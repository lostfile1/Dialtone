//! dtfiles - the Dialtone file manager.
//!
//! One folder per window. Click to select, with Ctrl or Shift for several;
//! double-click or Enter to open; the right button for all that can be
//! done; drag to another window or folder. At the left are places to go:
//! some of one's own folders, the Trash, drives that are plugged in, and
//! what one keeps on the servers of worlds.
//!
//! dtfiles [FOLDER | --trash | --drive ID]
//! dtfiles --storage [WORLD [--shared | --shelf ID PLACE]]
//! dtfiles --put WORLD PLACE FILES...      store them, and show a window
//! dtfiles --give WORLD KEY NAME FILES...  only if it takes a while

mod act;
mod draw;
mod list;
mod store;

use act::{Dialog, Job, Menu, Todo};
use dtdisks::Disk;
use dtops::Work;
use dtui::drag::{self, How, In, Out};
use dtui::{pal, Clip, Key, Res, Ui};
use list::{Entry, Hunt, Sort, Where};
use std::collections::{HashMap, HashSet, VecDeque};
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
    /// what a world keeps for us
    Shelf(String, Result<dtnet::store::Shelf, String>),
    /// someone it knows: key and name
    Person(Result<(String, String), String>),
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
    queue: VecDeque<(Todo, &'static str)>,
    told: Sender<Told>,
    /// worlds we know, and what they keep for us
    stores: Vec<(String, String)>,
    shelves: HashMap<String, dtnet::store::Shelf>,
    /// a question to a world is on its way, and when the last one went
    looking: bool,
    asked: Instant,
    trouble: Option<String>,
    /// a folder that was just made there, to be named
    new_one: Option<String>,
    /// the world we are in, and up to when we had seen what is shared with us
    seen_in: (String, u64),
    /// a shelf we were sent to, and where it is
    shelf_at: (String, String),
    /// we only came to do one thing, and aren't seen yet
    errand: Option<Instant>,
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
    let storage = args.first().is_some_and(|a| a == "--storage");
    let start = args.first().filter(|a| !a.starts_with("--")).map(PathBuf::from).unwrap_or_else(dtui::home);
    dtui::add_own_dir_to_path();
    let ui = Ui::new()?;
    let (w, h) = (680, 500);
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::BUTTON1_MOTION | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let own = ui.window(-10, -10, 1, 1, pal::FACE, EventMask::NO_EVENT, true)?;
    let del = ui.setup_app(win, "Files");
    let a = drag::Atoms::new(&ui, win);
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    let errand = args.first().is_some_and(|a| a == "--put" || a == "--give");
    if !errand {
        ui.conn.map_window(win)?;
    }
    let keys = ui.keymap()?;
    ui.watch_settings();
    let (ask, asks) = channel();
    let (told, rx) = channel();
    let for_disks = told.clone();
    std::thread::spawn(move || work(asks, for_disks));
    std::thread::spawn(store::tidy);
    let sort = match dtui::setting("filesort").as_deref() { Some("date") => Sort::Date, Some("size") => Sort::Size, _ => Sort::Name };
    let mut f = Files {
        a_files: ui.atom("x-special/gnome-copied-files"),
        ui, win, own, buf, w, h, at: Where::Folder("/".into()), entries: vec![], cur: 0, anchor: 0, marked: HashSet::new(), top: 0,
        hidden: dtui::setting("filehidden").as_deref() == Some("on"), sort, note: String::new(), last_click: (0, usize::MAX), seen: None, looked: Instant::now(),
        disks: vec![], ask, want, edit: None, find: None, menu: None, dialog: None, job: None, queue: VecDeque::new(), told, stores: dtnet::bookmarks(), shelves: HashMap::new(), looking: false, asked: Instant::now(), trouble: None, new_one: None, seen_in: Default::default(), shelf_at: Default::default(), errand: None, clip: None, press: None, out: None, coming: None, a,
    };
    let world = storage.then(|| args.get(1).cloned().or_else(|| dtui::setting("storeworld").filter(|w| f.stores.iter().any(|s| s.0 == *w))).or_else(|| f.stores.last().map(|s| s.0.clone())));
    if let Some(Some(w)) = &world {
        let a = |i: usize| args.get(i).map_or("", |a| a.as_str());
        match a(2) {
            "--shared" => f.go_store(store::Spot::in_tab(w, 3)),
            "--shelf" => {
                f.shelf_at = (a(3).into(), a(4).into());
                f.go_store(store::Spot::at_shelf(w, a(3)));
            }
            _ => f.go_store(store::Spot::root(w)),
        }
    } else if errand && args.len() > 3 {
        f.errand = Some(Instant::now());
        let files = |n: usize| args[n..].iter().map(PathBuf::from).collect::<Vec<_>>();
        if args[0] == "--put" {
            f.go_store(store::Spot { dir: args[2].clone(), ..store::Spot::root(&args[1]) });
            let to = f.at.clone();
            f.receive(files(3), to, false);
        } else {
            f.go_store(store::Spot { dir: "Sent".into(), ..store::Spot::root(&args[1]) });
            let to = args[3].split('#').next().unwrap_or("");
            // said once, and we are gone by then
            let done: &'static str = Box::leak(format!("given to {to}").into_boxed_str());
            f.start_store(store::Deed::Give { addr: args[1].clone(), key: args[2].clone(), who: args[3].clone(), things: files(4) }, done);
        }
    } else if trash { f.go(Where::Trash) } else { f.open_dir(start) }
    if f.seen.is_none() && f.at == Where::Folder("/".into()) {
        let why = std::mem::take(&mut f.note);
        f.open_dir("/".into());
        f.note = why;
    }
    if world == Some(None) {
        f.note = "Storage is on the server of a world. Visit one, then it is at the left.".into();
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
        if let Some(t) = f.errand {
            // done before anybody had to wait: a notice will do
            if f.job.is_none() {
                f.ui.notify("Storage", &f.note, dtui::Go::Nowhere);
                x11rb::wrapper::ConnectionExt::sync(&f.ui.conn)?;
                return Ok(());
            }
            if t.elapsed() > Duration::from_millis(2500) || f.dialog.is_some() {
                f.errand = None;
                f.ui.conn.map_window(win)?;
            }
        }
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
            Where::Trash | Where::Stored(_) => None,
        }
    }
    fn drives(&self) -> Vec<PathBuf> {
        self.disks.iter().filter_map(|d| d.at.clone()).collect()
    }

    // ---- going places ----

    fn go(&mut self, to: Where) {
        match to {
            Where::Folder(d) => self.open_dir(d),
            Where::Stored(s) => self.go_store(s),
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
                Where::Stored(_) => self.store_entries(),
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
        if let Some(s) = self.spot().cloned() {
            return self.up_store(s);
        }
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
        if let Some(s) = self.spot() {
            return self.shown_store(s);
        }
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
            self.tick_store();
            let known = dtnet::bookmarks();
            if known != self.stores {
                self.stores = known;
                dirty = true;
            }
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
                Where::Stored(_) => false,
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
            Told::Shelf(a, r) => self.hear_shelf(a, r),
            Told::Person(r) => self.hear_person(r),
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
        if self.spot().is_some() {
            // what is chosen has something to say of its own
            self.note.clear();
        }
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
            Key::F(5) => {
                self.look();
                return self.reload();
            }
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
        if x < SIDE || y < self.list_top() + 4 || y >= self.h - FOOT - 4 {
            return None;
        }
        let i = self.top + ((y - self.list_top() - 4) / self.row_h()) as usize;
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
                if y < self.list_top() {
                    return self.click_tabs(x);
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
        if let Some(s) = self.store_at(y) {
            return self.go_store(s);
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
            self.out = Out::new(&self.ui, &self.a, self.win, self.chosen_paths(), &self.chosen().first().map(|e| e.name.clone()).unwrap_or_default(), e.time);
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
        if let Some(s) = self.spot().filter(|_| x >= SIDE && y < self.list_top()) {
            let t = self.tabs().into_iter().find(|t| (t.2..t.2 + t.3).contains(&x))?;
            return Some(store::Spot::in_tab(&s.addr, t.0)).filter(|s| s.takes()).map(Where::Stored);
        }
        if x < SIDE {
            let rh = self.row_h();
            let i = (y - HEAD - 4).div_euclid(rh);
            let places = self.places();
            if i >= 0 && (i as usize) < places.len() {
                return Some(places[i as usize].1.clone());
            }
            if let Some(s) = self.store_at(y) {
                return Some(Where::Stored(s));
            }
            let i = usize::try_from((y - self.disks_at()).div_euclid(rh)).ok()?;
            return self.disks.get(i)?.at.clone().map(Where::Folder);
        }
        if let Some(e) = self.row_at(x, y).map(|i| &self.entries[i]).filter(|e| e.dir && e.item.is_none()) {
            // not onto what is being dragged itself
            if !self.out.as_ref().is_some_and(|o| o.files.contains(&e.path)) {
                return if self.spot().is_some() { self.spot_in(e).filter(|s| s.takes()).map(Where::Stored) } else { Some(Where::Folder(e.path.clone())) };
            }
        }
        if self.spot().is_some_and(|s| !s.takes()) {
            return None;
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
            Some(w) if !v.is_empty() => {
                use std::os::unix::fs::MetadataExt;
                let dev = |p: &Path| p.symlink_metadata().map(|m| m.dev()).ok();
                let moving = match how {
                    How::Auto => matches!(&w, Where::Folder(d) if v.iter().all(|p| dev(p) == dev(d))),
                    h => h == How::Move,
                };
                self.receive(v, w, moving);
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
        // only what is ours can be moved
        let cut = cut && (self.spot().is_none() || self.chosen().iter().all(|e| store::is_mine(e)));
        if self.spot().is_some() {
            self.note_copied(v.len(), cut);
        } else {
        self.note = format!("{} {}. Paste it where you want it.", act::count(v.len()), if cut { "cut" } else { "copied" });
        }
        self.clip = Some((cut, v));
        let _ = self.ui.conn.set_selection_owner(self.own, self.ui.atom("CLIPBOARD"), time);
    }
    fn paste(&mut self, time: u32) {
        if self.at == Where::Trash {
            return;
        }
        let _ = self.ui.conn.convert_selection(self.win, self.ui.atom("CLIPBOARD"), self.a_files, self.ui.atom("_DT_PASTE"), time);
    }
    fn got_selection(&mut self, e: SelectionNotifyEvent) {
        let t = Clip::answer(&self.ui, &e);
        if e.selection == self.a.selection {
            return self.landed(t.map(|t| drag::from_uris(&t)).unwrap_or_default());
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
        let v = drag::from_uris(&t);
        if self.at == Where::Trash {
            return;
        }
        if v.is_empty() {
            self.note = "There are no files to paste.".into();
            return;
        }
        let stored = v.iter().any(|p| drag::is_stored(p));
        let cut = e.target == self.a_files && t.lines().next() == Some("cut");
        if stored && !cut && self.spot().is_some() {
            self.note = "It is stored already. Use Cut to move it to another place.".into();
            return;
        }
        // what goes to a server, or comes from one, stays there as well
        let cut = cut && stored == self.spot().is_some();
        self.receive(v, self.at.clone(), cut);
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
                t if t == self.a.uris => Some(drag::to_uris(&v)),
                t if t == utf8 => Some(plain()),
                t if t == self.a_files && !dragged => Some(format!("{}\n{}", if cut { "cut" } else { "copy" }, drag::to_uris(&v).replace("\r\n", "\n").trim_end())),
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
        if self.at == Where::Trash {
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
        if self.spot().is_some() {
            (self.cur, self.anchor, self.top) = (0, 0, 0);
            self.marked.clear();
            return self.reload();
        }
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
/// the strip above the list, in storage
const TABS: i32 = 28;
