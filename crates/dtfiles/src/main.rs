//! dtfiles - the Dialtone file manager.
//!
//! One folder per window. Click to select, double-click or Enter to open
//! (folders in place, files with the system's default program), Backspace
//! to go up, arrows or the wheel to scroll.

use dtui::{pal, Key, Res, Ui};
use std::path::PathBuf;
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

struct Entry {
    name: String,
    dir: bool,
    size: u64,
}

struct Files {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    dir: PathBuf,
    entries: Vec<Entry>,
    sel: usize,
    top: usize,
    note: String,
    last_click: (u32, usize),
}

const HEAD: i32 = 34;
const FOOT: i32 = 24;

fn human(n: u64) -> String {
    match n {
        0..=999 => format!("{n} B"),
        1000..=999_999 => format!("{:.1} KB", n as f64 / 1e3),
        1_000_000..=999_999_999 => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{:.1} GB", n as f64 / 1e9),
    }
}

fn main() -> Res<()> {
    let start = std::env::args().nth(1).map(PathBuf::from).or_else(|| std::env::var("HOME").ok().map(PathBuf::from)).unwrap_or_else(|| "/".into());
    let ui = Ui::new()?;
    let (w, h) = (520, 400);
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Files");
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let mut f = Files { ui, win, buf, w, h, dir: PathBuf::new(), entries: vec![], sel: 0, top: 0, note: String::new(), last_click: (0, usize::MAX) };
    f.open_dir(start);
    if f.dir.as_os_str().is_empty() {
        f.open_dir("/".into());
    }
    f.draw();
    f.ui.flush();
    loop {
        let ev = f.ui.conn.wait_for_event()?;
        let mut next = Some(ev);
        while let Some(ev) = next {
            f.ui.settings_changed(&ev);
            match ev {
                Event::KeyPress(e) => f.key(keys.lookup(e.detail, u16::from(e.state))),
                Event::ButtonPress(e) => f.click(e),
                Event::ConfigureNotify(e) => {
                    let (nw, nh) = (e.width as i32, e.height as i32);
                    if (nw, nh) != (f.w, f.h) {
                        (f.w, f.h) = (nw, nh);
                        let _ = f.ui.conn.free_pixmap(f.buf);
                        f.buf = f.ui.conn.generate_id()?;
                        f.ui.conn.create_pixmap(f.ui.depth, f.buf, f.win, nw.max(1) as u16, nh.max(1) as u16)?;
                    }
                }
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
                _ => {}
            }
            next = f.ui.conn.poll_for_event()?;
        }
        f.draw();
        f.ui.flush();
        std::thread::sleep(Duration::from_millis(10));
    }
}

impl Files {
    fn row_h(&self) -> i32 {
        self.ui.ch as i32 + 8
    }
    fn rows(&self) -> usize {
        ((self.h - HEAD - FOOT - 8) / self.row_h()).max(1) as usize
    }

    fn open_dir(&mut self, dir: PathBuf) {
        match std::fs::read_dir(&dir) {
            Ok(rd) => {
                let mut v: Vec<Entry> = rd
                    .flatten()
                    .map(|e| {
                        let md = std::fs::metadata(e.path()).ok();
                        Entry { name: e.file_name().to_string_lossy().into_owned(), dir: md.as_ref().is_some_and(|m| m.is_dir()), size: md.map(|m| m.len()).unwrap_or(0) }
                    })
                    .filter(|e| !e.name.starts_with('.'))
                    .collect();
                v.sort_by(|a, b| b.dir.cmp(&a.dir).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
                self.dir = dir.canonicalize().unwrap_or(dir);
                self.entries = v;
                self.sel = 0;
                self.top = 0;
                self.note.clear();
                self.ui.set_title(self.win, &format!("{} - Files", self.shown()));
            }
            Err(e) => self.note = format!("Can't open {}: {e}", dir.display()),
        }
    }

    fn up(&mut self) {
        if let Some(p) = self.dir.parent().map(|p| p.to_path_buf()) {
            let was = self.dir.file_name().map(|n| n.to_string_lossy().into_owned());
            self.open_dir(p);
            if let Some(i) = was.and_then(|w| self.entries.iter().position(|e| e.name == w)) {
                self.sel = i;
                self.keep_visible();
            }
        }
    }

    fn activate(&mut self) {
        let Some(e) = self.entries.get(self.sel) else { return };
        let path = self.dir.join(&e.name);
        if e.dir {
            self.open_dir(path);
        } else {
            dtui::spawn(&dtlaunch::opener(&path));
            self.note = format!("Opening {}", e.name);
        }
    }

    /// Put a shortcut to the selected file or folder on the desktop.
    fn to_desktop(&mut self) {
        let Some(e) = self.entries.get(self.sel) else { return };
        let mut s = dtlaunch::for_path(&self.dir.join(&e.name));
        s.at = Some(dtlaunch::free_spot(&dtlaunch::load(), self.ui.sw as i32, self.ui.sh as i32));
        self.note = match dtlaunch::add(s) {
            Ok(()) => format!("{} is on the desktop.", e.name),
            Err(err) => format!("Could not save: {err}"),
        };
        self.ui.announce_settings();
    }

    /// The selected file, if it can be the desktop's background.
    fn picture(&self) -> Option<PathBuf> {
        let e = self.entries.get(self.sel).filter(|e| !e.dir)?;
        Some(self.dir.join(&e.name)).filter(|p| dtwall::is_picture(p))
    }
    fn to_background(&mut self) {
        let Some(p) = self.picture() else { return };
        self.note = match dtwall::open(&p) {
            Ok(_) => {
                let fit = match dtwall::Wall::load() {
                    dtwall::Wall::Picture(_, f) => f,
                    _ => dtwall::Fit::Fill,
                };
                dtwall::Wall::Picture(p, fit).keep();
                self.ui.announce_settings();
                "It is your background now. Settings has more.".into()
            }
            Err(e) => format!("No: {e}."),
        };
    }

    fn keep_visible(&mut self) {
        let rows = self.rows();
        if self.sel < self.top {
            self.top = self.sel;
        }
        if self.sel >= self.top + rows {
            self.top = self.sel + 1 - rows;
        }
    }

    fn key(&mut self, k: Key) {
        let n = self.entries.len();
        match k {
            Key::Up => self.sel = self.sel.saturating_sub(1),
            Key::Down if n > 0 => self.sel = (self.sel + 1).min(n - 1),
            Key::Enter | Key::Right => self.activate(),
            Key::Backspace | Key::Left => self.up(),
            Key::Char(c) => {
                // jump to the next entry starting with that letter
                let c = c.to_ascii_lowercase();
                if let Some(i) = (1..=n).map(|d| (self.sel + d) % n).find(|i| self.entries[*i].name.to_lowercase().starts_with(c)) {
                    self.sel = i;
                }
            }
            _ => {}
        }
        self.keep_visible();
    }

    fn click(&mut self, e: ButtonPressEvent) {
        let (x, y) = (e.event_x as i32, e.event_y as i32);
        let rows = self.rows();
        match e.detail {
            4 => self.top = self.top.saturating_sub(3),
            5 => self.top = (self.top + 3).min(self.entries.len().saturating_sub(rows)),
            1 => {
                if y < HEAD {
                    if x < 50 {
                        self.up();
                    } else if x >= self.w - 110 {
                        self.to_desktop();
                    } else if x >= self.w - 226 && self.picture().is_some() {
                        self.to_background();
                    }
                    return;
                }
                let i = self.top + ((y - HEAD - 4) / self.row_h()).max(0) as usize;
                if i < self.entries.len() && y < self.h - FOOT {
                    self.sel = i;
                    if self.last_click.1 == i && e.time.wrapping_sub(self.last_click.0) < 400 {
                        self.last_click = (0, usize::MAX);
                        self.activate();
                    } else {
                        self.last_click = (e.time, i);
                    }
                }
            }
            _ => {}
        }
    }

    fn icon(&self, x: i32, y: i32, dir: bool) {
        let (ui, b) = (&self.ui, self.buf);
        if dir {
            ui.fill(b, pal::DARK, x, y + 2, 16, 11);
            ui.fill(b, pal::DARK, x, y, 8, 3);
            ui.fill(b, ui.theme.accent, x + 1, y + 3, 14, 9);
            ui.fill(b, ui.theme.accent, x + 1, y + 1, 6, 2);
            ui.fill(b, pal::WHITE, x + 1, y + 3, 14, 1);
        } else {
            ui.fill(b, pal::DARK, x + 2, y, 12, 14);
            ui.fill(b, pal::WHITE, x + 3, y + 1, 10, 12);
            for l in 0..3 {
                ui.fill(b, pal::SHADE, x + 5, y + 4 + l * 3, 6, 1);
            }
        }
    }

    /// Where we are, with ~ for one's home.
    fn shown(&self) -> String {
        match self.dir.strip_prefix(dtui::home()) {
            Ok(p) if p.as_os_str().is_empty() => "Home".into(),
            Ok(p) => format!("~/{}", p.display()),
            _ => self.dir.display().to_string(),
        }
    }

    fn draw(&self) {
        let (ui, b, w, h) = (&self.ui, self.buf, self.w, self.h);
        let ch = ui.ch as i32;
        ui.fill(b, pal::FACE, 0, 0, w, h);
        // path bar
        ui.button(b, 6, 5, 40, HEAD - 10, "Up", false);
        let more = if self.picture().is_some() { 116 } else { 0 };
        ui.bevel(b, 52, 5, w - 166 - more, HEAD - 10, false, pal::FIELD);
        if more > 0 {
            ui.button(b, w - 224, 5, 110, HEAD - 10, "Background", false);
        }
        ui.button(b, w - 108, 5, 102, HEAD - 10, "To desktop", false);
        let path = self.shown();
        let room = ((w - 178 - more) / ui.cw as i32).max(4) as usize;
        let shown: String = if path.chars().count() > room { path.chars().skip(path.chars().count() - room).collect() } else { path };
        ui.text(b, 58, 5 + (HEAD - 10 - ch) / 2, pal::BLACK, pal::FIELD, &shown);
        // list
        ui.bevel(b, 6, HEAD, w - 12, h - HEAD - FOOT, false, pal::PAPER);
        let rh = self.row_h();
        for (row, (i, e)) in self.entries.iter().enumerate().skip(self.top).take(self.rows()).enumerate() {
            let y = HEAD + 4 + row as i32 * rh;
            let (fg, bg) = if i == self.sel { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::PAPER) };
            if i == self.sel {
                ui.fill(b, bg, 8, y, w - 16, rh);
            }
            self.icon(14, y + (rh - 14) / 2, e.dir);
            let size = if e.dir { String::new() } else { human(e.size) };
            let name_room = ((w - 60 - ui.text_w(&size) - 20) / ui.cw as i32).max(4) as usize;
            let name = Ui::cut(&e.name, name_room);
            ui.text(b, 38, y + 4, fg, bg, &name);
            ui.text(b, w - 18 - ui.text_w(&size), y + 4, fg, bg, &size);
        }
        if self.entries.is_empty() {
            ui.text(b, 20, HEAD + 12, pal::SHADE, pal::PAPER, "This folder is empty.");
        }
        let foot = if self.note.is_empty() { format!("{} item{}", self.entries.len(), if self.entries.len() == 1 { "" } else { "s" }) } else { self.note.clone() };
        ui.text(b, 10, h - FOOT + (FOOT - ch) / 2, pal::BLACK, pal::FACE, &foot);
        let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
    }
}
