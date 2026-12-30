//! dtsync - keeps folders on this computer in step with filing cabinets in
//! Dialtone worlds, whether or not you are visiting them.
//!
//! It runs in the background and needs no screen: `dtsync --once` does it a
//! single time, and `dtsync --status` says how each folder is doing.

mod folder;
mod watch;

use dtnet::shared::{self, Kept, Status};
use dtnet::{Me, Wire};
use folder::{Folder, Seen};
use proto::lock::{open_file, Meta, Opened, SEAL};
use proto::cabinet::{clash, decide, Ask, Base, Entry, Reply, Step, CAB_FILE_MAX};
use proto::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(2);
const SETTLE: Duration = Duration::from_millis(1500);

/// The connection to a world broke; anything else is told to the person.
struct Broken(String);

impl From<String> for Broken {
    fn from(s: String) -> Broken {
        Broken(s)
    }
}

fn answer(w: &mut Wire, id: &str) -> Result<Reply, Broken> {
    match w.recv()? {
        S2C::Cab { id: i, reply } if i == id => Ok(reply),
        S2C::Error { text } => Err(Broken(text)),
        _ => Err(Broken("the world sent something odd".into())),
    }
}

fn ask(w: &mut Wire, id: &str, ask: Ask) -> Result<Reply, Broken> {
    w.send(&C2S::Cab { id: id.into(), ask })?;
    answer(w, id)
}

/// What we know of one cabinet while we run.
#[derive(Default)]
struct Track {
    folder: Option<Folder>,
    mark: String,
    remote: BTreeMap<String, Entry>,
    /// a locked cabinet's key, and for each path in it the world's own name
    /// for the sealed file, with what we need to open it
    lock: Option<Opened>,
    sealed: BTreeMap<String, (String, Meta)>,
    /// tokens of files whose description made no sense
    odd: BTreeSet<String>,
    /// files that would not go, and when to try again
    later: HashMap<String, (Instant, String)>,
    status: Option<Status>,
    /// gone from our folder when we last looked
    missing: BTreeSet<String>,
}

/// What others did, for one notice.
#[derive(Default)]
struct News {
    /// for a calendar: what the events that came say
    events: Vec<String>,
    came: Vec<(String, String)>,
    went: Vec<(String, String)>,
    aside: Vec<String>,
}

fn list(files: &[(String, String)]) -> String {
    let short = |p: &str| p.rsplit('/').next().unwrap_or(p).to_string();
    match files {
        [one] => short(&one.0),
        [a, b] => format!("{} and {}", short(&a.0), short(&b.0)),
        _ => format!("{} files", files.len()),
    }
}

impl News {
    fn lines(&self, first: bool) -> Vec<String> {
        let who = |f: &[(String, String)]| {
            let names: BTreeSet<String> = f.iter().map(|x| clean_text(x.1.split('#').next().unwrap_or(""), 20)).collect();
            if names.len() == 1 { names.into_iter().next().unwrap() } else { format!("{} people", names.len()) }
        };
        let mut v = vec![];
        if first && !self.came.is_empty() {
            v.push(format!("Your copy is ready: {} came.", list(&self.came)));
        } else if let [one] = &self.events[..] {
            v.push(format!("{}: {one}", who(&self.came)));
        } else if !self.came.is_empty() {
            v.push(format!("{} put in {}.", who(&self.came), list(&self.came)));
        }
        if !self.went.is_empty() {
            let it = if self.went.len() == 1 { "It" } else { "They" };
            v.push(format!("{} removed {}. {it} can be brought back at the cabinet.", who(&self.went), list(&self.went)));
        }
        for a in self.aside.iter().take(3) {
            v.push(format!("Someone else changed the same file. Your version is now \"{a}\"."));
        }
        v
    }
}

/// Bring one file from the world.
fn fetch(w: &mut Wire, id: &str, hash: &str, size: u64) -> Result<Option<Vec<u8>>, Broken> {
    let mut data = Vec::with_capacity(size as usize);
    let (mut asked, mut waiting) = (0u64, 0);
    let mut whole = true;
    while waiting > 0 || (asked < size && whole) {
        // several questions on the way at once, so distance costs little
        while waiting < 8 && asked < size && whole {
            w.send(&C2S::Cab { id: id.into(), ask: Ask::Fetch { hash: hash.into(), at: asked } })?;
            asked += FILE_CHUNK as u64;
            waiting += 1;
        }
        waiting -= 1;
        match answer(w, id)? {
            Reply::Piece { data: d } if whole => match unhex(&d) {
                Some(b) if !b.is_empty() && data.len() + b.len() <= size as usize => data.extend(b),
                _ => whole = false,
            },
            _ => whole = false,
        }
    }
    Ok((whole && data.len() as u64 == size && sha256_hex(&data) == hash).then_some(data))
}

/// The file that is where a folder on the way to `path` should be.
fn above(remote: &BTreeMap<String, Entry>, path: &str) -> Option<String> {
    path.match_indices('/').map(|(i, _)| &path[..i]).find(|p| remote.get(*p).is_some_and(|e| e.hash.is_some())).map(String::from)
}

/// Ask for a file to be removed, by the names the world knows it by.
fn named(lock: Option<&Opened>, sealed: &BTreeMap<String, (String, Meta)>, path: &str, base: String) -> Ask {
    match (lock, sealed.get(path)) {
        (Some(l), Some(s)) => Ask::Remove { path: l.token(path), base: s.0.clone() },
        _ => Ask::Remove { path: path.into(), base },
    }
}

/// Send one of ours, sealed first if the cabinet is locked.
fn store(w: &mut Wire, id: &str, path: &str, base: Option<String>, seen: &Seen, data: &[u8], lock: Option<&Opened>) -> Result<Reply, Broken> {
    let sealed;
    let (q, data) = match lock {
        None => (Ask::Store { path: path.into(), base, hash: seen.hash.clone(), size: seen.size, meta: None, epoch: 0 }, data),
        Some(l) => {
            let Some((ct, meta)) = l.seal_file(path, &seen.hash, data) else { return Ok(Reply::No { why: "it could not be sealed".into() }) };
            sealed = ct;
            (Ask::Store { path: l.token(path), base, hash: sha256_hex(&sealed), size: sealed.len() as u64, meta: Some(meta), epoch: l.epoch }, &sealed[..])
        }
    };
    let r = ask(w, id, q)?;
    if !matches!(r, Reply::Ready) {
        return Ok(r);
    }
    for c in data.chunks(FILE_CHUNK) {
        w.send(&C2S::Cab { id: id.into(), ask: Ask::Chunk { data: hex(c) } })?;
    }
    answer(w, id)
}

/// Take in what the world says is in the cabinet. For a locked one, that
/// is only believed as far as it was sealed by someone who shares it.
fn learn(t: &mut Track, files: Vec<Entry>, lock: Option<Opened>) {
    let good = |e: &Entry| e.hash.as_ref().is_none_or(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()));
    (t.remote, t.sealed, t.odd) = Default::default();
    for mut e in files.into_iter().filter(good) {
        if let Some(l) = &lock {
            let Some(m) = e.meta.take().and_then(|s| l.meta(&e.path, &s)) else {
                t.odd.insert(e.path);
                continue;
            };
            if let Some(h) = &mut e.hash {
                // what we compare is the file itself
                t.sealed.insert(m.path.clone(), (std::mem::replace(h, m.hash.clone()), m.clone()));
            }
            (e.path, e.size) = (m.path, m.size);
        }
        t.remote.insert(e.path.clone(), e);
    }
    t.lock = lock;
}

/// Bring one folder and its cabinet closer together. Returns whether there
/// is more to do at once.
fn round(w: &mut Wire, id: &Identity, k: &Kept, t: &mut Track, settle: Duration, tell: &mut dyn FnMut(&str, String)) -> Result<bool, Broken> {
    let lost = "its folder was moved, removed or isn't mounted, so nothing is being synced. Put it back, or press K twice at the cabinet to start afresh.";
    if t.folder.as_ref().is_none_or(|f| f.dir != k.dir || !f.there()) {
        *t = Track { status: t.status.take(), folder: Folder::open(k), ..Track::default() };
    }
    if t.folder.is_none() {
        set_status(k, t, false, lost.into());
        return Ok(false);
    }
    match ask(w, &k.id, Ask::List { mark: t.mark.clone() })? {
        Reply::Same => {}
        Reply::List { mark, mut files, mut more, lock, .. } => {
            while more {
                let Reply::List { files: f, more: m, .. } = answer(w, &k.id)? else { return Err(Broken("the world sent something odd".into())) };
                if files.len() > 20_000 {
                    return Err(Broken("the world sent too much".into()));
                }
                files.extend(f);
                more = m;
            }
            match shared::open_lock(id, &k.id, lock.as_ref(), false) {
                Ok(l) => learn(t, files, l),
                Err(why) => {
                    t.mark.clear();
                    set_status(k, t, false, format!("{why}."));
                    return Ok(false);
                }
            }
            t.mark = mark;
            t.later.clear();
        }
        Reply::Shut => {
            set_status(k, t, false, "you no longer share this cabinet, or it is gone. Your files stay here.".into());
            return Ok(false);
        }
        _ => return Err(Broken("the world sent something odd".into())),
    }
    let Some(f) = t.folder.as_ref() else { return Ok(false) };
    let first = f.memory.files.is_empty();
    let scan = f.scan(settle);
    // look once more that it's the right folder: a disk may have gone away
    // while we were reading it, which must not look like an emptied folder
    if !f.there() {
        set_status(k, t, false, lost.into());
        return Ok(false);
    }
    let paths: BTreeSet<String> = f.memory.files.keys().chain(scan.files.keys()).chain(t.remote.keys()).cloned().collect();
    // our copy of something whose description is spoilt is left as it is
    let odd = |p: &str| !t.odd.is_empty() && t.lock.as_ref().is_some_and(|l| t.odd.contains(&l.token(p)));
    let mut steps: Vec<(String, Step)> = vec![];
    for p in paths {
        if scan.is_unsure(&p) || odd(&p) {
            continue;
        }
        let s = decide(f.memory.files.get(&p), scan.files.get(&p).map(|s| s.hash.as_str()), t.remote.get(&p));
        // the world can't see when a locked file and folder want the same
        // name, so whoever has the one in the folder moves it
        let s = if t.lock.is_some() && s == Step::Nothing && scan.files.contains_key(&p) && above(&t.remote, &p).is_some() { Step::Conflict } else { s };
        if s != Step::Nothing {
            steps.push((p, s));
        }
    }
    // some programs save by removing a file and writing it anew, so one that
    // is gone is believed only the second time
    let missing: BTreeSet<String> = steps.iter().filter(|s| matches!(s.1, Step::Remove(_))).map(|s| s.0.clone()).collect();
    let before = std::mem::replace(&mut t.missing, missing);
    let all = steps.len();
    steps.retain(|(p, s)| !matches!(s, Step::Remove(_)) || before.contains(p));
    let waiting = steps.len() != all;
    // clear the way first: a file may be making room for a folder
    steps.sort_by_key(|(_, s)| match s {
        Step::Remove(_) | Step::Discard | Step::Forget | Step::Agree => 0,
        Step::Store(_) | Step::Conflict => 1,
        _ => 2,
    });
    let mut left: BTreeSet<String> = BTreeSet::new();
    let me = dtnet::nick();
    let (mut news, mut moved, mut again) = (News::default(), false, scan.busy || waiting);
    let mut problems = scan.problems.clone();
    if !t.odd.is_empty() {
        problems.push(format!("{} of its files can't be opened with our key", t.odd.len()));
    }
    let todo = steps.iter().filter(|s| !matches!(s.1, Step::Agree | Step::Forget)).count();
    for (i, (path, step)) in steps.into_iter().enumerate() {
        if let Some((when, why)) = t.later.get(&path) {
            if Instant::now() < *when {
                problems.push(why.clone());
                continue;
            }
        }
        if i % 25 == 24 {
            let _ = t.folder.as_ref().unwrap().save();
        }
        if todo > 3 && i % 5 == 0 {
            set_status(k, t, true, format!("working: about {} files to go", todo.saturating_sub(i)));
        }
        let f = t.folder.as_mut().unwrap();
        let seen = scan.files.get(&path);
        let mut failed: Option<String> = None;
        moved = true;
        match step {
            Step::Nothing => {}
            Step::Agree => {
                if let (Some(s), Some(e)) = (seen, t.remote.get(&path)) {
                    f.agree(&path, s, e.n);
                }
            }
            Step::Forget => {
                f.memory.files.remove(&path);
            }
            Step::Discard => {
                let by = t.remote.get(&path).map(|e| e.by.clone()).unwrap_or_default();
                if seen.is_some_and(|s| f.discard(&path, s)) {
                    news.went.push((path.clone(), by));
                } else {
                    again = true;
                }
            }
            Step::Remove(base) => match ask(w, &k.id, named(t.lock.as_ref(), &t.sealed, &path, base))? {
                Reply::Stored { .. } => {
                    f.memory.files.remove(&path);
                    if let Some(e) = t.remote.get_mut(&path) {
                        e.hash = None;
                    }
                    again = true;
                }
                Reply::No { why } => failed = Some(format!("{path} could not be removed: {why}")),
                _ => again = true,
            },
            Step::Store(base) => {
                let Some(s) = seen else { continue };
                // a file of ours where the others have a folder, or the
                // other way round: both stay, ours under another name
                if let Some(other) = t.remote.values().find(|e| e.hash.is_some() && clash(&e.path, &path)).map(|e| e.path.clone()) {
                    let at = if path.len() > other.len() { other } else { path.clone() };
                    if let Some(name) = f.set_aside(&path, &at, s, &me) {
                        news.aside.push(name);
                        left.insert(path.clone());
                    }
                    t.later.clear();
                    again = true;
                    continue;
                }
                let Some(data) = f.read(&path, s) else {
                    again = true;
                    continue;
                };
                let base = base.map(|b| t.sealed.get(&path).map_or(b, |s| s.0.clone()));
                match store(w, &k.id, &path, base, s, &data, t.lock.as_ref())? {
                    Reply::Stored { n } => {
                        f.memory.files.insert(path.clone(), Base { hash: s.hash.clone(), n, size: s.size, mtime: s.mtime });
                        again = true;
                    }
                    Reply::No { why } => failed = Some(format!("{path} was not taken: {}", clean_text(&why, 100))),
                    _ => again = true,
                }
            }
            Step::Conflict => match seen.and_then(|s| f.set_aside(&path, above(&t.remote, &path).as_deref().unwrap_or(&path), s, &me)) {
                // the world's version comes in the next round
                Some(name) => {
                    news.aside.push(name);
                    again = true;
                }
                None => again = true,
            },
            Step::Fetch => {
                let Some(e) = t.remote.get(&path).cloned() else { continue };
                let Some(hash) = e.hash.clone() else { continue };
                if e.size > CAB_FILE_MAX {
                    failed = Some(format!("{path} is too big"));
                } else if scan.files.keys().any(|p| clash(p, &path) && !left.contains(p) && f.memory.files.contains_key(p)) {
                    failed = Some(format!("{path} can't be put next to what is in your folder"));
                } else {
                    let got = match t.sealed.get(&path) {
                        Some((blob, m)) => fetch(w, &k.id, blob, e.size + SEAL)?.and_then(|d| open_file(m, &d)),
                        None => fetch(w, &k.id, &hash, e.size)?,
                    };
                    match got {
                        // most likely replaced while we were fetching it
                        None => failed = Some(format!("{path} did not arrive whole")),
                        Some(data) => match f.write(&path, &data, &hash, e.n, e.time, seen) {
                            Ok(true) => {
                                if k.cal && !first {
                                    news.events.extend(announce(&data, seen.is_none()));
                                }
                                news.came.push((path.clone(), e.by));
                            }
                            Ok(false) => again = true,
                            Err(e) => failed = Some(e),
                        },
                    }
                }
            }
        }
        match failed {
            Some(why) => {
                let why = clean_text(&why, 200);
                problems.push(why.clone());
                t.later.insert(path, (Instant::now() + Duration::from_secs(30), why));
            }
            None => {
                t.later.remove(&path);
            }
        }
    }
    let f = t.folder.as_ref().unwrap();
    if moved {
        if let Err(e) = f.save() {
            problems.push(format!("can't write down what was synced: {e}"));
        }
    }
    for l in news.lines(first) {
        tell(&k.name, l);
    }
    let n = f.memory.files.len();
    match problems.first() {
        None if again => {}
        None => set_status(k, t, true, format!("up to date, {n} file{}", if n == 1 { "" } else { "s" })),
        Some(p) if problems.len() == 1 => set_status(k, t, false, p.clone()),
        Some(p) => set_status(k, t, false, format!("{p} (and {} more)", problems.len() - 1)),
    }
    Ok(again)
}

/// Say what an event that came is, and when.
fn announce(data: &[u8], new: bool) -> Option<String> {
    use dtdates::jiff::Zoned;
    let now = Zoned::now();
    let e = dtdates::parse(&String::from_utf8_lossy(data), now.time_zone()).into_iter().next()?;
    let title = clean_text(&e.title, 60);
    // the next time it happens, or else the first
    let far = now.date().saturating_add(dtdates::jiff::ToSpan::days(800));
    let o = e.between(now.date(), far, now.time_zone()).into_iter().next();
    let when = o.map(|o| format!(", {}{}", dtdates::day_name(o.start.date(), now.date()), if o.all_day { String::new() } else { format!(" at {}", dtdates::clock(&o.start, dtui::Theme::load().clock24)) })).unwrap_or_default();
    Some(format!("{} {title}{when}", if new { "added" } else { "changed" }))
}

/// Reminders of what is in all the calendars on this computer.
struct Reminders {
    books: HashMap<String, dtdates::Book>,
    given: dtdates::Reminded,
    looked: Option<Instant>,
}

impl Reminders {
    fn new() -> Reminders {
        Reminders { books: HashMap::new(), given: dtdates::Reminded::load(), looked: None }
    }
    fn give(&mut self, ui: &dtui::Ui) {
        if self.looked.is_some_and(|l| l.elapsed() < Duration::from_secs(5)) {
            return;
        }
        self.looked = Some(Instant::now());
        let now = dtdates::jiff::Zoned::now();
        let quiet = dtui::setting("quiet").unwrap_or_default();
        let h24 = dtui::Theme::load().clock24;
        let mut any = false;
        for c in dtdates::calendars() {
            let b = self.books.entry(c.id.clone()).or_default();
            b.refresh(&c.dir);
            if quiet.split(',').any(|q| q == c.id) {
                continue;
            }
            let new: Vec<String> = dtdates::due(&b.events, &now, h24).into_iter().filter(|d| self.given.first(&d.key, now.timestamp().as_second())).map(|d| d.text).collect();
            any |= !new.is_empty();
            // together, so that none covers another, and never a flood
            for some in new.chunks(2).take(2) {
                ui.notify(&format!("Reminder: {}", c.name), &some.join("; "), dtui::Go::Calendar);
            }
            if new.len() > 4 {
                ui.notify(&format!("Reminder: {}", c.name), &format!("And {} more. See the calendar.", new.len() - 4), dtui::Go::Calendar);
            }
        }
        if any {
            self.given.save(now.timestamp().as_second());
        }
    }
}

fn set_status(k: &Kept, t: &mut Track, ok: bool, text: String) {
    let s = Status { ok, text };
    if t.status.as_ref() != Some(&s) {
        shared::set_status(&k.id, &s);
        t.status = Some(s);
    }
}

fn connect(k: &Kept, id: &Identity) -> Result<Wire, String> {
    let mut w = dtnet::dial(&k.addr, Some(&k.world_key), Duration::from_secs(8))?;
    let me = Me { nick: dtnet::nick(), ..Me::default() };
    match dtnet::login_sync(&mut w, &k.addr, id, &me)? {
        S2C::Lobby { .. } => {}
        _ => return Err("that world is too old for shared folders".into()),
    }
    // files can take a while to be written down at the other end
    w.stream.set_read_timeout(Some(Duration::from_secs(60))).map_err(|e| e.to_string())?;
    Ok(w)
}

/// Look after all we keep from one world, until we keep nothing from it.
fn tend(world_key: String, tell: Sender<(String, String, bool)>) {
    let Ok(id) = dtnet::identity() else { return };
    let mut wire: Option<Wire> = None;
    let mut tracks: HashMap<String, Track> = HashMap::new();
    let mut wait = 5;
    loop {
        let mine: Vec<Kept> = shared::kept().into_iter().filter(|k| k.world_key == world_key).collect();
        let Some(any) = mine.first() else { return };
        tracks.retain(|i, _| mine.iter().any(|k| k.id == *i));
        let r = match wire.take().map_or_else(|| connect(any, &id), Ok) {
            Err(e) => Err(Broken(e)),
            Ok(mut w) => {
                let mut busy = false;
                let r = mine.iter().try_for_each(|k| {
                    let t = tracks.entry(k.id.clone()).or_default();
                    busy |= round(&mut w, &id, k, t, SETTLE, &mut |a, b| drop(tell.send((a.into(), b, k.cal))))?;
                    Ok(())
                });
                r.map(|()| {
                    wire = Some(w);
                    busy
                })
            }
        };
        match r {
            Ok(busy) => {
                wait = 5;
                std::thread::sleep(if busy { Duration::from_millis(300) } else { EVERY });
            }
            Err(Broken(e)) => {
                for k in &mine {
                    let t = tracks.entry(k.id.clone()).or_default();
                    // what was on its way is not lost, only later
                    set_status(k, t, false, format!("can't reach {} ({}). It will go on by itself.", clean_text(&k.world, 40), clean_text(&e, 80)));
                }
                std::thread::sleep(Duration::from_secs(wait));
                wait = (wait * 2).min(60);
            }
        }
    }
}

fn once() -> bool {
    let Ok(id) = dtnet::identity() else { return false };
    let mut fine = true;
    for k in shared::kept() {
        let mut t = Track::default();
        let r = connect(&k, &id).map_err(Broken).and_then(|mut w| {
            for _ in 0..20 {
                if !round(&mut w, &id, &k, &mut t, Duration::ZERO, &mut |a, b| println!("{a}: {b}"))? {
                    break;
                }
            }
            Ok(())
        });
        if let Err(Broken(e)) = r {
            set_status(&k, &mut t, false, format!("can't reach {}: {}", clean_text(&k.world, 40), clean_text(&e, 80)));
        }
        fine &= report(&k);
    }
    fine
}

fn report(k: &Kept) -> bool {
    let s = shared::status(&k.id).unwrap_or(Status { ok: false, text: "not synced yet".into() });
    println!("{} in {}: {}\n    {}", clean_text(&k.name, 40), clean_text(&k.world, 40), s.text, k.dir.display());
    s.ok
}

/// Only one of us at a time. The lock goes when the program does.
fn alone() -> Option<std::fs::File> {
    use std::os::fd::AsRawFd;
    let _ = std::fs::create_dir_all(shared::dir());
    let f = std::fs::File::create(shared::dir().join("lock")).ok()?;
    (unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0).then_some(f)
}

fn main() {
    let arg = std::env::args().nth(1);
    match arg.as_deref() {
        None | Some("--once") => {}
        Some("--status") => {
            let all: Vec<bool> = shared::kept().iter().map(report).collect();
            std::process::exit(if all.iter().all(|b| *b) { 0 } else { 1 })
        }
        _ => {
            eprintln!("usage: dtsync [--once | --status]");
            std::process::exit(2)
        }
    }
    let Some(_lock) = alone() else {
        eprintln!("dtsync is already running.");
        std::process::exit(if arg.is_some() { 1 } else { 0 })
    };
    if arg.is_some() {
        std::process::exit(if once() { 0 } else { 1 })
    }
    // notices are nice to have; without a screen it works all the same
    let ui = dtui::Ui::new().ok();
    let mut reminders = Reminders::new();
    // once a day at most, whether a newer Dialtone is out
    let (news_tx, news) = channel();
    std::thread::spawn(move || loop {
        if dtui::setting("news").as_deref() != Some("off") {
            if let Some(v) = dtnet::news::check().filter(|v| dtui::setting("told").as_deref() != Some(v)) {
                dtui::set_setting("told", &v);
                let _ = news_tx.send(v);
            }
        }
        std::thread::sleep(Duration::from_secs(3600));
    });
    let (watch_tx, watched) = channel();
    if ui.is_some() {
        std::thread::spawn(move || watch::run(watch_tx));
    }
    let (tx, rx) = channel();
    let mut tending: HashMap<String, std::thread::JoinHandle<()>> = HashMap::new();
    loop {
        tending.retain(|_, t| !t.is_finished());
        for k in shared::kept() {
            tending.entry(k.world_key.clone()).or_insert_with(|| {
                let tx = tx.clone();
                std::thread::spawn(move || tend(k.world_key, tx))
            });
        }
        for (name, text, cal) in rx.try_iter() {
            if let Some(ui) = &ui {
                ui.notify(&clean_text(&name, 40), &text, if cal { dtui::Go::Calendar } else { dtui::Go::Nowhere });
            }
        }
        // the desktop we belong to has been closed
        if let Some(ui) = &ui {
            reminders.give(ui);
            for n in watched.try_iter() {
                match &n.go {
                    watch::Go::Mail => ui.notify(&n.title, &n.text, dtui::Go::Mail),
                    watch::Go::Shared(a) => ui.notify_shared(&n.title, &n.text, a),
                    watch::Go::Chat(a) => ui.notify_place(&n.title, &n.text, a, true),
                    watch::Go::World(a) => ui.notify_place(&n.title, &n.text, a, false),
                }
            }
            for v in news.try_iter() {
                ui.notify(&format!("Dialtone {v} is out"), &format!("You have {}. Click here to put it in.", dtnet::news::HERE), dtui::Go::Update);
            }
            use x11rb::protocol::xproto::ConnectionExt;
            if ui.conn.get_input_focus().ok().and_then(|c| c.reply().ok()).is_none() {
                return;
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}
