//! Storage: what is kept on the server of a world, shown like a folder.
//!
//! Its things have names of their own, `dialtone:world|which|whose|f|id`,
//! so that they can be chosen, dragged and pasted like any file.

use crate::act::{count, Dialog};
use crate::*;
use dtnet::store::{below, last, parent, Fail, Kept, Shelf, Store};
pub use dtnet::store::Which;
use dtops::{Answer, Clash, Progress};
use std::sync::atomic::{AtomicBool, Ordering};

/// A place in someone's storage.
#[derive(Clone, PartialEq, Debug)]
pub struct Spot {
    pub addr: String,
    pub which: Which,
    /// whose, once we are in what one person shares
    pub by: String,
    pub dir: String,
}
impl Spot {
    pub fn root(addr: &str) -> Spot {
        Spot { addr: addr.into(), which: Which::Mine, by: String::new(), dir: String::new() }
    }
    fn path(&self, by: &str, sort: char, name: &str) -> PathBuf {
        format!("{SCHEME}{}|{:?}|{by}|{sort}|{name}", self.addr, self.which).into()
    }
}
pub const SCHEME: &str = "dialtone:";
pub fn is_stored(p: &Path) -> bool {
    p.to_str().is_some_and(|p| p.starts_with(SCHEME))
}
/// The world, which part, whose, and then an id or the name of a folder.
struct Name {
    addr: String,
    which: Which,
    by: String,
    dir: bool,
    name: String,
}
fn name_of(p: &Path) -> Option<Name> {
    let mut v = p.to_str()?.strip_prefix(SCHEME)?.splitn(5, '|');
    let (addr, which, by, sort, name) = (v.next()?, v.next()?, v.next()?, v.next()?, v.next()?);
    let which = match which { "Mine" => Which::Mine, "Given" => Which::Given, "Everyone" => Which::Everyone, _ => return None };
    Some(Name { addr: addr.into(), which, by: by.into(), dir: sort == "d", name: name.into() })
}

/// What there is at a place, folders that are only in names too.
fn entries(shelf: &Shelf, at: &Spot, by: Sort, find: &str) -> Vec<Entry> {
    let mut out: Vec<Entry> = vec![];
    let mut dirs: std::collections::BTreeMap<String, usize> = Default::default();
    let find = find.trim().to_lowercase();
    for k in shelf.of(at.which) {
        let (path, name, dir);
        if at.which != Which::Mine && at.by.is_empty() {
            (path, name, dir) = (at.path(&k.by, 'd', ""), k.by_name.clone(), true);
        } else {
            if at.which != Which::Mine && k.by != at.by || !below(&k.meta.name, &at.dir) {
                continue;
            }
            let rest = k.meta.name[at.dir.len()..].trim_start_matches('/');
            let first = if find.is_empty() { rest.split('/').next().unwrap_or(rest) } else if last(rest).to_lowercase().contains(&find) { rest } else { continue };
            dir = first.len() < rest.len() || k.meta.is_dir();
            let full = &k.meta.name[..k.meta.name.len() - rest.len() + first.len()];
            path = if dir { at.path(&k.by, 'd', full) } else { at.path(&k.by, 'f', &k.meta.id) };
            name = last(first).to_string();
        }
        let own = !dir || k.meta.is_dir() && path == at.path(&k.by, 'd', &k.meta.name);
        let when = if k.meta.time > 0 { (k.meta.time / 1000) as i64 } else { k.time as i64 };
        if dir {
            let id = path.to_string_lossy().into_owned();
            if let Some(i) = dirs.get(&id) {
                let e = &mut out[*i];
                e.when = e.when.max(when);
                if own {
                    e.kept = Some(Box::new(k.clone()));
                }
                continue;
            }
            dirs.insert(id, out.len());
        }
        out.push(Entry { path, name, dir, size: k.meta.size, when, item: None, kept: own.then(|| Box::new(k.clone())) });
    }
    list::sort(&mut out, by);
    out
}

/// Something to be done there, one after the other with other work.
#[derive(Clone)]
pub enum Deed {
    Put { files: Vec<PathBuf>, addr: String, dir: String },
    /// to a folder, or only to look at
    Get { things: Vec<PathBuf>, to: Option<PathBuf> },
    Drop { addr: String, things: Vec<PathBuf> },
    Share { addr: String, name: String, dir: bool, with: Vec<(String, String)>, everyone: bool },
    Rename { addr: String, moves: Vec<(String, String)> },
    Folder { addr: String, name: String },
    TakeDown { addr: String, things: Vec<(String, String)> },
}
type Asks<'a> = &'a dyn Fn(&Clash) -> (Answer, bool);

impl Deed {
    /// How many went, and what didn't and why.
    pub fn run(self, stop: &AtomicBool, tell: &dyn Fn(&Progress), ask: Asks) -> (usize, Vec<String>) {
        let mut wrong = vec![];
        let went = self.go(stop, tell, ask, &mut wrong).unwrap_or_else(|(n, e)| {
            if !matches!(e, Fail::Stopped) {
                wrong.insert(0, format!("done: {}", e.words()));
            }
            n
        });
        (went, wrong)
    }
    fn go(self, stop: &AtomicBool, tell: &dyn Fn(&Progress), ask: Asks, wrong: &mut Vec<String>) -> Result<usize, (usize, Fail)> {
        let none = |e: Fail| (0, e);
        let open = |a: &str| { tell(&Progress { name: "Calling the world...".into(), ..Progress::default() }); Store::open(a).map_err(|e| (0, Fail::Not(e))) };
        match self {
            Deed::Put { files, addr, dir } => put(&mut open(&addr)?, files, &dir, stop, tell, ask, wrong),
            Deed::Get { things, to } => {
                let Some(n) = things.first().and_then(|t| name_of(t)) else { return Ok(0) };
                get(&mut open(&n.addr)?, things, to, stop, tell, wrong)
            }
            Deed::Drop { addr, things } => {
                let mut st = open(&addr)?;
                let shelf = st.shelf().map_err(none)?;
                let ids: Vec<String> = things.iter().filter_map(|t| name_of(t)).filter(|n| n.which == Which::Mine).flat_map(|n| shelf.mine.iter().filter(move |k| if n.dir { k.meta.name == n.name || below(&k.meta.name, &n.name) } else { k.meta.id == n.name }).map(|k| k.meta.id.clone())).collect();
                st.remove(ids).map_err(none)?;
                Ok(things.len())
            }
            Deed::Share { addr, name, dir, with, everyone } => open(&addr)?.share(&name, dir, &with, everyone).map(|_| 1).map_err(none),
            Deed::Rename { addr, moves } => {
                let mut st = open(&addr)?;
                let mut n = 0;
                for (from, to) in moves {
                    match st.rename(&from, &to) {
                        Ok(()) => n += 1,
                        Err(Fail::Not(why)) => wrong.push(format!("{}: {why}", last(&from))),
                        Err(e) => return Err((n, e)),
                    }
                }
                Ok(n)
            }
            Deed::Folder { addr, name } => open(&addr)?.folder(&name).map(|_| 1).map_err(none),
            Deed::TakeDown { addr, things } => {
                let mut st = open(&addr)?;
                let mut n = 0;
                for (by, id) in things {
                    st.take_down(&by, &id).map_err(|e| (n, e))?;
                    n += 1;
                }
                Ok(n)
            }
        }
    }
}

/// A name with a number that isn't taken.
fn free(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let (dir, l) = (parent(name), last(name));
    let cut = l.rfind('.').filter(|i| *i > 0).unwrap_or(l.len());
    let dir = if dir.is_empty() { String::new() } else { format!("{dir}/") };
    (1..).map(|i| if i == 1 { name.to_string() } else { format!("{dir}{} ({i}){}", &l[..cut], &l[cut..]) }).find(|n| !taken(n)).unwrap()
}

fn put(st: &mut Store, files: Vec<PathBuf>, dir: &str, stop: &AtomicBool, tell: &dyn Fn(&Progress), ask: Asks, wrong: &mut Vec<String>) -> Result<usize, (usize, Fail)> {
    let mut mine = st.shelf().map_err(|e| (0, e))?.mine;
    let there = |mine: &[Kept], n: &str| mine.iter().any(|k| k.meta.name == n && k.whole() || below(&k.meta.name, n));
    let is_dir = |mine: &[Kept], n: &str| mine.iter().any(|k| k.meta.name == n && k.meta.is_dir() || below(&k.meta.name, n));
    let mut all: Option<Answer> = None;
    let mut settle = |c: Clash| {
        if let Some(a) = all.filter(|a| !(c.mixed && *a == Answer::Replace)) {
            return a;
        }
        let (a, same) = ask(&c);
        if same {
            all = Some(a);
        }
        a
    };
    // what goes, and as what
    let mut jobs: Vec<(PathBuf, String, u64)> = vec![];
    let mut dirs: Vec<String> = vec![];
    let mut went = 0;
    for f in &files {
        let Some(n) = f.file_name().and_then(|n| n.to_str()) else {
            wrong.push(format!("{}: its name can't be read", f.display()));
            continue;
        };
        let mut to = if dir.is_empty() { n.to_string() } else { format!("{dir}/{n}") };
        if f.is_dir() {
            if there(&mine, &to) {
                match settle(Clash { name: n.into(), merge: is_dir(&mine, &to), mixed: !is_dir(&mine, &to) }) {
                    Answer::Replace => {}
                    Answer::Both => to = free(&to, |x| there(&mine, x)),
                    Answer::Skip => continue,
                    Answer::Stop => return Err((0, Fail::Stopped)),
                }
            }
            let mut left = vec![(f.clone(), to)];
            while let Some((d, to)) = left.pop() {
                if stop.load(Ordering::Relaxed) {
                    return Err((0, Fail::Stopped));
                }
                let Ok(rd) = std::fs::read_dir(&d) else {
                    wrong.push(format!("{}: it can't be read", d.display()));
                    continue;
                };
                for e in rd.flatten() {
                    let name = format!("{to}/{}", e.file_name().to_string_lossy());
                    if e.file_name().to_string_lossy().starts_with('.') {
                        wrong.push(format!("{}: hidden files stay here", e.file_name().to_string_lossy()));
                        continue;
                    }
                    match e.file_type() {
                        // links could lead anywhere, also back
                        Ok(t) if t.is_dir() => left.push((e.path(), name)),
                        Ok(t) if t.is_file() => jobs.push((e.path(), name, e.metadata().map_or(0, |m| m.len()))),
                        _ => wrong.push(format!("{}: only files and folders can go", e.file_name().to_string_lossy())),
                    }
                }
                dirs.push(to);
            }
        } else if f.is_file() {
            jobs.push((f.clone(), to, f.metadata().map_or(0, |m| m.len())));
        } else {
            wrong.push(format!("{n}: only files and folders can go"));
        }
    }
    dirs.sort_by_key(|d| d.len());
    for d in dirs {
        match st.make_folder(&mut mine, &d) {
            Ok(()) => {}
            Err(Fail::Not(why)) => wrong.push(format!("{}: {why}", last(&d))),
            Err(e) => return Err((0, e)),
        }
    }
    let total = jobs.iter().map(|j| j.2).sum();
    let mut before = 0;
    for (f, name, size) in jobs {
        let mut name = name;
        let mut instead = None;
        if there(&mine, &name) {
            let mixed = is_dir(&mine, &name);
            match settle(Clash { name: last(&name).into(), merge: false, mixed }) {
                Answer::Replace => instead = mine.iter().find(|k| k.meta.name == name).cloned(),
                Answer::Both => name = free(&name, |x| there(&mine, x)),
                Answer::Skip => {
                    before += size;
                    continue;
                }
                Answer::Stop => return Err((went, Fail::Stopped)),
            }
        }
        let what = last(&name).to_string();
        let mut step = |at: u64| {
            tell(&Progress { done: before + at, total, name: what.clone() });
            !stop.load(Ordering::Relaxed)
        };
        if !step(0) {
            return Err((went, Fail::Stopped));
        }
        match st.put(&mine, &f, &name, instead.as_ref(), &mut step) {
            Ok(()) => went += 1,
            // it goes for one: the others may still fit
            Err(Fail::Not(why)) => wrong.push(format!("{what}: {why}")),
            Err(e) => return Err((went, e)),
        }
        before += size;
    }
    // what was in folders counts as they do
    Ok(if wrong.is_empty() { files.len() } else { went })
}

fn cache() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).unwrap_or_else(|| dtui::home().join(".cache")).join("dialtone/storage")
}
/// Copies that were only looked at don't stay for long.
pub fn tidy() {
    for d in std::fs::read_dir(cache()).into_iter().flatten().flatten() {
        let old = d.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t.as_secs() > 86_400);
        if old && dtnet::store::is_id(&d.file_name().to_string_lossy()) {
            for f in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
                let _ = std::fs::remove_file(f.path());
            }
            let _ = std::fs::remove_dir(d.path());
        }
    }
}

fn get(st: &mut Store, things: Vec<PathBuf>, to: Option<PathBuf>, stop: &AtomicBool, tell: &dyn Fn(&Progress), wrong: &mut Vec<String>) -> Result<usize, (usize, Fail)> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let shelf = st.shelf().map_err(|e| (0, e))?;
    let mut jobs: Vec<(Kept, PathBuf)> = vec![];
    for t in &things {
        let Some(n) = name_of(t) else { continue };
        let ours = |k: &&Kept| n.which == Which::Mine || k.by == n.by;
        let v: Vec<&Kept> = shelf.of(n.which).iter().filter(ours).filter(|k| if n.dir { k.meta.name == n.name || below(&k.meta.name, &n.name) } else { k.meta.id == n.name }).collect();
        let Some(one) = v.first() else {
            wrong.push(format!("{}: it is gone, or no longer shared with you", if n.dir { last(&n.name) } else { "one" }));
            continue;
        };
        let Some(to) = &to else {
            jobs.push(((*one).clone(), cache().join(&one.meta.id).join(last(&one.meta.name))));
            continue;
        };
        if !n.dir {
            jobs.push(((*one).clone(), to.join(last(&one.meta.name))));
            continue;
        }
        let top = if n.name.is_empty() { dtnet::safe_name(one.by_name.split('#').next().unwrap_or("")) } else { last(&n.name).to_string() };
        let top = dtops::free_name(&to.join(top));
        if let Err(e) = std::fs::create_dir(&top) {
            return Err((0, Fail::Not(dtops::plain(&e))));
        }
        for k in v {
            let rest = k.meta.name[n.name.len()..].trim_start_matches('/');
            jobs.push((k.clone(), if rest.is_empty() { top.clone() } else { top.join(rest) }));
        }
    }
    let total = jobs.iter().map(|j| j.0.meta.size).sum();
    let (mut before, mut went) = (0, 0);
    for (k, p) in jobs {
        if k.meta.is_dir() {
            let _ = std::fs::create_dir_all(&p);
            continue;
        }
        let what = last(&k.meta.name).to_string();
        if !k.whole() {
            wrong.push(format!("{what}: not all of it is there yet"));
            continue;
        }
        let look = to.is_none();
        let dir = p.parent().unwrap_or(Path::new("/"));
        if look && p.metadata().is_ok_and(|m| m.len() == k.meta.size) {
            dtui::spawn(&dtlaunch::opener(&p));
            went += 1;
            continue;
        }
        let made = if look { std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir) } else { std::fs::create_dir_all(dir) };
        let part = dir.join(format!(".dialtone-{}.part", &k.meta.id[..12]));
        let mut f = match made.and_then(|_| std::fs::File::create(&part)) {
            Ok(f) => f,
            Err(e) => return Err((went, Fail::Not(dtops::plain(&e)))),
        };
        let mut step = |at: u64| {
            tell(&Progress { done: before + at, total, name: what.clone() });
            !stop.load(Ordering::Relaxed)
        };
        let r = st.get(&k, &mut f, &mut step);
        if r.is_ok() && k.meta.time > 0 {
            let _ = f.set_modified(std::time::UNIX_EPOCH + Duration::from_millis(k.meta.time.min(1 << 45)));
        }
        drop(f);
        if let Err(e) = r {
            let _ = std::fs::remove_file(&part);
            match e {
                Fail::Not(why) => wrong.push(format!("{what}: {why}")),
                e => return Err((went, e)),
            }
        } else {
            let p = if look { p } else { dtops::free_name(&p) };
            if let Err(e) = std::fs::rename(&part, &p) {
                let _ = std::fs::remove_file(&part);
                return Err((went, Fail::Not(dtops::plain(&e))));
            }
            if look {
                // it is a copy: writing to it would change nothing there
                let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o400));
                dtui::spawn(&dtlaunch::opener(&p));
            }
            went += 1;
        }
        before += k.meta.size;
    }
    Ok(if wrong.is_empty() { things.len() } else { went })
}

/// Who may see something: the question, while it is being answered.
pub struct Share {
    pub addr: String,
    pub name: String,
    pub dir: bool,
    pub everyone: bool,
    pub world: String,
    /// key, name, and whether they may
    pub people: Vec<(String, String, bool)>,
    pub typed: String,
    pub note: String,
    /// 0 everyone, then people, then the field, Save and Cancel
    pub hot: usize,
    pub top: usize,
}
/// How many people are seen at once.
pub const SEEN: usize = 6;

impl Files {
    pub fn spot(&self) -> Option<&Spot> {
        match &self.at { Where::Stored(s) => Some(s), _ => None }
    }
    pub fn shelf(&self) -> Option<&Shelf> {
        self.shelves.get(&self.spot()?.addr)
    }
    /// What it is called: `Meadow > Trip`.
    pub fn shown_store(&self, s: &Spot) -> String {
        let world = self.stores.iter().find(|w| w.0 == s.addr).map_or(dtnet::short_addr(&s.addr), |w| w.1.clone());
        let mut t = format!("Storage in {world}");
        if !s.by.is_empty() {
            let who = self.shelves.get(&s.addr).and_then(|h| h.of(s.which).iter().find(|k| k.by == s.by)).map_or(dtnet::true_name("", &s.by), |k| k.by_name.clone());
            t += &format!(" > {who}");
        }
        if !s.dir.is_empty() {
            t += &format!(" > {}", s.dir.replace('/', " > "));
        }
        t
    }
    pub fn go_store(&mut self, s: Spot) {
        let new = self.spot().is_none_or(|o| o.addr != s.addr);
        dtui::set_setting("storeworld", &s.addr);
        (self.find, self.edit) = (None, None);
        (self.cur, self.anchor, self.top) = (0, 0, 0);
        self.marked.clear();
        self.note.clear();
        self.ui.set_title(self.win, &format!("{} - Files", self.shown_store(&s)));
        self.at = Where::Stored(s);
        self.reload();
        if new || self.shelf().is_none() {
            self.look();
        }
    }
    pub fn store_entries(&self) -> Vec<Entry> {
        let Some((s, h)) = self.spot().zip(self.shelf()) else { return vec![] };
        entries(h, s, self.sort, self.find.as_ref().map_or("", |f| &f.text))
    }
    /// Ask the world what there is.
    pub fn look(&mut self) {
        let Some(addr) = self.spot().map(|s| s.addr.clone()) else { return };
        self.asked = Instant::now();
        if self.looking {
            return;
        }
        self.looking = true;
        let tx = self.told.clone();
        std::thread::spawn(move || {
            let r = Store::open(&addr).and_then(|mut s| s.shelf().map_err(Fail::words));
            let _ = tx.send(Told::Shelf(addr, r));
        });
    }
    pub fn hear_shelf(&mut self, addr: String, r: Result<Shelf, String>) {
        self.looking = false;
        let ours = self.spot().is_some_and(|s| s.addr == addr);
        match r {
            Ok(s) => {
                self.trouble = None;
                self.shelves.insert(addr, s);
                if ours && self.edit.is_none() && self.out.is_none() {
                    self.reload();
                    if let Some(i) = self.new_one.take().and_then(|n| self.entries.iter().position(|e| e.dir && e.name == n)) {
                        self.pick(i, false, false);
                        self.start_edit();
                    }
                }
            }
            Err(e) if ours => self.trouble = Some(e.chars().take(1).flat_map(char::to_uppercase).chain(e.chars().skip(1)).collect()),
            Err(_) => {}
        }
        if !ours {
            self.look();
        }
    }
    /// Once in a while others change what they share.
    pub fn tick_store(&mut self) {
        if self.spot().is_some() && self.asked.elapsed() > Duration::from_secs(20) && self.job.is_none() {
            self.look();
        }
    }
    pub fn up_store(&mut self, s: Spot) {
        let was = if s.dir.is_empty() { s.by.clone() } else { s.dir.clone() };
        let up = if !s.dir.is_empty() { Spot { dir: parent(&s.dir).into(), ..s } } else if !s.by.is_empty() { Spot { by: String::new(), ..s } } else { return self.open_dir(dtui::home()) };
        self.go_store(up);
        if let Some(i) = self.entries.iter().position(|e| name_of(&e.path).is_some_and(|n| n.dir && (n.name == was || n.name.is_empty() && n.by == was))) {
            self.pick(i, false, false);
        }
    }
    /// The place that a folder there is.
    pub fn spot_in(&self, e: &Entry) -> Option<Spot> {
        let n = name_of(&e.path).filter(|n| n.dir)?;
        Some(Spot { by: if n.which == Which::Mine { String::new() } else { n.by }, addr: n.addr, which: n.which, dir: n.name })
    }
    pub fn activate_store(&mut self) {
        let v: Vec<Entry> = self.chosen().into_iter().cloned().collect();
        match &v[..] {
            [e] if e.dir => {
                if let Some(s) = self.spot_in(e) {
                    self.go_store(s);
                }
            }
            [] => {}
            v if v.iter().any(|e| e.dir) || v.len() > 12 => self.note = "Open those one at a time.".into(),
            v => self.start_store(Deed::Get { things: v.iter().map(|e| e.path.clone()).collect(), to: None }, "opened. It is a copy: download it to change it"),
        }
    }
    pub fn download(&mut self) {
        let things = self.chosen_paths();
        let to = Some(dtui::home().join("Downloads")).filter(|d| d.is_dir()).unwrap_or_else(dtui::home);
        if !things.is_empty() {
            self.start_store(Deed::Get { things, to: Some(to.clone()) }, if to == dtui::home() { "in your home folder" } else { "in Downloads" });
        }
    }
    /// Things came, from here or there, to go here or there.
    pub fn receive(&mut self, v: Vec<PathBuf>, to: Where, moving: bool) {
        let stored = v.iter().filter(|p| is_stored(p)).count();
        if stored > 0 && stored < v.len() {
            return;
        }
        match to {
            Where::Folder(d) if stored == 0 => self.bring(v, d, moving),
            Where::Folder(d) => self.start_store(Deed::Get { things: v, to: Some(d) }, "downloaded"),
            Where::Trash if stored == 0 => self.start(Work::Trash(v), "in the Trash"),
            Where::Trash => self.note = "What is in storage has no Trash. Delete removes it for good.".into(),
            Where::Stored(s) if s.which != Which::Mine => self.note = "Only what is yours can go there. Put it in My files, then share it.".into(),
            Where::Stored(s) if stored == 0 => self.start_store(Deed::Put { files: v, addr: s.addr, dir: s.dir }, "stored"),
            Where::Stored(s) => {
                let names: Vec<Name> = v.iter().filter_map(|p| name_of(p)).collect();
                if names.iter().any(|n| n.addr != s.addr || n.which != Which::Mine) {
                    self.note = "Download it first, then store it here.".into();
                    return;
                }
                let full = |n: &Name| if n.dir { Some(n.name.clone()) } else { self.shelves.get(&s.addr)?.mine.iter().find(|k| k.meta.id == n.name).map(|k| k.meta.name.clone()) };
                let moves: Vec<(String, String)> = names.iter().filter_map(full).filter(|n| parent(n) != s.dir).map(|n| { let to = if s.dir.is_empty() { last(&n).to_string() } else { format!("{}/{}", s.dir, last(&n)) }; (n, to) }).collect();
                if !moves.is_empty() {
                    self.start_store(Deed::Rename { addr: s.addr, moves }, "moved");
                }
            }
        }
    }
    pub fn rename_store(&mut self, p: &Path, to: &str) {
        let Some((n, k)) = name_of(p).and_then(|n| { let k = if n.dir { n.name.clone() } else { self.shelf()?.mine.iter().find(|k| k.meta.id == n.name)?.meta.name.clone() }; Some((n, k)) }) else { return };
        let to = to.trim();
        if to.is_empty() || to == last(&k) {
            return;
        }
        if to.contains('/') || to.starts_with('.') {
            self.note = "A name can't have / in it, or begin with a dot.".into();
            return;
        }
        let new = if parent(&k).is_empty() { to.to_string() } else { format!("{}/{to}", parent(&k)) };
        self.start_store(Deed::Rename { addr: n.addr, moves: vec![(k, new)] }, "renamed");
    }
    pub fn new_store_folder(&mut self) {
        let Some(s) = self.spot().filter(|s| s.which == Which::Mine).cloned() else { return };
        let n = if s.dir.is_empty() { "New folder".to_string() } else { format!("{}/New folder", s.dir) };
        let name = free(&n, |x| self.shelf().is_some_and(|h| h.mine.iter().any(|k| k.meta.name == x || below(&k.meta.name, x))));
        self.new_one = Some(last(&name).into());
        self.start_store(Deed::Folder { addr: s.addr, name }, "made");
    }
    pub fn take_down(&mut self) {
        let Some(addr) = self.spot().map(|s| s.addr.clone()) else { return };
        let things = self.chosen().iter().filter_map(|e| e.kept.as_ref()).map(|k| (k.by.clone(), k.meta.id.clone())).collect();
        self.start_store(Deed::TakeDown { addr, things }, "taken down. Whoever put it there still has it");
    }
    pub fn staff(&self) -> bool {
        self.shelf().is_some_and(|s| s.room.staff)
    }

    // ---- who may see it ----

    pub fn ask_share(&mut self) {
        let [e] = &self.chosen()[..] else { return };
        let Some(n) = name_of(&e.path).filter(|n| n.which == Which::Mine) else { return };
        let k = e.kept.as_deref();
        if k.is_some_and(|k| !k.whole()) {
            self.note = "Not all of it is there yet.".into();
            return;
        }
        let name = if n.dir { n.name.clone() } else { k.map(|k| k.meta.name.clone()).unwrap_or_default() };
        let mut people: Vec<(String, String, bool)> = k.map(|k| k.with.iter().map(|w| (w.0.clone(), w.1.clone(), true)).collect()).unwrap_or_default();
        for f in dtnet::friends() {
            if !people.iter().any(|p| p.0 == f.key) {
                people.push((f.key, f.name, false));
            }
        }
        self.dialog = Some(Dialog::Share(Box::new(Share { world: self.shelf().map(|s| s.room.world.clone()).unwrap_or_default(), addr: n.addr, name, dir: n.dir, everyone: k.is_some_and(|k| k.everyone), people, typed: String::new(), note: String::new(), hot: 0, top: 0 })));
    }
    fn share_row(&mut self, i: usize) {
        let Some(Dialog::Share(s)) = &mut self.dialog else { return };
        let n = s.people.len();
        s.hot = i;
        match i {
            0 => s.everyone = !s.everyone,
            i if i <= n => s.people[i - 1].2 = !s.people[i - 1].2,
            i if i == n + 1 => {}
            i if i == n + 2 => {
                let d = Deed::Share { addr: s.addr.clone(), name: s.name.clone(), dir: s.dir, everyone: s.everyone, with: s.people.iter().filter(|p| p.2).map(|p| (p.0.clone(), p.1.clone())).collect() };
                let done = if s.everyone { "for everyone here now" } else if s.people.iter().any(|p| p.2) { "shared" } else { "only for you now" };
                self.dialog = None;
                self.start_store(d, done);
            }
            _ => self.dialog = None,
        }
    }
    fn add_person(&mut self) {
        let Some(Dialog::Share(s)) = &mut self.dialog else { return };
        let who = s.typed.trim().to_string();
        if who.is_empty() {
            return;
        }
        s.note = "Looking for them...".into();
        let (addr, tx) = (s.addr.clone(), self.told.clone());
        std::thread::spawn(move || {
            let r = Store::open(&addr).and_then(|mut s| s.who(&who).map_err(Fail::words));
            let _ = tx.send(Told::Person(r));
        });
    }
    pub fn hear_person(&mut self, r: Result<(String, String), String>) {
        let me = dtnet::identity().map(|i| i.public_hex()).unwrap_or_default();
        let Some(Dialog::Share(s)) = &mut self.dialog else { return };
        match r {
            Err(e) => s.note = e,
            Ok((k, _)) if k == me => s.note = "That is you.".into(),
            Ok((k, n)) => {
                s.note = format!("{n} is on the list.");
                s.typed.clear();
                match s.people.iter_mut().find(|p| p.0 == k) {
                    Some(p) => p.2 = true,
                    None => s.people.insert(0, (k, n, true)),
                }
                s.top = 0;
                s.hot = s.people.len() + 2;
            }
        }
    }
    pub fn key_share(&mut self, k: Key) {
        let Some(Dialog::Share(s)) = &mut self.dialog else { return };
        let n = s.people.len();
        let all = n + 4;
        let field = s.hot == n + 1;
        match k {
            Key::Escape => return self.dialog = None,
            Key::Enter if field => return self.add_person(),
            Key::Enter => { let to = if s.hot > n + 1 { s.hot } else { n + 2 }; return self.share_row(to) }
            Key::Down | Key::Tab => s.hot = (s.hot + 1) % all,
            Key::Up => s.hot = (s.hot + all - 1) % all,
            Key::Left | Key::Right if s.hot > n + 1 => s.hot = 2 * n + 5 - s.hot,
            Key::Backspace => {
                s.typed.pop();
            }
            Key::Char(' ') if !field => { let i = s.hot; return self.share_row(i) }
            Key::Char(c) if s.typed.chars().count() < 40 => {
                s.hot = n + 1;
                s.typed.push(c);
            }
            _ => {}
        }
        if (1..=n).contains(&s.hot) {
            s.top = s.top.clamp(s.hot.saturating_sub(SEEN), s.hot - 1);
        }
    }
    /// The box, and in it: rows with what they are for, the field, buttons.
    pub fn share_places(&self) -> ((i32, i32, i32, i32), Vec<(usize, i32, i32, i32, i32)>) {
        let Some(Dialog::Share(s)) = &self.dialog else { return ((0, 0, 0, 0), vec![]) };
        let rh = self.row_h();
        let w = (self.w - 40).min(460);
        let seen = s.people.len().min(SEEN) as i32;
        let h = 3 * rh + 18 + seen * rh + (rh + 12) + rh + 44;
        let (x, y) = ((self.w - w) / 2, ((self.h - h) / 2).max(4));
        let (n, mut at) = (s.people.len(), y + 14 + rh + 6);
        let mut v = vec![(0, x + 16, at, w - 32, rh)];
        at += rh;
        for i in 0..seen {
            v.push((s.top + i as usize + 1, x + 16, at, w - 32, rh));
            at += rh;
        }
        at += 6;
        v.push((n + 1, x + 16, at, w - 32 - 70, rh));
        v.push((usize::MAX, x + w - 80, at, 64, rh));
        at = y + h - 38;
        v.push((n + 2, x + w - 232, at, 104, 28));
        v.push((n + 3, x + w - 120, at, 104, 28));
        ((x, y, w, h), v)
    }
    pub fn click_share(&mut self, x: i32, y: i32) {
        let hit = self.share_places().1.into_iter().find(|(_, bx, by, bw, bh)| (*bx..bx + bw).contains(&x) && (*by..by + bh).contains(&y)).map(|r| r.0);
        match hit {
            Some(usize::MAX) => self.add_person(),
            Some(i) => self.share_row(i),
            None => {}
        }
    }
    pub fn draw_share(&self) {
        let Some(Dialog::Share(s)) = &self.dialog else { return };
        let (ui, b, ch) = (&self.ui, self.buf, self.ui.ch as i32);
        let ((x, y, w, h), rows) = self.share_places();
        let cols = |px: i32| (px / ui.cw as i32).max(0) as usize;
        ui.fill(b, pal::DARK, x + 4, y + 4, w, h);
        ui.bevel(b, x, y, w, h, true, pal::FACE);
        ui.text(b, x + 16, y + 14, pal::BLACK, pal::FACE, &Ui::cut(&format!("Who can see and download \"{}\"?", last(&s.name)), cols(w - 32)));
        let n = s.people.len();
        for (i, rx, ry, rw, rh) in rows {
            let on = s.hot == i;
            match i {
                usize::MAX => ui.button(b, rx, ry, rw, rh, "Add", false),
                i if i <= n => {
                    let (t, tick) = if i == 0 { (format!("Everyone who comes to {}", s.world), s.everyone) } else { (s.people[i - 1].1.clone(), s.people[i - 1].2) };
                    let (fg, bg) = if on { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::FACE) };
                    ui.fill(b, bg, rx, ry, rw, rh);
                    ui.bevel(b, rx + 4, ry + (rh - 14) / 2, 14, 14, false, pal::FIELD);
                    if tick {
                        ui.fill(b, pal::BLACK, rx + 8, ry + (rh - 14) / 2 + 4, 6, 6);
                    }
                    ui.text(b, rx + 26, ry + (rh - ch) / 2, fg, bg, &Ui::cut(&t, cols(rw - 34)));
                }
                i if i == n + 1 => {
                    ui.bevel(b, rx, ry, rw, rh, false, pal::FIELD);
                    let (t, ink) = if s.typed.is_empty() && !on { ("Someone else, by name...".to_string(), pal::SHADE) } else { (format!("{}{}", s.typed, if on { "_" } else { "" }), pal::BLACK) };
                    let room = cols(rw - 12);
                    let t: String = t.chars().skip(t.chars().count().saturating_sub(room)).collect();
                    ui.text(b, rx + 6, ry + (rh - ch) / 2, ink, pal::FIELD, &t);
                }
                _ => {
                    ui.button(b, rx, ry, rw, rh, if i == n + 2 { "Save" } else { "Cancel" }, false);
                    if on {
                        ui.fill(b, pal::ACCENT, rx + 4, ry + rh - 5, rw - 8, 2);
                    }
                }
            }
        }
        if n > SEEN {
            let t = format!("{}-{} of {n}", s.top + 1, s.top + SEEN);
            ui.text(b, x + w - 16 - ui.text_w(&t), y + 14 + ch + 14, pal::SHADE, pal::FACE, &t);
        }
        let k = s.people.iter().filter(|p| p.2).count();
        let t = if !s.note.is_empty() { s.note.clone() } else if s.everyone { "The world's owner can read it then as well.".into() } else if k == 0 { "Only you, as it is now.".into() } else { format!("You and {} can open it, nobody else.", if k == 1 { "one person".into() } else { format!("{k} people") }) };
        ui.text(b, x + 16, y + h - 44 - self.row_h(), pal::SHADE, pal::FACE, &Ui::cut(&t, cols(w - 32)));
    }

    /// What there is to say about what is chosen.
    pub fn store_note(&self, e: &Entry) -> Option<String> {
        let s = self.spot()?;
        if s.which != Which::Mine {
            return Some(if e.dir && s.by.is_empty() { format!("What {} shares", e.name) } else { format!("From {}", e.kept.as_ref()?.by_name) });
        }
        let Some(k) = &e.kept else { return Some("Only you can open it.".into()) };
        Some(if !k.whole() {
            format!("{} in 100 came. Put the same file here again, and the rest goes.", k.got)
        } else if k.everyone {
            "Everyone who comes to this world can download it.".into()
        } else if k.with.is_empty() {
            "Only you can open it.".into()
        } else {
            format!("Shared with {}.", k.with.iter().map(|w| w.1.clone()).collect::<Vec<_>>().join(", "))
        })
    }
    pub fn store_empty(&self) -> &str {
        let Some(s) = self.spot() else { return "" };
        if let (None, Some(t)) = (self.shelf(), &self.trouble) {
            return t;
        }
        let Some(h) = self.shelf() else { return "Calling the world..." };
        match s.which {
            _ if self.find.as_ref().is_some_and(|f| !f.text.is_empty()) => "Nothing has that in its name.",
            Which::Mine if !h.room.may => "The owner of this world hasn't given you storage.",
            Which::Mine if s.dir.is_empty() => "Nothing yet. Drag files here to keep them on the server.",
            Which::Given if s.by.is_empty() => "Nobody shares anything with you here yet.",
            Which::Everyone if s.by.is_empty() => "Nobody shows anything to everyone here yet.",
            _ => "This folder is empty.",
        }
    }
    pub fn room_text(&self) -> String {
        let Some(r) = self.shelf().map(|s| &s.room) else { return String::new() };
        match (r.may, r.each) { (false, _) if r.used == 0 => String::new(), (_, 0) => list::human(r.used), (_, n) => format!("{} of {}", list::human(r.used), list::human(n)) }
    }
    pub fn sure_drop(&mut self, what: String) {
        let Some(addr) = self.spot().filter(|s| s.which == Which::Mine).map(|s| s.addr.clone()) else {
            self.note = "Only whose it is can delete it.".into();
            return;
        };
        let things = self.chosen_paths();
        if !things.is_empty() {
            self.dialog = Some(Dialog::Sure(format!("Delete {what} from the server for good? Nobody it is shared with can have it then either."), act::Todo::There(Deed::Drop { addr, things }), 1));
        }
    }
    pub fn note_copied(&mut self, n: usize) {
        self.note = format!("{} copied. Paste it in a folder to download it.", count(n));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dtnet::store::Meta;
    #[test]
    fn folders_from_names() {
        let k = |n: &str, dir: bool| Kept { meta: Meta::new(n, (!dir).then_some(5), 1000), by: "me".into(), by_name: "Me#1".into(), time: 1, got: 100, with: vec![], everyone: false };
        let shelf = Shelf { mine: vec![k("b.txt", false), k("Trip/a.jpg", false), k("Trip", true), k("Trip/More/c.jpg", false)], ..Default::default() };
        let names = |dir: &str, find: &str| entries(&shelf, &Spot { dir: dir.into(), ..Spot::root("h:1") }, Sort::Name, find).iter().map(|e| format!("{}{}", e.name, if e.dir { "/" } else { "" })).collect::<Vec<_>>().join(" ");
        assert_eq!(names("", ""), "Trip/ b.txt");
        assert_eq!(names("Trip", ""), "More/ a.jpg");
        assert_eq!(names("", "JPG"), "a.jpg c.jpg");
        let e = entries(&shelf, &Spot::root("h:1"), Sort::Name, "");
        assert!(e[0].kept.is_some() && name_of(&e[0].path).is_some_and(|n| n.dir && n.name == "Trip" && n.addr == "h:1"));
        assert_eq!(list::from_uris(&list::to_uris(&[e[0].path.clone(), "/x y".into()])), vec![e[0].path.clone(), "/x y".into()]);
        assert_eq!(free("a/x.txt", |n| n != "a/x (3).txt"), "a/x (3).txt");
    }
}
