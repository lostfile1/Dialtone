//! Filing cabinets: what is in them, who they belong to, and the talk with
//! each person's `dtsync`.
//!
//! Each cabinet is a small list of its own (`world.cabinets/ID.json`),
//! written out before a change is confirmed, next to a folder of its
//! contents named by their hashes.

use super::*;
use proto::cabinet::*;
use proto::lock::{LockView, GRANT_MAX, META_MAX, ROSTER_MAX, SEAL};

#[derive(Serialize, Deserialize, Clone)]
struct Kept {
    #[serde(flatten)]
    now: Entry,
    /// earlier versions, newest first
    #[serde(default)]
    old: Vec<Old>,
}

/// A lock, of which we only hold sealed pieces.
#[derive(Serialize, Deserialize, Clone)]
struct Lock {
    epoch: u32,
    roster: String,
    /// the key, sealed for each person
    grants: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Cabinet {
    name: String,
    by: String,
    by_name: String,
    open: bool,
    /// keys and names, whoever set it up among them
    people: Vec<(String, String)>,
    /// the room and piece of furniture it stands in
    at: Option<(String, u32)>,
    files: BTreeMap<String, Kept>,
    /// changes with every change to the files
    mark: String,
    #[serde(default)]
    lock: Option<Lock>,
    /// it is a calendar: the same thing in other clothes
    #[serde(default)]
    cal: bool,
}

/// Furniture that holds shared files.
pub fn holds(kind: &str) -> bool {
    matches!(kind, "cabinet" | "calendar")
}

/// Hash, size and, if locked, the sealed description of a new version.
type New = (String, u64, Option<String>);

fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn sealed(s: &str, max: usize) -> bool {
    s.len() <= max && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b':')
}

impl Cabinet {
    fn has(&self, key: &str) -> bool {
        self.people.iter().any(|p| p.0 == key)
    }
    /// Every version kept: what it is called and how big it is.
    fn blobs(&self) -> HashMap<&str, u64> {
        let now = self.files.values().filter_map(|k| Some((k.now.hash.as_deref()?, k.now.size)));
        now.chain(self.files.values().flat_map(|k| &k.old).map(|o| (o.hash.as_str(), o.size))).collect()
    }
    fn size(&self) -> u64 {
        self.blobs().values().sum()
    }
    fn lock_for(&self, key: &str) -> Option<LockView> {
        let l = self.lock.as_ref()?;
        Some(LockView { from: self.by.clone(), epoch: l.epoch, grant: l.grants.get(key).cloned().unwrap_or_default(), roster: l.roster.clone() })
    }
    fn put_out(&mut self, key: &str) {
        self.people.retain(|p| p.0 != key);
        if let Some(l) = &mut self.lock {
            l.grants.remove(key);
        }
        self.mark = nonce();
    }
    /// Put a new version (or none) in place of the present one.
    fn change(&mut self, path: &str, new: Option<New>, by: &str) -> u64 {
        let k = self.files.entry(path.into()).or_insert_with(|| Kept { now: Entry { path: path.into(), hash: None, size: 0, time: 0, by: String::new(), n: 0, meta: None }, old: vec![] });
        if let Some(h) = k.now.hash.take() {
            k.old.retain(|o| o.hash != h);
            k.old.insert(0, Old { hash: h, size: k.now.size, time: k.now.time, by: std::mem::take(&mut k.now.by), meta: k.now.meta.clone() });
        }
        // a removed file keeps its description: it says what was removed
        let (hash, size, meta) = new.map_or((None, 0, k.now.meta.take()), |(h, s, m)| (Some(h), s, m));
        k.now = Entry { path: path.into(), hash, size, time: now(), by: by.into(), n: k.now.n + 1, meta };
        let n = k.now.n;
        self.tidy();
        self.mark = nonce();
        n
    }
    /// Let go of versions that are too many or too old, and of the oldest
    /// removed files when there are many.
    fn tidy(&mut self) {
        let long_ago = now().saturating_sub(OLD_SECS);
        for k in self.files.values_mut() {
            k.old.retain(|o| o.time > long_ago || k.now.time > long_ago);
            k.old.truncate(OLD_MAX);
        }
        let mut gone: Vec<(u64, String)> = self.files.iter().filter(|f| f.1.now.hash.is_none()).map(|f| (f.1.now.time, f.0.clone())).collect();
        gone.sort();
        for (_, p) in gone.iter().take(gone.len().saturating_sub(CAB_GONE)) {
            self.files.remove(p);
        }
    }
    /// Can a file go here?
    fn no_room_for(&self, path: &str) -> Option<&'static str> {
        // a locked cabinet's names mean nothing to us, so whether they get
        // along is for its people to see to
        if if self.lock.is_some() { !is_hash(path) } else { !path_ok(path) } {
            return Some("its name can't be used on every computer");
        }
        let live = self.files.values().filter(|k| k.now.hash.is_some());
        if live.clone().any(|k| clash(&k.now.path, path)) {
            return Some("there is a file where its folder should be, or the other way round");
        }
        if self.files.get(path).is_none_or(|k| k.now.hash.is_none()) && live.count() >= CAB_FILES {
            return Some("the cabinet holds as many files as it can");
        }
        None
    }
}

impl State {
    fn cab_dir(&self) -> PathBuf {
        self.path.with_extension("cabinets")
    }
    fn blob(&self, id: &str, hash: &str) -> PathBuf {
        self.cab_dir().join(id).join(hash)
    }
    pub fn load_cabinets(&mut self) {
        for p in std::fs::read_dir(self.cab_dir()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")) {
            let Some(id) = p.file_stem().map(|s| s.to_string_lossy().into_owned()) else { continue };
            match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str::<Cabinet>(&s).map_err(|e| e.to_string())) {
                Ok(c) => {
                    self.cabs.insert(id.clone(), c);
                    self.sweep(&id);
                }
                // left alone, so that it can be mended by hand
                Err(e) => eprintln!("cabinet {} can't be read, so it stays shut: {e}", p.display()),
            }
        }
    }
    /// Write a cabinet's list out. Only then may a change be confirmed.
    fn save_cab(&self, id: &str) -> bool {
        let Some(c) = self.cabs.get(id) else { return false };
        let to = self.cab_dir().join(format!("{id}.json"));
        let tmp = to.with_extension("tmp");
        let write = || -> std::io::Result<()> {
            use std::io::Write;
            std::fs::create_dir_all(self.cab_dir().join(id))?;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&serde_json::to_vec(c).map_err(std::io::Error::other)?)?;
            f.sync_all()?;
            std::fs::rename(&tmp, &to)
        };
        write().map_err(|e| eprintln!("could not save a cabinet: {e}")).is_ok()
    }
    /// Change a cabinet and write it out, or leave it as it was.
    fn alter<T>(&mut self, id: &str, f: impl FnOnce(&mut Cabinet) -> T) -> Option<T> {
        let before = self.cabs.get(id)?.clone();
        let out = f(self.cabs.get_mut(id)?);
        if self.save_cab(id) {
            return Some(out);
        }
        self.cabs.insert(id.into(), before);
        None
    }
    /// Remove stored contents that no version needs any more.
    fn sweep(&self, id: &str) {
        let Some(c) = self.cabs.get(id) else { return };
        let used = c.blobs();
        for p in std::fs::read_dir(self.cab_dir().join(id)).into_iter().flatten().flatten() {
            let name = p.file_name().to_string_lossy().into_owned();
            // files still arriving belong to someone, unless we just started
            if !used.contains_key(name.as_str()) && (!name.starts_with("new-") || self.clients.is_empty() && self.next_id == 1) {
                let _ = std::fs::remove_file(p.path());
            }
        }
    }
    /// Make space by letting the oldest earlier versions go.
    fn space_for(&mut self, size: u64) -> bool {
        loop {
            let used: u64 = self.cabs.values().map(Cabinet::size).sum();
            if used + size <= self.shared_max {
                return true;
            }
            // is there any point? don't throw versions away for nothing
            let live: u64 = self.cabs.values().flat_map(|c| c.files.values()).filter(|k| k.now.hash.is_some()).map(|k| k.now.size).sum();
            if live + size > self.shared_max {
                return false;
            }
            let oldest = self.cabs.iter().flat_map(|(id, c)| c.files.iter().flat_map(move |(p, k)| k.old.last().map(|o| (o.time, id.clone(), p.clone())))).min();
            let Some((_, id, path)) = oldest else { return false };
            self.alter(&id, |c| c.files.get_mut(&path).map(|k| k.old.pop()));
            self.sweep(&id);
        }
    }
    fn runs(&self, id: &str, key: &str) -> bool {
        self.is_owner(key) || self.cabs.get(id).is_some_and(|c| c.by == key)
    }
    /// The cabinet in this piece of furniture.
    fn cab_at(&self, room: &str, piece: u32) -> Option<String> {
        self.cabs.iter().find(|(_, c)| c.at.as_ref().is_some_and(|a| a.0 == room && a.1 == piece)).map(|c| c.0.clone())
    }
    /// The piece, if it is a cabinet within reach.
    fn cab_near(&self, id: u32, piece: Option<u32>) -> Option<u32> {
        let p = &self.clients[&id].player;
        let near = |f: &&Furn| holds(&f.kind) && (f.x - p.x).abs() <= 2 && (f.y - p.y).abs() <= 2;
        self.room(id).furniture.iter().filter(near).filter(|f| piece.is_none_or(|p| p == f.id)).min_by_key(|f| (f.x - p.x).abs() + (f.y - p.y).abs()).map(|f| f.id)
    }
    /// Is this player standing at that cabinet?
    fn at_cab(&self, id: u32, cab: &str) -> bool {
        let at = self.cabs.get(cab).and_then(|c| c.at.clone());
        at.is_some_and(|(room, piece)| room == self.clients[&id].room && self.cab_near(id, Some(piece)).is_some())
    }

    /// A cabinet that is picked up keeps what is in it; whoever puts one
    /// down next gets the same one.
    pub fn cab_lifted(&mut self, id: u32, room: &str, piece: u32) {
        if let Some(cab) = self.cab_at(room, piece) {
            self.alter(&cab, |c| c.at = None);
            self.clients.get_mut(&id).unwrap().lifted = Some(cab);
        }
    }
    pub fn cab_placed(&mut self, id: u32, room: &str, piece: u32) {
        // the number may have belonged to a piece in a room since torn down
        if let Some(old) = self.cab_at(room, piece) {
            self.alter(&old, |c| c.at = None);
        }
        let Some(cab) = self.clients.get_mut(&id).unwrap().lifted.take() else { return };
        let cal = self.is_cal(room, piece);
        if self.cabs.get(&cab).is_some_and(|c| c.at.is_none() && c.cal == cal) {
            self.alter(&cab, |c| c.at = Some((room.into(), piece)));
        }
    }
    fn is_cal(&self, room: &str, piece: u32) -> bool {
        self.world.rooms.get(room).is_some_and(|r| r.furniture.iter().any(|f| f.id == piece && f.kind == "calendar"))
    }
    /// `/cabinet NAME`: set one up in the piece beside us, or rename it.
    pub fn name_cabinet(&mut self, id: u32, key: &str, name: &str) {
        let name = clean_text(name.trim(), 40);
        let Some(piece) = self.cab_near(id, None) else { return self.info(id, "Stand by a filing cabinet or calendar first. They are in the furniture list.") };
        if name.is_empty() {
            return self.info(id, "Give it a name: /cabinet NAME");
        }
        let room = self.clients[&id].room.clone();
        let cal = self.is_cal(&room, piece);
        if let Some(cab) = self.cab_at(&room, piece) {
            if !self.runs(&cab, key) {
                return self.info(id, "Only whoever set this up can rename it.");
            }
            self.alter(&cab, |c| (c.name = name.clone(), c.mark = nonce()));
            return self.info(id, &format!("This is now called {name}."));
        }
        if !self.builds_here(id) {
            return self.info(id, "Only someone who builds here can set up a cabinet.");
        }
        if self.cabs.len() >= CABS_MAX {
            return self.info(id, "This world has as many cabinets as it can hold.");
        }
        let cab = nonce()[..32].to_string();
        let me = self.clients[&id].player.name.clone();
        self.cabs.insert(cab.clone(), Cabinet { name: name.clone(), by: key.into(), by_name: me.clone(), open: false, people: vec![(key.into(), me)], at: Some((room, piece)), files: BTreeMap::new(), mark: nonce(), lock: None, cal });
        if !self.save_cab(&cab) {
            self.cabs.remove(&cab);
            return self.info(id, "This world could not store it.");
        }
        self.info(id, &if cal { format!("{name} is ready. K puts it in your own calendar, and P is for who shares it.") } else { format!("{name} is ready. K keeps its folder on your computer, and P is for who shares it.") });
        self.show_cabinet(id, key, piece, "");
    }

    pub fn show_cabinet(&self, id: u32, key: &str, piece: u32, mark: &str) {
        if self.cab_near(id, Some(piece)).is_none() {
            return;
        }
        let mut rest = vec![];
        let view = self.cab_at(&self.clients[&id].room, piece).map(|cab| {
            let c = &self.cabs[&cab];
            let (member, manage) = (c.has(key), self.runs(&cab, key));
            let inside = member || manage;
            View {
                name: c.name.clone(),
                by: c.by_name.clone(),
                manage,
                member,
                open: c.open,
                cal: c.cal,
                people: if inside { c.people.clone() } else { vec![] },
                lock: c.lock_for(key),
                files: if !inside {
                    Some(vec![])
                } else if c.mark == mark {
                    None
                } else {
                    let mut p = parts(c.files.values().map(|k| k.now.clone()).collect()).into_iter();
                    let first = p.next();
                    rest = p.map(|files| S2C::CabinetMore { id: cab.clone(), files }).collect();
                    first
                },
                mark: if inside { c.mark.clone() } else { String::new() },
                id: cab,
            }
        });
        let cal = self.is_cal(&self.clients[&id].room, piece);
        let spare = if view.is_none() && self.builds_here(id) { self.cabs.iter().filter(|(k, c)| c.cal == cal && c.at.as_ref().is_none_or(|a| !self.stands(a)) && self.runs(k, key)).map(|(k, c)| (k.clone(), c.name.clone())).collect() } else { vec![] };
        self.tell(id, &S2C::Cabinet { piece, view, spare });
        for m in rest {
            self.tell(id, &m);
        }
    }
    fn stands(&self, at: &(String, u32)) -> bool {
        // in a room that is put away it stands as it did
        self.away(&at.0) || self.world.rooms.get(&at.0).is_some_and(|r| r.furniture.iter().any(|f| f.id == at.1 && holds(&f.kind)))
    }
    /// A room goes by another name now.
    pub fn cab_moved(&mut self, from: &str, to: &str) {
        for cab in self.cabs.iter().filter(|c| c.1.at.as_ref().is_some_and(|a| a.0 == from)).map(|c| c.0.clone()).collect::<Vec<_>>() {
            self.alter(&cab, |c| if let Some(a) = &mut c.at { a.0 = to.into() });
        }
    }

    pub fn cab_msg(&mut self, id: u32, key: &str, msg: C2S) {
        match msg {
            C2S::Cabinet { piece, mark } => self.show_cabinet(id, key, piece, &mark),
            C2S::CabinetPut { piece, id: cab } => {
                let room = self.clients[&id].room.clone();
                let cal = self.is_cal(&room, piece);
                let free = self.cabs.get(&cab).is_some_and(|c| c.cal == cal && c.at.as_ref().is_none_or(|a| !self.stands(a)));
                if free && self.runs(&cab, key) && self.builds_here(id) && self.cab_near(id, Some(piece)).is_some() && self.cab_at(&room, piece).is_none() {
                    self.alter(&cab, |c| c.at = Some((room, piece)));
                }
                self.show_cabinet(id, key, piece, "");
            }
            C2S::CabinetOld { id: cab, path } => {
                let Some(c) = self.cabs.get(&cab).filter(|c| c.has(key) || self.runs(&cab, key)) else { return };
                let old = c.files.get(&path).map(|k| k.old.clone()).unwrap_or_default();
                self.tell(id, &S2C::CabinetOld { id: cab, path, old });
            }
            C2S::CabinetDo { id: cab, act } => {
                self.cab_act(id, key, &cab, act);
                if let Some((_, piece)) = self.cabs.get(&cab).and_then(|c| c.at.clone()) {
                    self.show_cabinet(id, key, piece, "");
                }
            }
            _ => {}
        }
    }

    fn cab_act(&mut self, id: u32, key: &str, cab: &str, act: Act) {
        let Some(c) = self.cabs.get(cab) else { return };
        let (runs, member) = (self.runs(cab, key), c.has(key));
        let me = self.clients[&id].player.name.clone();
        let (name, c_cal) = (c.name.clone(), c.cal);
        match act {
            Act::Join => {
                if c.lock.is_some() {
                    return self.info(id, "This cabinet is locked. Whoever locked it has to let you in.");
                }
                if member || !((c.open || runs) && self.at_cab(id, cab)) {
                    return;
                }
                if c.people.len() >= CAB_PEOPLE {
                    return self.info(id, "That cabinet has as many people as it can.");
                }
                self.alter(cab, |c| c.people.push((key.into(), me)));
            }
            // it always has someone to look after it
            Act::Leave if c.by == key => self.info(id, "You look after this cabinet. You can destroy it, but not leave it."),
            Act::Leave => {
                self.alter(cab, |c| c.put_out(key));
            }
            Act::GetBack { path, hash } => {
                if !member && !runs {
                    return;
                }
                let Some(o) = c.files.get(&path).and_then(|k| k.old.iter().find(|o| o.hash == hash)).cloned() else { return };
                if let Some(why) = c.no_room_for(&path) {
                    return self.info(id, &format!("That file can't come back: {why}."));
                }
                if self.alter(cab, |c| c.change(&path, Some((o.hash, o.size, o.meta)), &me)).is_some() {
                    self.sweep(cab);
                    self.info(id, "The file is back as it was. The version it replaced is kept too.");
                }
            }
            Act::Undo { path } => {
                let Some(first) = c.files.get(&path).map(|k| k.now.clone()).filter(|e| e.hash.is_none() && (member || runs)) else { return };
                let all: Vec<(String, Old)> = c.files.values().filter(|k| k.now.hash.is_none() && k.now.by == first.by && k.now.time.abs_diff(first.time) <= 300).filter_map(|k| Some((k.now.path.clone(), k.old.first()?.clone()))).collect();
                let back = self.alter(cab, |c| {
                    let fit: Vec<_> = all.into_iter().filter(|(p, o)| c.no_room_for(p).is_none() && c.change(p, Some((o.hash.clone(), o.size, o.meta.clone())), &me) > 0).collect();
                    fit.len()
                });
                if let Some(n) = back {
                    self.sweep(cab);
                    self.info(id, &format!("{n} removed file{} back.", if n == 1 { " is" } else { "s are" }));
                }
            }
            _ if !runs => self.info(id, "Only whoever set this cabinet up can do that."),
            Act::Lock { epoch, grants, roster } => {
                let next = c.lock.as_ref().map_or(1, |l| l.epoch + 1);
                let fresh = c.lock.is_some() || (c.files.is_empty() && c.people.len() == 1);
                let fine = c.by == key && fresh && epoch == next && sealed(&roster, ROSTER_MAX) && grants.iter().all(|g| c.has(&g.0) && sealed(&g.1, GRANT_MAX)) && grants.iter().any(|g| g.0 == key);
                if !fine {
                    return self.info(id, "This cabinet can't be locked like that. Only an empty one can.");
                }
                self.alter(cab, |c| {
                    let grants: BTreeMap<String, String> = grants.into_iter().collect();
                    c.people.retain(|p| grants.contains_key(&p.0));
                    c.lock = Some(Lock { epoch, roster, grants });
                    c.open = false;
                    c.mark = nonce();
                });
            }
            Act::Admit { key: k, grant, roster } => {
                let Some(p) = self.clients.values().find(|w| w.player.key == k).map(|w| (w.player.id, w.player.name.clone())) else { return };
                if c.by != key || c.lock.is_none() || c.has(&k) || c.people.len() >= CAB_PEOPLE || !sealed(&grant, GRANT_MAX) || !sealed(&roster, ROSTER_MAX) {
                    return;
                }
                self.alter(cab, |c| {
                    c.people.push((k.clone(), p.1));
                    if let Some(l) = &mut c.lock {
                        l.grants.insert(k, grant);
                        l.roster = roster;
                    }
                    c.mark = nonce();
                });
                self.info(p.0, &shares(&me, &name, "locked ", c_cal));
            }
            Act::Open { .. } | Act::Add { .. } if c.lock.is_some() => self.info(id, "This cabinet is locked. Whoever locked it has to let people in."),
            Act::Open { yes } => {
                self.alter(cab, |c| c.open = yes);
            }
            Act::Add { who } => {
                let Some(p) = self.clients.get(&who).map(|w| (w.player.key.clone(), w.player.name.clone())) else { return };
                if c.has(&p.0) || c.people.len() >= CAB_PEOPLE {
                    return;
                }
                self.alter(cab, |c| c.people.push(p));
                self.info(who, &shares(&me, &name, "", c_cal));
            }
            Act::Drop { key: k } => {
                if k == c.by {
                    return self.info(id, "Whoever set the cabinet up stays in it.");
                }
                self.alter(cab, |c| c.put_out(&k));
            }
            Act::Destroy => {
                self.cabs.remove(cab);
                let _ = std::fs::remove_file(self.cab_dir().join(format!("{cab}.json")));
                let _ = std::fs::remove_dir_all(self.cab_dir().join(cab));
                self.info(id, &format!("{name} is gone. Folders people kept are still on their computers."));
            }
        }
    }

    /// Everything `dtsync` can ask that needs no waiting.
    /// All that is in a cabinet, in as many messages as it takes.
    fn cab_lists(&self, key: &str, id: &str) -> Vec<Reply> {
        let c = &self.cabs[id];
        let parts = parts(c.files.values().map(|k| k.now.clone()).collect());
        let n = parts.len();
        parts.into_iter().enumerate().map(|(i, files)| Reply::List { mark: c.mark.clone(), name: c.name.clone(), files, more: i + 1 < n, lock: c.lock_for(key) }).collect()
    }
    fn cab_ask(&mut self, key: &str, name: &str, id: &str, ask: Ask) -> Vec<Reply> {
        if let (Ask::List { mark }, Some(c)) = (&ask, self.cabs.get(id).filter(|c| c.has(key))) {
            return if *mark == c.mark { vec![Reply::Same] } else { self.cab_lists(key, id) };
        }
        vec![self.cab_answer(key, name, id, ask)]
    }
    fn cab_answer(&mut self, key: &str, name: &str, id: &str, ask: Ask) -> Reply {
        let no = |why: &str| Reply::No { why: why.into() };
        let Some(c) = self.cabs.get(id).filter(|c| c.has(key)) else { return Reply::Shut };
        match ask {
            Ask::List { .. } => Reply::Same,
            Ask::Fetch { hash, at } => {
                use std::io::{Read, Seek, SeekFrom};
                // only what this very cabinet holds, so the name is safe
                if !c.blobs().contains_key(hash.as_str()) {
                    return Reply::Changed;
                }
                let read = || -> std::io::Result<Vec<u8>> {
                    let mut f = std::fs::File::open(self.blob(id, &hash))?;
                    f.seek(SeekFrom::Start(at))?;
                    let mut v = vec![];
                    f.take(FILE_CHUNK as u64).read_to_end(&mut v)?;
                    Ok(v)
                };
                read().map_or_else(|_| no("this world can't read it"), |v| Reply::Piece { data: hex(&v) })
            }
            Ask::Store { path, base, hash, size, meta, epoch } => {
                if let Some(r) = self.may_store(id, &path, &base, &hash, size, &meta, epoch) {
                    return r;
                }
                if self.cabs[id].blobs().get(hash.as_str()) == Some(&size) {
                    return self.commit(id, &path, (hash, size, meta), name);
                }
                if self.space_for(size) { Reply::Ready } else { no("this world has no more space for shared files") }
            }
            Ask::Remove { path, base } => {
                if c.files.get(&path).and_then(|k| k.now.hash.as_ref()) != Some(&base) {
                    return Reply::Changed;
                }
                match self.alter(id, |c| c.change(&path, None, name)) {
                    Some(n) => {
                        self.sweep(id);
                        Reply::Stored { n }
                    }
                    None => no("this world could not write it down"),
                }
            }
            Ask::Chunk { .. } => no("that came at the wrong time"),
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn may_store(&self, id: &str, path: &str, base: &Option<String>, hash: &str, size: u64, meta: &Option<String>, epoch: u32) -> Option<Reply> {
        let c = &self.cabs[id];
        match (&c.lock, meta) {
            (None, None) => {}
            (Some(l), Some(m)) if sealed(m, META_MAX) => {
                // sealed with a key that someone taken out still knows
                if epoch != l.epoch {
                    return Some(Reply::Changed);
                }
            }
            _ => return Some(Reply::No { why: "it is not sealed the way this cabinet needs".into() }),
        }
        if size > CAB_FILE_MAX + SEAL || !is_hash(hash) {
            return Some(Reply::No { why: "it is too big".into() });
        }
        if let Some(why) = c.no_room_for(path) {
            return Some(Reply::No { why: why.into() });
        }
        (c.files.get(path).and_then(|k| k.now.hash.as_ref()) != base.as_ref()).then_some(Reply::Changed)
    }
    fn commit(&mut self, id: &str, path: &str, new: New, name: &str) -> Reply {
        match self.alter(id, |c| c.change(path, Some(new), name)) {
            Some(n) => {
                self.sweep(id);
                Reply::Stored { n }
            }
            None => Reply::No { why: "this world could not write it down".into() },
        }
    }
}

fn shares(who: &str, name: &str, lock: &str, cal: bool) -> String {
    if cal { format!("{who} shares the {lock}calendar {name} with you now. Click it, then K to put it in your own calendar.") } else { format!("{who} shares the {lock}cabinet {name} with you now. Click it, then K to keep its folder on your computer.") }
}

/// Talk with someone's `dtsync` until it hangs up.
pub fn attend(state: &Mutex<State>, key: &str, name: &str, sealer: &mut Sealer, opener: &mut Opener, rd: &mut BufReader<TcpStream>, out: &mut TcpStream) -> std::io::Result<()> {
    let mut asks = Bucket::new(150.0, 600.0);
    loop {
        let (id, ask) = match opener.recv(rd) {
            Ok(C2S::Cab { id, ask }) => (id, ask),
            Ok(C2S::Cast { ask }) => {
                while !asks.take() {
                    std::thread::sleep(Duration::from_millis(10));
                }
                if state.lock().unwrap().world.bans.iter().any(|b| b == key) {
                    return Ok(());
                }
                casts::answer(state, key, name, ask, sealer, out)?;
                continue;
            }
            Ok(C2S::Store { ask }) => {
                while !asks.take() {
                    std::thread::sleep(Duration::from_millis(10));
                }
                if state.lock().unwrap().world.bans.iter().any(|b| b == key) {
                    return Ok(());
                }
                storage::answer(state, key, name, ask, sealer, opener, rd, out)?;
                continue;
            }
            Err(e) if is_news_to_us(&e) => return sealer.send(out, &S2C::Error { text: "that world runs an older Dialtone, which can't do this".into() }),
            Err(e) => return Err(e),
            Ok(_) => return Ok(()),
        };
        // slowed down rather than ignored: every question gets an answer
        while !asks.take() {
            std::thread::sleep(Duration::from_millis(10));
        }
        let what = if let Ask::Store { path, base, hash, size, meta, epoch } = &ask { Some((path.clone(), base.clone(), hash.clone(), *size, meta.clone(), *epoch)) } else { None };
        let mut replies = {
            let mut st = state.lock().unwrap();
            if st.world.bans.iter().any(|b| b == key) {
                return Ok(());
            }
            st.cab_ask(key, name, &id, ask)
        };
        let mut reply = replies.pop().unwrap_or(Reply::Shut);
        for r in replies {
            sealer.send(out, &S2C::Cab { id: id.clone(), reply: r })?;
        }
        if let (Reply::Ready, Some((path, base, hash, size, meta, epoch))) = (&reply, what) {
            sealer.send(out, &S2C::Cab { id: id.clone(), reply })?;
            let tmp = state.lock().unwrap().blob(&id, &format!("new-{}", &nonce()[..24]));
            let got = take_in(&tmp, &hash, size, opener, rd);
            reply = match got {
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
                Ok(false) => Reply::No { why: "it did not arrive whole".into() },
                Ok(true) => {
                    // things may have changed while it was on its way
                    let mut st = state.lock().unwrap();
                    if !st.cabs.get(&id).is_some_and(|c| c.has(key)) {
                        Reply::Shut
                    } else if let Some(r) = st.may_store(&id, &path, &base, &hash, size, &meta, epoch) {
                        r
                    } else if !st.space_for(size) {
                        Reply::No { why: "this world has no more space for shared files".into() }
                    } else if std::fs::rename(&tmp, st.blob(&id, &hash)).is_err() {
                        Reply::No { why: "this world could not store it".into() }
                    } else {
                        st.commit(&id, &path, (hash, size, meta), name)
                    }
                }
            };
            let _ = std::fs::remove_file(&tmp);
        }
        sealer.send(out, &S2C::Cab { id, reply })?;
    }
}

/// Receive a file to the end, whatever happens, so that we stay in step
/// with the sender. Ok(false) if it is not what was promised.
fn take_in(tmp: &std::path::Path, hash: &str, size: u64, opener: &mut Opener, rd: &mut BufReader<TcpStream>) -> std::io::Result<bool> {
    use std::io::Write;
    let mut file = std::fs::File::create(tmp).ok();
    let (mut got, mut sum) = (0, Sum::default());
    while got < size {
        let C2S::Cab { ask: Ask::Chunk { data }, .. } = opener.recv(rd)? else { return Err(std::io::Error::other("out of step")) };
        let b = unhex(&data).filter(|b| !b.is_empty()).ok_or_else(|| std::io::Error::other("bad chunk"))?;
        got += b.len() as u64;
        sum.add(&b);
        if file.as_mut().is_some_and(|f| f.write_all(&b).is_err()) {
            file = None;
        }
    }
    Ok(file.is_some_and(|f| f.sync_all().is_ok()) && got == size && sum.hex() == hash)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cab() -> Cabinet {
        Cabinet { name: "T".into(), by: "k".into(), by_name: "z".into(), open: false, people: vec![], at: None, files: BTreeMap::new(), mark: String::new(), lock: None, cal: false }
    }
    #[test]
    fn versions() {
        let mut c = cab();
        assert_eq!(c.change("a", Some(("1".into(), 5, None)), "z"), 1);
        assert_eq!(c.change("a", Some(("2".into(), 7, None)), "m"), 2);
        assert_eq!(c.change("a", None, "m"), 3);
        assert_eq!(c.files["a"].old.iter().map(|o| (o.hash.as_str(), o.by.as_str())).collect::<Vec<_>>(), [("2", "m"), ("1", "z")]);
        assert_eq!(c.size(), 12);
        for i in 0..20 {
            c.change("a", Some((format!("v{i}"), 1, None)), "z");
        }
        assert_eq!(c.files["a"].old.len(), OLD_MAX);
        // the same contents twice take space once
        c.change("b", Some(("v19".into(), 1, None)), "z");
        assert_eq!(c.size(), 1 + OLD_MAX as u64);
        assert!(c.no_room_for("a/x").is_some() && c.no_room_for("../a").is_some() && c.no_room_for("c/x").is_none());
        for i in 0..CAB_GONE + 50 {
            c.change(&format!("g{i}"), Some(("x".into(), 1, None)), "z");
            c.change(&format!("g{i}"), None, "z");
        }
        assert_eq!(c.files.values().filter(|k| k.now.hash.is_none()).count(), CAB_GONE);
        assert!(c.files.contains_key("a"));
        // what is sealed goes with its version, and stays with a removal
        c.change("s", Some(("s1".into(), 1, Some("m1".into()))), "z");
        c.change("s", Some(("s2".into(), 1, Some("m2".into()))), "z");
        c.change("s", None, "z");
        assert_eq!(c.files["s"].now.meta.as_deref(), Some("m2"));
        assert_eq!(c.files["s"].old.iter().map(|o| o.meta.as_deref().unwrap()).collect::<Vec<_>>(), ["m2", "m1"]);
    }
}
