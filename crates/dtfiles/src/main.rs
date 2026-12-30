//! dtfiles - the Dialtone file manager.
//!
//! One folder per window. Click to select, with Ctrl or Shift for several;
//! double-click or Enter to open; the right button for all that can be
//! done; drag to another window or folder. At the left are places to go:
//! some of one's own folders, the Trash, and drives that are plugged in.
//!
//! dtfiles [FOLDER | --trash | --drive ID]

mod act;
mod drag;
mod draw;
mod list;

use act::{Dialog, Job, Menu};
use drag::{How, In, Out};
use dtdisks::Disk;
use dtops::Work;
use dtui::{pal, Clip, Key, Res, Ui};
use list::{Entry, Hunt, Sort, Where};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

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

/// A name that is being typed in its row.
struct Edit {
    path: PathBuf,
    text: Vec<char>,
    at: usize,
    /// nothing was typed yet: the first letter takes the place of this many
    fresh: Option<usize>,
}
/// What is looked for, below the folder we are in.
struct Find {
    text: String,
    /// the keys go to the words, not to what was found
    typing: bool,
    hunt: Option<Hunt>,
}
/// The left button is down on something.
struct Press {
    x: i32,
    y: i32,
    /// it was one of several: if nothing is dragged, only it stays chosen
    only: Option<usize>,
}

struct Files {
    ui: Ui,
    win: Window,
    /// holds what was copied, also when the window is closed
    own: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    at: Where,
    entries: Vec<Entry>,
    /// the row of the keys, and where a stretch of several began
    cur: usize,
    anchor: usize,
    marked: HashSet<PathBuf>,
    top: usize,
    hidden: bool,
    sort: Sort,
    note: String,
    last_click: (u32, usize),
    /// when the folder was changed, as far as we have seen
    seen: Option<std::time::SystemTime>,
    looked: Instant,
    disks: Vec<Disk>,
    ask: Sender<Ask>,
    /// a drive to open as soon as it is seen
    want: Option<String>,
    edit: Option<Edit>,
    find: Option<Find>,
    menu: Option<Menu>,
    dialog: Option<Dialog>,
    job: Option<Job>,
    queue: VecDeque<(Work, &'static str)>,
    /// what was copied here, or cut
    clip: Option<(bool, Vec<PathBuf>)>,
    press: Option<Press>,
    out: Option<Out>,
    coming: Option<In>,
    a: drag::Atoms,
    a_files: Atom,
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let want = args.get(1).filter(|_| args[0] == "--drive").cloned();
    let trash = args.first().is_some_and(|a| a == "--trash");
    let start = args.first().filter(|a| !a.starts_with("--")).map(PathBuf::from).unwrap_or_else(dtui::home);
    dtui::add_own_dir_to_path();
    let ui = Ui::new()?;
    let (w, h) = (680, 440);
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::BUTTON1_MOTION | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let own = ui.window(-10, -10, 1, 1, pal::FACE, EventMask::NO_EVENT, true)?;
    let del = ui.setup_app(win, "Files");
    let a = drag::Atoms::new(&ui, win);
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let (ask, asks) = channel();
    let (told, rx) = channel();
    std::thread::spawn(move || work(asks, told));
    let sort = match dtui::setting("filesort").as_deref() { Some("date") => Sort::Date, Some("size") => Sort::Size, _ => Sort::Name };
    let mut f = Files {
        a_files: ui.atom("x-special/gnome-copied-files"),
        ui, win, own, buf, w, h, at: Where::Folder("/".into()), entries: vec![], cur: 0, anchor: 0, marked: HashSet::new(), top: 0,
        hidden: dtui::setting("filehidden").as_deref() == Some("on"), sort, note: String::new(), last_click: (0, usize::MAX), seen: None, looked: Instant::now(),
        disks: vec![], ask, want, edit: None, find: None, menu: None, dialog: None, job: None, queue: VecDeque::new(), clip: None, press: None, out: None, coming: None, a,
    };
    if trash { f.go(Where::Trash) } else { f.open_dir(start) }
    if f.seen.is_none() && f.at == Where::Folder("/".into()) {
        let why = std::mem::take(&mut f.note);
        f.open_dir("/".into());
        f.note = why;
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
                Event::KeyPress(e) => {
                    f.key(keys.lookup(e.detail, u16::from(e.state)), u16::from(e.state), e.time);
                }
                Event::ButtonPress(e) if f.menu.as_ref().is_some_and(|m| m.win == e.event) => f.click_menu(e.event_x as i32, e.event_y as i32),
                Event::ButtonPress(e) => f.click(e),
                Event::ButtonRelease(e) if e.detail == 1 && e.event == f.win => f.release(e.time),
                Event::MotionNotify(e) if f.menu.as_ref().is_some_and(|m| m.win == e.event) => f.point_menu(e.event_x as i32, e.event_y as i32),
                Event::MotionNotify(e) => f.motion(e),
                Event::Expose(e) if f.menu.as_ref().is_some_and(|m| m.win == e.window) => f.draw_menu(),
                Event::ConfigureNotify(e) if e.window == f.win => {
                    let (nw, nh) = (e.width as i32, e.height as i32);
                    if (nw, nh) != (f.w, f.h) {
                        (f.w, f.h) = (nw, nh);
                        let _ = f.ui.conn.free_pixmap(f.buf);
                        f.buf = f.ui.conn.generate_id()?;
                        f.ui.conn.create_pixmap(f.ui.depth, f.buf, f.win, nw.max(1) as u16, nh.max(1) as u16)?;
                    }
                }
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => {
                    if f.may_close() {
                        return f.linger();
                    }
                }
                Event::ClientMessage(e) => f.drag_message(e),
                Event::SelectionRequest(e) => f.lend(&e),
                Event::SelectionClear(e) if e.owner == f.own => f.clip = None,
                Event::SelectionNotify(e) => f.got_selection(e),
                _ => {}
            }
            next = f.ui.conn.poll_for_event()?;
        }
        dirty |= f.tick();
        if dirty {
            f.draw();
        }
        f.ui.flush();
        std::thread::sleep(Duration::from_millis(25));
    }
}

impl Files {
    fn dir(&self) -> Option<&Path> {
        match &self.at {
            Where::Folder(d) => Some(d),
            Where::Trash => None,
        }
    }
    fn drives(&self) -> Vec<PathBuf> {
        self.disks.iter().filter_map(|d| d.at.clone()).collect()
    }

    // ---- going places ----

    fn go(&mut self, to: Where) {
        match to {
            Where::Folder(d) => self.open_dir(d),
            Where::Trash => {
                (self.at, self.find, self.edit) = (Where::Trash, None, None);
                (self.cur, self.anchor, self.top) = (0, 0, 0);
                self.marked.clear();
                self.note.clear();
                self.reload();
                self.ui.set_title(self.win, "Trash - Files");
            }
        }
    }
    fn open_dir(&mut self, dir: PathBuf) {
        match list::folder(&dir, self.hidden, self.sort) {
            Ok(v) => {
                let dir = dir.canonicalize().unwrap_or(dir);
                self.seen = dir.metadata().and_then(|m| m.modified()).ok();
                (self.at, self.entries) = (Where::Folder(dir), v);
                (self.find, self.edit) = (None, None);
                (self.cur, self.anchor, self.top) = (0, 0, 0);
                self.marked.clear();
                self.note.clear();
                self.ui.set_title(self.win, &format!("{} - Files", self.shown()));
            }
            Err(e) => self.note = format!("Can't open {}: {}", dir.display(), dtops::plain(&e)),
        }
    }
    /// Look again at where we are, keeping what is chosen.
    fn reload(&mut self) {
        if self.find.as_ref().is_some_and(|f| f.hunt.is_some()) {
            // only what is gone goes
            self.entries.retain(|e| e.path.symlink_metadata().is_ok());
        } else {
            let was = self.entries.get(self.cur).map(|e| e.path.clone());
            self.entries = match &self.at {
                Where::Trash => list::thrown_away(&self.drives()),
                Where::Folder(d) => {
                    self.seen = d.metadata().and_then(|m| m.modified()).ok();
                    list::folder(d, self.hidden, self.sort).unwrap_or_default()
                }
            };
            if let Some(i) = was.and_then(|p| self.entries.iter().position(|e| e.path == p)) {
                self.cur = i;
            }
        }
        let there: HashSet<PathBuf> = self.entries.iter().map(|e| e.path.clone()).collect();
        self.marked.retain(|p| there.contains(p));
        self.cur = self.cur.min(self.entries.len().saturating_sub(1));
        self.anchor = self.anchor.min(self.cur);
        self.top = self.top.min(self.entries.len().saturating_sub(self.rows()));
    }
    fn up(&mut self) {
        let Some(d) = self.dir().map(Path::to_path_buf) else { return self.open_dir(dtui::home()) };
        if let Some(p) = d.parent() {
            self.open_dir(p.to_path_buf());
            self.choose_only(&d);
        }
    }
    fn choose_only(&mut self, p: &Path) {
        if let Some(i) = self.entries.iter().position(|e| e.path == p) {
            self.pick(i, false, false);
        }
    }
    /// Where we are, with ~ for one's home.
    fn shown(&self) -> String {
        let Some(d) = self.dir() else { return "Trash".into() };
        short(d)
    }

    /// Folders of one's own that are there, then what every one has.
    fn places(&self) -> Vec<(String, Where)> {
        let home = dtui::home();
        let own = ["Desktop", "Documents", "Downloads", "Music", "Pictures", "Videos", "Dialtone"].map(|n| (n.to_string(), home.join(n))).into_iter().filter(|p| p.1.is_dir());
        let mut v: Vec<(String, Where)> = [("Home".to_string(), home.clone())].into_iter().chain(own).chain([("Computer".to_string(), "/".into())]).map(|(n, p)| (n, Where::Folder(p))).collect();
        v.push(("Trash".into(), Where::Trash));
        v
    }

    // ---- once in a while ----

    /// True if there is something new to show.
    fn tick(&mut self) -> bool {
        let mut dirty = self.tick_job();
        if let Some(h) = self.find.as_mut().and_then(|f| f.hunt.as_mut()) {
            loop {
                match h.rx.try_recv() {
                    Ok(v) => {
                        self.entries.extend(v);
                        dirty = true;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(_) => {
                        dirty |= !h.over;
                        h.over = true;
                        break;
                    }
                }
            }
        }
        if self.out.as_ref().is_some_and(|o| o.stale()) {
            self.end_drag();
        }
        if self.looked.elapsed() > Duration::from_millis(900) && self.edit.is_none() && self.out.is_none() {
            self.looked = Instant::now();
            let changed = match &self.at {
                Where::Folder(d) => match d.metadata().and_then(|m| m.modified()) {
                    Ok(t) => self.find.is_none() && Some(t) != self.seen,
                    Err(_) => {
                        // it may have been on a drive that was pulled out
                        self.open_dir(dtui::home());
                        self.note = "That folder is gone.".into();
                        return true;
                    }
                },
                Where::Trash => list::thrown_away(&self.drives()) != self.entries,
            };
            if changed {
                self.reload();
                dirty = true;
            }
        }
        dirty
    }
    fn hear(&mut self, t: Told) {
        match t {
            Told::Disks(d) => {
                self.disks = d;
                if let Some(d) = self.want.as_ref().and_then(|w| self.disks.iter().find(|d| d.id == *w)).cloned() {
                    self.want = None;
                    self.open_disk(d);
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
    fn take_out(&mut self, d: Disk) {
        if self.job.is_some() {
            self.note = "Wait until the copying is done.".into();
            return;
        }
        // our own look at it must not be what holds it
        if d.at.as_ref().is_some_and(|a| self.dir().is_some_and(|d| d.starts_with(a))) {
            self.open_dir(dtui::home());
        }
        self.note = format!("Writing what is left on {}...", d.name);
        let _ = self.ask.send(Ask::TakeOut(d));
    }

    // ---- choosing ----

    /// Choose a row: alone, one more or less (`add`), or all up to it.
    fn pick(&mut self, i: usize, add: bool, to: bool) {
        let Some(e) = self.entries.get(i) else { return };
        let p = e.path.clone();
        if to {
            let (a, b) = (self.anchor.min(i), self.anchor.max(i));
            if !add {
                self.marked.clear();
            }
            self.marked.extend(self.entries[a..=b].iter().map(|e| e.path.clone()));
        } else {
            if add {
                if !self.marked.remove(&p) {
                    self.marked.insert(p);
                }
            } else {
                self.marked = HashSet::from([p]);
            }
            self.anchor = i;
        }
        self.cur = i;
        self.keep_visible();
    }
    /// What is chosen, in the order it is shown.
    fn chosen(&self) -> Vec<&Entry> {
        self.entries.iter().filter(|e| self.marked.contains(&e.path)).collect()
    }
    fn chosen_paths(&self) -> Vec<PathBuf> {
        self.chosen().iter().map(|e| e.path.clone()).collect()
    }
    fn keep_visible(&mut self) {
        let rows = self.rows();
        if self.cur < self.top {
            self.top = self.cur;
        }
        if self.cur >= self.top + rows {
            self.top = self.cur + 1 - rows;
        }
    }

    // ---- keys ----

    fn key(&mut self, k: Key, state: u16, time: u32) {
        let (shift, ctrl) = (state & 1 != 0, state & 4 != 0);
        if self.menu.is_some() {
            return self.key_menu(k);
        }
        if self.dialog.is_some() {
            return self.key_dialog(k);
        }
        if self.out.is_some() {
            if k == Key::Escape {
                if let Some(o) = &mut self.out {
                    o.cancel(&self.ui, &self.a, self.win);
                }
                self.end_drag();
            }
            return;
        }
        if self.edit.is_some() {
            return self.key_edit(k, ctrl);
        }
        if self.find.as_ref().is_some_and(|f| f.typing) && !ctrl {
            let Some(f) = &mut self.find else { return };
            match k {
                Key::Escape => return self.end_find(),
                Key::Enter | Key::Down => {
                    f.typing = false;
                    if !self.entries.is_empty() {
                        self.pick(0, false, false);
                    }
                    return;
                }
                Key::Backspace => {
                    f.text.pop();
                }
                Key::Char(c) if f.text.chars().count() < 80 => f.text.push(c),
                _ => return,
            }
            return self.hunt();
        }
        let n = self.entries.len();
        if ctrl {
            match k {
                Key::Char('c' | 'C') => self.copy(false, time),
                Key::Char('x' | 'X') => self.copy(true, time),
                Key::Char('v' | 'V') => self.paste(time),
                Key::Char('a' | 'A') => self.choose_all(),
                Key::Char('f' | 'F') => self.start_find(),
                Key::Char('h' | 'H') => self.flip_hidden(),
                Key::Char('n' | 'N') if shift => self.new_folder(),
                Key::Char('n' | 'N') => self.new_window(),
                _ => {}
            }
            return;
        }
        let to = match k {
            Key::Up => self.cur.saturating_sub(1),
            Key::Down => (self.cur + if self.marked.is_empty() { 0 } else { 1 }).min(n.saturating_sub(1)),
            Key::PageUp => self.cur.saturating_sub(self.rows()),
            Key::PageDown => (self.cur + self.rows()).min(n.saturating_sub(1)),
            Key::Home => 0,
            Key::End => n.saturating_sub(1),
            Key::Enter | Key::Right => return self.activate(),
            Key::Backspace | Key::Left => return self.up(),
            Key::Delete => return self.throw_away(shift),
            Key::F(2) => return self.start_edit(),
            Key::F(5) => return self.reload(),
            Key::Escape => {
                if self.find.is_some() {
                    return self.end_find();
                }
                self.marked.clear();
                return self.note.clear();
            }
            Key::Char(c) if n > 0 => {
                // jump to the next entry starting with that letter
                let c: String = c.to_lowercase().collect();
                match (1..=n).map(|d| (self.cur + d) % n).find(|i| self.entries[*i].name.to_lowercase().starts_with(&c)) {
                    Some(i) => i,
                    None => return,
                }
            }
            _ => return,
        };
        self.pick(to, false, shift && !matches!(k, Key::Char(_)));
    }

    // ---- the mouse ----

    fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        if x < SIDE || y < HEAD + 4 || y >= self.h - FOOT - 4 {
            return None;
        }
        let i = self.top + ((y - HEAD - 4) / self.row_h()) as usize;
        (i < self.entries.len() && i < self.top + self.rows()).then_some(i)
    }
    fn click(&mut self, e: ButtonPressEvent) {
        let (x, y) = (e.event_x as i32, e.event_y as i32);
        if self.dialog.is_some() {
            if e.detail == 1 {
                self.click_dialog(x, y);
            }
            return;
        }
        let state = u16::from(e.state);
        let (shift, ctrl) = (state & 1 != 0, state & 4 != 0);
        if self.edit.is_some() && matches!(e.detail, 1 | 3) {
            self.end_edit(true);
        }
        match e.detail {
            4 => self.top = self.top.saturating_sub(3),
            5 => self.top = (self.top + 3).min(self.entries.len().saturating_sub(self.rows())),
            1 => {
                if y < HEAD {
                    return self.click_head(x, e.root_x as i32, e.root_y as i32);
                }
                if y >= self.h - FOOT {
                    if self.job.is_some() && x >= self.w - 76 {
                        self.stop_job();
                    }
                    return;
                }
                if x < SIDE {
                    return self.click_side(x, y);
                }
                if let Some(f) = &mut self.find {
                    f.typing = false;
                }
                let Some(i) = self.row_at(x, y) else {
                    if !ctrl && !shift {
                        self.marked.clear();
                    }
                    return;
                };
                if self.last_click.1 == i && e.time.wrapping_sub(self.last_click.0) < 400 && !ctrl && !shift {
                    self.last_click = (0, usize::MAX);
                    self.pick(i, false, false);
                    return self.activate();
                }
                self.last_click = if ctrl || shift { (0, usize::MAX) } else { (e.time, i) };
                let among = self.marked.len() > 1 && self.marked.contains(&self.entries[i].path) && !ctrl && !shift;
                if !among {
                    self.pick(i, ctrl, shift);
                }
                self.press = Some(Press { x, y, only: among.then_some(i) });
            }
            3 => {
                if x >= SIDE && y >= HEAD {
                    match self.row_at(x, y) {
                        Some(i) if !self.marked.contains(&self.entries[i].path) => self.pick(i, false, false),
                        Some(_) => {}
                        None => self.marked.clear(),
                    }
                    self.open_menu(e.root_x as i32, e.root_y as i32);
                }
            }
            _ => {}
        }
    }
    fn click_head(&mut self, x: i32, rx: i32, ry: i32) {
        if x < 50 {
            self.up();
        } else if x >= self.w - 68 {
            self.open_menu(rx, ry);
        } else if x >= self.w - 134 {
            if self.find.is_some() { self.end_find() } else { self.start_find() }
        } else if let Some(f) = &mut self.find {
            f.typing = true;
        }
    }
    fn click_side(&mut self, x: i32, y: i32) {
        let rh = self.row_h();
        let places = self.places();
        let i = (y - HEAD - 4).div_euclid(rh);
        if i >= 0 && (i as usize) < places.len() {
            return self.go(places[i as usize].1.clone());
        }
        let i = (y - self.disks_at()).div_euclid(rh);
        let Some(d) = usize::try_from(i).ok().and_then(|i| self.disks.get(i)).cloned() else { return };
        if x >= SIDE - 26 && d.at.is_some() { self.take_out(d) } else { self.open_disk(d) }
    }

    fn how(state: u16) -> How {
        match (state & 4 != 0, state & 1 != 0) {
            (true, _) => How::Copy,
            (_, true) => How::Move,
            _ => How::Auto,
        }
    }
    fn motion(&mut self, e: MotionNotifyEvent) {
        if self.out.is_none() {
            let far = self.press.as_ref().is_some_and(|p| (e.event_x as i32 - p.x).abs() + (e.event_y as i32 - p.y).abs() > 7);
            // what is in the Trash has to be restored first
            if !far || self.at == Where::Trash || self.marked.is_empty() {
                return;
            }
            self.press = None;
            self.last_click = (0, usize::MAX);
            self.out = Out::new(&self.ui, &self.a, self.win, self.chosen_paths(), e.time);
        }
        if let Some(o) = self.out.as_mut().filter(|o| o.gone.is_none()) {
            o.step(&self.ui, &self.a, self.win, Files::how(u16::from(e.state)), e.time);
        }
    }
    fn release(&mut self, time: u32) {
        if let Some(i) = self.press.take().and_then(|p| p.only) {
            self.pick(i, false, false);
        }
        if let Some(o) = self.out.as_mut().filter(|o| o.gone.is_none()) {
            if !o.let_go(&self.ui, &self.a, self.win, time) {
                self.end_drag();
            }
        }
    }
    fn end_drag(&mut self) {
        if let Some(o) = self.out.take() {
            o.end(&self.ui, &self.a, self.win);
        }
    }

    // ---- what is dragged here ----

    /// Where something would go if it were let go there.
    fn landing(&self, x: i32, y: i32) -> Option<Where> {
        if y < HEAD || y >= self.h - FOOT || x < 0 || x >= self.w {
            return None;
        }
        if x < SIDE {
            let rh = self.row_h();
            let i = (y - HEAD - 4).div_euclid(rh);
            let places = self.places();
            if i >= 0 && (i as usize) < places.len() {
                return Some(places[i as usize].1.clone());
            }
            let i = usize::try_from((y - self.disks_at()).div_euclid(rh)).ok()?;
            return self.disks.get(i)?.at.clone().map(Where::Folder);
        }
        if let Some(e) = self.row_at(x, y).map(|i| &self.entries[i]).filter(|e| e.dir && e.item.is_none()) {
            // not onto what is being dragged itself
            if !self.out.as_ref().is_some_and(|o| o.files.contains(&e.path)) {
                return Some(Where::Folder(e.path.clone()));
            }
        }
        // what was found is in many places
        if self.find.as_ref().is_some_and(|f| f.hunt.is_some()) { None } else { Some(self.at.clone()) }
    }
    fn drag_message(&mut self, e: ClientMessageEvent) {
        let d = e.data.as_data32();
        let k = e.type_;
        if k == self.a.enter {
            self.coming = Some(In::new(&self.ui, &self.a, &d));
        } else if k == self.a.position {
            let Some(mut c) = self.coming.take().filter(|c| c.is_from(d[0])) else { return };
            c.moved(&self.ui, self.win, &d);
            let takes = self.landing(c.at.0, c.at.1).is_some() && self.dialog.is_none();
            c.answer(&self.ui, &self.a, self.win, takes);
            self.coming = Some(c);
        } else if k == self.a.leave {
            self.coming = None;
        } else if k == self.a.drop {
            if let Some(c) = &self.coming {
                c.fetch(&self.ui, &self.a, self.win, d[2]);
            }
        } else if k == self.a.status {
            if let Some(o) = &mut self.out {
                o.status(&d);
            }
        } else if k == self.a.finished {
            self.end_drag();
        }
    }
    fn landed(&mut self, v: Vec<PathBuf>) {
        let Some(c) = self.coming.take() else { return };
        let to = self.landing(c.at.0, c.at.1);
        let how = c.how(&self.ui, &self.a);
        let ok = !v.is_empty() && to.is_some();
        c.done(&self.ui, &self.a, self.win, ok);
        match to {
            Some(Where::Trash) if !v.is_empty() => self.start(Work::Trash(v), "in the Trash"),
            Some(Where::Folder(d)) if !v.is_empty() => {
                use std::os::unix::fs::MetadataExt;
                let dev = |p: &Path| p.symlink_metadata().map(|m| m.dev()).ok();
                let moving = match how {
                    How::Auto => v.iter().all(|p| dev(p) == dev(&d)),
                    h => h == How::Move,
                };
                self.bring(v, d, moving);
            }
            _ => {}
        }
    }

    // ---- the clipboard ----

    fn copy(&mut self, cut: bool, time: u32) {
        let v = self.chosen_paths();
        if v.is_empty() || self.at == Where::Trash {
            return;
        }
        self.note = format!("{} {}. Paste it where you want it.", act::count(v.len()), if cut { "cut" } else { "copied" });
        self.clip = Some((cut, v));
        let _ = self.ui.conn.set_selection_owner(self.own, self.ui.atom("CLIPBOARD"), time);
    }
    fn paste(&mut self, time: u32) {
        if self.dir().is_none() {
            return;
        }
        let _ = self.ui.conn.convert_selection(self.win, self.ui.atom("CLIPBOARD"), self.a_files, self.ui.atom("_DT_PASTE"), time);
    }
    fn got_selection(&mut self, e: SelectionNotifyEvent) {
        let t = Clip::answer(&self.ui, &e);
        if e.selection == self.a.selection {
            return self.landed(t.map(|t| list::from_uris(&t)).unwrap_or_default());
        }
        let Some(t) = t else {
            // others only have a plain list
            if e.target == self.a_files {
                let _ = self.ui.conn.convert_selection(self.win, e.selection, self.a.uris, self.ui.atom("_DT_PASTE"), e.time);
            } else {
                self.note = "There are no files to paste.".into();
            }
            return;
        };
        let v = list::from_uris(&t);
        let Some(d) = self.dir().map(Path::to_path_buf) else { return };
        if v.is_empty() {
            self.note = "There are no files to paste.".into();
            return;
        }
        let cut = e.target == self.a_files && t.lines().next() == Some("cut");
        self.bring(v, d, cut);
        if cut {
            // they are there now, and can't be had a second time
            let _ = self.ui.conn.set_selection_owner(x11rb::NONE, e.selection, e.time);
            self.clip = None;
        }
    }
    /// Another program, or we ourselves, wants what we have.
    fn lend(&self, e: &SelectionRequestEvent) {
        use x11rb::wrapper::ConnectionExt as _;
        let c = &self.ui.conn;
        let (targets, utf8) = (self.ui.atom("TARGETS"), self.ui.atom("UTF8_STRING"));
        let dragged = e.selection == self.a.selection;
        let none = (false, vec![]);
        let (cut, v) = if dragged { (false, self.out.as_ref().map(|o| o.files.clone()).unwrap_or_default()) } else { self.clip.clone().unwrap_or(none) };
        let to = if e.property == x11rb::NONE { e.target } else { e.property };
        let ok = !v.is_empty() && if e.target == targets {
            let mut t = vec![targets, self.a.uris, utf8];
            if !dragged {
                t.push(self.a_files);
            }
            c.change_property32(PropMode::REPLACE, e.requestor, to, AtomEnum::ATOM, &t).is_ok()
        } else {
            let plain = || v.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n");
            let text = match e.target {
                t if t == self.a.uris => Some(list::to_uris(&v)),
                t if t == utf8 => Some(plain()),
                t if t == self.a_files && !dragged => Some(format!("{}\n{}", if cut { "cut" } else { "copy" }, list::to_uris(&v).replace("\r\n", "\n").trim_end())),
                _ => None,
            };
            text.is_some_and(|t| c.change_property8(PropMode::REPLACE, e.requestor, to, e.target, t.as_bytes()).is_ok())
        };
        let ev = SelectionNotifyEvent { response_type: SELECTION_NOTIFY_EVENT, sequence: 0, time: e.time, requestor: e.requestor, selection: e.selection, target: e.target, property: if ok { to } else { x11rb::NONE } };
        let _ = c.send_event(false, e.requestor, EventMask::NO_EVENT, ev);
        let _ = c.flush();
    }
    /// The window is closed. What was copied can still be pasted, until
    /// something else is copied.
    fn linger(mut self) -> Res<()> {
        self.ui.conn.destroy_window(self.win)?;
        self.ui.flush();
        while self.clip.is_some() {
            match self.ui.conn.wait_for_event()? {
                Event::SelectionRequest(e) => self.lend(&e),
                Event::SelectionClear(e) if e.owner == self.own => self.clip = None,
                _ => {}
            }
        }
        Ok(())
    }

    // ---- searching ----

    fn start_find(&mut self) {
        if self.dir().is_none() {
            self.note = "Search in a folder instead.".into();
            return;
        }
        match &mut self.find {
            Some(f) => f.typing = true,
            None => self.find = Some(Find { text: String::new(), typing: true, hunt: None }),
        }
        self.note.clear();
    }
    fn end_find(&mut self) {
        if self.find.take().is_some() {
            self.reload();
        }
    }
    fn hunt(&mut self) {
        let Some(d) = self.dir().map(Path::to_path_buf) else { return };
        let hidden = self.hidden;
        let Some(f) = &mut self.find else { return };
        f.hunt = (!f.text.trim().is_empty()).then(|| Hunt::new(d, f.text.trim(), hidden));
        (self.cur, self.anchor, self.top) = (0, 0, 0);
        self.marked.clear();
        if f.hunt.is_some() { self.entries.clear() } else { self.reload() }
    }
}

/// A path with ~ for one's home.
fn short(d: &Path) -> String {
    match d.strip_prefix(dtui::home()) {
        Ok(p) if p.as_os_str().is_empty() => "Home".into(),
        Ok(p) => format!("~/{}", p.display()),
        _ => d.display().to_string(),
    }
}

const HEAD: i32 = 34;
const FOOT: i32 = 26;
/// the places at the left
const SIDE: i32 = 150;
