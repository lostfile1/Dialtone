//! dtlink - the network window: which Wi-Fi there is, joining and leaving.

use dtbus::Bus;
use dtlink::{Lock, Net, State};
use dtui::{pal, Clip, Key, Res, Ui};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const ROW: i32 = 28;
const TOP: i32 = 74;
const FOOT: i32 = 84;

enum Ask {
    Look,
    Wifi(bool),
    Join(Net, Option<String>),
    Leave(Net),
    Forget(Net),
}
enum Told {
    State(State),
    /// what came of it; the network whose password should be asked for
    Done(String, Option<Net>),
}

/// The part that waits for answers.
fn work(rx: Receiver<Ask>, tx: Sender<Told>) {
    let mut bus = Bus::system();
    if let Some(b) = &mut bus {
        dtlink::look_again(b);
    }
    loop {
        if bus.as_ref().is_none_or(|b| b.dead()) {
            bus = Bus::system();
        }
        let st = bus.as_mut().map(dtlink::state).unwrap_or_default();
        if tx.send(Told::State(st)).is_err() {
            return;
        }
        let ask = match rx.recv_timeout(Duration::from_millis(2500)) {
            Ok(a) => a,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(_) => return,
        };
        let Some(b) = &mut bus else { continue };
        let say = |r: Result<(), String>, ok: String| r.map_or_else(|e| e, |_| ok);
        let told = match ask {
            Ask::Look => {
                dtlink::look_again(b);
                std::thread::sleep(Duration::from_millis(1500));
                Told::Done(String::new(), None)
            }
            Ask::Wifi(on) => Told::Done(say(dtlink::set_wifi(b, on), String::new()), None),
            Ask::Leave(n) => Told::Done(say(dtlink::leave(b, &n), format!("Left {}.", n.name)), None),
            Ask::Forget(n) => Told::Done(say(dtlink::forget(b, &n), format!("Forgot {}.", n.name)), None),
            Ask::Join(n, p) => match dtlink::join(b, &n, p.as_deref()) {
                Ok(()) => Told::Done(format!("Connected to {}.", n.name), None),
                Err(e) => Told::Done(e, Some(n).filter(|n| n.lock != Lock::Open)),
            },
        };
        let _ = tx.send(told);
    }
}

struct Win {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    st: Option<State>,
    /// by name, since the list changes under it
    sel: Option<String>,
    top: usize,
    note: String,
    busy: bool,
    /// the network whose password is being typed
    ask: Option<Net>,
    typed: String,
    show: bool,
    clicked: u32,
    tx: Sender<Ask>,
}

fn main() -> Res<()> {
    let ui = Ui::new()?;
    let (w, h) = (470, 430);
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Network");
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let (tx, work_rx) = channel();
    let (work_tx, rx) = channel();
    std::thread::spawn(move || work(work_rx, work_tx));
    let mut a = Win { ui, win, buf, w, h, st: None, sel: None, top: 0, note: String::new(), busy: false, ask: None, typed: String::new(), show: false, clicked: 0, tx };
    let mut dirty = true;
    loop {
        while let Some(ev) = a.ui.conn.poll_for_event()? {
            dirty |= a.ui.settings_changed(&ev);
            match ev {
                Event::KeyPress(e) => {
                    if !a.key(keys.lookup(e.detail, e.state.into()), u16::from(e.state) & 4 != 0, e.time) {
                        return Ok(());
                    }
                    dirty = true;
                }
                Event::ButtonPress(e) => {
                    a.click(e.event_x as i32, e.event_y as i32, e.detail, e.time);
                    dirty = true;
                }
                Event::SelectionNotify(e) => {
                    if let Some(t) = Clip::answer(&a.ui, &e).filter(|_| a.ask.is_some()) {
                        a.typed.extend(t.trim().chars().filter(|c| !c.is_control()).take(64));
                    }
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
            dirty = true;
            match t {
                Told::State(s) => {
                    a.st = Some(s);
                    a.keep_in_sight();
                }
                Told::Done(t, again) => {
                    a.busy = false;
                    a.note = t;
                    if let Some(n) = again {
                        a.ask_for(n);
                    }
                }
            }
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
    fn nets(&self) -> &[Net] {
        self.st.as_ref().map_or(&[], |s| &s.nets)
    }
    fn at(&self) -> Option<usize> {
        self.nets().iter().position(|n| Some(&n.name) == self.sel.as_ref())
    }
    fn chosen(&self) -> Option<Net> {
        self.at().map(|i| self.nets()[i].clone())
    }
    fn rows(&self) -> usize {
        ((self.h - TOP - FOOT - 6) / ROW).max(1) as usize
    }
    fn keep_in_sight(&mut self) {
        let rows = self.rows();
        self.top = self.top.min(self.nets().len().saturating_sub(rows));
        if let Some(i) = self.at() {
            self.top = self.top.clamp((i + 1).saturating_sub(rows), i.max((i + 1).saturating_sub(rows)));
        }
    }
    fn send(&mut self, a: Ask, note: String) {
        if !self.busy {
            self.busy = true;
            self.note = note;
            let _ = self.tx.send(a);
        }
    }
    fn ask_for(&mut self, n: Net) {
        self.typed.clear();
        self.sel = Some(n.name.clone());
        self.ask = Some(n);
    }

    fn join(&mut self) {
        let Some(n) = self.chosen() else { return };
        if n.here {
            let t = format!("Leaving {}...", n.name);
            return self.send(Ask::Leave(n), t);
        }
        if n.lock == Lock::Work && !n.kept {
            self.note = "This one wants a name as well as a password. Set it up in a terminal with nmtui.".into();
        } else if n.kept || n.lock == Lock::Open {
            let t = format!("Joining {}...", n.name);
            self.send(Ask::Join(n, None), t);
        } else {
            self.note.clear();
            self.ask_for(n);
        }
    }
    fn done_typing(&mut self) {
        let Some(n) = self.ask.clone() else { return };
        if !dtlink::good_password(n.lock, &self.typed) {
            self.note = "A password there has 8 letters or more.".into();
            if n.lock == Lock::Wep {
                self.note = "A key there has 5, 10, 13 or 26 letters.".into();
            }
            return;
        }
        if self.busy {
            return;
        }
        self.ask = None;
        let t = format!("Joining {}...", n.name);
        let p = std::mem::take(&mut self.typed);
        self.send(Ask::Join(n, Some(p)), t);
    }

    fn key(&mut self, k: Key, ctrl: bool, time: u32) -> bool {
        if self.ask.is_some() {
            if k != Key::Enter {
                self.note.clear();
            }
            match k {
                Key::Escape => self.ask = None,
                Key::Enter => self.done_typing(),
                Key::Backspace => {
                    self.typed.pop();
                }
                Key::Char('v' | 'V') if ctrl => Clip::ask(&self.ui, self.win, time),
                Key::Char(c) if !ctrl && self.typed.chars().count() < 128 => self.typed.push(c),
                _ => {}
            }
            return true;
        }
        let n = self.nets().len();
        let to = match k {
            Key::Escape => return false,
            Key::Enter => {
                self.join();
                return true;
            }
            Key::Down => self.at().map_or(0, |i| (i + 1).min(n.saturating_sub(1))),
            Key::Up => self.at().map_or(0, |i| i.saturating_sub(1)),
            Key::Home => 0,
            Key::End => n.saturating_sub(1),
            _ => return true,
        };
        self.sel = self.nets().get(to).map(|n| n.name.clone());
        self.keep_in_sight();
        true
    }

    /// What can be pressed: where, and what it says.
    fn buttons(&self) -> Vec<((i32, i32, i32, i32), &'static str)> {
        let bh = self.ui.ch as i32 + 12;
        let y = self.h - bh - 10;
        if self.ask.is_some() {
            return vec![((12, y, 100, bh), "Join"), ((120, y, 100, bh), "Cancel"), ((self.w - 142, y, 130, bh), if self.show { "Hide it" } else { "Show it" })];
        }
        let mut v = vec![];
        let Some(st) = &self.st else { return v };
        if st.has_wifi {
            v.push(((self.w - 158, 10, 146, bh), if st.wifi_on { "Turn Wi-Fi off" } else { "Turn Wi-Fi on" }));
        }
        if st.has_wifi && st.wifi_on {
            if let Some(n) = self.chosen() {
                v.push(((12, y, 100, bh), if n.here { "Leave" } else { "Join" }));
                if n.kept {
                    v.push(((120, y, 100, bh), "Forget"));
                }
            }
            v.push(((self.w - 142, y, 130, bh), "Look again"));
        }
        v
    }

    fn click(&mut self, x: i32, y: i32, button: u8, time: u32) {
        if matches!(button, 4 | 5) {
            let most = self.nets().len().saturating_sub(self.rows());
            self.top = if button == 5 { (self.top + 2).min(most) } else { self.top.saturating_sub(2) };
            return;
        }
        let hit = self.buttons().into_iter().find(|((bx, by, bw, bh), _)| (*bx..bx + bw).contains(&x) && (*by..by + bh).contains(&y));
        match hit.map(|h| h.1) {
            Some("Join" | "Leave") if self.ask.is_some() => self.done_typing(),
            Some("Join" | "Leave") => self.join(),
            Some("Cancel") => self.ask = None,
            Some("Hide it" | "Show it") => self.show = !self.show,
            Some("Turn Wi-Fi off") => self.send(Ask::Wifi(false), "Turning Wi-Fi off...".into()),
            Some("Turn Wi-Fi on") => self.send(Ask::Wifi(true), "Turning Wi-Fi on...".into()),
            Some("Look again") => self.send(Ask::Look, "Looking...".into()),
            Some("Forget") => {
                if let Some(n) = self.chosen() {
                    self.send(Ask::Forget(n), String::new());
                }
            }
            _ if self.ask.is_none() && y >= TOP + 3 && y < self.h - FOOT => {
                let i = self.top + ((y - TOP - 3) / ROW) as usize;
                let name = self.nets().get(i).map(|n| n.name.clone());
                // two quick clicks on the same one join it
                let quick = time.wrapping_sub(self.clicked) < 500;
                self.clicked = time;
                if quick && name.is_some() && name == self.sel {
                    self.join();
                } else {
                    self.sel = name;
                }
            }
            _ => {}
        }
    }

    fn draw(&self) {
        let (ui, d, w, h, ch) = (&self.ui, self.buf, self.w, self.h, self.ui.ch as i32);
        ui.fill(d, pal::FACE, 0, 0, w, h);
        let cols = |px: i32| (px / ui.cw as i32).max(0) as usize;
        let Some(st) = &self.st else {
            ui.text(d, 14, 14, pal::BLACK, pal::FACE, "Looking...");
            return self.show_it();
        };
        // what it is on now
        let here = st.nets.iter().find(|n| n.here);
        let cable = st.wired.iter().any(|c| c.1);
        let line = match here {
            Some(n) => format!("Connected to {}", n.name),
            None if cable => "Connected by cable".into(),
            None if st.joining => "Joining...".into(),
            None => "Not connected".into(),
        };
        ui.text(d, 14, 14, pal::BLACK, pal::FACE, &Ui::cut(&line, cols(w - 14 - if st.has_wifi { 172 } else { 14 })));
        let mut more = vec![];
        if here.is_some() && cable {
            more.push("a cable too".to_string());
        }
        if !st.address.is_empty() {
            more.push(st.address.clone());
        }
        ui.text(d, 14, 18 + ch, pal::SHADE, pal::FACE, &more.join("   "));
        // the list
        let lh = h - TOP - FOOT;
        ui.bevel(d, 10, TOP, w - 20, lh, false, pal::PAPER);
        let none = if !st.managed {
            "NetworkManager isn't running here, so the network can't be changed from this window."
        } else if !st.has_wifi {
            "This computer has no Wi-Fi that Linux can use. A cable is joined by itself."
        } else if !st.wifi_on {
            "Wi-Fi is off."
        } else if st.nets.is_empty() {
            "No Wi-Fi in reach yet."
        } else {
            ""
        };
        for (i, l) in dtui::wrap(none, cols(w - 48)).iter().enumerate() {
            ui.text(d, 22, TOP + 12 + i as i32 * (ch + 3), pal::SHADE, pal::PAPER, l);
        }
        for (r, n) in st.nets.iter().skip(self.top).take(self.rows()).enumerate() {
            let y = TOP + 3 + r as i32 * ROW;
            let on = Some(&n.name) == self.sel.as_ref();
            let (fg, bg) = if on { (pal::WHITE, pal::TITLE) } else { (pal::BLACK, pal::PAPER) };
            ui.fill(d, bg, 12, y, w - 24, ROW);
            // four bars, the taller the stronger
            for k in 0..4 {
                let lit = n.strength as i32 > k * 25;
                // a weak one has only feet for the rest
                let tall = if lit { 4 * (k + 1) } else { 2 };
                ui.fill(d, if lit { ui.theme.words(fg, bg).0 } else { pal::SHADE }, 20 + k * 5, y + 22 - tall, 3, tall);
            }
            let state = if n.here { "connected" } else if n.kept { "saved" } else if n.lock == Lock::Open { "open" } else { "" };
            let sw = ui.text_w(state);
            ui.text(d, w - 24 - sw, y + (ROW - ch) / 2, fg, bg, state);
            ui.text(d, 50, y + (ROW - ch) / 2, fg, bg, &Ui::cut(&n.name, cols(w - 50 - 40 - sw)));
        }
        // the foot: a password to type, or what happened last
        let y = h - FOOT + 8;
        if let Some(n) = &self.ask {
            let label = format!("Password of {}:", Ui::cut(&n.name, 14));
            ui.text(d, 14, y + 4, pal::BLACK, pal::FACE, &label);
            let x = 22 + ui.text_w(&label);
            ui.bevel(d, x, y - 1, w - x - 12, ch + 10, false, pal::FIELD);
            let shown: String = if self.show { self.typed.clone() } else { "*".repeat(self.typed.chars().count()) };
            let (all, room) = (shown.chars().count(), cols(w - x - 30));
            let end: String = shown.chars().skip(all.saturating_sub(room)).collect();
            ui.text(d, x + 6, y + 4, pal::BLACK, pal::FIELD, &format!("{end}_"));
            // a wrong one has to be told about too
            if !self.note.is_empty() {
                let t = Ui::cut(&self.note, cols(w - 40));
                ui.fill(d, pal::PAPER, 12, TOP + lh - ch - 10, w - 24, ch + 8);
                ui.text(d, 20, TOP + lh - ch - 6, pal::HOT, pal::PAPER, &t);
            }
        } else {
            for (i, l) in dtui::wrap(&self.note, cols(w - 28)).iter().take(2).enumerate() {
                ui.text(d, 14, y - 4 + i as i32 * (ch + 1), pal::BLACK, pal::FACE, l);
            }
        }
        for ((x, y, bw, bh), t) in self.buttons() {
            ui.button(d, x, y, bw, bh, t, false);
        }
        self.show_it();
    }
    fn show_it(&self) {
        let _ = self.ui.conn.copy_area(self.buf, self.win, self.ui.gc, 0, 0, 0, 0, self.w as u16, self.h as u16);
    }
}
