//! dtcast - a big screen in a room of a world: watch what someone shows
//! there, or show your own desktop, a window or a picture.
//!
//! The world browser starts it, with a pass for the screen.

mod grab;
mod line;

use dtui::{Choose, Said};
use dtui::{pal, Key, Res, Ui};
use grab::What;
use line::News;
use proto::cast::Ask;
use std::sync::atomic::{AtomicU8, Ordering};
use std::thread::JoinHandle;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const BAR: i32 = 36;
const FOOT: i32 = 26;

struct App {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    addr: String,
    pass: String,
    /// width, height and points of what is shown
    pic: (usize, usize, Vec<u32>),
    now: Option<(Option<String>, bool, bool, bool, bool)>,
    note: String,
    trouble: String,
    gone: bool,
    watched: u32,
    /// we show something; set to END or NEXT to end it
    ours: Option<(Arc<AtomicU8>, JoinHandle<()>)>,
    list: Option<(Vec<(String, Option<What>)>, usize)>,
    choose: Option<Choose>,
    full: bool,
    asks: Sender<Ask>,
    tell: Sender<News>,
}

fn main() -> Res<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (Some(addr), Some(pass)) = (a.first().filter(|a| !a.starts_with('-')), a.get(1)) else {
        eprintln!("usage: dtcast ADDRESS PASS PLACE\nThe world browser starts this when you click a big screen.");
        std::process::exit(2);
    };
    let ui = Ui::new()?;
    let on = ui.free(ui.screen_in_use());
    let (w, h) = (820.min(on.w - 20), 560.min(on.h - 40));
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let place = proto::clean_text(a.get(2).map_or("", |p| p), 40);
    let del = ui.setup_app(win, &if place.is_empty() { "Big screen".into() } else { format!("Big screen in {place}") });
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let (tell, news) = channel();
    let (asks, asked) = channel();
    {
        let (addr, pass, tell) = (addr.clone(), pass.clone(), tell.clone());
        std::thread::spawn(move || line::watch(addr, pass, asked, tell));
    }
    let mut a = App { ui, win, buf, w, h, addr: addr.clone(), pass: pass.clone(), pic: (0, 0, vec![]), now: None, note: String::new(), trouble: String::new(), gone: false, watched: 0, ours: None, list: None, choose: None, full: false, asks, tell };
    let mut dirty = true;
    loop {
        while let Some(ev) = a.ui.conn.poll_for_event()? {
            dirty |= a.ui.settings_changed(&ev);
            match ev {
                Event::KeyPress(e) => {
                    if !a.key(keys.lookup(e.detail, e.state.into())) {
                        return a.bye();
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
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => return a.bye(),
                _ => {}
            }
        }
        dirty |= a.hear(&news);
        if dirty {
            a.draw();
            a.ui.flush();
            dirty = false;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

impl App {
    /// Take down what we show before we go.
    fn bye(&mut self) -> Res<()> {
        if let Some((s, t)) = self.ours.take() {
            s.store(line::END, Ordering::Relaxed);
            // it says so to the world, if that answers
            let began = Instant::now();
            while !t.is_finished() && began.elapsed() < Duration::from_millis(1500) {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        Ok(())
    }

    fn hear(&mut self, news: &Receiver<News>) -> bool {
        let mut any = false;
        let began = Instant::now();
        while let Ok(n) = news.try_recv() {
            any = true;
            match n {
                News::Now { by, mine, show, runs, open } => {
                    if by.is_none() {
                        self.pic = (0, 0, vec![]);
                    }
                    self.now = Some((by, mine, show, runs, open));
                }
                News::Size(w, h) => self.pic = (w, h, vec![0x202428; w * h]),
                News::Tile(i, px) => {
                    let (w, h, all) = &mut self.pic;
                    if i < proto::cast::tiles(*w, *h) {
                        let (x, y, tw, th) = grab::tile(i, *w, *h);
                        if px.len() == tw * th {
                            for (r, row) in px.chunks_exact(tw).enumerate() {
                                let at = (y + r) * *w + x;
                                all[at..at + tw].copy_from_slice(row);
                            }
                        }
                    }
                }
                News::Watched(n) => self.watched = n,
                News::Ended(why) => {
                    self.ours = None;
                    self.note = if why.is_empty() { "You show nothing any more.".into() } else { why };
                }
                News::Gone(why) => {
                    self.gone = true;
                    self.trouble = why;
                    self.pic = (0, 0, vec![]);
                    if let Some((s, _)) = &self.ours {
                        s.store(line::END, Ordering::Relaxed);
                    }
                }
                News::Trouble(t) => self.trouble = t,
                News::Fine => self.trouble.clear(),
            }
            if began.elapsed() > Duration::from_millis(60) {
                break;
            }
        }
        any
    }

    fn title_of(&self, w: Window) -> String {
        let c = &self.ui.conn;
        let get = |p: Atom| c.get_property(false, w, p, AtomEnum::ANY, 0, 200).ok().and_then(|r| r.reply().ok()).map(|r| String::from_utf8_lossy(&r.value).to_string()).filter(|t| !t.is_empty());
        proto::clean_text(&get(self.ui.atom("_NET_WM_NAME")).or_else(|| get(AtomEnum::WM_NAME.into())).unwrap_or_else(|| "A window".into()), 60)
    }
    /// What there is to show.
    fn open_list(&mut self) {
        let k = self.ui.conn.size();
        let mut v: Vec<(String, Option<What>)> = vec![];
        let all = &self.ui.screens;
        for (i, s) in all.iter().enumerate() {
            v.push((if all.len() == 1 { "My whole screen".into() } else { format!("Screen {}, {} by {}", i + 1, s.w * k, s.h * k) }, Some(What::Part(s.x * k, s.y * k, s.w * k, s.h * k))));
        }
        v.push(("A picture...".into(), None));
        let wins: Vec<Window> = self.ui.conn.get_property(false, self.ui.root, self.ui.atom("_NET_CLIENT_LIST"), AtomEnum::WINDOW, 0, 400).ok().and_then(|r| r.reply().ok()).and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default();
        v.extend(wins.into_iter().filter(|w| *w != self.win).map(|w| (self.title_of(w), Some(What::Window(w)))));
        self.list = Some((v, 0));
    }
    fn take(&mut self) {
        let Some((v, i)) = self.list.take() else { return };
        match v.get(i) {
            Some((_, Some(w))) => self.show(w.clone()),
            Some((_, None)) => self.choose = Some(Choose::new("Which picture?", dtwall::is_picture, "Pictures", self.area())),
            None => {}
        }
    }
    fn show(&mut self, what: What) {
        let old = self.ours.take().map(|(s, t)| {
            s.store(line::NEXT, Ordering::Relaxed);
            t
        });
        let stop = Arc::new(AtomicU8::new(0));
        self.note.clear();
        self.watched = 0;
        let (addr, pass, tell) = (self.addr.clone(), self.pass.clone(), self.tell.clone());
        let on = stop.clone();
        let t = std::thread::spawn(move || {
            // two at once would get in each other's way
            let _ = old.map(|t| t.join());
            line::show(addr, pass, what, on, tell)
        });
        self.ours = Some((stop, t));
    }
    fn stop(&mut self) {
        match &self.ours {
            Some((s, _)) => s.store(line::END, Ordering::Relaxed),
            None => {
                let _ = self.asks.send(Ask::Stop { pass: self.pass.clone() });
            }
        }
    }
    fn full(&mut self, on: bool) {
        self.full = on;
        let ev = ClientMessageEvent::new(32, self.win, self.ui.atom("_NET_WM_STATE"), [on as u32, self.ui.atom("_NET_WM_STATE_FULLSCREEN"), 0, 1, 0]);
        let _ = self.ui.conn.send_event(false, self.ui.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
    }

    /// Buttons along the top: x, width, words, and what they do.
    fn buttons(&self) -> Vec<(i32, i32, &'static str, char)> {
        let Some((by, mine, show, runs, open)) = self.now.as_ref().filter(|_| !self.gone) else { return vec![] };
        let mut v: Vec<(&'static str, char)> = vec![];
        if *show && (by.is_none() || *mine || *runs) {
            v.push(("Show something...", 's'));
        }
        if by.is_some() && (*mine || *runs) {
            v.push(("Stop", 'x'));
        }
        if *runs {
            v.push((if *open { "Others may show: yes" } else { "Others may show: no" }, 'o'));
        }
        if by.is_some() {
            v.push(("Full screen", 'f'));
        }
        let mut x = 6;
        v.into_iter().map(|(t, c)| {
            let w = self.ui.text_w(t) + 18;
            x += w + 5;
            (x - w - 5, w, t, c)
        }).collect()
    }
    fn act(&mut self, c: char) {
        if !self.buttons().iter().any(|b| b.3 == c) {
            return;
        }
        match c {
            's' => self.open_list(),
            'x' => self.stop(),
            'o' => {
                let on = !self.now.as_ref().is_some_and(|n| n.4);
                if let Some(n) = &mut self.now {
                    n.4 = on;
                }
                let _ = self.asks.send(Ask::Open { pass: self.pass.clone(), on });
            }
            _ => self.full(!self.full),
        }
    }
    fn area(&self) -> (i32, i32, i32, i32) {
        if self.full { (0, 0, self.w, self.h) } else { (6, BAR, self.w - 12, (self.h - BAR - FOOT).max(20)) }
    }
    /// The first row of the list, and how high they are.
    fn rows(&self) -> (i32, i32) {
        (BAR + 34, self.ui.ch as i32 + 10)
    }

    /// False to close.
    fn key(&mut self, k: Key) -> bool {
        if let Some(c) = &mut self.choose {
            match c.key(k) {
                Said::Closed => self.choose = None,
                Said::Took(p) => {
                    self.choose = None;
                    self.show(What::Picture(p));
                }
                Said::Nothing => {}
            }
            return true;
        }
        if let Some((v, i)) = &mut self.list {
            match k {
                Key::Up => *i = i.saturating_sub(1),
                Key::Down => *i = (*i + 1).min(v.len() - 1),
                Key::Enter => self.take(),
                Key::Escape => self.list = None,
                _ => {}
            }
            return true;
        }
        match k {
            Key::Escape if self.full => self.full(false),
            Key::Escape => return false,
            Key::Char(c) => self.act(c.to_ascii_lowercase()),
            _ => {}
        }
        true
    }
    fn click(&mut self, x: i32, y: i32, button: u8, time: u32) {
        if let Some(c) = &mut self.choose {
            match button {
                4 => c.scroll(-3),
                5 => c.scroll(3),
                1 => match c.click(x, y, time) {
                    Said::Closed => self.choose = None,
                    Said::Took(p) => {
                        self.choose = None;
                        self.show(What::Picture(p));
                    }
                    Said::Nothing => {}
                },
                _ => {}
            }
            return;
        }
        if button != 1 {
            return;
        }
        if self.full {
            return self.full(false);
        }
        if y < BAR {
            let hit = self.buttons().iter().find(|b| (b.0..b.0 + b.1).contains(&x)).map(|b| b.3);
            self.list = None;
            if let Some(c) = hit {
                self.act(c);
            }
            return;
        }
        let (top, row) = self.rows();
        if let Some((v, i)) = &mut self.list {
            let n = (y - top).div_euclid(row);
            if (0..v.len() as i32).contains(&n) {
                *i = n as usize;
                self.take();
            }
        }
    }

    fn draw(&mut self) {
        let (ui, b, w, h) = (&self.ui, self.buf, self.w, self.h);
        let (ch, cw) = (ui.ch as i32, ui.cw as i32);
        ui.fill(b, if self.full { 0 } else { pal::FACE }, 0, 0, w, h);
        let (ax, ay, aw, ah) = self.area();
        if let Some(c) = &self.choose {
            c.draw(ui, b);
        } else if let Some((v, sel)) = &self.list {
            ui.bevel(b, ax, ay, aw, ah, false, pal::PAPER);
            ui.text(b, ax + 12, ay + 10, pal::BLACK, pal::PAPER, "What should everyone here see?");
            let (top, row) = self.rows();
            for (i, (t, _)) in v.iter().enumerate().take(((ay + ah - top) / row).max(0) as usize) {
                let y = top + i as i32 * row;
                let (bg, fg) = if i == *sel { (ui.theme.title, 0xffffff) } else { (pal::PAPER, pal::BLACK) };
                ui.fill(b, bg, ax + 4, y, aw - 8, row);
                ui.text(b, ax + 14, y + 5, fg, bg, &Ui::cut(t, ((aw - 40) / cw).max(4) as usize));
            }
        } else {
            if !self.full {
                ui.bevel(b, ax, ay, aw, ah, false, 0x101418);
            }
            let (pw, ph, px) = &self.pic;
            if *pw > 0 {
                // real points, however large everything else is
                let k = ui.conn.size();
                let (rw, rh) = (((aw - 4) * k).max(1) as f64, ((ah - 4) * k).max(1) as f64);
                let z = (rw / *pw as f64).min(rh / *ph as f64);
                let (nw, nh) = (((*pw as f64 * z) as usize).max(1), ((*ph as f64 * z) as usize).max(1));
                let small = grab::scale(px, *pw, *ph, nw, nh);
                ui.sharp_picture(b, ax + (aw - nw as i32 / k) / 2, ay + (ah - nh as i32 / k) / 2, nw, &small);
            } else {
                let t = if self.gone { self.trouble.as_str() } else if self.now.is_none() { if self.trouble.is_empty() { "Going to the screen..." } else { &self.trouble } } else if self.ours.is_some() { "One moment..." } else { "Nobody shows anything here now." };
                for (i, l) in dtui::wrap(t, ((aw - 40) / cw).max(8) as usize).iter().enumerate() {
                    ui.text(b, ax + (aw - ui.text_w(l)) / 2, ay + ah / 2 - ch + i as i32 * (ch + 2), 0xc8ccd0, 0x101418, l);
                }
            }
        }
        if !self.full {
            for (x, bw, t, c) in self.buttons() {
                ui.button(b, x, 5, bw, 26, t, c == 'o' && self.now.as_ref().is_some_and(|n| n.4) || c == 's' && self.list.is_some());
            }
            let who = match &self.now {
                Some((Some(_), true, ..)) => match self.watched { 0 => "You show this. Nobody watches yet.".into(), 1 => "You show this. One person watches.".into(), n => format!("You show this. {n} people watch.") },
                Some((Some(by), ..)) => format!("{by} shows this."),
                _ => String::new(),
            };
            let (t, col) = if !self.trouble.is_empty() && !self.gone { (&self.trouble, pal::HOT) } else if !self.note.is_empty() && who.is_empty() { (&self.note, pal::SHADE) } else { (&who, pal::BLACK) };
            ui.text(b, 10, h - FOOT + (FOOT - ch) / 2, col, pal::FACE, &Ui::cut(t, ((w - 20) / cw).max(4) as usize));
        }
        let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
    }
}
