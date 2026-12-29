//! Finding a file, without leaving the window.

use crate::{pal, Key, Ui};
use std::path::PathBuf;
use x11rb::protocol::xproto::Drawable;

pub struct Choose {
    dir: PathBuf,
    all: Vec<(String, bool)>,
    sel: usize,
    top: usize,
    good: fn(&std::path::Path) -> bool,
    title: &'static str,
    note: String,
    last: (u32, usize),
    /// where it is in the window: x, y, width, height
    area: (i32, i32, i32, i32),
}

/// What came of a click or a key.
pub enum Said {
    Nothing,
    Closed,
    Took(PathBuf),
}

const ROW: i32 = 22;
/// from the top to the list, and under it
const ABOVE: i32 = 60;
const BELOW: i32 = 38;

pub fn home() -> PathBuf {
    std::env::var("HOME").map_or_else(|_| "/".into(), PathBuf::from)
}
fn places() -> [(&'static str, PathBuf); 5] {
    [("Home", home()), ("Pictures", home().join("Pictures")), ("Downloads", home().join("Downloads")), ("Dialtone", home().join("Dialtone")), ("System", "/usr/share/icons".into())]
}

impl Choose {
    pub fn new(title: &'static str, good: fn(&std::path::Path) -> bool, first: &str, area: (i32, i32, i32, i32)) -> Choose {
        let mut c = Choose { dir: "/".into(), all: vec![], sel: 0, top: 0, good, title, note: String::new(), last: (0, usize::MAX), area };
        let at = home().join(first);
        c.open(if at.is_dir() { at } else { home() });
        c
    }
    fn rows(&self) -> usize {
        ((self.area.3 - ABOVE - BELOW - 8) / ROW).max(1) as usize
    }
    /// How wide the buttons for places are.
    fn step(&self) -> i32 {
        (self.area.2 / 5).min(110)
    }
    fn open(&mut self, d: PathBuf) {
        let rd = match std::fs::read_dir(&d) {
            Ok(r) => r,
            Err(e) => {
                self.note = format!("That folder can't be opened: {e}");
                return;
            }
        };
        self.note.clear();
        let mut v: Vec<(String, bool)> = rd.flatten().take(20_000).filter_map(|e| {
            let n = e.file_name().to_str()?.to_string();
            let p = e.path();
            let dir = p.is_dir();
            (!n.starts_with('.') && (dir || (self.good)(&p))).then_some((n, dir))
        }).collect();
        v.sort_by_key(|(n, d)| (!d, n.to_lowercase()));
        let up = d.parent().is_some();
        if up {
            v.insert(0, ("..".into(), true));
        }
        (self.dir, self.all, self.sel, self.top) = (d.canonicalize().unwrap_or(d), v, 0, 0);
        // what is in it comes before the way out
        self.sel = (up && self.all.len() > 1) as usize;
    }
    pub fn scroll(&mut self, by: i32) {
        self.top = (self.top as i32 + by).clamp(0, self.all.len().saturating_sub(self.rows()) as i32) as usize;
    }
    fn select(&mut self, i: usize) {
        self.sel = i.min(self.all.len().saturating_sub(1));
        self.top = self.top.clamp((self.sel + 1).saturating_sub(self.rows()), self.sel);
    }
    /// Go into the folder, or give the file.
    fn enter(&mut self) -> Option<PathBuf> {
        let (n, dir) = self.all.get(self.sel)?.clone();
        if n == ".." {
            let was = self.dir.file_name().map(|n| n.to_string_lossy().into_owned());
            self.open(self.dir.parent()?.to_path_buf());
            if let Some(i) = was.and_then(|w| self.all.iter().position(|e| e.0 == w)) {
                self.select(i);
            }
            return None;
        }
        let p = self.dir.join(n);
        if dir {
            self.open(p);
            return None;
        }
        Some(p)
    }

    pub fn draw(&self, ui: &Ui, b: Drawable) {
        let (c, (x0, y0, w, h), rows) = (self, self.area, self.rows());
        let (list, list_h) = (y0 + ABOVE, h - ABOVE - BELOW);
        ui.text(b, x0, y0, pal::BLACK, pal::FACE, c.title);
        for (i, (n, p)) in places().iter().enumerate() {
            ui.button(b, x0 + i as i32 * self.step(), y0 + 24, self.step() - 6, 26, n, *p == c.dir);
        }
        ui.bevel(b, x0, list, w, list_h, false, pal::PAPER);
        for (row, (i, (n, dir))) in c.all.iter().enumerate().skip(c.top).take(rows).enumerate() {
            let y = list + 4 + row as i32 * ROW;
            let (fg, bg) = if i == c.sel { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::PAPER) };
            if i == c.sel {
                ui.fill(b, bg, x0 + 2, y, w - 4, ROW);
            }
            if *dir {
                ui.fill(b, pal::DARK, x0 + 10, y + 6, 14, 10);
                ui.fill(b, pal::DARK, x0 + 10, y + 4, 7, 3);
                ui.fill(b, pal::ACCENT, x0 + 11, y + 7, 12, 8);
            } else {
                ui.fill(b, pal::DARK, x0 + 11, y + 3, 11, 15);
                ui.fill(b, pal::WHITE, x0 + 12, y + 4, 9, 13);
                ui.fill(b, pal::HOT, x0 + 14, y + 7, 5, 5);
            }
            let room = ((w - 60) / ui.cw as i32) as usize;
            ui.text(b, x0 + 32, y + (ROW - ui.ch as i32) / 2, fg, bg, &n.chars().take(room).collect::<String>());
        }
        if c.all.iter().all(|e| e.1) {
            ui.text(b, x0 + 32, list + 14 + c.all.len().min(rows - 1) as i32 * ROW, pal::SHADE, pal::PAPER, "Nothing here that can be used.");
        }
        let y = y0 + h - 28;
        ui.button(b, x0 + w - 100, y, 100, 28, "Use it", false);
        ui.button(b, x0 + w - 206, y, 100, 28, "Cancel", false);
        let room = ((w - 220) / ui.cw as i32) as usize;
        let t = if c.note.is_empty() { c.dir.display().to_string() } else { c.note.clone() };
        let n = t.chars().count();
        ui.text(b, x0, y + 7, pal::SHADE, pal::FACE, &t.chars().skip(n.saturating_sub(room)).collect::<String>());
    }
    pub fn click(&mut self, x: i32, y: i32, time: u32) -> Said {
        let ((x0, y0, w, h), rows, list) = (self.area, self.rows(), self.area.1 + ABOVE);
        let c = &mut *self;
        let i = (x - x0).div_euclid(c.step());
        if (y0 + 24..y0 + 50).contains(&y) && (0..5).contains(&i) {
            c.open(places()[i as usize].1.clone());
            return Said::Nothing;
        }
        if (y0 + h - 28..y0 + h).contains(&y) && x >= x0 + w - 206 {
            if x < x0 + w - 104 {
                return Said::Closed;
            }
            return self.take();
        }
        let i = c.top as i32 + (y - list - 4).div_euclid(ROW);
        if (list + 4..list + 4 + rows as i32 * ROW).contains(&y) && (i as usize) < c.all.len() {
            let i = i as usize;
            c.sel = i;
            if c.last.1 == i && time.wrapping_sub(c.last.0) < 400 {
                c.last = (0, usize::MAX);
                return self.take();
            }
            c.last = (time, i);
        }
        Said::Nothing
    }
    fn take(&mut self) -> Said {
        self.enter().map_or(Said::Nothing, Said::Took)
    }
    pub fn key(&mut self, k: Key) -> Said {
        let rows = self.rows();
        let c = &mut *self;
        match k {
            Key::Escape => return Said::Closed,
            Key::Up => c.select(c.sel.saturating_sub(1)),
            Key::Down => c.select(c.sel + 1),
            Key::PageUp => c.select(c.sel.saturating_sub(rows)),
            Key::PageDown => c.select(c.sel + rows),
            Key::Enter | Key::Right => return self.take(),
            Key::Backspace | Key::Left if c.all.first().is_some_and(|e| e.0 == "..") => {
                c.sel = 0;
                c.enter();
            }
            Key::Char(ch) => {
                let n = c.all.len();
                if let Some(i) = (1..=n).map(|d| (c.sel + d) % n).find(|i| c.all[*i].0.to_lowercase().starts_with(ch.to_ascii_lowercase())) {
                    c.select(i);
                }
            }
            _ => {}
        }
        Said::Nothing
    }
}
