//! dtblue - the Bluetooth window: what is near, joining and leaving.

use dtblue::{Ask, Dev, Question, State, Told};
use dtui::{pal, Key, Res, Ui};
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const ROW: i32 = 28;
const TOP: i32 = 54;
const FOOT: i32 = 92;

struct Win {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    st: Option<State>,
    sel: Option<String>,
    top: usize,
    note: String,
    busy: bool,
    ask: Option<(String, Question)>,
    typed: String,
    clicked: u32,
    tx: Sender<Ask>,
}

fn main() -> Res<()> {
    let ui = Ui::new()?;
    let (w, h) = (470, 420);
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Bluetooth");
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let (tx, asks) = channel();
    let (told, rx) = channel();
    std::thread::spawn(move || dtblue::work(asks, |t| told.send(t).is_ok()));
    let mut a = Win { ui, win, buf, w, h, st: None, sel: None, top: 0, note: String::new(), busy: false, ask: None, typed: String::new(), clicked: 0, tx };
    let mut dirty = true;
    loop {
        while let Some(ev) = a.ui.conn.poll_for_event()? {
            dirty |= a.ui.settings_changed(&ev);
            match ev {
                Event::KeyPress(e) => {
                    if !a.key(keys.lookup(e.detail, e.state.into())) {
                        return Ok(());
                    }
                    dirty = true;
                }
                Event::ButtonPress(e) => {
                    a.click(e.event_x as i32, e.event_y as i32, e.detail, e.time);
                    dirty = true;
                }
                Event::ConfigureNotify(e) if (e.width as i32, e.height as i32) != (a.w, a.h) => {
                    (a.w, a.h) = (e.width as i32, e.height as i32);
                    let _ = a.ui.conn.free_pixmap(a.buf);
                    a.buf = a.ui.conn.generate_id()?;
                    a.ui.conn.create_pixmap(a.ui.depth, a.buf, a.win, e.width.max(1), e.height.max(1))?;
                    dirty = true;
                }
                Event::Expose(_) => dirty = true,
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
                _ => {}
            }
        }
        while let Ok(t) = rx.try_recv() {
            match t {
                Told::State(s) if a.st.as_ref() == Some(&s) => continue,
                Told::State(s) => {
                    a.st = Some(s);
                    a.keep_in_sight();
                }
                Told::Question(n, q) => {
                    a.typed.clear();
                    a.ask = Some((n, q));
                }
                Told::Done(t) => {
                    (a.busy, a.ask, a.note) = (false, None, t);
                }
            }
            dirty = true;
        }
        if dirty {
            a.draw();
            dirty = false;
        }
        a.ui.flush();
        std::thread::sleep(Duration::from_millis(40));
    }
}

impl Win {
    fn devs(&self) -> &[Dev] {
        self.st.as_ref().filter(|s| s.on).map_or(&[], |s| &s.devs)
    }
    fn at(&self) -> Option<usize> {
        self.devs().iter().position(|n| Some(&n.id) == self.sel.as_ref())
    }
    fn chosen(&self) -> Option<Dev> {
        self.at().map(|i| self.devs()[i].clone())
    }
    fn rows(&self) -> usize {
        ((self.h - TOP - FOOT - 6) / ROW).max(1) as usize
    }
    fn keep_in_sight(&mut self) {
        let rows = self.rows();
        self.top = self.top.min(self.devs().len().saturating_sub(rows));
        if let Some(i) = self.at() {
            let least = (i + 1).saturating_sub(rows);
            self.top = self.top.clamp(least, i.max(least));
        }
    }
    fn send(&mut self, a: Ask, note: String) {
        if !self.busy {
            self.busy = true;
            self.note = note;
            let _ = self.tx.send(a);
        }
    }
    fn join(&mut self) {
        let Some(d) = self.chosen() else { return };
        let t = format!("{} {}...", if d.here { "Disconnecting" } else { "Connecting to" }, d.name);
        self.send(if d.here { Ask::Leave(d) } else { Ask::Join(d) }, t);
    }
    /// What the buttons of a question do. It is not over yet: what comes of
    /// it is told later.
    fn answer(&mut self, yes: bool) {
        let Some((_, q)) = &self.ask else { return };
        let t = match q {
            Question::Enter(digits) if yes => {
                if self.typed.is_empty() || self.typed.len() > if *digits { 6 } else { 16 } {
                    return;
                }
                Some(self.typed.clone())
            }
            Question::Type(_) if yes => return,
            _ => yes.then(String::new),
        };
        self.ask = None;
        let _ = self.tx.send(Ask::Answer(t));
    }

    fn key(&mut self, k: Key) -> bool {
        if let Some((_, q)) = &self.ask {
            match (k, q) {
                (Key::Escape, _) => self.answer(false),
                (Key::Enter, _) => self.answer(true),
                (Key::Backspace, _) => {
                    self.typed.pop();
                }
                (Key::Char(c), Question::Enter(digits)) if self.typed.len() < 16 && (c.is_ascii_digit() || !digits && c.is_ascii_graphic()) => self.typed.push(c),
                _ => {}
            }
            return true;
        }
        let n = self.devs().len();
        let to = match k {
            Key::Escape => return false,
            Key::Enter => {
                self.join();
                return true;
            }
            Key::Down => self.at().map_or(0, |i| (i + 1).min(n.saturating_sub(1))),
            Key::Up => self.at().map_or(0, |i| i.saturating_sub(1)),
            _ => return true,
        };
        self.sel = self.devs().get(to).map(|n| n.id.clone());
        self.keep_in_sight();
        true
    }

    fn buttons(&self) -> Vec<((i32, i32, i32, i32), &'static str)> {
        let bh = self.ui.ch as i32 + 12;
        let y = self.h - bh - 10;
        if let Some((_, q)) = &self.ask {
            return match q {
                Question::Type(_) => vec![((12, y, 110, bh), "Cancel")],
                Question::Enter(_) => vec![((12, y, 110, bh), "Go on"), ((130, y, 110, bh), "Cancel")],
                _ => vec![((12, y, 110, bh), "Yes"), ((130, y, 110, bh), "No")],
            };
        }
        let mut v = vec![];
        let Some(st) = self.st.as_ref().filter(|s| s.there) else { return v };
        v.push(((self.w - 118, 10, 106, bh), if st.on { "Turn it off" } else { "Turn it on" }));
        if let Some(d) = self.chosen() {
            v.push(((12, y, 110, bh), if d.here { "Disconnect" } else { "Connect" }));
            if d.kept {
                v.push(((130, y, 110, bh), "Forget"));
            }
        }
        v
    }

    fn click(&mut self, x: i32, y: i32, button: u8, time: u32) {
        if matches!(button, 4 | 5) {
            let most = self.devs().len().saturating_sub(self.rows());
            self.top = if button == 5 { (self.top + 2).min(most) } else { self.top.saturating_sub(2) };
            return;
        }
        let hit = self.buttons().into_iter().find(|((bx, by, bw, bh), _)| (*bx..bx + bw).contains(&x) && (*by..by + bh).contains(&y));
        match hit.map(|h| h.1) {
            Some("Yes" | "Go on") => self.answer(true),
            Some("No" | "Cancel") => self.answer(false),
            Some("Connect" | "Disconnect") => self.join(),
            Some("Turn it off") => self.send(Ask::Power(false), "Turning it off...".into()),
            Some("Turn it on") => self.send(Ask::Power(true), "Turning it on...".into()),
            Some("Forget") => {
                if let Some(d) = self.chosen() {
                    self.send(Ask::Forget(d), String::new());
                }
            }
            _ if self.ask.is_none() && y >= TOP + 3 && y < self.h - FOOT => {
                let i = self.top + ((y - TOP - 3) / ROW) as usize;
                let id = self.devs().get(i).map(|n| n.id.clone());
                let quick = time.wrapping_sub(self.clicked) < 500;
                self.clicked = time;
                if quick && id.is_some() && id == self.sel {
                    self.join();
                } else {
                    self.sel = id;
                }
            }
            _ => {}
        }
    }

    fn draw(&self) {
        let (ui, d, w, h, ch) = (&self.ui, self.buf, self.w, self.h, self.ui.ch as i32);
        ui.fill(d, pal::FACE, 0, 0, w, h);
        let cols = |px: i32| (px / ui.cw as i32).max(0) as usize;
        let st = self.st.clone().unwrap_or_default();
        let line = if self.st.is_none() {
            "Looking...".into()
        } else if !st.there {
            "No Bluetooth here".into()
        } else if !st.on {
            "Bluetooth is off".into()
        } else {
            match st.devs.iter().filter(|d| d.here).count() {
                0 => "Looking for what is near...".into(),
                1 => format!("Connected to {}", st.devs.iter().find(|d| d.here).map_or("", |d| &d.name)),
                n => format!("Connected to {n} things"),
            }
        };
        ui.text(d, 14, 18, pal::BLACK, pal::FACE, &Ui::cut(&line, cols(w - 146)));
        let lh = h - TOP - FOOT;
        ui.bevel(d, 10, TOP, w - 20, lh, false, pal::PAPER);
        let none = if self.st.is_none() {
            ""
        } else if !st.there {
            "This computer has no Bluetooth that Linux can use, or the service for it (bluez) isn't running."
        } else if st.on && st.devs.is_empty() {
            "Nothing yet. Make the other thing ready to connect: on headphones and controllers one mostly holds a button until a light blinks."
        } else {
            ""
        };
        for (i, l) in dtui::wrap(none, cols(w - 48)).iter().enumerate() {
            ui.text(d, 22, TOP + 12 + i as i32 * (ch + 3), pal::SHADE, pal::PAPER, l);
        }
        for (r, n) in self.devs().iter().skip(self.top).take(self.rows()).enumerate() {
            let y = TOP + 3 + r as i32 * ROW;
            let on = Some(&n.id) == self.sel.as_ref();
            let (fg, bg) = if on { (pal::WHITE, pal::TITLE) } else { (pal::BLACK, pal::PAPER) };
            ui.fill(d, bg, 12, y, w - 24, ROW);
            let mut t = String::new();
            if let Some(b) = n.battery.filter(|_| n.here) {
                t += &format!("{b}%  ");
            }
            t += if n.here { "connected" } else if n.kept { "saved" } else { n.what };
            let sw = ui.text_w(&t);
            ui.text(d, w - 24 - sw, y + (ROW - ch) / 2, fg, bg, &t);
            ui.text(d, 22, y + (ROW - ch) / 2, fg, bg, &Ui::cut(&n.name, cols(w - 22 - 40 - sw)));
        }
        let y = h - FOOT + 6;
        if let Some((name, q)) = &self.ask {
            let n = Ui::cut(name, 24);
            let t = match q {
                Question::Same(c) => format!("{n} shows a number. Is it {c}?"),
                Question::Type(c) => format!("Type {c} on {n}, then press Enter there."),
                Question::Enter(_) => format!("The code of {n}, from its papers or its screen (often 0000):"),
                Question::Allow => format!("{n} wants to connect to this computer. Let it?"),
            };
            for (i, l) in dtui::wrap(&t, cols(w - 28)).iter().take(2).enumerate() {
                ui.text(d, 14, y + i as i32 * (ch + 1), pal::BLACK, pal::FACE, l);
            }
            if matches!(q, Question::Enter(_)) {
                let by = h - ch - 24;
                ui.bevel(d, 252, by + 2, w - 264, ch + 10, false, pal::FIELD);
                ui.text(d, 258, by + 7, pal::BLACK, pal::FIELD, &format!("{}_", self.typed));
            }
        } else {
            for (i, l) in dtui::wrap(&self.note, cols(w - 28)).iter().take(2).enumerate() {
                ui.text(d, 14, y + i as i32 * (ch + 1), pal::BLACK, pal::FACE, l);
            }
        }
        for ((x, y, bw, bh), t) in self.buttons() {
            ui.button(d, x, y, bw, bh, t, false);
        }
        let _ = ui.conn.copy_area(self.buf, self.win, ui.gc, 0, 0, 0, 0, w as u16, h as u16);
    }
}
