//! dtmail - Dialtone mail.
//!
//! Letters are left at a world, sealed so only the person they are for can
//! read them, and collected from every world in your list. There is no mail
//! server and no address: you write to a friend's key.

use dtnet::Letter;
use dtui::{pal, Key, Res, Ui};
use proto::Identity;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const BAR: i32 = 38;
const BUTTONS: [&str; 4] = ["Check mail", "Write", "Reply", "Delete"];
const TEXT_MAX: usize = 2000;

struct Draft {
    /// (key, name) of everyone we could write to
    people: Vec<(String, String)>,
    to: usize,
    worlds: Vec<(String, String)>,
    world: usize,
    text: String,
}

enum Note {
    Said(String),
    Checked(String),
    Sent(Letter),
    Failed(String),
}

struct Mail {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    id: Arc<Identity>,
    letters: Vec<Letter>,
    sel: usize,
    draft: Option<Draft>,
    status: String,
    busy: bool,
    tx: Sender<Note>,
    rx: Receiver<Note>,
}

fn ago(t: u64) -> String {
    match proto::now().saturating_sub(t) {
        0..=90 => "just now".into(),
        s @ 91..=5400 => format!("{} min ago", s / 60),
        s @ 5401..=129_600 => format!("{} h ago", s / 3600),
        s => format!("{} days ago", s / 86_400),
    }
}

fn main() -> Res<()> {
    let mut to = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--to" => to = args.next(),
            _ => {
                eprintln!("usage: dtmail [--to KEY]");
                std::process::exit(2);
            }
        }
    }
    let ui = Ui::new()?;
    let (w, h) = (600, 440);
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Mail");
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    let (tx, rx) = channel();
    let mut m = Mail { ui, win, buf, w, h, id: Arc::new(dtnet::identity()?), letters: vec![], sel: 0, draft: None, status: String::new(), busy: false, tx, rx };
    m.reload();
    m.check();
    if let Some(k) = to {
        m.write_to(Some(&k));
    }
    let mut dirty = true;
    loop {
        while let Some(ev) = m.ui.conn.poll_for_event()? {
            dirty = true;
            match ev {
                Event::KeyPress(e) => {
                    let st = u16::from(e.state);
                    m.key(keys.lookup(e.detail, st & 1 != 0), st & 4 != 0);
                }
                Event::ButtonPress(e) => match e.detail {
                    1 => m.click(e.event_x as i32, e.event_y as i32),
                    4 => m.pick(m.sel.saturating_sub(1)),
                    5 => m.pick(m.sel + 1),
                    _ => {}
                },
                Event::ConfigureNotify(e) => {
                    let (nw, nh) = (e.width as i32, e.height as i32);
                    if (nw, nh) != (m.w, m.h) {
                        (m.w, m.h) = (nw, nh);
                        let _ = m.ui.conn.free_pixmap(m.buf);
                        m.buf = m.ui.conn.generate_id()?;
                        m.ui.conn.create_pixmap(m.ui.depth, m.buf, m.win, nw.max(1) as u16, nh.max(1) as u16)?;
                    }
                }
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
                _ => {}
            }
        }
        while let Ok(n) = m.rx.try_recv() {
            dirty = true;
            match n {
                Note::Said(s) => m.status = s,
                Note::Checked(s) => {
                    m.status = s;
                    m.busy = false;
                    m.reload();
                }
                Note::Sent(l) => {
                    m.status = format!("Left for {} in {}.", l.name, l.world);
                    m.busy = false;
                    let mut all = dtnet::letters();
                    all.push(l);
                    let _ = dtnet::save_letters(&all);
                    m.draft = None;
                    m.reload();
                }
                Note::Failed(s) => {
                    m.status = format!("Not sent: {s}");
                    m.busy = false;
                }
            }
        }
        if dirty {
            m.draw();
            dirty = false;
        }
        m.ui.flush();
        std::thread::sleep(Duration::from_millis(25));
    }
}

impl Mail {
    /// Letters newest first, keeping the selection on the same one.
    fn reload(&mut self) {
        let was = self.letters.get(self.sel).cloned();
        self.letters = dtnet::letters();
        self.letters.sort_by_key(|l| std::cmp::Reverse(l.time));
        self.sel = was.and_then(|w| self.letters.iter().position(|l| l.time == w.time && l.key == w.key && l.text == w.text)).unwrap_or(0);
    }

    fn check(&mut self) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = "Checking your worlds...".into();
        let (tx, id) = (self.tx.clone(), self.id.clone());
        std::thread::spawn(move || {
            let (mut new, mut asked, mut ok) = (0, 0, 0);
            for (addr, name) in dtnet::bookmarks() {
                if dtnet::known_key(&addr).is_none() {
                    continue;
                }
                asked += 1;
                let _ = tx.send(Note::Said(format!("Checking {name}...")));
                if let Ok(p) = dtnet::lobby(&addr, &id, None) {
                    ok += 1;
                    new += p.new_mail.len();
                }
            }
            let _ = tx.send(Note::Checked(format!("{new} new. {ok} of {asked} worlds answered.")));
        });
    }

    fn write_to(&mut self, key: Option<&str>) {
        let mut people: Vec<(String, String)> = dtnet::friends().into_iter().map(|f| (f.key, f.name)).collect();
        for l in &self.letters {
            if !people.iter().any(|p| p.0 == l.key) {
                people.push((l.key.clone(), l.name.clone()));
            }
        }
        // one address under two names is still one world
        let mut worlds: Vec<(String, String)> = vec![];
        let mut keys = vec![];
        for (a, n) in dtnet::bookmarks() {
            if let Some(k) = dtnet::known_key(&a) {
                if !keys.contains(&k) {
                    keys.push(k);
                    worlds.push((a, n));
                }
            }
        }
        if people.is_empty() || worlds.is_empty() {
            self.status = "You need a friend and a world you have visited before you can write.".into();
            return;
        }
        let to = key.and_then(|k| people.iter().position(|p| p.0 == k)).unwrap_or(0);
        self.draft = Some(Draft { people, to, worlds, world: 0, text: String::new() });
        self.status.clear();
    }

    fn post(&mut self) {
        let Some(d) = &self.draft else { return };
        let text = d.text.trim().to_string();
        if self.busy || text.is_empty() {
            self.status = if self.busy { "One moment...".into() } else { "The letter is empty.".into() };
            return;
        }
        let ((key, name), (addr, world)) = (d.people[d.to].clone(), d.worlds[d.world].clone());
        self.busy = true;
        self.status = format!("Taking it to {world}...");
        let (tx, id) = (self.tx.clone(), self.id.clone());
        std::thread::spawn(move || {
            let _ = tx.send(match dtnet::lobby(&addr, &id, Some((&key, &text))) {
                Ok(_) => Note::Sent(Letter { key, name, text, time: proto::now(), world, sent: true, read: true }),
                Err(e) => Note::Failed(e),
            });
        });
    }

    /// Select a letter, which also marks it read.
    fn pick(&mut self, i: usize) {
        if self.draft.is_some() || self.letters.is_empty() {
            return;
        }
        self.sel = i.min(self.letters.len() - 1);
        self.mark_read();
    }

    fn mark_read(&mut self) {
        let Some(l) = self.letters.get_mut(self.sel).filter(|l| !l.read) else { return };
        l.read = true;
        let mut all = dtnet::letters();
        for o in all.iter_mut().filter(|o| o.time == l.time && o.key == l.key && o.text == l.text) {
            o.read = true;
        }
        let _ = dtnet::save_letters(&all);
    }

    fn button(&mut self, i: usize) {
        if self.draft.is_some() {
            match i {
                0 => self.post(),
                _ => {
                    self.draft = None;
                    self.status.clear();
                }
            }
            return;
        }
        let cur = self.letters.get(self.sel).cloned();
        match (i, cur) {
            (0, _) => self.check(),
            (1, _) => self.write_to(None),
            (2, Some(l)) => self.write_to(Some(&l.key)),
            (3, Some(l)) => {
                let mut all = dtnet::letters();
                all.retain(|o| *o != l);
                let _ = dtnet::save_letters(&all);
                let at = self.sel;
                self.reload();
                self.sel = at.min(self.letters.len().saturating_sub(1));
                self.status = "Deleted.".into();
            }
            _ => {}
        }
    }

    fn buttons(&self) -> &'static [&'static str] {
        if self.draft.is_some() { &["Send", "Discard"] } else { &BUTTONS }
    }

    fn button_x(&self, i: usize) -> (i32, i32) {
        let b = self.buttons();
        let w = |i: usize| self.ui.text_w(b[i]) + 22;
        (8 + (0..i).map(|j| w(j) + 6).sum::<i32>(), w(i))
    }

    fn list(&self) -> (i32, i32, usize, usize) {
        let row_h = self.ui.ch as i32 + 8;
        let rows = ((self.h / 2 - BAR - 8) / row_h).max(3) as usize;
        (BAR + 4, row_h, rows, (self.sel + 1).saturating_sub(rows))
    }

    fn click(&mut self, x: i32, y: i32) {
        if y < BAR {
            let hit = (0..self.buttons().len()).find(|i| { let (bx, bw) = self.button_x(*i); x >= bx && x < bx + bw });
            if let Some(i) = hit {
                self.button(i);
            }
            return;
        }
        let ch = self.ui.ch as i32;
        if let Some(d) = &mut self.draft {
            // the To and World lines step through the choices
            if y < BAR + ch + 14 {
                d.to = (d.to + 1) % d.people.len();
            } else if y < BAR + 2 * (ch + 14) {
                d.world = (d.world + 1) % d.worlds.len();
            }
            return;
        }
        let (y0, row_h, rows, top) = self.list();
        let i = top + ((y - y0).max(0) / row_h) as usize;
        if y >= y0 && y < y0 + rows as i32 * row_h && i < self.letters.len() {
            self.pick(i);
        }
    }

    fn key(&mut self, k: Key, ctrl: bool) {
        if let Some(d) = &mut self.draft {
            match k {
                Key::Enter if ctrl => self.post(),
                Key::Enter => d.text.push('\n'),
                Key::Up => d.to = (d.to + 1) % d.people.len(),
                Key::Down => d.world = (d.world + 1) % d.worlds.len(),
                Key::Backspace => {
                    d.text.pop();
                }
                Key::Char(c) if !ctrl && d.text.len() < TEXT_MAX => d.text.push(c),
                Key::Escape => self.button(1),
                _ => {}
            }
            return;
        }
        match k {
            Key::Up => self.pick(self.sel.saturating_sub(1)),
            Key::Down => self.pick(self.sel + 1),
            Key::Enter => self.mark_read(),
            Key::Char('c') => self.button(0),
            Key::Char('w') => self.button(1),
            Key::Char('r') => self.button(2),
            Key::Char('d') => self.button(3),
            _ => {}
        }
    }

    fn draw(&self) {
        let (ui, b, w, h) = (&self.ui, self.buf, self.w, self.h);
        let ch = ui.ch as i32;
        ui.fill(b, pal::FACE, 0, 0, w, h);
        for (i, label) in self.buttons().iter().enumerate() {
            let (x, bw) = self.button_x(i);
            ui.button(b, x, 6, bw, BAR - 12, label, false);
        }
        let cols = ((w - 36) / ui.cw as i32).max(8) as usize;
        let foot = h - ch - 10;
        if let Some(d) = &self.draft {
            let rows = [("To:", &d.people[d.to].1, d.people.len(), "Up"), ("Leave at:", &d.worlds[d.world].1, d.worlds.len(), "Down")];
            for (i, (label, val, n, key)) in rows.iter().enumerate() {
                let y = BAR + i as i32 * (ch + 14);
                ui.text(b, 12, y + 6, pal::BLACK, pal::FACE, label);
                ui.bevel(b, 100, y, w - 108, ch + 12, false, pal::WHITE);
                ui.text(b, 108, y + 6, pal::BLACK, pal::WHITE, val);
                let hint = format!("{key}: next of {n}");
                ui.text(b, w - 18 - ui.text_w(&hint), y + 6, pal::SHADE, pal::WHITE, &hint);
            }
            let y = BAR + 2 * (ch + 14) + 4;
            ui.bevel(b, 8, y, w - 16, foot - y - 6, false, pal::PAPER);
            let lines = dtui::wrap(&format!("{}_", d.text), cols);
            let vis = ((foot - y - 20) / (ch + 2)).max(1) as usize;
            for (i, l) in lines.iter().skip(lines.len().saturating_sub(vis)).enumerate() {
                ui.text(b, 18, y + 8 + i as i32 * (ch + 2), pal::BLACK, pal::PAPER, l);
            }
            let s = if self.status.is_empty() { "Ctrl+Enter sends. Only they can read it." } else { &self.status };
            ui.text(b, 10, foot, pal::BLACK, pal::FACE, s);
        } else {
            let (y0, row_h, rows, top) = self.list();
            ui.bevel(b, 8, BAR, w - 16, rows as i32 * row_h + 8, false, pal::PAPER);
            if self.letters.is_empty() {
                ui.text(b, 20, y0 + 8, pal::SHADE, pal::PAPER, "No letters yet.");
            }
            for (row, (i, l)) in self.letters.iter().enumerate().skip(top).take(rows).enumerate() {
                let y = y0 + row as i32 * row_h;
                let (fg, bg) = if i == self.sel { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::PAPER) };
                if i == self.sel {
                    ui.fill(b, bg, 10, y, w - 20, row_h);
                }
                if !l.read {
                    ui.fill(b, pal::HOT, 15, y + row_h / 2 - 3, 6, 6);
                }
                let who = format!("{} {}", if l.sent { "to" } else { "from" }, l.name);
                let when = ago(l.time);
                ui.text(b, 28, y + 4, fg, bg, &who);
                let sx = 28 + 32 * ui.cw as i32;
                let room = ((w - 30 - ui.text_w(&when) - sx) / ui.cw as i32).max(0) as usize;
                ui.text(b, sx, y + 4, fg, bg, &l.text.replace('\n', " ").chars().take(room).collect::<String>());
                ui.text(b, w - 18 - ui.text_w(&when), y + 4, if i == self.sel { ui.theme.accent } else { pal::SHADE }, bg, &when);
            }
            let y = BAR + rows as i32 * row_h + 16;
            ui.bevel(b, 8, y, w - 16, foot - y - 6, false, pal::WHITE);
            if let Some(l) = self.letters.get(self.sel) {
                ui.text(b, 18, y + 8, pal::SHADE, pal::WHITE, &format!("{} {}, by way of {}", if l.sent { "To" } else { "From" }, l.name, l.world));
                let vis = ((foot - y - 24 - ch) / (ch + 2)).max(1) as usize;
                for (i, line) in dtui::wrap(&l.text, cols).iter().take(vis).enumerate() {
                    ui.text(b, 18, y + 14 + ch + i as i32 * (ch + 2), pal::BLACK, pal::WHITE, line);
                }
            }
            ui.text(b, 10, foot, pal::BLACK, pal::FACE, &self.status);
        }
        let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
    }
}
