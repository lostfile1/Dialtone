//! dtnote - Notepad: plain text, one file to a window.
//!
//! dtnote [FILE]

use dtui::{pal, Choose, Clip, Key, Res, Said, Text, Ui};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const BAR: i32 = 34;
const FOOT: i32 = 24;
const BUTTONS: [&str; 6] = ["New", "Open", "Save", "Save as", "Find", "Help"];
const BIG: u64 = 4_000_000;

/// A line that is being typed at the bottom.
#[derive(PartialEq, Clone, Copy)]
enum Ask {
    Name,
    Find,
    /// there are changes: leave them, for what?
    Drop(Next),
}
#[derive(PartialEq, Clone, Copy)]
enum Next {
    New,
    Open,
    Close,
}

struct Note {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    t: Text,
    path: Option<PathBuf>,
    /// as it was on disk when we last read or wrote it
    on_disk: Option<SystemTime>,
    top: usize,
    clip: Clip,
    ask: Option<Ask>,
    line: String,
    said: String,
    choose: Option<Choose>,
    last: (u32, usize),
    held: bool,
    help: bool,
}

fn is_text(p: &Path) -> bool {
    let known = ["txt", "md", "theme", "conf", "ini", "json", "toml", "log", "csv", "sh", "py", "rs", "c", "h", "js", "css", "html", "xml", "yml", "yaml", "desktop"];
    p.extension().is_none_or(|e| known.iter().any(|k| e.eq_ignore_ascii_case(k))) && std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() < BIG)
}
fn made(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}
fn here(s: &str) -> PathBuf {
    let s = s.trim();
    if let Some(r) = s.strip_prefix("~/") {
        return dtui::home().join(r);
    }
    if s.starts_with('/') { s.into() } else { dtui::home().join("Documents").join(s) }
}

fn main() -> Res<()> {
    let ui = Ui::new()?;
    let (w, h) = (640, 460);
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::BUTTON1_MOTION | EventMask::STRUCTURE_NOTIFY | EventMask::FOCUS_CHANGE;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Notepad");
    ui.limits(win, (400, 220), None);
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    ui.watch_settings();
    let keys = ui.keymap()?;
    let mut n = Note { ui, win, buf, w, h, t: Text::default(), path: None, on_disk: None, top: 0, clip: Clip::default(), ask: None, line: String::new(), said: String::new(), choose: None, last: (0, 0), held: false, help: false };
    if let Some(p) = std::env::args_os().nth(1) {
        let p = PathBuf::from(p);
        n.open(std::path::absolute(&p).unwrap_or(p));
    }
    n.title();
    loop {
        n.draw();
        n.ui.flush();
        let mut next = Some(n.ui.conn.wait_for_event()?);
        while let Some(ev) = next {
            n.ui.settings_changed(&ev);
            match ev {
                Event::KeyPress(e) => {
                    let st = u16::from(e.state);
                    if !n.key(keys.lookup(e.detail, st), st & 1 != 0, st & 4 != 0, e.time) {
                        return Ok(());
                    }
                }
                Event::ButtonPress(e) => n.press(&e),
                Event::ButtonRelease(e) if e.detail == 1 => n.held = false,
                Event::MotionNotify(e) if n.held => {
                    let at = n.under(e.event_x as i32, e.event_y as i32);
                    n.t.move_to(at, true);
                    n.follow();
                }
                Event::FocusIn(_) => n.look(),
                Event::SelectionRequest(e) => n.clip.lend(&n.ui, &e),
                Event::SelectionNotify(e) => {
                    if let Some(s) = Clip::answer(&n.ui, &e) {
                        if n.ask.is_some() {
                            n.line.extend(s.chars().filter(|c| !c.is_control()).take(300));
                        } else {
                            n.t.put(&s);
                            n.follow();
                        }
                    }
                }
                Event::ConfigureNotify(e) if (e.width as i32, e.height as i32) != (n.w, n.h) => {
                    (n.w, n.h) = (e.width as i32, e.height as i32);
                    n.ui.fit_buffer(&mut n.buf, n.win, e.width as i32, e.height as i32)?;
                    n.choose = None;
                }
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => {
                    if !n.leave(Next::Close) {
                        return Ok(());
                    }
                }
                _ => {}
            }
            next = n.ui.conn.poll_for_event()?;
        }
    }
}

impl Note {
    fn cols(&self) -> usize {
        ((self.w - 44) / self.ui.cw as i32).max(8) as usize
    }
    fn rows(&self) -> usize {
        ((self.h - BAR - FOOT - 16) / (self.ui.ch as i32 + 2)).max(1) as usize
    }
    fn name(&self) -> String {
        self.path.as_ref().and_then(|p| p.file_name()).map_or("Untitled".into(), |n| n.to_string_lossy().into_owned())
    }
    fn title(&self) {
        self.ui.set_title(self.win, &format!("{}{} - Notepad", if self.t.changed { "*" } else { "" }, self.name()));
    }
    fn open(&mut self, p: PathBuf) {
        if !p.exists() {
            // a new file of that name
            (self.t, self.path, self.on_disk) = (Text::default(), Some(p), None);
            return;
        }
        let r = std::fs::metadata(&p).map_err(|e| e.to_string()).and_then(|m| if !m.is_file() { Err("it is not a file".into()) } else if m.len() > BIG { Err("it is too big for Notepad".into()) } else { std::fs::read(&p).map_err(|e| e.to_string()) });
        match r {
            Ok(b) if b.contains(&0) => self.said = format!("{} isn't text.", p.display()),
            Ok(b) => {
                let odd = std::str::from_utf8(&b).is_err();
                self.t = Text::new(&String::from_utf8_lossy(&b));
                self.on_disk = made(&p);
                self.path = Some(p);
                self.top = 0;
                // what could not be read would be lost by saving over it
                self.said = if odd { "Some letters in it could not be read. Save it under another name to keep them.".into() } else { String::new() };
            }
            Err(e) => self.said = format!("Can't open {}: {e}", p.display()),
        }
        self.title();
    }
    fn save(&mut self) -> bool {
        let Some(p) = self.path.clone() else {
            self.ask = Some(Ask::Name);
            self.line = "~/Documents/note.txt".into();
            return false;
        };
        if self.on_disk.is_some() && made(&p) != self.on_disk && made(&p).is_some() && !self.said.starts_with("Another") {
            self.said = "Another program changed this file. Save again to write over that.".into();
            return false;
        }
        let mut s = self.t.all();
        if !s.is_empty() && !s.ends_with('\n') {
            s.push('\n');
        }
        // through a link, not in place of it, and never half a file
        let to = p.canonicalize().unwrap_or_else(|_| p.clone());
        let tmp = to.with_file_name(format!(".{}.dtnote", to.file_name().unwrap_or_default().to_string_lossy()));
        let r = to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&tmp, s)).and_then(|_| {
            if let Ok(m) = std::fs::metadata(&to) {
                let _ = std::fs::set_permissions(&tmp, m.permissions());
            }
            std::fs::rename(&tmp, &to)
        });
        match r {
            Ok(()) => {
                self.t.changed = false;
                self.on_disk = made(&p);
                self.said = format!("Saved {}", p.display());
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                self.said = format!("Could not save: {e}");
            }
        }
        self.title();
        !self.t.changed
    }
    /// Read it again if somebody else wrote to it and we haven't.
    fn look(&mut self) {
        let Some(p) = self.path.clone() else { return };
        if self.on_disk.is_some() && made(&p).is_some_and(|m| Some(m) != self.on_disk) && !self.t.changed {
            let at = self.t.cursor;
            self.open(p);
            self.t.cursor = at.min(self.t.text.len());
            self.follow();
        }
    }
    /// Go on to something that ends this text. True if that has to wait.
    fn leave(&mut self, to: Next) -> bool {
        if self.t.changed {
            self.ask = Some(Ask::Drop(to));
            self.line.clear();
            return true;
        }
        match to {
            Next::New => {
                (self.t, self.path, self.on_disk, self.top) = (Text::default(), None, None, 0);
                self.title();
            }
            Next::Open => self.choose = Some(Choose::new("Choose a text to open", is_text, "Documents", (12, 10, self.w - 24, self.h - 20))),
            Next::Close => {}
        }
        false
    }
    fn follow(&mut self) {
        let r = dtui::row_of(&dtui::rows(&self.t.text, self.cols()), self.t.cursor);
        self.top = self.top.clamp((r + 1).saturating_sub(self.rows()), r);
    }
    fn under(&self, x: i32, y: i32) -> usize {
        let rows = dtui::rows(&self.t.text, self.cols());
        let r = (self.top as i32 + (y - BAR - 8).div_euclid(self.ui.ch as i32 + 2)).clamp(0, rows.len() as i32 - 1) as usize;
        let c = ((x - 18 + self.ui.cw as i32 / 2).max(0) / self.ui.cw as i32) as usize;
        (rows[r].0 + c).min(rows[r].1)
    }
    fn chose(&mut self, s: Said) {
        match s {
            Said::Nothing => return,
            Said::Closed => {}
            Said::Took(p) => self.open(p),
        }
        self.choose = None;
    }

    /// False when the window should close.
    fn key(&mut self, k: Key, shift: bool, ctrl: bool, time: u32) -> bool {
        if let Some(c) = &mut self.choose {
            let s = c.key(k);
            self.chose(s);
            return true;
        }
        if std::mem::take(&mut self.help) {
            return true;
        }
        if let Some(a) = self.ask {
            return self.answer(a, k, ctrl, time);
        }
        let was = self.t.changed;
        if !self.said.starts_with("Another") || !ctrl {
            self.said.clear();
        }
        match k {
            Key::Char(c) if ctrl => match c.to_ascii_lowercase() {
                's' if shift => self.save_as(),
                's' => {
                    self.save();
                }
                'o' => {
                    self.leave(Next::Open);
                }
                'n' => {
                    self.leave(Next::New);
                }
                'p' => match &self.path {
                    Some(p) => dtui::spawn(&format!("dtprint '{}'", p.display().to_string().replace('\'', "'\\''"))),
                    None => self.said = "Save it first; then Ctrl+P prints what is saved.".into(),
                },
                'q' | 'w' => return self.leave(Next::Close),
                'f' => (self.ask, self.line) = (Some(Ask::Find), self.t.picked().filter(|p| !p.contains('\n')).unwrap_or_default()),
                'a' => {
                    self.t.anchor = Some(0);
                    self.t.cursor = self.t.text.len();
                }
                'z' if shift => self.undo(true),
                'z' => self.undo(false),
                'y' => self.undo(true),
                'c' | 'x' => match self.t.picked() {
                    Some(p) => {
                        self.clip.copy(&self.ui, self.win, p, time);
                        if c.eq_ignore_ascii_case(&'x') {
                            self.t.put("");
                        }
                    }
                    None => self.said = "Select something first: drag, or Shift and the arrows.".into(),
                },
                'v' => Clip::ask(&self.ui, self.win, time),
                _ => {}
            },
            Key::F(1) => self.help = true,
            Key::F(3) if !self.line.is_empty() => self.find(),
            Key::F(5) => {
                // the date and time, as the first notepads had it
                let t = std::process::Command::new("date").arg("+%H:%M %Y-%m-%d").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
                self.t.put(&t);
            }
            _ => {
                let (c, p) = (self.cols(), self.rows());
                self.t.key(k, shift, ctrl, c, p);
            }
        }
        if self.t.changed != was {
            self.title();
        }
        self.follow();
        true
    }
    fn undo(&mut self, redo: bool) {
        if !(if redo { self.t.redo() } else { self.t.undo() }) {
            self.said = "Nothing left to do that to.".into();
        }
    }
    fn find(&mut self) {
        if !self.t.find(&self.line.clone()) {
            self.said = format!("\"{}\" isn't in here.", self.line);
        }
        self.follow();
    }
    fn save_as(&mut self) {
        self.ask = Some(Ask::Name);
        self.line = self.path.as_ref().map_or("~/Documents/note.txt".into(), |p| p.display().to_string());
    }
    fn answer(&mut self, a: Ask, k: Key, ctrl: bool, time: u32) -> bool {
        if let Ask::Drop(to) = a {
            let next = match k {
                Key::Enter | Key::Char('s' | 'S' | 'y' | 'Y') => {
                    self.ask = None;
                    if self.path.is_none() {
                        self.save_as();
                        return true;
                    }
                    self.save()
                }
                Key::Char('d' | 'D' | 'n' | 'N') => {
                    self.t.changed = false;
                    true
                }
                Key::Escape => {
                    self.ask = None;
                    false
                }
                _ => return true,
            };
            if next {
                self.ask = None;
                self.leave(to);
                return to != Next::Close;
            }
            return true;
        }
        match k {
            Key::Escape => self.ask = None,
            Key::Char('v' | 'V') if ctrl => Clip::ask(&self.ui, self.win, time),
            Key::Char(c) if !ctrl && self.line.len() < 400 => self.line.push(c),
            Key::Backspace => {
                self.line.pop();
            }
            Key::Enter if a == Ask::Find => {
                self.find();
            }
            Key::Enter if !self.line.trim().is_empty() => {
                let p = here(&self.line);
                if p.is_dir() {
                    self.said = "That is a folder. Add a name.".into();
                } else if p.exists() && Some(&p) != self.path.as_ref() && !self.said.starts_with("There is already") {
                    self.said = "There is already a file of that name. Enter again writes over it.".into();
                } else {
                    (self.path, self.on_disk, self.ask) = (Some(p), None, None);
                    self.said.clear();
                    self.save();
                }
            }
            _ => {}
        }
        true
    }

    fn button(&self, i: usize) -> (i32, i32) {
        let w = |i: usize| self.ui.text_w(BUTTONS[i]) + 18;
        (6 + (0..i).map(|j| w(j) + 4).sum::<i32>(), w(i))
    }
    fn press(&mut self, e: &ButtonPressEvent) {
        let (x, y) = (e.event_x as i32, e.event_y as i32);
        if matches!(e.detail, 4 | 5) {
            if let Some(c) = &mut self.choose {
                return c.scroll(if e.detail == 5 { 3 } else { -3 });
            }
            let n = dtui::rows(&self.t.text, self.cols()).len();
            self.top = if e.detail == 5 { (self.top + 3).min(n.saturating_sub(self.rows())) } else { self.top.saturating_sub(3) };
            return;
        }
        if e.detail != 1 {
            return;
        }
        if let Some(c) = &mut self.choose {
            let s = c.click(x, y, e.time);
            return self.chose(s);
        }
        self.help = false;
        if y < BAR {
            let hit = (0..BUTTONS.len()).find(|i| { let (bx, bw) = self.button(*i); x >= bx && x < bx + bw });
            self.said.clear();
            match hit {
                Some(0) => { self.leave(Next::New); }
                Some(1) => { self.leave(Next::Open); }
                Some(2) => { self.save(); }
                Some(3) => self.save_as(),
                Some(4) => (self.ask, self.line) = (Some(Ask::Find), String::new()),
                Some(5) => self.help = true,
                _ => {}
            }
            return;
        }
        if y > self.h - FOOT {
            return;
        }
        if matches!(self.ask, Some(Ask::Find)) {
            self.ask = None;
        }
        let at = self.under(x, y);
        if self.last.1 == at && e.time.wrapping_sub(self.last.0) < 400 {
            // twice takes the word
            let w = |c: char| c.is_alphanumeric() || c == '_';
            let t = &self.t.text;
            let a = (0..at).rev().find(|i| !w(t[*i])).map_or(0, |i| i + 1);
            let b = (at..t.len()).find(|i| !w(t[*i])).unwrap_or(t.len());
            (self.t.anchor, self.t.cursor) = (Some(a), b);
        } else {
            self.t.move_to(at, u16::from(e.state) & 1 != 0);
            self.held = true;
        }
        self.last = (e.time, at);
    }

    fn draw(&mut self) {
        let (ui, b, w, h) = (&self.ui, self.buf, self.w, self.h);
        let (ch, cw) = (ui.ch as i32, ui.cw as i32);
        ui.fill(b, pal::FACE, 0, 0, w, h);
        if let Some(c) = &self.choose {
            c.draw(ui, b);
            let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
            return;
        }
        for (i, l) in BUTTONS.iter().enumerate() {
            let (x, bw) = self.button(i);
            ui.button(b, x, 4, bw, 26, l, false);
        }
        ui.bevel(b, 6, BAR, w - 12, h - BAR - FOOT, false, pal::PAPER);
        let cols = self.cols();
        let rows = dtui::rows(&self.t.text, cols);
        let sel = self.t.selection();
        let cur = dtui::row_of(&rows, self.t.cursor);
        for (row, (i, (a, z))) in rows.iter().enumerate().skip(self.top).take(self.rows()).enumerate() {
            let y = BAR + 8 + row as i32 * (ch + 2);
            let s: String = self.t.text[*a..*z].iter().collect();
            ui.text(b, 18, y, pal::BLACK, pal::PAPER, &s);
            if let Some((sa, sb)) = sel.map(|(p, q)| (p.max(*a), q.min(*z))).filter(|(p, q)| p < q) {
                let s: String = self.t.text[sa..sb].iter().collect();
                ui.text(b, 18 + (sa - a) as i32 * cw, y, pal::WHITE, ui.theme.title, &s);
            }
            if i == cur && self.ask.is_none() {
                ui.fill(b, pal::HOT, 17 + (self.t.cursor - a) as i32 * cw, y, 2, ch);
            }
        }
        // how far down we are
        let (n, vis) = (rows.len(), self.rows());
        if n > vis {
            let (y0, len) = (BAR + 4, h - BAR - FOOT - 8);
            let knob = (len * vis as i32 / n as i32).max(16);
            ui.fill(b, pal::FACE, w - 20, y0, 11, len);
            ui.bevel(b, w - 20, y0 + ((len - knob) as i64 * self.top as i64 / (n - vis).max(1) as i64) as i32, 11, knob, true, pal::FACE);
        }
        let y = h - FOOT + (FOOT - ch) / 2;
        let room = ((w - 16) / cw).max(8) as usize;
        match self.ask {
            Some(Ask::Drop(_)) => ui.text(b, 8, y, pal::HOT, pal::FACE, &dtui::Ui::cut(&"It isn't saved.  Enter: save   D: throw the changes away   Esc: go back", room)),
            Some(a) => {
                let l = if a == Ask::Name { "Save as: " } else { "Find: " };
                ui.bevel(b, 6, h - FOOT + 1, w - 12, FOOT - 3, false, pal::FIELD);
                let t = format!("{}_", self.line);
                let k = t.chars().count().saturating_sub(room.saturating_sub(l.len() + 2));
                ui.text(b, 12, y, pal::SHADE, pal::FIELD, l);
                ui.text(b, 12 + ui.text_w(l), y, pal::BLACK, pal::FIELD, &t.chars().skip(k).collect::<String>());
                if !self.said.is_empty() {
                    let s = dtui::Ui::cut(&self.said, room);
                    ui.text(b, 8, y - ch - 8, pal::HOT, pal::FACE, &s);
                }
            }
            None if !self.said.is_empty() => ui.text(b, 8, y, pal::BLACK, pal::FACE, &dtui::Ui::cut(&self.said, room)),
            None => {
                let words = self.t.text.split(|c| c.is_whitespace()).filter(|w| !w.is_empty()).count();
                let line = self.t.text[..self.t.cursor].iter().filter(|c| **c == '\n').count() + 1;
                ui.text(b, 8, y, pal::SHADE, pal::FACE, &dtui::Ui::cut(&format!("Line {line}   {words} words   F1: keys"), room));
            }
        }
        if self.help {
            let all = ["Ctrl+S  save      Ctrl+Shift+S  save as", "Ctrl+O  open      Ctrl+N  new", "Ctrl+F  find      F3  find the next", "Ctrl+Z  undo      Ctrl+Y  redo", "Ctrl+C X V  copy, cut, paste", "Ctrl+A  all       Ctrl+arrows  by words", "F5  the date and time"];
            let (bw, bh) = (46 * cw + 24, all.len() as i32 * (ch + 6) + 24);
            let (x, y) = ((w - bw) / 2, (h - bh) / 2);
            ui.bevel(b, x, y, bw, bh, true, pal::FACE);
            for (i, l) in all.iter().enumerate() {
                ui.text(b, x + 14, y + 14 + i as i32 * (ch + 6), pal::BLACK, pal::FACE, l);
            }
        }
        let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
    }
}
