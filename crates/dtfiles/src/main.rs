//! dtfiles - the Dialtone file manager.
//!
//! One folder per window. Click to select, double-click or Enter to open
//! (folders in place, files with the system's default program), Backspace
//! to go up, arrows or the wheel to scroll. At the left are places to go:
//! some of one's own folders, and drives that are plugged in.
//!
//! dtfiles [FOLDER | --drive ID]

use dtui::{pal, Key, Res, Ui};
use std::path::PathBuf;
use dtdisks::Disk;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

struct Entry {
    name: String,
    dir: bool,
    size: u64,
}

/// Drives are asked after in a thread of their own: some take their time.
enum Ask {
    Open(Disk),
    TakeOut(Disk),
}
enum Told {
    Disks(Vec<Disk>),
    /// a drive is open, and where
    At(PathBuf),
    /// one can be pulled out
    Out(Disk),
    Wrong(String),
}
fn work(rx: Receiver<Ask>, tx: Sender<Told>) {
    let Some(mut b) = dtbus::Bus::system() else { return };
    dtdisks::listen(&mut b);
    let mut look = true;
    while !b.dead() {
        if look {
            if tx.send(Told::Disks(dtdisks::list(&mut b).unwrap_or_default())).is_err() {
                return;
            }
            look = false;
        }
        while let Ok(a) = rx.try_recv() {
            let t = match a {
                Ask::Open(d) => dtdisks::open(&mut b, &d).map_or_else(Told::Wrong, Told::At),
                Ask::TakeOut(d) => dtdisks::take_out(&mut b, &d).map_or_else(Told::Wrong, |_| Told::Out(d)),
            };
            let _ = tx.send(t);
            look = true;
        }
        if b.next(Duration::from_millis(100)).is_some_and(|m| dtdisks::is_news(&m)) {
            // several come at once
            let t = Instant::now();
            while t.elapsed() < Duration::from_millis(300) {
                b.next(Duration::from_millis(50));
            }
            look = true;
        }
    }
}

struct Files {
    disks: Vec<Disk>,
    ask: Sender<Ask>,
    /// one to open as soon as it is seen
    want: Option<String>,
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
/// the places at the left
const SIDE: i32 = 150;

fn human(n: u64) -> String {
    match n {
        0..=999 => format!("{n} B"),
        1000..=999_999 => format!("{:.1} KB", n as f64 / 1e3),
        1_000_000..=999_999_999 => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{:.1} GB", n as f64 / 1e9),
    }
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let want = args.get(1).filter(|_| args[0] == "--drive").cloned();
    let start = args.first().filter(|_| want.is_none()).map(PathBuf::from).or_else(|| std::env::var("HOME").ok().map(PathBuf::from)).unwrap_or_else(|| "/".into());
    let ui = Ui::new()?;
    let (w, h) = (660, 420);
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Files");
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let (ask, asks) = channel();
    let (told, rx) = channel();
    std::thread::spawn(move || work(asks, told));
    let mut f = Files { disks: vec![], ask, want, ui, win, buf, w, h, dir: PathBuf::new(), entries: vec![], sel: 0, top: 0, note: String::new(), last_click: (0, usize::MAX) };
    f.open_dir(start);
    if f.dir.as_os_str().is_empty() {
        f.open_dir("/".into());
    }
    f.draw();
    f.ui.flush();
    loop {
        let mut next = f.ui.conn.poll_for_event()?;
        let mut dirty = next.is_some();
        while let Ok(t) = rx.try_recv() {
            dirty = true;
            f.hear(t);
        }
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
        if dirty {
            f.draw();
        }
        f.ui.flush();
        std::thread::sleep(Duration::from_millis(30));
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

    // ---- the places at the left ----
    /// Folders of one's own that are there, then drives.
    fn places(&self) -> Vec<(String, PathBuf)> {
        let home = dtui::home();
        let own = ["Desktop", "Documents", "Downloads", "Music", "Pictures", "Videos", "Dialtone"].map(|n| (n.to_string(), home.join(n))).into_iter().filter(|p| p.1.is_dir());
        [("Home".to_string(), home.clone())].into_iter().chain(own).chain([("Computer".to_string(), "/".into())]).collect()
    }
    /// The first row of the drives.
    fn disks_at(&self) -> i32 {
        HEAD + 8 + self.places().len() as i32 * self.row_h() + self.ui.ch as i32 + 14
    }
    fn hear(&mut self, t: Told) {
        match t {
            Told::Disks(d) => {
                self.disks = d;
                if let Some(d) = self.want.as_ref().and_then(|w| self.disks.iter().find(|d| d.id == *w)).cloned() {
                    self.want = None;
                    self.open_disk(d);
                }
                // it may have been pulled out with its folder on show
                if !self.dir.is_dir() {
                    self.open_dir(dtui::home());
                    self.note = "That drive is gone.".into();
                }
            }
            Told::At(p) => self.open_dir(p),
            Told::Out(d) => {
                self.note = format!("You can take out {} now.", d.name);
                self.ui.notify("You can take it out now", &format!("{} is written and closed.", d.name), dtui::Go::Nowhere);
            }
            Told::Wrong(e) => self.note = e,
        }
    }
    fn open_disk(&mut self, d: Disk) {
        self.note = format!("Opening {}...", d.name);
        let _ = self.ask.send(Ask::Open(d));
    }
    fn click_side(&mut self, x: i32, y: i32) {
        let rh = self.row_h();
        let places = self.places();
        let i = (y - HEAD - 4).div_euclid(rh);
        if i >= 0 && (i as usize) < places.len() {
            return self.open_dir(places[i as usize].1.clone());
        }
        let i = (y - self.disks_at()).div_euclid(rh);
        let Some(d) = usize::try_from(i).ok().and_then(|i| self.disks.get(i)).cloned() else { return };
        if x >= SIDE - 26 && d.at.is_some() {
            // our own look at it must not be what holds it
            if d.at.as_ref().is_some_and(|a| self.dir.starts_with(a)) {
                self.open_dir(dtui::home());
            }
            self.note = format!("Writing what is left on {}...", d.name);
            let _ = self.ask.send(Ask::TakeOut(d));
        } else {
            self.open_disk(d);
        }
    }
    fn draw_side(&self) {
        let (ui, b, ch, rh) = (&self.ui, self.buf, self.ui.ch as i32, self.row_h());
        let cols = |px: i32| (px / ui.cw as i32).max(0) as usize;
        let row = |y: i32, t: &str, on: bool, room: i32| {
            let (fg, bg) = if on { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::FACE) };
            if y + rh < self.h - FOOT {
                ui.fill(b, bg, 6, y, SIDE - 10, rh);
                ui.text(b, 14, y + 4, fg, bg, &Ui::cut(t, cols(room)));
            }
            (fg, bg)
        };
        // the most particular place that this folder is in
        let places = self.places();
        let disk = self.disks.iter().position(|d| d.at.as_ref().is_some_and(|a| self.dir.starts_with(a)));
        let here = if disk.is_some() { None } else { places.iter().enumerate().filter(|(_, p)| self.dir.starts_with(&p.1)).max_by_key(|(_, p)| p.1.components().count()).map(|p| p.0) };
        for (i, (n, _)) in places.iter().enumerate() {
            row(HEAD + 4 + i as i32 * rh, n, here == Some(i), SIDE - 26);
        }
        if self.disks.is_empty() {
            return;
        }
        let top = self.disks_at();
        ui.text(b, 14, top - ch - 4, pal::SHADE, pal::FACE, "Drives");
        for (i, d) in self.disks.iter().enumerate() {
            let y = top + i as i32 * rh;
            let (fg, bg) = row(y, &d.name, disk == Some(i), SIDE - 50);
            if d.at.is_some() && y + rh < self.h - FOOT {
                // the sign for taking it out
                let (ink, x, y) = (ui.theme.words(fg, bg).0, SIDE - 22, y + (rh - 10) / 2);
                for k in 0..5 {
                    ui.fill(b, ink, x + 4 - k, y + k, 2 * k + 2, 1);
                }
                ui.fill(b, ink, x, y + 7, 10, 2);
            }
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
        s.at = Some(dtlaunch::free_spot(&dtlaunch::load(), self.ui.main().w, self.ui.main().h));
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
                if x < SIDE {
                    return self.click_side(x, y);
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
        self.draw_side();
        ui.bevel(b, SIDE, HEAD, w - 6 - SIDE, h - HEAD - FOOT, false, pal::PAPER);
        let rh = self.row_h();
        for (row, (i, e)) in self.entries.iter().enumerate().skip(self.top).take(self.rows()).enumerate() {
            let y = HEAD + 4 + row as i32 * rh;
            let (fg, bg) = if i == self.sel { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::PAPER) };
            if i == self.sel {
                ui.fill(b, bg, SIDE + 2, y, w - 10 - SIDE, rh);
            }
            self.icon(SIDE + 8, y + (rh - 14) / 2, e.dir);
            let size = if e.dir { String::new() } else { human(e.size) };
            let name_room = ((w - 54 - SIDE - ui.text_w(&size) - 20) / ui.cw as i32).max(4) as usize;
            let name = Ui::cut(&e.name, name_room);
            ui.text(b, SIDE + 32, y + 4, fg, bg, &name);
            ui.text(b, w - 18 - ui.text_w(&size), y + 4, fg, bg, &size);
        }
        if self.entries.is_empty() {
            ui.text(b, SIDE + 14, HEAD + 12, pal::SHADE, pal::PAPER, "This folder is empty.");
        }
        let foot = if self.note.is_empty() { format!("{} item{}", self.entries.len(), if self.entries.len() == 1 { "" } else { "s" }) } else { self.note.clone() };
        ui.text(b, 10, h - FOOT + (FOOT - ch) / 2, pal::BLACK, pal::FACE, &foot);
        let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
    }
}
