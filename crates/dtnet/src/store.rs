//! Storage, seen from here: what we keep on a world's server, what others
//! share with us, and moving files either way. Files are locked before they
//! leave, and opened only after they came.

use crate::*;
pub use proto::store::{Meta, Room, Which, FILE_MAX};
use proto::store::*;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

/// A file or folder that we can open.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub meta: Meta,
    pub by: String,
    pub by_name: String,
    /// when it came there, in seconds
    pub time: u64,
    /// how much of it came, of 100
    pub got: u8,
    /// whom we share it with: key and name
    pub with: Vec<(String, String)>,
    pub everyone: bool,
}
impl Kept {
    pub fn whole(&self) -> bool {
        self.got == 100
    }
}

/// All there is for us in one world.
#[derive(Clone, Debug, Default)]
pub struct Shelf {
    pub room: Room,
    pub mine: Vec<Kept>,
    pub given: Vec<Kept>,
    pub everyone: Vec<Kept>,
}
impl Shelf {
    pub fn of(&self, w: Which) -> &Vec<Kept> {
        match w { Which::Mine => &self.mine, Which::Given => &self.given, Which::Everyone => &self.everyone }
    }
}

/// Is this what a file is known by there?
pub fn is_id(s: &str) -> bool {
    id_ok(s)
}
pub fn parent(name: &str) -> &str {
    name.rfind('/').map_or("", |i| &name[..i])
}
pub fn last(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}
/// Is `name` in this folder, however deep? All is in the nameless one.
pub fn below(name: &str, dir: &str) -> bool {
    dir.is_empty() || name.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))
}

/// The folders over a file, the outermost first.
fn over<'a>(mine: &'a [Kept], name: &'a str) -> impl Iterator<Item = &'a Kept> {
    let mut v: Vec<&Kept> = mine.iter().filter(move |k| k.meta.is_dir() && below(name, &k.meta.name)).collect();
    v.sort_by_key(|k| k.meta.name.len());
    v.into_iter()
}
/// What others see it as: from the outermost folder that they see too.
/// What that folder is in is nobody's business.
fn seen_as<'a>(mine: &[Kept], name: &'a str, sees: impl Fn(&Kept) -> bool) -> &'a str {
    let from = over(mine, name).find(|k| sees(k)).map_or(name, |k| k.meta.name.as_str());
    &name[parent(from).len()..].trim_start_matches('/')
}
/// Whom something new in this folder is shared with.
fn passed_on(mine: &[Kept], name: &str) -> (Vec<String>, bool) {
    let dir = parent(name);
    mine.iter().find(|k| k.meta.is_dir() && k.meta.name == dir).map_or((vec![], false), |k| (k.with.iter().map(|w| w.0.clone()).collect(), k.everyone))
}

pub enum Fail {
    /// the line broke: it can be tried again
    Line(String),
    /// it was refused, or makes no sense
    Not(String),
    Stopped,
}
impl From<String> for Fail {
    fn from(s: String) -> Fail {
        Fail::Not(s)
    }
}
impl Fail {
    pub fn words(self) -> String {
        match self { Fail::Line(t) | Fail::Not(t) => t, Fail::Stopped => "stopped".into() }
    }
}
type Go<T> = Result<T, Fail>;

pub struct Store {
    pub me: Identity,
    addr: String,
    wire: Wire,
}

const OLD: &str = "that world runs an older Dialtone, without storage";

impl Store {
    pub fn open(addr: &str) -> Result<Store, String> {
        Store::open_as(addr, identity().map_err(|e| e.to_string())?)
    }
    pub fn open_as(addr: &str, me: Identity) -> Result<Store, String> {
        let wire = Store::dial(addr, &me)?;
        Ok(Store { me, addr: addr.into(), wire })
    }
    fn dial(addr: &str, id: &Identity) -> Result<Wire, String> {
        let mut w = dial(addr, None, Duration::from_secs(6))?;
        let me = Me { nick: nick(), ..Me::default() };
        login_sync(&mut w, addr, id, &me)?;
        let e = |x: std::io::Error| x.to_string();
        // the last word on a big file comes once it is safe on their disk
        w.stream.set_read_timeout(Some(Duration::from_secs(60))).map_err(e)?;
        w.stream.set_write_timeout(Some(Duration::from_secs(60))).map_err(e)?;
        Ok(w)
    }
    fn again(&mut self) -> Result<(), String> {
        self.wire = Store::dial(&self.addr, &self.me)?;
        Ok(())
    }

    fn send(&mut self, ask: Ask) -> Go<()> {
        self.wire.send(&C2S::Store { ask }).map_err(Fail::Line)
    }
    fn hear(&mut self) -> Go<Reply> {
        match self.wire.opener.recv(&mut self.wire.rd) {
            Ok(S2C::Store { reply: Reply::No { why } }) => Err(Fail::Not(clean_text(&why, 200))),
            Ok(S2C::Store { reply }) => Ok(reply),
            Ok(S2C::Error { .. }) => Err(Fail::Not(OLD.into())),
            Ok(_) => Err(Fail::Not("the world sent something odd".into())),
            Err(e) => Err(Fail::Line(in_words(&e))),
        }
    }
    fn ask(&mut self, ask: Ask) -> Go<Reply> {
        self.send(ask)?;
        self.hear()
    }
    fn done(&mut self, ask: Ask) -> Go<()> {
        match self.ask(ask)? {
            Reply::Done => Ok(()),
            _ => Err(Fail::Not("the world sent something odd".into())),
        }
    }

    fn list(&mut self, which: Which) -> Go<(Vec<Kept>, Room)> {
        self.send(Ask::List { which })?;
        let mut out = vec![];
        loop {
            let Reply::List { items, more, room } = self.hear()? else { return Err(Fail::Not("the world sent something odd".into())) };
            for i in items {
                let mine = self.me.public_hex();
                if which == Which::Mine && i.by != mine || !id_ok(&i.id) || i.by.len() != 64 {
                    continue;
                }
                let meta = match (&i.public, which) {
                    (Some(p), Which::Everyone) => Meta::public(p, &i.id),
                    _ => Meta::open(&self.me, &i.by, &i.id, &i.meta),
                };
                // what we can't open is not for us
                let Some(meta) = meta else { continue };
                if !meta.is_dir() && locked(meta.size) != i.size {
                    continue;
                }
                out.push(Kept {
                    got: if i.size == 0 { 100 } else { (i.got.min(i.size) as u128 * 100 / i.size as u128) as u8 }.min(if i.got >= i.size { 100 } else { 99 }),
                    by_name: true_name(&i.name, &i.by),
                    by: i.by,
                    time: i.time,
                    everyone: i.public.is_some(),
                    with: i.with.into_iter().map(|(k, n)| { let n = true_name(&n, &k); (k, n) }).collect(),
                    meta,
                });
            }
            if !more {
                return Ok((out, Room { world: clean_text(&room.world, 40), ..room }));
            }
            if out.len() > 100_000 {
                return Err(Fail::Not("that is more than can be shown".into()));
            }
        }
    }
    pub fn shelf(&mut self) -> Go<Shelf> {
        let (mine, room) = self.list(Which::Mine)?;
        Ok(Shelf { mine, room, given: self.list(Which::Given)?.0, everyone: self.list(Which::Everyone)?.0 })
    }
    pub fn who(&mut self, name: &str) -> Go<(String, String)> {
        match self.ask(Ask::Who { name: name.into() })? {
            Reply::Person { key, name } if unhex(&key).is_some_and(|k| k.len() == 32) => { let n = true_name(&name, &key); Ok((key, n)) }
            _ => Err(Fail::Not("the world sent something odd".into())),
        }
    }

    /// Everything that hangs on a name and on who may see it.
    fn set_all(&mut self, mine: &[Kept], meta: &Meta, with: &[String], everyone: bool, renamed: bool) -> Go<()> {
        let own = renamed.then(|| meta.for_me(&self.me)).flatten();
        let with = with.iter().filter_map(|k| {
            let name = seen_as(mine, &meta.name, |f| f.with.iter().any(|w| w.0 == *k));
            Some((k.clone(), meta.for_them(&self.me, k, name)?))
        }).collect();
        let public = everyone.then(|| Public { name: seen_as(mine, &meta.name, |f| f.everyone).into(), size: meta.size, key: meta.key.clone(), time: meta.time });
        self.done(Ask::Set { id: meta.id.clone(), meta: own, with: Some(with), public: Some(public.into_iter().collect()) })
    }
    /// Say who may see something of ours; for a folder, all that is in it.
    pub fn share(&mut self, name: &str, dir: bool, with: &[(String, String)], everyone: bool) -> Go<()> {
        if dir {
            self.folder(name)?;
        }
        let (mut mine, _) = self.list(Which::Mine)?;
        for k in mine.iter_mut().filter(|k| k.meta.name == name || dir && below(&k.meta.name, name)) {
            (k.with, k.everyone) = (with.to_vec(), everyone);
        }
        let keys: Vec<String> = with.iter().map(|w| w.0.clone()).collect();
        let these: Vec<Meta> = mine.iter().filter(|k| k.meta.name == name || dir && below(&k.meta.name, name)).map(|k| k.meta.clone()).collect();
        if these.is_empty() {
            return Err(Fail::Not("it is gone".into()));
        }
        for m in these {
            self.set_all(&mine, &m, &keys, everyone, false)?;
        }
        Ok(())
    }
    /// Give something of ours, or a folder with all in it, another name.
    pub fn rename(&mut self, from: &str, to: &str) -> Go<()> {
        let (mut mine, _) = self.list(Which::Mine)?;
        if !proto::cabinet::path_ok(to) {
            return Err(Fail::Not("a name like that can't be kept there".into()));
        }
        if to == from || below(to, from) {
            return Err(Fail::Not("a folder can't go into itself".into()));
        }
        if mine.iter().any(|k| k.meta.name == to || below(&k.meta.name, to)) {
            return Err(Fail::Not(format!("there is \"{}\" already", last(to))));
        }
        let moved: Vec<usize> = mine.iter().enumerate().filter(|(_, k)| k.meta.name == from || below(&k.meta.name, from)).map(|x| x.0).collect();
        // too long names are found before anything was done
        for i in &moved {
            let n = format!("{to}{}", &mine[*i].meta.name[from.len()..]);
            if !proto::cabinet::path_ok(&n) {
                return Err(Fail::Not("the names would be too long".into()));
            }
            mine[*i].meta.name = n;
        }
        let into = passed_on(&mine, to);
        for i in &moved {
            // in another folder it is also for those who see that one
            if parent(from) != parent(to) {
                for k in &into.0 {
                    if !mine[*i].with.iter().any(|w| w.0 == *k) {
                        mine[*i].with.push((k.clone(), String::new()));
                    }
                }
                mine[*i].everyone |= into.1;
            }
        }
        for i in moved {
            let k = mine[i].clone();
            let keys: Vec<String> = k.with.iter().map(|w| w.0.clone()).collect();
            self.set_all(&mine, &k.meta, &keys, k.everyone, true)?;
        }
        Ok(())
    }
    pub fn remove(&mut self, ids: Vec<String>) -> Go<()> {
        for v in ids.chunks(1000) {
            self.done(Ask::Drop { ids: v.to_vec() })?;
        }
        Ok(())
    }
    pub fn take_down(&mut self, by: &str, id: &str) -> Go<()> {
        self.done(Ask::Hide { by: by.into(), id: id.into() })
    }
    /// Make a folder, unless it is there.
    pub fn folder(&mut self, name: &str) -> Go<()> {
        if !proto::cabinet::path_ok(name) {
            return Err(Fail::Not("a name like that can't be kept there".into()));
        }
        let (mut mine, _) = self.list(Which::Mine)?;
        self.make_folder(&mut mine, name)
    }
    /// The same, for one who knows what there is, and learns of it.
    pub fn make_folder(&mut self, mine: &mut Vec<Kept>, name: &str) -> Go<()> {
        if !proto::cabinet::path_ok(name) {
            return Err(Fail::Not("a name like that can't be kept there".into()));
        }
        if mine.iter().any(|k| k.meta.is_dir() && k.meta.name == name) {
            return Ok(());
        }
        let m = Meta::new(name, None, now() * 1000);
        let sealed = m.for_me(&self.me).ok_or("it could not be locked".to_string())?;
        self.done(Ask::New { id: m.id.clone(), size: 0, meta: sealed })?;
        let (with, everyone) = passed_on(mine, name);
        let by = self.me.public_hex();
        mine.push(Kept { by_name: tag(&by), by, time: now(), got: 100, with: with.iter().map(|k| (k.clone(), String::new())).collect(), everyone, meta: m.clone() });
        if with.is_empty() && !everyone { Ok(()) } else { self.set_all(mine, &m, &with, everyone, false) }
    }

    /// Put a file there under a name, in place of `instead` if there is one.
    /// `step` hears how far it is, and says whether to go on.
    pub fn put(&mut self, mine: &[Kept], file: &Path, name: &str, instead: Option<&Kept>, step: &mut dyn FnMut(u64) -> bool) -> Go<()> {
        let plain = |e: std::io::Error| Fail::Not(e.to_string());
        if !proto::cabinet::path_ok(name) {
            return Err(Fail::Not("a name like that can't be kept there".into()));
        }
        let mut f = File::open(file).map_err(plain)?;
        let about = f.metadata().map_err(plain)?;
        let size = about.len();
        if size > FILE_MAX {
            return Err(Fail::Not("it is over 2 GB".into()));
        }
        let time = about.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
        // the rest of one that broke off, if it is still the same file
        let begun = mine.iter().find(|k| !k.whole() && k.meta.name == name && (k.meta.size, k.meta.time) == (size, time));
        let meta = begun.map_or_else(|| Meta::new(name, Some(size), time), |k| k.meta.clone());
        let mut ask = if begun.is_some() { Ask::More { id: meta.id.clone() } } else {
            Ask::New { id: meta.id.clone(), size: locked(size), meta: meta.for_me(&self.me).ok_or("it could not be locked".to_string())? }
        };
        let (mut tries, mut before) = (0, 0);
        loop {
            let r = self.put_parts(ask, &meta, &mut f, step);
            match r {
                Ok(()) => break,
                Err(Fail::Line(why)) => {
                    // a line that carries something is worth trying on
                    let at = f.stream_position().unwrap_or(0);
                    tries = if at > before + (4 << 20) { 0 } else { tries + 1 };
                    before = at;
                    self.wait_and_dial(tries, why, step, at)?;
                    // the server may never have heard of it, or have all of it
                    let (now, _) = self.list(Which::Mine)?;
                    match now.iter().find(|k| k.meta.id == meta.id) {
                        Some(k) if k.whole() => break,
                        Some(_) => ask = Ask::More { id: meta.id.clone() },
                        None => ask = Ask::New { id: meta.id.clone(), size: locked(size), meta: meta.for_me(&self.me).ok_or("it could not be locked".to_string())? },
                    }
                }
                Err(e) => return Err(e),
            }
        }
        let (mut with, mut everyone) = passed_on(mine, name);
        if let Some(k) = instead {
            with.extend(k.with.iter().map(|w| w.0.clone()).filter(|k| !with.contains(k)).collect::<Vec<_>>());
            everyone |= k.everyone;
        }
        if !with.is_empty() || everyone {
            self.set_all(mine, &meta, &with, everyone, false)?;
        }
        // the old one goes last
        match instead {
            Some(k) => self.remove(vec![k.meta.id.clone()]),
            None => Ok(()),
        }
    }
    /// After a break: wait a little, then call again.
    fn wait_and_dial(&mut self, mut tries: u32, why: String, step: &mut dyn FnMut(u64) -> bool, at: u64) -> Go<()> {
        loop {
            if tries > 6 {
                return Err(Fail::Line(why));
            }
            for _ in 0..tries * 10 {
                if !step(at) {
                    return Err(Fail::Stopped);
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            if self.again().is_ok() {
                return Ok(());
            }
            tries += 1;
        }
    }
    fn put_parts(&mut self, ask: Ask, meta: &Meta, f: &mut File, step: &mut dyn FnMut(u64) -> bool) -> Go<()> {
        let Reply::Go { at } = self.ask(ask)? else { return Err(Fail::Not("the world sent something odd".into())) };
        let line = |e: std::io::Error| Fail::Line(in_words(&e));
        let all = parts_of(meta.size);
        let mut i = if at >= locked(meta.size) { all } else { at / LOCKED_PART as u64 };
        f.seek(SeekFrom::Start(i * PART as u64)).map_err(|e| Fail::Not(e.to_string()))?;
        let mut buf = vec![0; PART];
        while i < all {
            let n = (meta.size - i * PART as u64).min(PART as u64) as usize;
            if f.read_exact(&mut buf[..n]).is_err() {
                // what was sent of it is of no use to anyone
                let _ = self.again().map(|_| self.remove(vec![meta.id.clone()]));
                return Err(Fail::Not("it changed while it was read".into()));
            }
            let part = meta.lock(i, &buf[..n]).ok_or("it could not be locked".to_string())?;
            self.wire.sealer.send_frame(&mut self.wire.stream, &part).map_err(line)?;
            i += 1;
            if !step((i * PART as u64).min(meta.size)) {
                // we can only stop between files, so this line is done for
                let _ = self.again();
                return Err(Fail::Stopped);
            }
        }
        match self.hear()? {
            Reply::Done => Ok(()),
            _ => Err(Fail::Not("the world sent something odd".into())),
        }
    }

    /// Bring a file, or a piece at its start, into `out`.
    pub fn get(&mut self, k: &Kept, out: &mut File, step: &mut dyn FnMut(u64) -> bool) -> Go<()> {
        let mut i = 0;
        let (mut tries, mut before) = (0, 0);
        loop {
            match self.get_parts(k, &mut i, out, step) {
                Err(Fail::Line(why)) => {
                    tries = if i > before + 16 { 0 } else { tries + 1 };
                    before = i;
                    self.wait_and_dial(tries, why, step, (i * PART as u64).min(k.meta.size))?;
                }
                r => return r,
            }
        }
    }
    fn get_parts(&mut self, k: &Kept, i: &mut u64, out: &mut File, step: &mut dyn FnMut(u64) -> bool) -> Go<()> {
        const AT_ONCE: u64 = 8;
        let all = parts_of(k.meta.size);
        let (mut asked, mut waiting) = (*i, 0);
        out.seek(SeekFrom::Start(*i * PART as u64)).map_err(|e| Fail::Not(e.to_string()))?;
        while *i < all {
            // some questions ahead, so that distance costs little
            while waiting < 3 && asked < all {
                self.send(Ask::Get { by: k.by.clone(), id: k.meta.id.clone(), at: asked, parts: AT_ONCE as u32 })?;
                asked += AT_ONCE;
                waiting += 1;
            }
            let r = self.hear();
            waiting -= 1;
            let bytes = match r {
                Ok(Reply::Here { bytes }) => bytes,
                r => {
                    // the other answers are still on their way
                    let _ = self.again();
                    return Err(r.err().unwrap_or(Fail::Not("the world sent something odd".into())));
                }
            };
            let want = AT_ONCE.min(all - *i);
            if bytes.div_ceil(LOCKED_PART as u64) != want {
                let _ = self.again();
                return Err(Fail::Not("the world sent something odd".into()));
            }
            for _ in 0..want {
                let b = self.wire.opener.recv_frame(&mut self.wire.rd).map_err(|e| Fail::Line(in_words(&e)))?;
                let Some(p) = k.meta.unlock(*i, &b) else {
                    let _ = self.again();
                    return Err(Fail::Not("it is damaged, or was changed by someone".into()));
                };
                if let Err(e) = out.write_all(&p) {
                    let _ = self.again();
                    return Err(Fail::Not(if e.raw_os_error() == Some(28) { "there is no room left".into() } else { e.to_string() }));
                }
                *i += 1;
                if !step((*i * PART as u64).min(k.meta.size)) {
                    let _ = self.again();
                    return Err(Fail::Stopped);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_others_see() {
        let dir = |n: &str, with: &[&str]| Kept { meta: Meta::new(n, None, 0), by: String::new(), by_name: String::new(), time: 0, got: 100, with: with.iter().map(|k| (k.to_string(), String::new())).collect(), everyone: false };
        let mine = [dir("Secret", &[]), dir("Secret/Trip", &["ann"]), dir("Secret/Trip/Day 1", &["ann", "bob"])];
        let see = |who: &str, name: &'static str| seen_as(&mine, name, |k| k.with.iter().any(|w| w.0 == who));
        assert_eq!(see("ann", "Secret/Trip/Day 1/a.jpg"), "Trip/Day 1/a.jpg");
        assert_eq!(see("bob", "Secret/Trip/Day 1/a.jpg"), "Day 1/a.jpg");
        assert_eq!(see("eve", "Secret/Trip/Day 1/a.jpg"), "a.jpg");
        assert_eq!(see("ann", "Secret/Trip"), "Trip");
        assert_eq!(passed_on(&mine, "Secret/Trip/new.txt").0, ["ann"]);
        assert_eq!(passed_on(&mine, "top.txt").0, Vec::<String>::new());
        assert!(below("a/b", "a") && !below("ab/c", "a") && !below("a", "a") && below("a", ""));
    }
}
