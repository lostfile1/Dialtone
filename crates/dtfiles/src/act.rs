//! What can be done to files: the menu, the questions, and the jobs.

use crate::store::Deed;
use crate::*;
use dtlaunch::apps;
use dtops::{Answer, Clash, Progress, Run};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub fn count(n: usize) -> String {
    if n == 1 { "1 thing".into() } else { format!("{n} things") }
}

// ---- jobs ----

/// Work on this computer, or on a server.
pub enum Todo {
    Here(Work),
    There(Deed),
}

pub enum News {
    Step(Progress),
    Clash(Clash, Sender<(Answer, bool)>),
    Done(usize, Vec<String>),
}
pub struct Job {
    pub now: Progress,
    /// as in "3 things copied"
    done: &'static str,
    pub stop: Arc<AtomicBool>,
    rx: Receiver<News>,
}

impl Files {
    pub fn start(&mut self, w: Work, done: &'static str) {
        self.start_any(Todo::Here(w), done);
    }
    pub fn start_store(&mut self, d: Deed, done: &'static str) {
        self.start_any(Todo::There(d), done);
    }
    fn start_any(&mut self, w: Todo, done: &'static str) {
        if self.job.is_some() {
            // one after the other
            self.queue.push_back((w, done));
            return;
        }
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        std::thread::spawn(move || {
            let tell = |p: &Progress| { let _ = tx.send(News::Step(p.clone())); };
            let ask = |c: &Clash| {
                let (a, b) = channel();
                let _ = tx.send(News::Clash(c.clone(), a));
                b.recv().unwrap_or((Answer::Stop, false))
            };
            let (went, wrong) = match w {
                Todo::Here(w) => {
                    let mut r = Run::new(&s, &tell, &ask);
                    r.go(w);
                    (r.went, std::mem::take(&mut r.wrong))
                }
                Todo::There(d) => d.run(&s, &tell, &ask),
            };
            let _ = tx.send(News::Done(went, wrong));
        });
        self.note.clear();
        self.job = Some(Job { now: Progress::default(), done, stop, rx });
    }
    pub fn stop_job(&mut self) {
        if let Some(j) = &self.job {
            j.stop.store(true, Ordering::Relaxed);
        }
        self.queue.clear();
        self.dialog = None;
    }
    pub fn tick_job(&mut self) -> bool {
        let mut dirty = false;
        while let Some(t) = self.job.as_ref().and_then(|j| j.rx.try_recv().ok()) {
            dirty = true;
            match t {
                News::Step(p) => {
                    if let Some(j) = &mut self.job {
                        j.now = p;
                    }
                }
                News::Clash(c, tx) => self.dialog = Some(Dialog::Clash(c, tx, false, 1)),
                News::Done(went, wrong) => {
                    let Some(j) = self.job.take() else { break };
                    let stopped = j.stop.load(Ordering::Relaxed);
                    let mut t = if went > 0 || wrong.is_empty() && !stopped { format!("{} {}.", count(went), j.done) } else { String::new() };
                    if went == 0 && wrong.is_empty() && !stopped {
                        t = "Nothing was changed.".into();
                    }
                    if stopped {
                        t = format!("Stopped. {t}");
                    }
                    if let Some(w) = wrong.first() {
                        t = format!("{t} Not {w}{}.", if wrong.len() > 1 { format!(", and {} more", wrong.len() - 1) } else { String::new() }).trim().into();
                    }
                    self.reload();
                    self.look();
                    if let Some((w, d)) = self.queue.pop_front() {
                        self.start_any(w, d);
                    }
                    self.note = t;
                }
            }
        }
        dirty
    }
    /// Copy or move things into a folder.
    pub fn bring(&mut self, v: Vec<PathBuf>, to: PathBuf, moving: bool) {
        if moving { self.start(Work::Move(v, to), "moved") } else { self.start(Work::Copy(v, to), "copied") }
    }
    /// While something is being copied, closing asks to be done twice.
    pub fn may_close(&mut self) -> bool {
        let Some(j) = &self.job else { return true };
        if j.stop.load(Ordering::Relaxed) {
            return false; // it is about to
        }
        if self.note.starts_with("Still") {
            self.stop_job();
            // the last piece is cleared away before we go
            for _ in 0..200 {
                self.tick_job();
                if self.job.is_none() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            return true;
        }
        self.note = "Still at it. Close again to stop it.".into();
        false
    }

    // ---- what is chosen ----

    pub fn activate(&mut self) {
        if self.spot().is_some() {
            return self.activate_store();
        }
        let v: Vec<Entry> = self.chosen().into_iter().cloned().collect();
        if self.at == Where::Trash {
            if !v.is_empty() {
                self.note = "It is in the Trash. Restore it first, with the right button.".into();
            }
            return;
        }
        if let [e] = &v[..] {
            if e.dir {
                return self.open_dir(e.path.clone());
            }
        }
        // where nothing else opens them, a zip is unpacked
        if !v.is_empty() && v.iter().all(|e| dtops::zip::is_zip(&e.path)) && apps::opens("application/zip", &apps::all()).is_none() {
            return self.unpack(v.into_iter().map(|e| e.path).collect());
        }
        if v.len() > 12 {
            self.note = "Those are too many to open at once.".into();
            return;
        }
        for e in &v {
            dtui::spawn(&if e.dir { format!("dtfiles {}", dtlaunch::quote(&e.path.display().to_string())) } else { dtlaunch::opener(&e.path) });
        }
        if !v.is_empty() {
            self.note = format!("Opening {}", if v.len() == 1 { v[0].name.clone() } else { count(v.len()) });
        }
    }
    pub fn choose_all(&mut self) {
        self.marked = self.entries.iter().map(|e| e.path.clone()).collect();
    }
    pub fn flip_hidden(&mut self) {
        self.hidden = !self.hidden;
        dtui::set_setting("filehidden", if self.hidden { "on" } else { "off" });
        self.note = if self.hidden { "Hidden files are shown." } else { "Hidden files are not shown." }.into();
        if self.find.is_some() { self.hunt() } else { self.reload() }
    }
    pub fn new_window(&self) {
        let p = match &self.at {
            Where::Folder(d) => dtlaunch::quote(&d.display().to_string()),
            Where::Trash => "--trash".into(),
            Where::Stored(s) => format!("--storage {}", dtlaunch::quote(&s.addr)),
        };
        dtui::spawn(&format!("dtfiles {p}"));
    }
    /// To the Trash, or for good.
    pub fn throw_away(&mut self, for_good: bool) {
        if self.at == Where::Trash {
            let v: Vec<_> = self.chosen().into_iter().filter_map(|e| e.item.clone()).collect();
            if !v.is_empty() {
                self.dialog = Some(Dialog::Sure(format!("Delete {} for good? This can't be undone.", self.what()), Todo::Here(Work::Drop(v)), 1));
            }
            return;
        }
        if self.spot().is_some() {
            let what = self.what();
            return self.sure_drop(what);
        }
        let v = self.chosen_paths();
        if v.is_empty() {
            return;
        }
        if for_good {
            self.dialog = Some(Dialog::Sure(format!("Delete {} for good, without the Trash? This can't be undone.", self.what()), Todo::Here(Work::Delete(v)), 1));
        } else {
            self.start(Work::Trash(v), "in the Trash");
        }
    }
    fn restore(&mut self) {
        let v: Vec<_> = self.chosen().into_iter().filter_map(|e| e.item.clone()).collect();
        if !v.is_empty() {
            self.start(Work::Restore(v), "put back");
        }
    }
    fn what(&self) -> String {
        match &self.chosen()[..] {
            [e] => format!("\"{}\"", Ui::cut(&e.name, 40)),
            v => count(v.len()),
        }
    }
    /// The chosen file, if it can be the desktop's background.
    fn picture(&self) -> Option<PathBuf> {
        match &self.chosen()[..] {
            [e] if !e.dir && e.item.is_none() && e.kept.is_none() && dtwall::is_picture(&e.path) => Some(e.path.clone()),
            _ => None,
        }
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
    /// Into a zip beside them, with the name of the one or of the folder.
    fn pack(&mut self) {
        let v = self.chosen_paths();
        let Some(d) = v.first().and_then(|p| p.parent()).map(Path::to_path_buf) else { return };
        let of = if v.len() == 1 { &v[0] } else { &d };
        let stem = if of.is_dir() { of.file_name() } else { of.file_stem() }.unwrap_or("Packed".as_ref()).to_string_lossy().into_owned();
        self.start(Work::Pack(v, d.join(format!("{stem}.zip"))), "packed");
    }
    fn unpack(&mut self, v: Vec<PathBuf>) {
        if let Some(d) = v.first().and_then(|p| p.parent()).map(Path::to_path_buf) {
            self.start(Work::Unpack(v, d), "unpacked");
        }
    }
    fn to_desktop(&mut self) {
        let v = self.chosen_paths();
        let mut n = 0;
        for p in &v {
            let mut s = dtlaunch::for_path(p);
            s.at = Some(dtlaunch::free_spot(&dtlaunch::load(), self.ui.main().w, self.ui.main().h));
            match dtlaunch::add(s) {
                Ok(()) => n += 1,
                Err(e) => self.note = format!("Could not save: {e}"),
            }
        }
        if n > 0 {
            self.note = format!("{} on the desktop, as a shortcut.", count(n));
            self.ui.announce_settings();
        }
    }

    // ---- names ----

    pub fn start_edit(&mut self) {
        let [e] = &self.chosen()[..] else { return };
        if e.item.is_some() || self.spot().is_some() && !crate::store::is_mine(e) {
            return;
        }
        let n = if self.spot().is_some() { e.name.clone() } else { e.path.file_name().unwrap_or_default().to_string_lossy().into_owned() };
        let text: Vec<char> = n.chars().collect();
        // the end of a name mostly stays
        let stem = if e.dir { text.len() } else { text.iter().rposition(|c| *c == '.').filter(|i| *i > 0).unwrap_or(text.len()) };
        self.edit = Some(Edit { path: e.path.clone(), at: stem, text, fresh: Some(stem) });
        self.note = "Enter keeps the new name, Esc the old one.".into();
    }
    pub fn end_edit(&mut self, keep: bool) {
        let Some(e) = self.edit.take() else { return };
        self.note.clear();
        if !keep {
            return;
        }
        if dtui::drag::is_stored(&e.path) {
            return self.rename_store(&e.path, &e.text.iter().collect::<String>());
        }
        match dtops::rename(&e.path, &e.text.iter().collect::<String>()) {
            Ok(p) => {
                self.reload();
                self.choose_only(&p);
            }
            Err(why) => self.note = why,
        }
    }
    pub fn key_edit(&mut self, k: Key, ctrl: bool) {
        let Some(e) = &mut self.edit else { return };
        let fresh = e.fresh.take();
        match k {
            Key::Escape => return self.end_edit(false),
            Key::Enter => return self.end_edit(true),
            Key::Char(c) if !ctrl && e.text.len() < 255 => {
                if let Some(n) = fresh {
                    e.text.drain(..n);
                    e.at = 0;
                }
                e.text.insert(e.at, c);
                e.at += 1;
            }
            Key::Backspace => match fresh {
                Some(n) => {
                    e.text.drain(..n);
                    e.at = 0;
                }
                None if e.at > 0 => {
                    e.at -= 1;
                    e.text.remove(e.at);
                }
                None => {}
            },
            Key::Delete if e.at < e.text.len() => {
                e.text.remove(e.at);
            }
            Key::Left => e.at = e.at.saturating_sub(1),
            Key::Right => e.at = (e.at + 1).min(e.text.len()),
            Key::Home => e.at = 0,
            Key::End => e.at = e.text.len(),
            _ => e.fresh = fresh,
        }
    }
    fn make(&mut self, name: &str, f: impl Fn(&Path) -> std::io::Result<()>) {
        let Some(d) = self.dir().map(Path::to_path_buf) else { return };
        if self.find.is_some() {
            self.end_find();
        }
        let p = dtops::free_name(&d.join(name));
        match f(&p) {
            Ok(()) => {
                self.reload();
                self.choose_only(&p);
                self.start_edit();
            }
            Err(e) => self.note = format!("It could not be made: {}.", dtops::plain(&e)),
        }
    }
    pub fn new_folder(&mut self) {
        if self.spot().is_some() {
            return self.new_store_folder();
        }
        self.make("New folder", |p| std::fs::create_dir(p));
    }
    fn new_text(&mut self) {
        self.make("New text.txt", |p| std::fs::OpenOptions::new().write(true).create_new(true).open(p).map(|_| ()));
    }
}

// ---- the menu ----

#[derive(Clone, PartialEq)]
pub enum Do {
    Line,
    Open,
    /// the programs for it
    With,
    Run(String),
    Cut,
    Copy,
    Paste,
    Rename,
    Trash,
    Delete,
    Restore,
    Empty,
    Desktop,
    Background,
    Pack,
    Unpack,
    NewFolder,
    NewText,
    NewWindow,
    Terminal,
    Download,
    /// one of the places in storage
    To(usize),
    Share,
    TakeDown,
    Again,
    Find,
    All,
    By(Sort),
    Hidden,
}
pub struct Menu {
    pub win: Window,
    pub rows: Vec<(String, &'static str, Do)>,
    pub hot: Option<usize>,
    pub w: i32,
    pub h: i32,
    x: i32,
    y: i32,
}
pub const MROW: i32 = 24;

impl Files {
    fn rows_of_menu(&self) -> Vec<(String, &'static str, Do)> {
        let v = self.chosen();
        let mut r: Vec<(String, &'static str, Do)> = vec![];
        let mut put = |t: &str, key: &'static str, d: Do| r.push((t.to_string(), key, d));
        if self.at == Where::Trash {
            if !v.is_empty() {
                put("Restore", "", Do::Restore);
                put("Delete for good...", "Del", Do::Delete);
                put("", "", Do::Line);
            }
            put("Choose all", "Ctrl+A", Do::All);
            if !self.entries.is_empty() {
                put("Empty the Trash...", "", Do::Empty);
            }
            return r;
        }
        if let Some(s) = self.spot() {
            if !v.is_empty() {
                put("Open", "Enter", Do::Open);
                put("Download", "", Do::Download);
                put("Copy", "Ctrl+C", Do::Copy);
                if s.takes() && v.iter().all(|e| crate::store::is_mine(e)) {
                    put("Cut", "Ctrl+X", Do::Cut);
                    put("", "", Do::Line);
                    for t in (0..3).filter(|t| *t != s.tab()) {
                        put(&format!("Move to {}", crate::store::TABS_AT[t]), "", Do::To(t));
                    }
                    if v.len() == 1 {
                        if s.tab() == 0 {
                            put("Share with...", "", Do::Share);
                        }
                        put("Rename", "F2", Do::Rename);
                    }
                    put("Delete for good...", "Del", Do::Delete);
                } else if self.can_take_down(&v) {
                    put("", "", Do::Line);
                    put("Take down", "", Do::TakeDown);
                }
                return r;
            }
            // where things of several people are, the newest is always first
            let sorts = s.takes() && !matches!(s.tab(), 2 | 4);
            if self.adds() {
                put("New folder", "Ctrl+Shift+N", Do::NewFolder);
                put("Paste", "Ctrl+V", Do::Paste);
            }
            put("Choose all", "Ctrl+A", Do::All);
            put("Search...", "Ctrl+F", Do::Find);
            put("Look again", "F5", Do::Again);
            put("New window", "Ctrl+N", Do::NewWindow);
            if !sorts {
                return r;
            }
            put("", "", Do::Line);
            for (t, s) in [("By name", Sort::Name), ("By date", Sort::Date), ("By size", Sort::Size)] {
                put(&format!("{t}{}", if self.sort == s { "  (now)" } else { "" }), "", Do::By(s));
            }
            return r;
        }
        if !v.is_empty() {
            put("Open", "Enter", Do::Open);
            if v.len() == 1 && !v[0].dir && !self.programs().is_empty() {
                put("Open with", ">", Do::With);
            }
            put("", "", Do::Line);
            put("Cut", "Ctrl+X", Do::Cut);
            put("Copy", "Ctrl+C", Do::Copy);
            if v.len() == 1 {
                put("Rename", "F2", Do::Rename);
            }
            put("Move to Trash", "Del", Do::Trash);
            put("Delete for good...", "Shift+Del", Do::Delete);
            put("", "", Do::Line);
            if v.iter().all(|e| dtops::zip::is_zip(&e.path)) {
                put("Unpack here", "", Do::Unpack);
            } else {
                put("Pack into a zip", "", Do::Pack);
            }
            put("Shortcut on desktop", "", Do::Desktop);
            if self.picture().is_some() {
                put("Use as background", "", Do::Background);
            }
            return r;
        }
        put("New folder", "Ctrl+Shift+N", Do::NewFolder);
        put("New text file", "", Do::NewText);
        put("Open a terminal here", "", Do::Terminal);
        put("Paste", "Ctrl+V", Do::Paste);
        put("Choose all", "Ctrl+A", Do::All);
        put("", "", Do::Line);
        put("Search...", "Ctrl+F", Do::Find);
        put("New window", "Ctrl+N", Do::NewWindow);
        put("", "", Do::Line);
        for (t, s) in [("By name", Sort::Name), ("By date", Sort::Date), ("By size", Sort::Size)] {
            put(&format!("{t}{}", if self.sort == s { "  (now)" } else { "" }), "", Do::By(s));
        }
        put(if self.hidden { "Don't show hidden files" } else { "Show hidden files" }, "Ctrl+H", Do::Hidden);
        r
    }
    /// Programs that say they can open what is chosen: name and command.
    fn programs(&self) -> Vec<(String, String)> {
        let [e] = &self.chosen()[..] else { return vec![] };
        let Some(k) = apps::kind_of(&e.path) else { return vec![] };
        let all = apps::all();
        let p = e.path.display().to_string();
        let v = match apps::SORTS.iter().find(|s| s.kinds.contains(&k)) {
            Some(s) => apps::can_open(s, &all),
            None => vec![],
        };
        v.into_iter().filter_map(|(_, a)| Some((a.name.clone(), a.command(&[&p])?))).take(14).collect()
    }

    pub fn open_menu(&mut self, x: i32, y: i32) {
        self.close_menu();
        let rows = self.rows_of_menu();
        self.show_menu(rows, x, y);
    }
    fn show_menu(&mut self, rows: Vec<(String, &'static str, Do)>, x: i32, y: i32) {
        let ui = &self.ui;
        let long = |f: &dyn Fn(&(String, &'static str, Do)) -> usize| rows.iter().map(f).max().unwrap_or(0) as i32 * ui.cw as i32;
        let w = (long(&|r| r.0.chars().count()) + long(&|r| r.1.len()) + 44).clamp(140, 420);
        let h = rows.iter().map(|r| if r.2 == Do::Line { 8 } else { MROW }).sum::<i32>() + 8;
        let (x, y) = ui.free(ui.screen_at(x, y)).hold(x, y, w, h);
        let mask = EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::POINTER_MOTION;
        let Ok(win) = ui.window(x as i16, y as i16, w as u16, h as u16, pal::FACE, mask, true) else { return };
        let _ = ui.conn.map_window(win);
        // a click anywhere else comes here too, and closes it
        let _ = ui.conn.grab_pointer(true, win, EventMask::BUTTON_PRESS | EventMask::POINTER_MOTION, GrabMode::ASYNC, GrabMode::ASYNC, x11rb::NONE, x11rb::NONE, x11rb::CURRENT_TIME);
        ui.hold_keys(self.win, true);
        self.menu = Some(Menu { win, rows, hot: None, w, h, x, y });
        self.draw_menu();
    }
    pub fn close_menu(&mut self) {
        if let Some(m) = self.menu.take() {
            self.ui.hold_keys(self.win, false);
            let _ = self.ui.conn.ungrab_pointer(x11rb::CURRENT_TIME);
            let _ = self.ui.conn.destroy_window(m.win);
        }
    }
    fn menu_row(&self, x: i32, y: i32) -> Option<usize> {
        let m = self.menu.as_ref()?;
        let mut at = 4;
        for (i, r) in m.rows.iter().enumerate() {
            let h = if r.2 == Do::Line { 8 } else { MROW };
            if (0..m.w).contains(&x) && (at..at + h).contains(&y) {
                return (r.2 != Do::Line).then_some(i);
            }
            at += h;
        }
        None
    }
    pub fn point_menu(&mut self, x: i32, y: i32) {
        let r = self.menu_row(x, y);
        if let Some(m) = self.menu.as_mut().filter(|m| m.hot != r) {
            m.hot = r;
            self.draw_menu();
        }
    }
    pub fn click_menu(&mut self, x: i32, y: i32) {
        let Some(m) = &self.menu else { return };
        if x < 0 || y < 0 || x >= m.w || y >= m.h {
            return self.close_menu();
        }
        if let Some(i) = self.menu_row(x, y) {
            self.choose_row(i);
        }
    }
    pub fn key_menu(&mut self, k: Key) {
        let Some(m) = &mut self.menu else { return };
        let n = m.rows.len();
        let by = match k {
            Key::Escape => return self.close_menu(),
            Key::Enter => {
                if let Some(i) = m.hot {
                    self.choose_row(i);
                }
                return;
            }
            Key::Down => 1,
            Key::Up => n - 1,
            _ => return,
        };
        let from = m.hot.unwrap_or(if by == 1 { n - 1 } else { 0 });
        m.hot = (1..=n).map(|s| (from + by * s) % n).find(|i| m.rows[*i].2 != Do::Line);
        self.draw_menu();
    }
    fn choose_row(&mut self, i: usize) {
        let Some((d, x, y)) = self.menu.as_ref().and_then(|m| Some((m.rows.get(i)?.2.clone(), m.x, m.y))) else { return };
        self.close_menu();
        let now = x11rb::CURRENT_TIME;
        match d {
            Do::Line => {}
            Do::Open => self.activate(),
            Do::With => {
                let rows = self.programs().into_iter().map(|(n, c)| (n, "", Do::Run(c))).collect();
                self.show_menu(rows, x, y);
            }
            Do::Run(c) => {
                dtui::spawn(&c);
                self.note = "Opening it.".into();
            }
            Do::Terminal => if let Where::Folder(d) = &self.at {
                dtui::spawn(&format!("dtterm --in '{0}' || (cd '{0}' && {1})", d.to_string_lossy().replace('\'', "'\\''"), self.ui.theme.terminal()));
            },
            Do::Cut => self.copy(true, now),
            Do::Copy => self.copy(false, now),
            Do::Paste => self.paste(now),
            Do::Rename => self.start_edit(),
            Do::Trash => self.throw_away(false),
            Do::Delete => self.throw_away(true),
            Do::Restore => self.restore(),
            Do::Empty => {
                let v: Vec<_> = self.entries.iter().filter_map(|e| e.item.clone()).collect();
                self.dialog = Some(Dialog::Sure(format!("Delete all that is in the Trash ({}) for good? This can't be undone.", count(v.len())), Todo::Here(Work::Drop(v)), 1));
            }
            Do::Desktop => self.to_desktop(),
            Do::Background => self.to_background(),
            Do::Pack => self.pack(),
            Do::Unpack => self.unpack(self.chosen_paths()),
            Do::NewFolder => self.new_folder(),
            Do::NewText => self.new_text(),
            Do::NewWindow => self.new_window(),
            Do::Download => self.download(),
            Do::To(t) => self.move_to(t),
            Do::Share => self.ask_share(),
            Do::TakeDown => self.take_down(),
            Do::Again => self.look(),
            Do::Find => self.start_find(),
            Do::All => self.choose_all(),
            Do::By(s) => {
                self.sort = s;
                dtui::set_setting("filesort", match s { Sort::Name => "name", Sort::Date => "date", Sort::Size => "size" });
                if self.find.is_some() { list::sort(&mut self.entries, s) } else { self.reload() }
            }
            Do::Hidden => self.flip_hidden(),
        }
    }
}

// ---- questions ----

pub enum Dialog {
    /// whether to do so for all, and the button that the keys are on
    Clash(Clash, Sender<(Answer, bool)>, bool, usize),
    Sure(String, Todo, usize),
    /// who may see something on a server
    Share(Box<crate::store::Share>),
}
impl Dialog {
    pub fn text(&self) -> String {
        match self {
            Dialog::Clash(c, ..) if c.mixed => format!("There is \"{}\" here already, and one is a folder and the other a file. They can't take each other's place.", Ui::cut(&c.name, 40)),
            Dialog::Clash(c, ..) if c.merge => format!("There is a folder \"{}\" here already. Put what is in the other one into it?", Ui::cut(&c.name, 40)),
            Dialog::Clash(c, ..) => format!("There is \"{}\" here already.", Ui::cut(&c.name, 40)),
            Dialog::Sure(t, ..) => t.clone(),
            Dialog::Share(_) => String::new(),
        }
    }
    pub fn buttons(&self) -> Vec<&'static str> {
        match self {
            Dialog::Clash(c, ..) if c.mixed => vec!["Keep both", "Skip", "Stop"],
            Dialog::Clash(c, ..) => vec![if c.merge { "Into it" } else { "Replace" }, "Keep both", "Skip", "Stop"],
            Dialog::Sure(..) => vec!["Delete", "Cancel"],
            Dialog::Share(_) => vec![],
        }
    }
    pub fn hot(&self) -> usize {
        match self {
            Dialog::Clash(_, _, _, h) | Dialog::Sure(_, _, h) => *h,
            Dialog::Share(_) => 0,
        }
    }
}
impl Files {
    fn answer(&mut self, i: usize) {
        let Some(d) = self.dialog.take() else { return };
        let b = d.buttons().get(i).copied().unwrap_or("Stop");
        match d {
            Dialog::Clash(_, tx, all, _) => {
                let a = match b { "Replace" | "Into it" => Answer::Replace, "Keep both" => Answer::Both, "Skip" => Answer::Skip, _ => Answer::Stop };
                let _ = tx.send((a, all));
                if a == Answer::Stop {
                    self.queue.clear();
                }
            }
            Dialog::Sure(_, w, _) if b == "Delete" => self.start_any(w, "deleted"),
            Dialog::Sure(..) | Dialog::Share(_) => {}
        }
    }
    pub fn key_dialog(&mut self, k: Key) {
        if matches!(self.dialog, Some(Dialog::Share(_))) {
            return self.key_share(k);
        }
        let Some(d) = &mut self.dialog else { return };
        let n = d.buttons().len();
        let hot = d.hot();
        let to = match k {
            Key::Enter => return self.answer(hot),
            Key::Escape => return self.answer(n - 1),
            Key::Left | Key::Up => (hot + n - 1) % n,
            Key::Right | Key::Down | Key::Tab => (hot + 1) % n,
            Key::Char(' ' | 'a') => {
                if let Dialog::Clash(_, _, all, _) = d {
                    *all = !*all;
                }
                return;
            }
            _ => return,
        };
        match d {
            Dialog::Clash(_, _, _, h) | Dialog::Sure(_, _, h) => *h = to,
            Dialog::Share(_) => {}
        }
    }
    pub fn click_dialog(&mut self, x: i32, y: i32) {
        if matches!(self.dialog, Some(Dialog::Share(_))) {
            return self.click_share(x, y);
        }
        let (boxes, tick) = self.dialog_places();
        if let Some(i) = boxes.iter().position(|(bx, by, bw, bh)| (*bx..bx + bw).contains(&x) && (*by..by + bh).contains(&y)) {
            return self.answer(i);
        }
        if let (Some(Dialog::Clash(_, _, all, _)), Some((tx, ty))) = (&mut self.dialog, tick) {
            if (tx..tx + 260).contains(&x) && (ty..ty + 18).contains(&y) {
                *all = !*all;
            }
        }
    }
}
