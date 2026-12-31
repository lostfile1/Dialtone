//! Storage: what people keep here. Each person has a folder with a list and
//! their files, named by numbers and locked before they came.

use super::*;
use proto::store::*;
use proto::store::{Ask, Item, Reply, Room, FILE_MAX};

/// How long a shelf that was opened can be read, so that big files come
/// through after one has walked on.
const PASS: Duration = Duration::from_secs(4 * 3600);
use std::io::{Read, Seek, SeekFrom, Write};

/// What is always left free on the disk.
const LEAVE: u64 = 1 << 30;
/// How long an unfinished file waits for the rest.
const WAIT: u64 = 7 * 86_400;

#[derive(Serialize, Deserialize, Clone)]
struct Kept {
    size: u64,
    time: u64,
    meta: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    public: Option<Public>,
    /// key: what is locked for them
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    with: BTreeMap<String, String>,
    /// since when they, or everyone (without a key), have had it
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    since: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    shelves: BTreeMap<String, Public>,
    /// all of it is here
    whole: bool,
}

/// The owner's rules for it.
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    off: bool,
    pub everyone: bool,
    each: u64,
    total: u64,
    /// ranks from before there was storage have been given it
    ranked: bool,
    /// who gave something to someone who wasn't here: key, names
    news: BTreeMap<String, Vec<String>>,
    /// shelves with files that somebody has opened: the room and the piece
    shelves: BTreeMap<String, (String, u32)>,
}
impl Default for Rules {
    fn default() -> Rules {
        Rules { off: false, everyone: false, each: 1_000_000_000, total: 10_000_000_000, ranked: false, news: BTreeMap::new(), shelves: BTreeMap::new() }
    }
}

#[derive(Default)]
pub struct Storage {
    all: BTreeMap<String, BTreeMap<String, Kept>>,
    /// files that are on their way in
    busy: HashSet<(String, String)>,
    /// when someone was last told that somebody shares with them
    told: HashMap<(String, String), Vec<Instant>>,
    /// who opened which shelf, when, and whether they may add to it
    passes: HashMap<(String, String), (Instant, bool)>,
    swept: u64,
}

pub fn human(n: u64) -> String {
    match n {
        0..=999_999 => format!("{} KB", n.div_ceil(1000)),
        1_000_000..=999_999_999 => format!("{:.0} MB", n as f64 / 1e6),
        _ => format!("{:.1} GB", n as f64 / 1e9).replace(".0 ", " "),
    }
}
/// `500MB`, `2GB` or `1.5 tb` in bytes.
fn bytes(s: &str) -> Option<u64> {
    let s: String = s.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    let (n, k) = ["kb", "mb", "gb", "tb"].iter().zip([1e3, 1e6, 1e9, 1e12]).find_map(|(u, k)| Some((s.strip_suffix(u)?, k)))?;
    n.parse::<f64>().ok().filter(|n| *n > 0.0 && n * k <= 1e15).map(|n| (n * k) as u64)
}
fn free_on(p: &std::path::Path) -> u64 {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(p.as_os_str().as_bytes()) else { return 0 };
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        // the types differ between machines
        #[allow(clippy::unnecessary_cast)]
        if libc::statvfs(c.as_ptr(), &mut s) == 0 { s.f_bavail as u64 * s.f_frsize as u64 } else { 0 }
    }
}
fn no(why: &str) -> Reply {
    Reply::No { why: why.into() }
}

impl Rules {
    /// Those who gave someone a file while they were out.
    pub fn given_to(&self, key: &str) -> Vec<String> {
        self.news.get(key).cloned().unwrap_or_default()
    }
}

impl State {
    fn store_dir(&self) -> PathBuf {
        self.path.with_extension("storage")
    }
    fn store_file(&self, by: &str, id: &str) -> PathBuf {
        self.store_dir().join(by).join(id)
    }
    fn save_store(&self, by: &str) -> bool {
        let dir = self.store_dir().join(by);
        let Some(m) = self.storage.all.get(by) else { return true };
        std::fs::create_dir_all(&dir).is_ok() && serde_json::to_string(m).is_ok_and(|t| homes::put(&dir.join("list.json"), &t).is_ok())
    }
    pub fn load_storage(&mut self) {
        if !self.world.store.ranked {
            self.world.store.ranked = true;
            self.world.ranks.allow_too(&["admin", "builder"], "storage");
            self.dirty = true;
        }
        for d in std::fs::read_dir(self.store_dir()).into_iter().flatten().flatten() {
            let key = d.file_name().to_string_lossy().into_owned();
            let Ok(t) = std::fs::read_to_string(d.path().join("list.json")) else { continue };
            match serde_json::from_str::<BTreeMap<String, Kept>>(&t) {
                Ok(m) => {
                    // what no list knows of was being removed when we stopped
                    for f in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
                        let n = f.file_name().to_string_lossy().into_owned();
                        if id_ok(&n) && !m.contains_key(&n) {
                            let _ = std::fs::remove_file(f.path());
                        }
                    }
                    self.storage.all.insert(key, m);
                }
                Err(e) => eprintln!("storage of {}: {e}", tag(&key)),
            }
        }
    }
    /// Files that never came to an end make room again.
    pub fn sweep_storage(&mut self) {
        let t = now();
        if t < self.storage.swept + 3600 {
            return;
        }
        self.storage.swept = t;
        let old: Vec<(String, String)> = self.storage.all.iter().flat_map(|(k, m)| m.iter().filter(|(_, i)| !i.whole && i.time + WAIT < t).map(move |(id, _)| (k.clone(), id.clone()))).filter(|x| !self.storage.busy.contains(x)).collect();
        for (by, id) in old {
            self.drop_files(&by, &[id]);
        }
        self.storage.told.retain(|_, v| v.iter().any(|t| t.elapsed() < Duration::from_secs(60)));
        self.storage.passes.retain(|_, p| p.0.elapsed() < PASS);
    }

    fn used_by(&self, key: &str) -> u64 {
        self.storage.all.get(key).map_or(0, |m| m.values().map(|i| i.size).sum())
    }
    fn used_all(&self) -> u64 {
        self.storage.all.values().flat_map(|m| m.values()).map(|i| i.size).sum()
    }
    pub fn may_keep(&self, key: &str) -> bool {
        !self.world.store.off && self.may(key, "storage")
    }
    fn room_of(&self, key: &str) -> Room {
        let each = if self.is_owner(key) { 0 } else { self.world.store.each };
        Room { world: self.world.name.clone(), may: self.may_keep(key), used: self.used_by(key), each, staff: self.may(key, "order"), shelves: self.shelves_of(key), adds: false }
    }
    /// Why something of this size can't be put in.
    fn no_room(&self, key: &str, size: u64) -> Option<String> {
        let r = &self.world.store;
        if r.off {
            return Some("storage is off in this world".into());
        }
        if !self.may_keep(key) {
            return Some("this world's owner hasn't given you storage".into());
        }
        if self.storage.all.get(key).is_some_and(|m| m.len() >= FILES_MAX) {
            return Some(format!("you have {FILES_MAX} files and folders here, and that is as many as can be"));
        }
        if !self.is_owner(key) && self.used_by(key) + size > r.each {
            return Some(format!("you can have {} here, and use {}", human(r.each), human(self.used_by(key))));
        }
        if self.used_all() + size > r.total {
            return Some("this world's storage is full".into());
        }
        let _ = std::fs::create_dir_all(self.store_dir());
        (free_on(&self.store_dir()) < size.saturating_add(LEAVE)).then(|| "the server's disk is full".into())
    }

    fn drop_files(&mut self, by: &str, ids: &[String]) -> bool {
        let Some(m) = self.storage.all.get_mut(by) else { return true };
        m.retain(|id, _| !ids.contains(id));
        // first off the list: a file without a name is found and removed,
        // a name without a file is a riddle
        let ok = self.save_store(by);
        for id in ids.iter().filter(|i| id_ok(i)) {
            let _ = std::fs::remove_file(self.store_file(by, id));
        }
        ok
    }
    /// May they have it? Then what is known of it.
    fn may_get(&self, key: &str, by: &str, id: &str) -> Option<&Kept> {
        self.storage.all.get(by)?.get(id).filter(|i| i.whole && (by == key || i.with.contains_key(key) || i.public.is_some() || i.shelves.keys().any(|s| self.pass(key, s).is_some())))
    }
    /// May they look at this shelf, and add to it? It has to be there still.
    fn pass(&self, key: &str, shelf: &str) -> Option<bool> {
        if let Some(c) = self.world.clubs.by_shelf(shelf) {
            return (self.world.clubs.rank(c, key) > 0).then_some(true);
        }
        self.storage.passes.get(&(key.to_string(), shelf.to_string())).filter(|p| p.0.elapsed() < PASS).map(|p| p.1)
    }
    fn shelf_there(&self, shelf: &str) -> Option<&(String, u32)> {
        self.world.store.shelves.get(shelf).filter(|(room, piece)| self.world.rooms.get(room).is_none_or(|r| r.furniture.iter().any(|f| f.id == *piece && f.kind == "fileshelf")))
    }
    fn shelf_is(&self, shelf: &str) -> bool {
        self.shelf_there(shelf).is_some() || self.world.clubs.by_shelf(shelf).is_some()
    }
    /// What was put on it stays with whoever put it there, but is off it:
    /// what one person has there, or all.
    pub fn off_shelf(&mut self, shelf: &str, key: Option<&str>) {
        let mut touched = vec![];
        for (by, m) in self.storage.all.iter_mut().filter(|(by, _)| key.is_none_or(|k| k == *by)) {
            for i in m.values_mut().filter(|i| i.shelves.contains_key(shelf)) {
                i.shelves.remove(shelf);
                i.since.remove(shelf);
                touched.push(by.clone());
            }
        }
        touched.dedup();
        for by in touched {
            self.save_store(&by);
        }
    }
    fn shelf_place(&self, shelf: &str) -> String {
        match self.shelf_there(shelf) {
            Some((room, _)) if self.is_outside(room) => "outside".into(),
            Some((room, _)) => room.clone(),
            None => self.world.clubs.by_shelf(shelf).map_or("gone".into(), |c| format!("club {c}")),
        }
    }
    fn shelves_of(&self, key: &str) -> Vec<(String, String)> {
        let all: BTreeSet<&String> = self.storage.all.get(key).into_iter().flat_map(|m| m.values()).flat_map(|i| i.shelves.keys()).collect();
        let clubs = self.world.clubs.shelves(key);
        let mut v: Vec<(String, String)> = all.into_iter().filter(|s| !clubs.iter().any(|c| c.0 == **s)).map(|s| (s.clone(), self.shelf_place(s))).collect();
        v.extend(clubs);
        v
    }
    /// Someone stands before a shelf with files. Who can go in can look.
    pub fn open_files(&mut self, id: u32, piece: u32) {
        let (room, key) = { let c = &self.clients[&id]; (c.room.clone(), c.player.key.clone()) };
        if !self.world.rooms.get(&room).is_some_and(|r| r.furniture.iter().any(|f| f.id == piece && f.kind == "fileshelf")) {
            return;
        }
        let known = self.world.store.shelves.iter().find(|(_, s)| **s == (room.clone(), piece)).map(|s| s.0.clone());
        let shelf = known.unwrap_or_else(|| {
            let n = nonce()[..16].to_string();
            self.world.store.shelves.insert(n.clone(), (room.clone(), piece));
            self.dirty = true;
            n
        });
        let adds = self.builds_here(id);
        self.storage.passes.insert((key, shelf.clone()), (Instant::now(), adds));
        self.tell(id, &S2C::Files { place: self.shelf_place(&shelf), shelf });
    }
    fn store_list(&self, key: &str, which: Which, shelf: Option<&str>) -> Vec<Item> {
        let item = |by: &String, id: &String, i: &Kept| {
            let mine = by == key;
            let got = if i.whole { i.size } else { std::fs::metadata(self.store_file(by, id)).map_or(0, |m| m.len()) };
            Item {
                id: id.clone(),
                by: by.clone(),
                name: self.world.order.name_of(by),
                size: i.size,
                got,
                time: match which { _ if shelf.is_some() => i.since.get(shelf.unwrap_or_default()), Which::Mine => None, Which::Given => i.since.get(key), Which::Everyone => i.since.get("") }.copied().unwrap_or(i.time),
                meta: match which { Which::Mine => i.meta.clone(), Which::Given => i.with.get(key).cloned().unwrap_or_default(), Which::Everyone => String::new() },
                public: match shelf { Some(s) => i.shelves.get(s).cloned(), None => i.public.clone().filter(|_| which != Which::Given) },
                shelves: if mine { i.shelves.keys().cloned().collect() } else { vec![] },
                with: if mine { i.with.keys().map(|k| (k.clone(), self.world.order.name_of(k))).collect() } else { vec![] },
            }
        };
        let all = |f: &dyn Fn(&String, &Kept) -> bool| self.storage.all.iter().filter(|(by, _)| !self.world.bans.contains(by)).flat_map(|(by, m)| m.iter().map(move |(id, i)| (by, id, i))).filter(|(by, _, i)| i.whole && f(by, i)).take(20_000).map(|(by, id, i)| item(by, id, i)).collect();
        if let Some(s) = shelf {
            return all(&|_, i| i.shelves.contains_key(s));
        }
        match which {
            Which::Mine => self.storage.all.get(key).into_iter().flatten().map(|(id, i)| item(&key.to_string(), id, i)).collect(),
            Which::Given => all(&|by, i| by != key && i.with.contains_key(key)),
            Which::Everyone => all(&|_, i| i.public.is_some()),
        }
    }

    /// Tell someone that somebody shares with them, now or when they come.
    fn tell_given(&mut self, by: &str, name: &str, to: &str, id: &str, meta: &str) {
        // a few in a row are told one by one, a flood is not
        let v = self.storage.told.entry((by.to_string(), to.to_string())).or_default();
        v.retain(|t| t.elapsed() < Duration::from_secs(60));
        if v.len() >= 3 {
            return;
        }
        v.push(Instant::now());
        let here: Vec<(u32, bool)> = self.clients.values().filter(|c| c.player.key == to && c.sock.is_some()).map(|c| (c.player.id, c.real >= 10)).collect();
        for (n, new) in &here {
            if *new {
                self.tell(*n, &S2C::Given { by: by.into(), name: name.into(), id: id.into(), meta: meta.into() });
            } else {
                self.info(*n, &format!("{name} shares a file with you. A newer Dialtone shows it, in Storage."));
            }
        }
        if here.is_empty() {
            let news = &mut self.world.store.news;
            if news.len() < 500 || news.contains_key(to) {
                let v = news.entry(to.into()).or_default();
                if v.len() < 10 && !v.iter().any(|n| n == name) {
                    v.push(name.into());
                    self.dirty = true;
                }
            }
        }
    }
    pub fn tell_store_news(&mut self, id: u32) {
        let key = self.clients[&id].player.key.clone();
        if let Some(v) = self.world.store.news.remove(&key) {
            self.dirty = true;
            if self.clients[&id].real >= 10 {
                self.tell(id, &S2C::Given { by: String::new(), name: v.join(", "), id: String::new(), meta: String::new() });
            } else {
                self.info(id, &format!("While you were out, {} shared files with you. A newer Dialtone shows them, in Storage.", v.join(", ")));
            }
        }
    }

    /// Answer what needs no file.
    fn store_ask(&mut self, key: &str, name: &str, ask: Ask) -> Reply {
        match ask {
            Ask::Set { id, meta, with, public, shelves, quiet } => {
                let sealed = |t: &String| t.len() <= META_MAX && !t.is_empty() && t.bytes().all(|b| b.is_ascii_hexdigit());
                if with.as_ref().is_some_and(|w| w.len() > PEOPLE_MAX || w.iter().any(|(k, g)| k.len() != 64 || unhex(k).is_none() || !sealed(g))) {
                    return no("a file can be shared with up to 100 people");
                }
                let fine = |p: &Public| proto::cabinet::path_ok(&p.name) && p.size <= FILE_MAX && (p.key.is_empty() || (p.key.len() == 64 && unhex(&p.key).is_some()));
                if meta.as_ref().is_some_and(|m| !sealed(m)) || public.as_ref().is_some_and(|p| p.len() > 1 || !p.iter().all(fine)) {
                    return no("that doesn't fit");
                }
                if let Some(v) = &shelves {
                    if v.len() > SHELVES_MAX || !v.iter().all(|(s, p)| shelf_ok(s) && fine(p)) {
                        return no("that doesn't fit");
                    }
                    let had = |s: &String| self.storage.all.get(key).and_then(|m| m.get(&id)).is_some_and(|i| i.shelves.contains_key(s));
                    if !v.iter().all(|(s, _)| had(s) || self.pass(key, s) == Some(true) && self.shelf_is(s)) {
                        return no("only those who build where the shelf stands can add to it. Open it there first");
                    }
                }
                let Some(i) = self.storage.all.get_mut(key).and_then(|m| m.get_mut(&id)) else { return no("it is gone") };
                let was = i.clone();
                if let Some(m) = meta {
                    i.meta = m;
                }
                let mut new = vec![];
                if let Some(w) = with {
                    let w: BTreeMap<String, String> = w.into_iter().filter(|(k, _)| k != key).collect();
                    new = w.keys().filter(|k| !i.with.contains_key(*k)).cloned().collect();
                    i.with = w;
                }
                if let Some(p) = public {
                    i.public = p.into_iter().next();
                }
                if let Some(v) = shelves {
                    i.shelves = v.into_iter().collect();
                }
                let has: BTreeSet<String> = i.with.keys().chain(i.shelves.keys()).cloned().chain(i.public.is_some().then(String::new)).collect();
                i.since.retain(|k, _| has.contains(k));
                for k in has {
                    i.since.entry(k).or_insert_with(now);
                }
                let now_is = i.clone();
                if !self.save_store(key) {
                    self.storage.all.get_mut(key).unwrap().insert(id, was);
                    return no("the server could not write it down");
                }
                for k in new.iter().filter(|_| !quiet) {
                    self.tell_given(key, name, k, &id, now_is.with.get(k).map_or("", |m| m));
                }
                Reply::Done
            }
            Ask::Drop { ids } => if self.drop_files(key, &ids) { Reply::Done } else { no("the server could not write it down") },
            Ask::Hide { by, id, shelf: Some(s) } => {
                if self.pass(key, &s) != Some(true) {
                    return no("only those who build where the shelf stands can do that");
                }
                if by != key && self.world.clubs.by_shelf(&s).is_some_and(|c| self.world.clubs.rank(c, key) < proto::clubs::OFFICER) {
                    return no("only officers of the club can take down what others put there");
                }
                let Some(i) = self.storage.all.get_mut(&by).and_then(|m| m.get_mut(&id)) else { return no("it is gone") };
                i.shelves.remove(&s);
                i.since.remove(&s);
                if self.save_store(&by) { Reply::Done } else { no("the server could not write it down") }
            }
            Ask::Hide { by, id, shelf: None } => {
                if !self.may(key, "order") || (by != key && self.level(&by) <= self.level(key)) {
                    return no("your rank here doesn't allow that");
                }
                let Some(i) = self.storage.all.get_mut(&by).and_then(|m| m.get_mut(&id)) else { return no("it is gone") };
                let what = i.public.take().map_or_else(String::new, |p| clean_text(&p.name, 60));
                i.since.remove("");
                let ok = self.save_store(&by);
                let whose = self.world.order.name_of(&by);
                self.note(name, format!("took down \"{what}\", which {whose} showed everyone"));
                if ok { Reply::Done } else { no("the server could not write it down") }
            }
            Ask::Who { name } => self.whom(&name).map_or_else(|why| Reply::No { why }, |(key, name)| Reply::Person { key, name }),
            _ => no("that came at the wrong time"),
        }
    }

    /// `/storage`, for everyone, and with more for the owner.
    pub fn storage_command(&mut self, id: u32, key: &str, rest: &str) {
        let r = &self.world.store;
        let each = if self.is_owner(key) { "as much as there is".into() } else { human(r.each) };
        if rest.is_empty() {
            self.info(id, &if self.may_keep(key) { format!("Storage: you use {} and can have {each}. Open it from the Dial menu, or in Files.", human(self.used_by(key))) } else if r.off { "Storage is off in this world.".into() } else { "This world's owner hasn't given you storage. What others share with you is in Storage, in the Dial menu.".into() });
            if self.is_owner(key) {
                self.info(id, &format!("All together: {} of {}, {} each, for {}.", human(self.used_all()), human(r.total), human(r.each), if r.off { "nobody (off)" } else if r.everyone { "everyone" } else { "ranks that allow it" }));
                self.info(id, "/storage all  /storage ranks  /storage off  /storage each 2GB  /storage total 50GB  /storage who  /storage clear NAME");
            }
            return;
        }
        if !self.is_owner(key) {
            return self.info(id, "Only the world's owner can do that.");
        }
        let (verb, arg) = rest.split_once(' ').unwrap_or((rest, ""));
        let r = &mut self.world.store;
        let said = match (verb, bytes(arg)) {
            ("all", _) => {
                (r.off, r.everyone) = (false, true);
                format!("Everyone who comes here can keep files now, {} each.", human(r.each))
            }
            ("ranks", _) => {
                (r.off, r.everyone) = (false, false);
                "Only ranks with \"storage\" can put files in now: /rank allow RANK storage. What is there stays.".into()
            }
            ("off", _) => {
                r.off = true;
                "Nobody can put files in now. What is there stays, and can still be fetched. /storage ranks turns it on again.".into()
            }
            ("each", Some(n)) => {
                r.each = n;
                format!("Each person can have {} now.", human(n))
            }
            ("total", Some(n)) => {
                r.total = n;
                let free = free_on(self.path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(std::path::Path::new(".")));
                format!("All together can have {} now. The disk has {} free, of which {} is always left.", human(n), human(free), human(LEAVE))
            }
            ("each" | "total", None) => format!("Usage: /storage {verb} 2GB"),
            ("who", _) => {
                let mut v: Vec<(u64, String)> = self.storage.all.keys().map(|k| (self.used_by(k), self.world.order.name_of(k))).filter(|x| x.0 > 0).collect();
                v.sort_by(|a, b| b.cmp(a));
                if v.is_empty() { "Nobody keeps anything here.".into() } else { v.iter().take(15).map(|(n, k)| format!("{k}: {}", human(*n))).collect::<Vec<_>>().join(", ") }
            }
            ("clear", _) if !arg.is_empty() => {
                let (who, yes) = arg.strip_suffix(" yes").map_or((arg, false), |a| (a, true));
                match self.whom(who.trim()) {
                    Err(e) => e,
                    Ok((k, n)) => {
                        let ids: Vec<String> = self.storage.all.get(&k).map(|m| m.keys().cloned().collect()).unwrap_or_default();
                        if ids.is_empty() {
                            format!("{n} keeps nothing here.")
                        } else if yes {
                            self.drop_files(&k, &ids);
                            self.note_by(id, format!("removed everything {n} kept in storage"));
                            format!("All that {n} kept here is gone.")
                        } else {
                            format!("{n} keeps {} here. Type /storage clear {who} yes to delete all of it for good.", human(self.used_by(&k)))
                        }
                    }
                }
            }
            _ => "Usage: /storage all, ranks, off, each 2GB, total 50GB, who, or clear NAME".into(),
        };
        self.save();
        for c in self.clients.keys().copied().collect::<Vec<_>>() {
            self.tell(c, &self.role(c));
        }
        self.info(id, &said);
    }
    pub fn storage_status(&self) -> serde_json::Value {
        let r = &self.world.store;
        serde_json::json!({ "on": !r.off, "everyone": r.everyone && !r.off, "each": human(r.each), "total": human(r.total), "used": human(self.used_all()) })
    }
}

/// Answer one question of someone's Storage window, with the file that goes
/// with it. An error ends the talk.
pub fn answer(state: &Mutex<State>, key: &str, name: &str, ask: Ask, sealer: &mut Sealer, opener: &mut Opener, rd: &mut BufReader<TcpStream>, out: &mut TcpStream) -> std::io::Result<()> {
    let say = |sealer: &mut Sealer, out: &mut TcpStream, reply: Reply| sealer.send(out, &S2C::Store { reply });
    match ask {
        Ask::List { which } => {
            let (items, room) = { let st = state.lock().unwrap(); (st.store_list(key, which, None), st.room_of(key)) };
            send_list(items, room, sealer, out)
        }
        Ask::Shelf { shelf } => {
            let r = { let st = state.lock().unwrap(); st.pass(key, &shelf).filter(|_| st.shelf_is(&shelf)).map(|adds| (st.store_list(key, Which::Everyone, Some(&shelf)), Room { adds: adds && st.may_keep(key), ..st.room_of(key) })) };
            match r {
                Some((items, room)) => send_list(items, room, sealer, out),
                None => say(sealer, out, no("open the shelf where it stands first")),
            }
        }
        Ask::New { id, size, meta } => {
            {
                let mut st = state.lock().unwrap();
                let bad = !id_ok(&id) || (size != 0 && !locked_ok(size)) || meta.len() > META_MAX || unhex(&meta).is_none();
                let why = if bad { Some("a file can have up to 2 GB".into()) } else if st.storage.all.get(key).is_some_and(|m| m.contains_key(&id)) { Some("that is there already".into()) } else { st.no_room(key, size) };
                if let Some(why) = why {
                    drop(st);
                    return say(sealer, out, Reply::No { why });
                }
                st.storage.all.entry(key.into()).or_default().insert(id.clone(), Kept { size, time: now(), meta, public: None, with: BTreeMap::new(), since: BTreeMap::new(), shelves: BTreeMap::new(), whole: size == 0 });
                if !st.save_store(key) {
                    st.storage.all.get_mut(key).unwrap().remove(&id);
                    drop(st);
                    return say(sealer, out, no("the server could not write it down"));
                }
            }
            if size == 0 { say(sealer, out, Reply::Done) } else { take_in(state, key, &id, sealer, opener, rd, out) }
        }
        Ask::More { id } => take_in(state, key, &id, sealer, opener, rd, out),
        Ask::Get { by, id, at, parts } => {
            let file = {
                let st = state.lock().unwrap();
                st.may_get(key, &by, &id).map(|i| (st.store_file(&by, &id), i.size))
            };
            let Some((path, size)) = file else { return say(sealer, out, no("it is gone, or no longer shared with you")) };
            let from = at.saturating_mul(LOCKED_PART as u64).min(size);
            let bytes = (parts.min(PARTS_MAX) as u64 * LOCKED_PART as u64).min(size - from);
            let mut f = match std::fs::File::open(&path).and_then(|mut f| f.seek(SeekFrom::Start(from)).map(|_| f)) {
                Ok(f) if f.metadata().is_ok_and(|m| m.len() == size) => f,
                _ => return say(sealer, out, no("the server can't read it")),
            };
            say(sealer, out, Reply::Here { bytes })?;
            let mut left = bytes as usize;
            let mut buf = vec![0; LOCKED_PART];
            while left > 0 {
                let n = left.min(LOCKED_PART);
                f.read_exact(&mut buf[..n])?;
                sealer.send_frame(out, &buf[..n])?;
                left -= n;
            }
            out.flush()
        }
        ask => {
            let r = state.lock().unwrap().store_ask(key, name, ask);
            say(sealer, out, r)
        }
    }
}

fn send_list(items: Vec<Item>, room: Room, sealer: &mut Sealer, out: &mut TcpStream) -> std::io::Result<()> {
    let pages = pages(items);
    let n = pages.len();
    for (i, items) in pages.into_iter().enumerate() {
        sealer.send(out, &S2C::Store { reply: Reply::List { items, more: i + 1 < n, room: room.clone() } })?;
    }
    Ok(())
}

/// Take in a file, or the rest of one.
fn take_in(state: &Mutex<State>, key: &str, id: &str, sealer: &mut Sealer, opener: &mut Opener, rd: &mut BufReader<TcpStream>, out: &mut TcpStream) -> std::io::Result<()> {
    let me = (key.to_string(), id.to_string());
    let (path, size) = {
        let mut st = state.lock().unwrap();
        let why = match st.storage.all.get(key).and_then(|m| m.get(id)) {
            None => Some("it is gone"),
            Some(i) if i.whole => Some("all of it is here already"),
            _ if st.world.store.off => Some("storage is off in this world"),
            _ if st.storage.busy.contains(&me) => Some("it is on its way already. Wait a minute and try again"),
            _ => None,
        };
        if let Some(why) = why {
            drop(st);
            return sealer.send(out, &S2C::Store { reply: no(why) });
        }
        st.storage.busy.insert(me.clone());
        (st.store_file(key, id), st.storage.all[key][id].size)
    };
    let r = take_parts(&path, size, sealer, opener, rd, out);
    let mut st = state.lock().unwrap();
    st.storage.busy.remove(&me);
    r?;
    let there = st.storage.all.get_mut(key).and_then(|m| m.get_mut(id));
    let reply = match there {
        None => {
            let _ = std::fs::remove_file(&path);
            no("it was removed while it was on its way")
        }
        Some(i) => {
            (i.whole, i.time) = (true, now());
            if st.save_store(key) { Reply::Done } else { no("the server could not write it down") }
        }
    };
    drop(st);
    sealer.send(out, &S2C::Store { reply })
}
fn take_parts(path: &std::path::Path, size: u64, sealer: &mut Sealer, opener: &mut Opener, rd: &mut BufReader<TcpStream>, out: &mut TcpStream) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(path)?;
    // a part that only came half is sent again
    let len = f.metadata()?.len().min(size);
    let mut at = if len == size { size } else { len - len % LOCKED_PART as u64 };
    f.set_len(at)?;
    f.seek(SeekFrom::Start(at))?;
    sealer.send(out, &S2C::Store { reply: Reply::Go { at } })?;
    while at < size {
        let b = opener.recv_frame(rd)?;
        if b.len() as u64 != (size - at).min(LOCKED_PART as u64) {
            return Err(std::io::Error::other("out of step"));
        }
        f.write_all(&b)?;
        at += b.len() as u64;
    }
    f.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn amounts() {
        assert_eq!([bytes("2GB"), bytes("1.5 tb"), bytes("500mb"), bytes("5"), bytes("-1gb"), bytes("xgb"), bytes("9e9gb"), bytes("")], [Some(2_000_000_000), Some(1_500_000_000_000), Some(500_000_000), None, None, None, None, None]);
        assert_eq!([human(0), human(1), human(1_000_000_000), human(1_500_000_000), human(310_000_000)], ["0 KB", "1 KB", "1 GB", "1.5 GB", "310 MB"]);
        assert!(free_on(&std::env::temp_dir()) > 0);
    }
}
