//! Storage: what is kept on the server of a world, shown like a folder.
//!
//! Its things have names of their own, `dialtone:world|which|whose|f|id`,
//! so that they can be chosen, dragged and pasted like any file.

use crate::act::{count, Dialog};
use crate::*;
use dtnet::store::{below, last, parent, place, shelf_dir, Fail, Kept, Place, Shelf, Store, FRIENDS, PUBLIC};
use dtui::drag::{is_stored, SCHEME};
use dtops::{Answer, Clash, Progress};
use std::sync::atomic::{AtomicBool, Ordering};

/// Whose things we look at, and by what right.
#[derive(Clone, PartialEq, Debug)]
pub enum Part {
    Mine,
    /// shared with us
    Given,
    Everyone,
    /// on a shelf in the world
    Shelf(String),
}
impl Part {
    fn code(&self) -> String {
        match self { Part::Mine => "mine".into(), Part::Given => "given".into(), Part::Everyone => "all".into(), Part::Shelf(s) => format!("shelf-{s}") }
    }
    fn of(t: &str) -> Option<Part> {
        Some(match t { "mine" => Part::Mine, "given" => Part::Given, "all" => Part::Everyone, t => Part::Shelf(t.strip_prefix("shelf-")?.into()) })
    }
    fn things<'a>(&self, h: &'a Shelf) -> &'a [Kept] {
        match self { Part::Mine => &h.mine, Part::Given => &h.given, Part::Everyone => &h.everyone, Part::Shelf(s) => h.on.get(s).map_or(&[], |v| &v.0) }
    }
}
/// The list of our shelves, which is no folder.
const SHELVES: &str = "@shelves";

/// A place in someone's storage.
#[derive(Clone, PartialEq, Debug)]
pub struct Spot {
    pub addr: String,
    pub part: Part,
    /// whose, once we are in a folder of someone else
    pub by: String,
    pub dir: String,
}
impl Spot {
    pub fn root(addr: &str) -> Spot {
        Spot::in_tab(addr, 0)
    }
    /// Private, Friends, Public, Shared with me, Shelves.
    pub fn in_tab(addr: &str, tab: usize) -> Spot {
        Spot { addr: addr.into(), part: if tab == 3 { Part::Given } else { Part::Mine }, by: String::new(), dir: ["", FRIENDS, PUBLIC, "", SHELVES][tab].into() }
    }
    pub fn at_shelf(addr: &str, shelf: &str) -> Spot {
        Spot { dir: shelf_dir(shelf), ..Spot::root(addr) }
    }
    pub fn tab(&self) -> usize {
        match &self.part {
            Part::Mine if self.dir == SHELVES => 4,
            Part::Mine => match place(&self.dir) { Place::Private => 0, Place::Friends => 1, Place::Public => 2, Place::Shelf(_) => 4 },
            Part::Given => 3,
            Part::Everyone => 2,
            Part::Shelf(_) => 4,
        }
    }
    /// Can things be put here?
    pub fn takes(&self) -> bool {
        self.part == Part::Mine && self.dir != SHELVES
    }
    /// Where things of several people are: what others have here, too.
    fn others(&self) -> Option<Part> {
        match (&self.part, place(&self.dir)) {
            (Part::Given, _) if self.by.is_empty() => Some(Part::Given),
            (Part::Mine, Place::Public) if self.dir == PUBLIC => Some(Part::Everyone),
            (Part::Mine, Place::Shelf(s)) if !self.dir.contains('/') => Some(Part::Shelf(s)),
            _ => None,
        }
    }
    /// The shelf that we are at.
    pub fn shelf(&self) -> Option<String> {
        match (&self.part, place(&self.dir)) { (Part::Shelf(s), _) => Some(s.clone()), (Part::Mine, Place::Shelf(s)) => Some(s), _ => None }
    }
}
fn path_of(addr: &str, part: &Part, by: &str, sort: char, name: &str) -> PathBuf {
    format!("{SCHEME}{addr}|{}|{by}|{sort}|{name}", part.code()).into()
}
/// The world, which part, whose, and then an id or the name of a folder.
struct Name {
    addr: String,
    part: Part,
    by: String,
    dir: bool,
    name: String,
}
fn name_of(p: &Path) -> Option<Name> {
    let mut v = p.to_str()?.strip_prefix(SCHEME)?.splitn(5, '|');
    let (addr, part, by, sort, name) = (v.next()?, v.next()?, v.next()?, v.next()?, v.next()?);
    Some(Name { addr: addr.into(), part: Part::of(part)?, by: by.into(), dir: sort == "d", name: name.into() })
}
pub fn is_mine(e: &Entry) -> bool {
    name_of(&e.path).is_some_and(|n| n.part == Part::Mine)
}
fn nick(name: &str) -> String {
    name.split('#').next().unwrap_or("").into()
}

/// What there is at a place, folders that are only in names too.
fn entries(h: &Shelf, at: &Spot, by: Sort, find: &str) -> Vec<Entry> {
    if at.dir == SHELVES {
        let mut v: Vec<Entry> = h.room.shelves.iter().map(|(s, n)| Entry { path: path_of(&at.addr, &Part::Mine, "", 'd', &shelf_dir(s)), name: shelf_name(n), dir: true, size: 0, when: 0, item: None, kept: None, from: String::new() }).collect();
        list::sort(&mut v, Sort::Name);
        return v;
    }
    let mut out: Vec<Entry> = vec![];
    let mut dirs: HashMap<PathBuf, usize> = HashMap::new();
    let find = find.trim().to_lowercase();
    let others = at.others();
    // where things of several people are, what came last is first
    let mixed = others.is_some();
    let mut add = |k: &Kept, part: &Part, dir: &str| {
        let rest = k.meta.name[dir.len()..].trim_start_matches('/');
        let first = if find.is_empty() { rest.split('/').next().unwrap_or(rest) } else if last(rest).to_lowercase().contains(&find) { rest } else { return };
        let is_dir = first.len() < rest.len() || k.meta.is_dir();
        let full = &k.meta.name[..k.meta.name.len() - rest.len() + first.len()];
        let whose = if *part == Part::Mine { "" } else { &k.by };
        let path = if is_dir { path_of(&at.addr, part, whose, 'd', full) } else { path_of(&at.addr, part, whose, 'f', &k.meta.id) };
        let own = first.len() == rest.len();
        let when = if k.meta.time > 0 && !mixed { (k.meta.time / 1000) as i64 } else { k.time as i64 };
        if is_dir {
            if let Some(i) = dirs.get(&path) {
                let e = &mut out[*i];
                e.when = e.when.max(when);
                if own {
                    e.kept = Some(Box::new(k.clone()));
                }
                return;
            }
            dirs.insert(path.clone(), out.len());
        }
        let from = if !mixed { String::new() } else if *part == Part::Mine { "you".into() } else { nick(&k.by_name) };
        out.push(Entry { path, name: last(first).into(), dir: is_dir, size: k.meta.size, when, item: None, kept: own.then(|| Box::new(k.clone())), from });
    };
    let here = |k: &&Kept| below(&k.meta.name, &at.dir) && (at.part == Part::Mine || k.by == at.by) && !(at.part == Part::Mine && at.dir.is_empty() && place(&k.meta.name) != Place::Private);
    if others.as_ref() != Some(&at.part) {
        at.part.things(h).iter().filter(here).for_each(|k| add(k, &at.part, &at.dir));
    }
    if let Some(p) = &others {
        // our own are there already
        p.things(h).iter().filter(|k| !h.mine.iter().any(|m| m.meta.id == k.meta.id && below(&m.meta.name, &at.dir))).for_each(|k| add(k, p, ""));
    }
    if mixed { out.sort_by(|a, b| b.when.cmp(&a.when).then_with(|| a.name.cmp(&b.name))) } else { list::sort(&mut out, by) }
    out
}
fn shelf_name(at: &str) -> String {
    match at { "gone" => "A shelf that is gone".into(), "outside" => "Shelf outside".into(), "" => "Shelf".into(), at if at.starts_with("club ") => format!("Club: {}", &at[5..]), at => format!("Shelf in {}", at.replace('/', " > ")) }
}

/// Something to be done there, one after the other with other work.
#[derive(Clone)]
pub enum Deed {
    Put { files: Vec<PathBuf>, addr: String, dir: String },
    /// to a folder, or only to look at
    Get { things: Vec<PathBuf>, to: Option<PathBuf> },
    Drop { addr: String, things: Vec<PathBuf> },
    Share { addr: String, name: String, dir: bool, with: Vec<(String, String)> },
    /// store things, or take what is stored, for one person to see
    Give { addr: String, key: String, who: String, things: Vec<PathBuf> },
    Rename { addr: String, moves: Vec<(String, String)> },
    Folder { addr: String, name: String },
    TakeDown { addr: String, things: Vec<(String, String)>, shelf: Option<String> },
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
            Deed::Put { files, addr, dir } => put(&mut open(&addr)?, files, &dir, stop, tell, ask, wrong, &mut vec![]),
            Deed::Give { addr, key, who, things } => give(&mut open(&addr)?, things, (key, who), stop, tell, wrong),
            Deed::Get { things, to } => {
                let Some(n) = things.first().and_then(|t| name_of(t)) else { return Ok(0) };
                get(&mut open(&n.addr)?, things, to, stop, tell, wrong)
            }
            Deed::Drop { addr, things } => {
                let mut st = open(&addr)?;
                let shelf = st.shelf().map_err(none)?;
                let ids: Vec<String> = things.iter().filter_map(|t| name_of(t)).filter(|n| n.part == Part::Mine).flat_map(|n| shelf.mine.iter().filter(move |k| if n.dir { k.meta.name == n.name || below(&k.meta.name, &n.name) } else { k.meta.id == n.name }).map(|k| k.meta.id.clone())).collect();
                st.remove(ids).map_err(none)?;
                Ok(things.len())
            }
            Deed::Share { addr, name, dir, with } => open(&addr)?.share(&name, dir, &with).map(|_| 1).map_err(none),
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
            Deed::TakeDown { addr, things, shelf } => {
                let mut st = open(&addr)?;
                let mut n = 0;
                for (by, id) in things {
                    st.take_down(&by, &id, shelf.clone()).map_err(|e| (n, e))?;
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

/// Give someone files: they go where we keep what we sent, and one of them
/// that is there already doesn't go twice.
fn give(st: &mut Store, things: Vec<PathBuf>, to: (String, String), stop: &AtomicBool, tell: &dyn Fn(&Progress), wrong: &mut Vec<String>) -> Result<usize, (usize, Fail)> {
    const SENT: &str = "Sent";
    let mut went = 0;
    for t in things {
        let mine = st.shelf().map_err(|e| (went, e))?.mine;
        let name = if let Some(n) = name_of(&t) {
            let full = if n.dir { Some(n.name.clone()) } else { mine.iter().find(|k| k.meta.id == n.name).map(|k| k.meta.name.clone()) };
            match full.filter(|_| n.part == Part::Mine) {
                Some(f) if place(&f) == Place::Private => (f, n.dir),
                Some(f) => {
                    wrong.push(format!("{}: only what is in Private can be given to one person", last(&f)));
                    continue;
                }
                None => {
                    wrong.push("that: it isn't yours. Download it first".into());
                    continue;
                }
            }
        } else {
            let there = t.metadata().ok().filter(|m| m.is_file()).and_then(|m| {
                let time = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64;
                let n = t.file_name()?.to_str()?;
                mine.iter().find(|k| k.whole() && parent(&k.meta.name) == SENT && last(&k.meta.name) == n && (k.meta.size, k.meta.time) == (m.len(), time)).map(|k| k.meta.name.clone())
            });
            match there {
                Some(n) => (n, false),
                None => {
                    let mut tops = vec![];
                    let both = |_: &Clash| (Answer::Both, true);
                    let n = put(st, vec![t.clone()], SENT, stop, tell, &both, wrong, &mut tops).map_err(|(_, e)| (went, e))?;
                    match tops.pop().filter(|_| n > 0) { Some(n) => (n, t.is_dir()), None => continue }
                }
            }
        };
        let mut with: Vec<(String, String)> = st.shelf().map_err(|e| (went, e))?.mine.into_iter().find(|k| k.meta.name == name.0).map(|k| k.with).unwrap_or_default();
        with.retain(|w| w.0 != to.0);
        with.push(to.clone());
        st.share(&name.0, name.1, &with).map_err(|e| (went, e))?;
        went += 1;
    }
    Ok(went)
}

/// `tops` hears what the things are called there.
#[allow(clippy::too_many_arguments)]
fn put(st: &mut Store, files: Vec<PathBuf>, dir: &str, stop: &AtomicBool, tell: &dyn Fn(&Progress), ask: Asks, wrong: &mut Vec<String>, tops: &mut Vec<String>) -> Result<usize, (usize, Fail)> {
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
            tops.push(to.clone());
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
            Ok(()) => {
                went += 1;
                if parent(&name) == dir {
                    tops.push(name.clone());
                }
            }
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
    let mut shelf = st.shelf().map_err(|e| (0, e))?;
    for t in &things {
        if let Some(Name { part: Part::Shelf(s), .. }) = name_of(t) {
            if !shelf.on.contains_key(&s) {
                let v = st.on_shelf(&s).map_err(|e| (0, e))?;
                shelf.on.insert(s, v);
            }
        }
    }
    let mut jobs: Vec<(Kept, PathBuf)> = vec![];
    for t in &things {
        let Some(n) = name_of(t) else { continue };
        let ours = |k: &&Kept| n.part == Part::Mine || k.by == n.by;
        let v: Vec<&Kept> = n.part.things(&shelf).iter().filter(ours).filter(|k| if n.dir { k.meta.name == n.name || below(&k.meta.name, &n.name) } else { k.meta.id == n.name }).collect();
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
    /// key, name, and whether they may
    pub people: Vec<(String, String, bool)>,
    pub typed: String,
    pub note: String,
    /// from 1: people, then the field, Save and Cancel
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
    fn world_name(&self, addr: &str) -> String {
        self.stores.iter().find(|w| w.0 == addr).map_or(dtnet::short_addr(addr), |w| w.1.clone())
    }
    /// What it is called: `Meadow: Friends > Trip`.
    pub fn shown_store(&self, s: &Spot) -> String {
        let h = self.shelves.get(&s.addr);
        let shelf = |id: &str| shelf_name(h.and_then(|h| h.room.shelves.iter().find(|x| x.0 == id)).map_or(if self.shelf_at.0 == id { &self.shelf_at.1 } else { "" }, |x| &x.1));
        let mut v: Vec<String> = vec![TABS_AT[s.tab()].into()];
        let mut dir = s.dir.as_str();
        if let Some(id) = s.shelf() {
            v = vec![shelf(&id)];
        }
        if s.part == Part::Mine && (place(dir) != Place::Private || dir == SHELVES) {
            dir = dir.split_once('/').map_or("", |d| d.1);
        }
        if !s.by.is_empty() {
            v.push(h.and_then(|h| s.part.things(h).iter().find(|k| k.by == s.by)).map_or(dtnet::true_name("", &s.by), |k| k.by_name.clone()));
        }
        v.extend(dir.split('/').filter(|d| !d.is_empty()).map(String::from));
        format!("{}: {}", self.world_name(&s.addr), v.join(" > "))
    }
    pub fn go_store(&mut self, s: Spot) {
        let new = self.spot().is_none_or(|o| o.addr != s.addr || o.shelf() != s.shelf());
        dtui::set_setting("storeworld", &s.addr);
        if self.seen_in.0 != s.addr || s.tab() != 3 {
            // what was new there a moment ago isn't any more
            self.seen_in = (s.addr.clone(), dtui::setting(&seen_key(&s.addr)).and_then(|t| t.parse().ok()).unwrap_or(0));
        }
        (self.find, self.edit) = (None, None);
        (self.cur, self.anchor, self.top) = (0, 0, 0);
        self.marked.clear();
        self.note.clear();
        self.ui.set_title(self.win, &format!("{} - Files", self.shown_store(&s)));
        self.at = Where::Stored(s);
        self.mind_new();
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
        let Some((addr, shelf)) = self.spot().map(|s| (s.addr.clone(), s.shelf())) else { return };
        self.asked = Instant::now();
        if self.looking {
            return;
        }
        self.looking = true;
        let tx = self.told.clone();
        std::thread::spawn(move || {
            let r = Store::open(&addr).and_then(|mut s| {
                let mut h = s.shelf().map_err(Fail::words)?;
                // friends may have come and gone
                if s.mind_friends(&h.mine).map_err(Fail::words)? {
                    h = s.shelf().map_err(Fail::words)?;
                }
                if let Some(id) = shelf {
                    // without leave to look, there is still what is ours
                    let v = s.on_shelf(&id).unwrap_or_default();
                    h.on.insert(id, v);
                }
                Ok(h)
            });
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
                self.mind_new();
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
        // we may have gone on meanwhile
        let other = self.spot().and_then(Spot::shelf).is_some_and(|id| self.shelf().is_some_and(|h| !h.on.contains_key(&id)));
        if !ours || other {
            self.look();
        }
    }
    /// Once in a while others change what they share.
    pub fn tick_store(&mut self) {
        if self.spot().is_some() && self.asked.elapsed() > Duration::from_secs(20) && self.job.is_none() {
            self.look();
        }
    }
    /// What came since we last looked at what is shared with us.
    fn mind_new(&self) {
        if let (Some(3), Some(h)) = (self.spot().map(Spot::tab), self.shelf()) {
            let t = h.given.iter().map(|k| k.time).max().unwrap_or(0);
            if t > self.seen_in.1 {
                dtui::set_setting(&seen_key(&self.seen_in.0), &t.to_string());
            }
        }
    }
    pub fn is_new(&self, e: &Entry) -> bool {
        self.spot().is_some_and(|s| s.part == Part::Given && s.by.is_empty()) && e.when as u64 > self.seen_in.1
    }
    pub fn how_many_new(&self) -> usize {
        let Some((s, h)) = self.spot().zip(self.shelf()) else { return 0 };
        entries(h, &Spot::in_tab(&s.addr, 3), Sort::Name, "").iter().filter(|e| e.when as u64 > self.seen_in.1).count()
    }
    pub fn up_store(&mut self, s: Spot) {
        let was = s.clone();
        let home = |t| Spot::in_tab(&s.addr, t);
        let up = if s.dir.contains('/') || !s.dir.is_empty() && s.part == Part::Mine && s.tab() == 0 {
            Spot { dir: parent(&s.dir).into(), ..s.clone() }
        } else {
            match (&s.part, s.by.is_empty()) {
                (Part::Shelf(id), _) => Spot::at_shelf(&s.addr, id),
                (_, false) => home(s.tab()),
                _ if s.tab() == 4 && s.dir != SHELVES && self.has_shelves() => home(4),
                _ => return self.open_dir(dtui::home()),
            }
        };
        self.go_store(up);
        if let Some(i) = self.entries.iter().position(|e| self.spot_in(e).as_ref() == Some(&was)) {
            self.pick(i, false, false);
        }
    }
    pub fn has_shelves(&self) -> bool {
        self.shelf().is_some_and(|h| !h.room.shelves.is_empty())
    }
    /// The place that a folder there is.
    pub fn spot_in(&self, e: &Entry) -> Option<Spot> {
        let n = name_of(&e.path).filter(|n| n.dir)?;
        Some(Spot { by: n.by, addr: n.addr, part: n.part, dir: n.name })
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
            Where::Stored(s) if !s.takes() => self.note = "What is there comes from others. Put yours in Private, Friends or Public.".into(),
            Where::Stored(s) if stored == 0 => {
                let done = stored_in(&s.dir);
                self.start_store(Deed::Put { files: v, addr: s.addr, dir: s.dir }, done);
            }
            Where::Stored(s) => {
                let names: Vec<Name> = v.iter().filter_map(|p| name_of(p)).collect();
                if names.iter().any(|n| n.addr != s.addr || n.part != Part::Mine) {
                    self.note = "Download it first, then store it here.".into();
                    return;
                }
                let full = |n: &Name| if n.dir { Some(n.name.clone()) } else { self.shelves.get(&s.addr)?.mine.iter().find(|k| k.meta.id == n.name).map(|k| k.meta.name.clone()) };
                let moves: Vec<(String, String)> = names.iter().filter_map(full).filter(|n| parent(n) != s.dir).map(|n| { let to = if s.dir.is_empty() { last(&n).to_string() } else { format!("{}/{}", s.dir, last(&n)) }; (n, to) }).collect();
                if !moves.is_empty() {
                    let done = match place(&s.dir) { _ if s.dir.contains('/') => "moved", Place::Private => "in Private. Only you see it now", Place::Friends => "in Friends. All your friends see it", Place::Public => "in Public. Everyone here sees it", Place::Shelf(_) => "on the shelf" };
                    self.start_store(Deed::Rename { addr: s.addr, moves }, done);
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
        let Some(s) = self.spot().filter(|s| s.takes()).cloned() else { return };
        let n = if s.dir.is_empty() { "New folder".to_string() } else { format!("{}/New folder", s.dir) };
        let name = free(&n, |x| self.shelf().is_some_and(|h| h.mine.iter().any(|k| k.meta.name == x || below(&k.meta.name, x))));
        self.new_one = Some(last(&name).into());
        self.start_store(Deed::Folder { addr: s.addr, name }, "made");
    }
    /// Things that others show here can go, if we look after the place.
    pub fn can_take_down(&self, v: &[&Entry]) -> bool {
        let Some((s, h)) = self.spot().zip(self.shelf()) else { return false };
        let may = match s.shelf() { Some(id) => h.on.get(&id).is_some_and(|x| x.1), None => s.tab() == 2 && h.room.staff };
        may && v.iter().all(|e| !is_mine(e) && e.kept.is_some())
    }
    pub fn take_down(&mut self) {
        let Some((addr, shelf)) = self.spot().map(|s| (s.addr.clone(), s.shelf())) else { return };
        let things = self.chosen().iter().filter_map(|e| e.kept.as_ref()).map(|k| (k.by.clone(), k.meta.id.clone())).collect();
        self.start_store(Deed::TakeDown { addr, things, shelf }, "taken down. Whoever put it there still has it");
    }
    pub fn move_to(&mut self, tab: usize) {
        let Some(addr) = self.spot().map(|s| s.addr.clone()) else { return };
        let v = self.chosen_paths();
        self.receive(v, Where::Stored(Spot::in_tab(&addr, tab)), true);
    }
    /// May we add to where we are?
    pub fn adds(&self) -> bool {
        let Some((s, h)) = self.spot().zip(self.shelf()) else { return false };
        s.takes() && s.shelf().map_or(h.room.may, |id| h.on.get(&id).is_some_and(|x| x.1))
    }

    // ---- who may see it ----

    pub fn ask_share(&mut self) {
        let [e] = &self.chosen()[..] else { return };
        let Some(n) = name_of(&e.path).filter(|n| n.part == Part::Mine) else { return };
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
        self.dialog = Some(Dialog::Share(Box::new(Share { addr: n.addr, name, dir: n.dir, people, typed: String::new(), note: String::new(), hot: 1, top: 0 })));
    }
    fn share_row(&mut self, i: usize) {
        let Some(Dialog::Share(s)) = &mut self.dialog else { return };
        let n = s.people.len();
        s.hot = i;
        match i {
            0 => {}
            i if i <= n => s.people[i - 1].2 = !s.people[i - 1].2,
            i if i == n + 1 => {}
            i if i == n + 2 => {
                let d = Deed::Share { addr: s.addr.clone(), name: s.name.clone(), dir: s.dir, with: s.people.iter().filter(|p| p.2).map(|p| (p.0.clone(), p.1.clone())).collect() };
                let done = if s.people.iter().any(|p| p.2) { "shared" } else { "only for you now" };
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
            Key::Down | Key::Tab => s.hot = s.hot % (all - 1) + 1,
            Key::Up => s.hot = (s.hot + all - 3) % (all - 1) + 1,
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
        let h = 2 * rh + 18 + seen * rh + (rh + 12) + rh + 44;
        let (x, y) = ((self.w - w) / 2, ((self.h - h) / 2).max(4));
        let (n, mut at) = (s.people.len(), y + 14 + rh + 6);
        let mut v = vec![];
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
                    let (t, tick) = (s.people[i - 1].1.clone(), s.people[i - 1].2);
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
        let t = if !s.note.is_empty() { s.note.clone() } else if k == 0 { "Only you. For all friends, put it in Friends.".into() } else { format!("You and {} can open it, nobody else.", if k == 1 { "one person".into() } else { format!("{k} people") }) };
        ui.text(b, x + 16, y + h - 44 - self.row_h(), pal::SHADE, pal::FACE, &Ui::cut(&t, cols(w - 32)));
    }

    /// What there is to say about what is chosen.
    pub fn store_note(&self, e: &Entry) -> Option<String> {
        let s = self.spot()?;
        if s.dir == SHELVES {
            return Some("What you put on a shelf in the world.".into());
        }
        if !is_mine(e) {
            let by = name_of(&e.path)?.by;
            let who = self.shelf().and_then(|h| h.given.iter().chain(&h.everyone).chain(h.on.values().flat_map(|v| &v.0)).find(|k| k.by == by)).map_or(dtnet::true_name("", &by), |k| k.by_name.clone());
            return Some(format!("From {who}"));
        }
        if let Some(k) = e.kept.as_ref().filter(|k| !k.whole()) {
            return Some(format!("{} in 100 came. Put the same file here again, and the rest goes.", k.got));
        }
        Some(match s.tab() {
            1 => "All your friends can see and download it.".into(),
            2 => "Everyone who comes to this world can download it.".into(),
            4 => "Anyone who opens the shelf can download it.".into(),
            _ => match &e.kept {
                Some(k) if !k.with.is_empty() => format!("Shared with {}.", k.with.iter().map(|w| w.1.clone()).collect::<Vec<_>>().join(", ")),
                _ => "Only you can open it.".into(),
            },
        })
    }
    pub fn store_empty(&self) -> &str {
        let Some(s) = self.spot() else { return "" };
        if let (None, Some(t)) = (self.shelf(), &self.trouble) {
            return t;
        }
        let Some(h) = self.shelf() else { return "Calling the world..." };
        let top = !s.dir.contains('/') && s.by.is_empty();
        match s.tab() {
            _ if self.find.as_ref().is_some_and(|f| !f.text.is_empty()) => "Nothing has that in its name.",
            3 if top => "Nobody shares anything with you here yet.",
            4 if top && self.adds() => "The shelf is empty. Drag files here: anyone who opens it can take a copy.",
            4 if top => "The shelf is empty.",
            t if t < 2 && !h.room.may => "The owner of this world hasn't given you storage.",
            0 if s.dir.is_empty() => "Nothing yet. Drag files here to keep them on the server. Only you can open them.",
            1 if top => "Drag files here, and all your friends can see and download them.",
            2 if top => "Nothing yet. What anyone puts here, everyone in this world can see and download.",
            _ => "This folder is empty.",
        }
    }
    pub fn room_text(&self) -> String {
        let Some(r) = self.shelf().filter(|_| self.spot().is_some_and(|s| s.takes())).map(|s| &s.room) else { return String::new() };
        match (r.may, r.each) { (false, _) if r.used == 0 => String::new(), (_, 0) => list::human(r.used), (_, n) => format!("{} of {}", list::human(r.used), list::human(n)) }
    }
    pub fn sure_drop(&mut self, what: String) {
        let ours = self.chosen().iter().all(|e| is_mine(e));
        let Some(addr) = self.spot().filter(|s| ours && s.takes()).map(|s| s.addr.clone()) else {
            self.note = "Only whose it is can delete it.".into();
            return;
        };
        let things = self.chosen_paths();
        if !things.is_empty() {
            self.dialog = Some(Dialog::Sure(format!("Delete {what} from the server for good? Nobody it is shared with can have it then either."), act::Todo::There(Deed::Drop { addr, things }), 1));
        }
    }
    pub fn note_copied(&mut self, n: usize, cut: bool) {
        self.note = if cut { format!("{} cut. Paste it in another place here to move it.", count(n)) } else { format!("{} copied. Paste it in a folder to download it.", count(n)) };
    }
}

/// The names of the places, as they stand above the list.
pub const TABS_AT: [&str; 5] = ["Private", "Friends", "Public", "Shared with me", "Shelves"];
fn seen_key(addr: &str) -> String {
    format!("seen {addr}")
}
pub fn stored_in(dir: &str) -> &'static str {
    match place(dir) { Place::Private => "stored", Place::Friends => "stored, for all your friends", Place::Public => "stored, for everyone here", Place::Shelf(_) => "on the shelf" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dtnet::store::Meta;
    #[test]
    fn folders_from_names() {
        let k = |n: &str, dir: bool, by: &str, time: u64| Kept { meta: Meta::new(n, (!dir).then_some(5), 1000), by: by.into(), by_name: format!("{by}#1"), time, got: 100, with: vec![], everyone: false, shelves: vec![] };
        let mut shelf = Shelf { mine: vec![k("b.txt", false, "me", 1), k("Trip/a.jpg", false, "me", 1), k("Trip", true, "me", 1), k("Trip/More/c.jpg", false, "me", 1), k("@public/mine.txt", false, "me", 5), k("@friends/f.txt", false, "me", 1)], ..Default::default() };
        shelf.everyone = vec![shelf.mine[4].clone(), k("Songs/x.mp3", false, "ann", 9), k("Songs/y.mp3", false, "ann", 2), k("z.txt", false, "bob", 3)];
        shelf.given = vec![k("Songs/x.mp3", false, "ann", 9), k("Songs/x.mp3", false, "bob", 10)];
        let names = |at: Spot, find: &str| entries(&shelf, &at, Sort::Name, find).iter().map(|e| format!("{}{}{}", e.name, if e.dir { "/" } else { "" }, if e.from.is_empty() { String::new() } else { format!(":{}", e.from) })).collect::<Vec<_>>().join(" ");
        let at = |t| Spot::in_tab("h:1", t);
        assert_eq!(names(at(0), ""), "Trip/ b.txt");
        assert_eq!(names(Spot { dir: "Trip".into(), ..at(0) }, ""), "More/ a.jpg");
        assert_eq!(names(at(0), "JPG"), "a.jpg c.jpg");
        assert_eq!(names(at(1), ""), "f.txt");
        assert_eq!(names(at(2), ""), "Songs/:ann mine.txt:you z.txt:bob");
        assert_eq!(names(at(3), ""), "Songs/:bob Songs/:ann");
        assert_eq!(names(Spot { part: Part::Everyone, by: "ann".into(), dir: "Songs".into(), ..at(2) }, ""), "x.mp3 y.mp3");
        for t in 0..5 {
            assert_eq!(at(t).tab(), t);
        }
        let e = entries(&shelf, &at(0), Sort::Name, "");
        assert!(e[0].kept.is_some() && name_of(&e[0].path).is_some_and(|n| n.dir && n.name == "Trip" && n.addr == "h:1"));
        use dtui::drag::{from_uris, to_uris};
        assert_eq!(from_uris(&to_uris(&[e[0].path.clone(), "/x y".into()])), vec![e[0].path.clone(), "/x y".into()]);
        assert_eq!(free("a/x.txt", |n| n != "a/x (3).txt"), "a/x (3).txt");
    }
}
