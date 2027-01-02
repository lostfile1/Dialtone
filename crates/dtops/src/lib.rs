//! What is done to files: copying, moving, deleting, and the Trash. No file
//! is ever written over unless somebody said so, and one is only taken away
//! from where it was once it is whole where it goes.

pub mod tar;
pub mod trash;
pub mod zip;

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// What to do when there is one of that name already.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Answer {
    /// for two folders: put one into the other
    Replace,
    Both,
    Skip,
    Stop,
}
/// What is in the way of what.
#[derive(Clone, Debug, PartialEq)]
pub struct Clash {
    pub name: String,
    /// both are folders
    pub merge: bool,
    /// one is a folder and the other isn't, so it can't be replaced
    pub mixed: bool,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    pub name: String,
}

#[derive(Clone, Debug)]
pub enum Work {
    Copy(Vec<PathBuf>, PathBuf),
    Move(Vec<PathBuf>, PathBuf),
    Trash(Vec<PathBuf>),
    Restore(Vec<trash::Item>),
    /// for good: things, or what is in the Trash
    Delete(Vec<PathBuf>),
    Drop(Vec<trash::Item>),
    /// into a zip file of this name
    Pack(Vec<PathBuf>, PathBuf),
    /// each zip or tar file into this folder
    Unpack(Vec<PathBuf>, PathBuf),
}

/// One job, and those it talks with.
pub struct Run<'a> {
    pub stop: &'a AtomicBool,
    pub tell: &'a dyn Fn(&Progress),
    /// what to do about a clash, and whether to do so for all that follow
    pub ask: &'a dyn Fn(&Clash) -> (Answer, bool),
    all: Option<Answer>,
    now: Progress,
    told: Option<Instant>,
    /// how many went well, and what didn't
    pub went: usize,
    pub wrong: Vec<String>,
}

fn there(p: &Path) -> bool {
    p.symlink_metadata().is_ok()
}
fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}
fn is_dir(p: &Path) -> bool {
    p.symlink_metadata().is_ok_and(|m| m.is_dir())
}
/// In words that help.
pub fn plain(e: &io::Error) -> String {
    match e.raw_os_error() {
        Some(libc::EACCES | libc::EPERM) => "you may not do that there".into(),
        Some(libc::ENOSPC | libc::EDQUOT) => "there is no room left".into(),
        Some(libc::EROFS) => "it can only be read there".into(),
        Some(libc::ENOENT) => "it isn't there any more".into(),
        Some(libc::EFBIG) => "it is too big for that drive".into(),
        Some(libc::ENAMETOOLONG) => "the name is too long".into(),
        Some(libc::EINVAL) => "that drive doesn't take a name like this".into(),
        Some(libc::EIO) => "the drive could not be read or written".into(),
        Some(libc::EBUSY) => "something uses it".into(),
        _ => e.to_string(),
    }
}

/// The same name with a number, for the first that is free.
pub fn free_name(p: &Path) -> PathBuf {
    if !there(p) {
        return p.into();
    }
    let n = name(p);
    // what comes after the first dot of a double ending stays together
    let cut = if is_dir(p) { None } else { n.find(".tar.").or_else(|| n.rfind('.')).filter(|i| *i > 0) };
    let (stem, end) = n.split_at(cut.unwrap_or(n.len()));
    // one that has a number already goes on from there
    let (stem, from) = match stem.strip_suffix(')').and_then(|s| s.rsplit_once(" (")).and_then(|(s, k)| Some((s, k.parse::<u32>().ok()?))) {
        Some((s, k)) if k < 100_000 => (s, k + 1),
        _ => (stem, 2),
    };
    (from..).map(|k| p.with_file_name(format!("{stem} ({k}){end}"))).find(|p| !there(p)).unwrap_or(p.into())
}

/// Can this be the name of a file?
pub fn good_name(n: &str) -> Result<(), &'static str> {
    if n.trim().is_empty() || n == "." || n == ".." {
        Err("It needs a name.")
    } else if n.contains('/') || n.contains('\0') {
        Err("A name can't have a / in it.")
    } else if n.len() > 255 {
        Err("That name is too long.")
    } else {
        Ok(())
    }
}
pub fn rename(p: &Path, to: &str) -> Result<PathBuf, String> {
    good_name(to)?;
    let new = p.with_file_name(to);
    if new == p {
        return Ok(new);
    }
    if needed(p) {
        return Err("It is needed where it is.".into());
    }
    // on some drives big and small letters are the same, so that it is the
    // file itself that is found
    if there(&new) && !same(p, &new) {
        return Err(format!("There is a {to} here already."));
    }
    fs::rename(p, &new).map(|_| new).map_err(|e| format!("It could not be renamed: {}.", plain(&e)))
}
fn same(a: &Path, b: &Path) -> bool {
    matches!((a.symlink_metadata(), b.symlink_metadata()), (Ok(a), Ok(b)) if (a.dev(), a.ino()) == (b.dev(), b.ino()))
}

/// Places that must stay where they are: the root, one's home and what it
/// is in, and where a drive is open.
pub fn needed(p: &Path) -> bool {
    if p.symlink_metadata().is_ok_and(|m| m.is_symlink()) {
        return false; // only the link goes
    }
    let real = p.canonicalize().unwrap_or(p.into());
    let home = std::env::var_os("HOME").map(PathBuf::from).and_then(|h| h.canonicalize().ok());
    real.parent().is_none() || home.is_some_and(|h| h.starts_with(&real)) || mount_point(&real)
}
fn mount_point(p: &Path) -> bool {
    match (p.symlink_metadata(), p.parent().and_then(|p| p.symlink_metadata().ok())) {
        (Ok(a), Some(b)) => a.is_dir() && a.dev() != b.dev(),
        _ => false,
    }
}

/// How many bytes all of this is. Stops counting when told to stop.
pub fn weigh(p: &Path, stop: &AtomicBool) -> u64 {
    let Ok(m) = p.symlink_metadata() else { return 0 };
    if !m.is_dir() {
        return if m.is_file() { m.len() } else { 0 };
    }
    if stop.load(Ordering::Relaxed) {
        return 0;
    }
    fs::read_dir(p).into_iter().flatten().flatten().map(|e| weigh(&e.path(), stop)).sum()
}

impl<'a> Run<'a> {
    pub fn new(stop: &'a AtomicBool, tell: &'a dyn Fn(&Progress), ask: &'a dyn Fn(&Clash) -> (Answer, bool)) -> Run<'a> {
        Run { stop, tell, ask, all: None, now: Progress::default(), told: None, went: 0, wrong: vec![] }
    }
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
    fn say(&mut self, force: bool) {
        if force || self.told.is_none_or(|t| t.elapsed() > Duration::from_millis(120)) {
            self.told = Some(Instant::now());
            (self.tell)(&self.now);
        }
    }
    fn bad(&mut self, p: &Path, why: &str) {
        self.wrong.push(format!("{}: {why}", name(p)));
    }

    pub fn go(&mut self, w: Work) {
        match w {
            Work::Copy(v, to) => self.bring(v, &to, false),
            Work::Move(v, to) => self.bring(v, &to, true),
            Work::Trash(v) => self.each(v, |r, p| trash::put(p, r)),
            Work::Pack(v, to) => {
                let n = v.len();
                let r = zip::pack(self, &v, &to);
                match r {
                    Ok(true) => self.went += n,
                    Ok(false) => self.went += n.saturating_sub(self.wrong.len().max(self.stopped() as usize * n)),
                    Err(e) => self.bad(&to, &plain(&e)),
                }
            }
            Work::Unpack(v, to) => self.each(v, |r, p| if tar::is_tar(p) { tar::unpack(r, p, &to) } else { zip::unpack(r, p, &to) }),
            Work::Delete(v) => self.each(v, |_, p| remove(p).map(|_| true)),
            Work::Restore(v) => {
                for i in v {
                    if self.stopped() {
                        return;
                    }
                    let r = i.from.parent().map_or(Ok(()), fs::create_dir_all).and_then(|_| self.put(&i.file, &i.from, true));
                    if let Ok(true) = r {
                        let _ = fs::remove_file(&i.info);
                    }
                    self.count(&i.from, r);
                }
            }
            Work::Drop(v) => {
                for i in v {
                    if self.stopped() {
                        return;
                    }
                    self.now.name = name(&i.from);
                    self.say(false);
                    let r = remove(&i.file).map(|_| true);
                    if r.is_ok() {
                        let _ = fs::remove_file(&i.info);
                    }
                    self.count(&i.from, r);
                }
            }
        }
    }
    /// Do something to each, but never to what must stay.
    fn each(&mut self, v: Vec<PathBuf>, f: impl Fn(&mut Self, &Path) -> io::Result<bool>) {
        for p in v {
            if self.stopped() {
                return;
            }
            self.now.name = name(&p);
            self.say(false);
            if needed(&p) {
                self.bad(&p, "it is needed where it is");
                continue;
            }
            let r = f(self, &p);
            self.count(&p, r);
        }
    }
    fn count(&mut self, p: &Path, r: io::Result<bool>) {
        match r {
            Ok(true) => self.went += 1,
            Ok(false) => {}
            Err(e) => self.bad(p, &plain(&e)),
        }
    }

    fn bring(&mut self, v: Vec<PathBuf>, to: &Path, moving: bool) {
        let Ok(to) = to.canonicalize() else { return self.bad(to, "it isn't there any more") };
        let dev = to.metadata().map(|m| m.dev()).unwrap_or(0);
        // within one drive a move is only a new name
        self.now.total = v.iter().filter(|p| !moving || p.symlink_metadata().is_ok_and(|m| m.dev() != dev)).map(|p| weigh(p, self.stop)).sum();
        self.say(true);
        for p in v {
            if self.stopped() {
                break;
            }
            let Some(n) = p.file_name().filter(|_| !moving || !needed(&p)) else {
                self.bad(&p, "it is needed where it is");
                continue;
            };
            if is_dir(&p) && p.canonicalize().is_ok_and(|r| to.starts_with(r)) {
                self.bad(&p, "a folder can't go into itself");
                continue;
            }
            let mut dst = to.join(n);
            if same(&p, &dst) {
                if moving {
                    continue; // it is there
                }
                dst = free_name(&dst);
            }
            let r = self.put(&p, &dst, moving);
            self.count(&p, r);
        }
        self.say(true);
    }

    /// One thing, with all that is in it. True if all of it is there now;
    /// what is not has been told of, or was left out on purpose.
    pub(crate) fn put(&mut self, src: &Path, dst: &Path, moving: bool) -> io::Result<bool> {
        if self.stopped() {
            return Ok(false);
        }
        let m = src.symlink_metadata()?;
        self.now.name = name(src);
        self.say(false);
        let mut dst = dst.to_path_buf();
        let (mut into, mut over) = (false, false);
        if there(&dst) {
            if same(src, &dst) {
                return Ok(false);
            }
            let c = Clash { name: name(&dst), merge: m.is_dir() && is_dir(&dst), mixed: m.is_dir() != is_dir(&dst) };
            // what was said for all may not fit this one
            let a = match self.all.filter(|a| !(c.mixed && *a == Answer::Replace)) {
                Some(a) => a,
                None => {
                    let (a, all) = (self.ask)(&c);
                    if all {
                        self.all = Some(a);
                    }
                    a
                }
            };
            match a {
                Answer::Skip => return Ok(false),
                Answer::Stop => {
                    self.stop.store(true, Ordering::Relaxed);
                    return Ok(false);
                }
                Answer::Both => dst = free_name(&dst),
                Answer::Replace if c.mixed => return Err(io::Error::other("a folder and a file have the same name")),
                Answer::Replace => (into, over) = (c.merge, !c.merge),
            }
        }
        if moving && !into {
            match fs::rename(src, &dst) {
                Ok(()) => return Ok(true),
                Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {}
                Err(e) => return Err(e),
            }
        }
        if m.is_dir() {
            return self.folder(src, &dst, &m, into, moving);
        }
        if m.is_symlink() {
            let to = fs::read_link(src)?;
            let tmp = part(&dst);
            std::os::unix::fs::symlink(to, &tmp)?;
            finish(&tmp, &dst, over)?;
        } else if m.is_file() {
            if !self.file(src, &dst, &m, over)? {
                return Ok(false);
            }
        } else {
            return Err(io::Error::other("it isn't a file that can be copied"));
        }
        if moving {
            fs::remove_file(src)?;
        }
        Ok(true)
    }

    fn folder(&mut self, src: &Path, dst: &Path, m: &fs::Metadata, into: bool, moving: bool) -> io::Result<bool> {
        if !into {
            fs::create_dir(dst)?;
        }
        let mut whole = true;
        let mut inside: Vec<PathBuf> = vec![];
        for e in fs::read_dir(src)? {
            inside.push(e?.path());
        }
        inside.sort();
        for p in inside {
            let to = dst.join(p.file_name().unwrap_or_default());
            match self.put(&p, &to, moving) {
                Ok(all) => whole &= all,
                Err(e) => {
                    self.bad(&p, &plain(&e));
                    whole = false;
                }
            }
            if self.stopped() {
                return Ok(false);
            }
        }
        if !into {
            // last, for a folder that can only be read could not be filled
            let _ = fs::set_permissions(dst, fs::Permissions::from_mode(m.mode() & 0o7777));
            if let Ok(d) = File::open(dst) {
                let _ = d.set_times(times(m));
            }
        }
        if moving && whole {
            fs::remove_dir(src)?;
        }
        Ok(whole)
    }

    /// False if it was stopped half way.
    fn file(&mut self, src: &Path, dst: &Path, m: &fs::Metadata, over: bool) -> io::Result<bool> {
        let mut from = File::open(src)?;
        let tmp = part(dst);
        let r = (|| -> io::Result<bool> {
            // nobody else may look at it before it has its own rights
            let mut to = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
            let mut buf = vec![0; 1 << 20];
            loop {
                if self.stopped() {
                    return Ok(false);
                }
                let n = match from.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                };
                to.write_all(&buf[..n])?;
                self.now.done += n as u64;
                self.say(false);
            }
            // drives of other systems may not know of rights or times
            let _ = to.set_permissions(fs::Permissions::from_mode(m.mode() & 0o777));
            let _ = to.set_times(times(m));
            drop(to);
            finish(&tmp, dst, over)?;
            Ok(true)
        })();
        if !matches!(r, Ok(true)) {
            let _ = fs::remove_file(&tmp);
        }
        r
    }
}

fn times(m: &fs::Metadata) -> fs::FileTimes {
    let mut t = fs::FileTimes::new();
    if let Ok(x) = m.modified() {
        t = t.set_modified(x);
    }
    if let Ok(x) = m.accessed() {
        t = t.set_accessed(x);
    }
    t
}
/// The name of something that isn't whole yet.
fn part(dst: &Path) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    dst.with_file_name(format!(".dialtone-{}-{}.part", std::process::id(), N.fetch_add(1, Ordering::Relaxed)))
}
/// Give it its name, and not over one that came in the meantime.
fn finish(tmp: &Path, dst: &Path, over: bool) -> io::Result<()> {
    let r = if !over && there(dst) { Err(io::Error::from(io::ErrorKind::AlreadyExists)) } else { fs::rename(tmp, dst) };
    if r.is_err() {
        let _ = fs::remove_file(tmp);
    }
    r
}
/// For good. What a link leads to stays.
fn remove(p: &Path) -> io::Result<()> {
    if is_dir(p) { fs::remove_dir_all(p) } else { fs::remove_file(p) }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A new folder of our own to try things in.
    pub fn place(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("dtops-{n}-{}", std::process::id()));
        fs::create_dir(&d).unwrap();
        d.canonicalize().unwrap()
    }
    /// Do it, with these answers to what is asked.
    fn run(w: Work, answers: &[(Answer, bool)]) -> (usize, Vec<String>, Vec<Clash>) {
        let stop = AtomicBool::new(false);
        let left = RefCell::new(answers.to_vec());
        let seen = RefCell::new(vec![]);
        let ask = |c: &Clash| {
            seen.borrow_mut().push(c.clone());
            left.borrow_mut().remove(0)
        };
        let mut r = Run::new(&stop, &|_| {}, &ask);
        r.go(w);
        let (went, wrong) = (r.went, r.wrong);
        assert!(left.borrow().is_empty(), "not asked: {left:?}");
        (went, wrong, seen.into_inner())
    }
    fn put(p: &Path, t: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, t).unwrap();
    }
    fn got(p: &Path) -> String {
        fs::read_to_string(p).unwrap_or_else(|e| format!("<{e}>"))
    }
    fn names(p: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(p).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }

    #[test]
    fn packed_and_unpacked_again() {
        let d = place("zip");
        put(&d.join("Trip/one.txt"), "one");
        put(&d.join("Trip/deep/two é.txt"), &"two ".repeat(5000));
        fs::create_dir(d.join("Trip/empty")).unwrap();
        fs::set_permissions(d.join("Trip/one.txt"), fs::Permissions::from_mode(0o755)).unwrap();
        std::os::unix::fs::symlink("one.txt", d.join("Trip/in")).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", d.join("Trip/out")).unwrap();
        put(&d.join("loose.txt"), "loose");
        assert_eq!(run(Work::Pack(vec![d.join("Trip")], d.join("Trip.zip")), &[]).0, 1);
        // a look into it: folders by their names, as the files
        let inside = tar::list(&d.join("Trip.zip")).unwrap();
        assert!(inside.iter().any(|e| e.name == "Trip" && e.dir) && inside.iter().all(|e| !e.name.ends_with('/')) && inside.iter().any(|e| !e.dir && e.name.starts_with("Trip/")), "{inside:?}");
        assert_eq!(run(Work::Pack(vec![d.join("Trip"), d.join("loose.txt")], d.join("Trip.zip")), &[]).0, 2);
        assert!(d.join("Trip (2).zip").is_file());
        let (_, wrong, _) = run(Work::Unpack(vec![d.join("Trip.zip")], d.clone()), &[]);
        assert_eq!(wrong.len(), 1, "{wrong:?}");
        let t = d.join("Trip (2)");
        assert_eq!((got(&t.join("one.txt")), got(&t.join("in")), names(&t).len()), ("one".into(), "one".into(), 4));
        assert_eq!(got(&t.join("deep/two é.txt")).len(), 20000);
        assert_eq!(t.join("one.txt").metadata().unwrap().mode() & 0o777, 0o755);
        run(Work::Unpack(vec![d.join("Trip (2).zip")], d.clone()), &[]);
        assert_eq!(names(&d.join("Trip (3)")), ["Trip", "loose.txt"]);
        put(&d.join("bad.zip"), "no zip at all");
        assert_eq!(run(Work::Unpack(vec![d.join("bad.zip")], d.clone()), &[]).0, 0);
        assert!(names(&d).iter().all(|n| !n.ends_with(".part")));
        fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn a_zip_cant_write_elsewhere() {
        use ::zip::write::SimpleFileOptions;
        let d = place("slip");
        let mut z = ::zip::ZipWriter::new(File::create(d.join("evil.zip")).unwrap());
        let o = SimpleFileOptions::default();
        z.start_file("../slipped.txt", o).unwrap();
        z.write_all(b"x").unwrap();
        z.add_symlink("a/link", "../..", o).unwrap();
        z.start_file("a/good.txt", o).unwrap();
        z.write_all(b"y").unwrap();
        z.finish().unwrap();
        fs::create_dir(d.join("in")).unwrap();
        let (_, wrong, _) = run(Work::Unpack(vec![d.join("evil.zip")], d.join("in")), &[]);
        assert_eq!(wrong.len(), 2, "{wrong:?}");
        assert_eq!((names(&d), names(&d.join("in")), names(&d.join("in/a"))), (vec!["evil.zip".into(), "in".into()], vec!["a".into()], vec!["good.txt".into()]));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_folder_with_all_in_it() {
        let d = place("copy");
        put(&d.join("a/x.txt"), "one");
        put(&d.join("a/deep/run.sh"), "two");
        fs::set_permissions(d.join("a/deep/run.sh"), fs::Permissions::from_mode(0o750)).unwrap();
        std::os::unix::fs::symlink("x.txt", d.join("a/link")).unwrap();
        std::os::unix::fs::symlink("/nowhere", d.join("a/broken")).unwrap();
        let old = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        File::options().write(true).open(d.join("a/x.txt")).unwrap().set_times(fs::FileTimes::new().set_modified(old)).unwrap();
        fs::set_permissions(d.join("a/deep"), fs::Permissions::from_mode(0o555)).unwrap();
        fs::create_dir(d.join("b")).unwrap();
        assert_eq!(run(Work::Copy(vec![d.join("a")], d.join("b")), &[]), (1, vec![], vec![]));
        let b = d.join("b/a");
        assert_eq!((got(&b.join("x.txt")), got(&b.join("deep/run.sh"))), ("one".into(), "two".into()));
        assert_eq!(fs::read_link(b.join("link")).unwrap(), Path::new("x.txt"));
        assert_eq!(fs::read_link(b.join("broken")).unwrap(), Path::new("/nowhere"));
        assert_eq!(b.join("x.txt").metadata().unwrap().modified().unwrap(), old);
        assert_eq!(b.join("deep/run.sh").metadata().unwrap().mode() & 0o777, 0o750);
        assert_eq!(b.join("deep").metadata().unwrap().mode() & 0o777, 0o555);
        // the same again beside itself
        assert_eq!(run(Work::Copy(vec![d.join("a/x.txt")], d.join("a")), &[]).0, 1);
        assert_eq!(got(&d.join("a/x (2).txt")), "one");
        for p in ["a/deep", "b/a/deep"] {
            fs::set_permissions(d.join(p), fs::Permissions::from_mode(0o755)).unwrap();
        }
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn when_there_is_one() {
        let d = place("clash");
        for (p, t) in [("a/1", "new"), ("a/2", "new"), ("a/3", "new"), ("b/1", "old"), ("b/2", "old"), ("b/3", "old")] {
            put(&d.join(p), t);
        }
        let all = || ["1", "2", "3"].map(|n| d.join("a").join(n)).to_vec();
        let (n, wrong, asked) = run(Work::Copy(all(), d.join("b")), &[(Answer::Replace, false), (Answer::Both, false), (Answer::Skip, false)]);
        assert_eq!((n, wrong.len(), asked.len()), (2, 0, 3));
        assert_eq!(["1", "2", "2 (2)", "3"].map(|n| got(&d.join("b").join(n))), ["new", "old", "new", "old"]);
        // a move that is skipped leaves it where it was
        assert_eq!(run(Work::Move(all(), d.join("b")), &[(Answer::Skip, true)]).0, 0);
        assert_eq!(names(&d.join("a")), ["1", "2", "3"]);
        // stopping leaves the rest
        assert_eq!(run(Work::Move(all(), d.join("b")), &[(Answer::Replace, false), (Answer::Stop, false)]).0, 1);
        assert_eq!(names(&d.join("a")), ["2", "3"]);
        // a folder never takes the place of a file, whatever was said for all
        put(&d.join("c/2/in"), "x");
        let (n, wrong, asked) = run(Work::Move(vec![d.join("a/3"), d.join("c/2")], d.join("b")), &[(Answer::Replace, true), (Answer::Skip, false)]);
        assert_eq!((n, wrong.len(), asked[1].mixed), (1, 0, true));
        assert_eq!((got(&d.join("b/2")), got(&d.join("c/2/in"))), ("old".into(), "x".into()));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn one_folder_into_another() {
        let d = place("merge");
        for (p, t) in [("a/f/both", "new"), ("a/f/only", "new"), ("a/f/s/deep", "new"), ("b/f/both", "old"), ("b/f/mine", "old"), ("b/f/s/kept", "old")] {
            put(&d.join(p), t);
        }
        let (n, wrong, asked) = run(Work::Move(vec![d.join("a/f")], d.join("b")), &[(Answer::Replace, false), (Answer::Skip, false), (Answer::Replace, false)]);
        assert_eq!((n, wrong.len()), (0, 0));
        assert_eq!(asked.iter().map(|c| c.merge).collect::<Vec<_>>(), [true, false, true]);
        // what was skipped is still where it was, and nothing of either is lost
        assert_eq!(names(&d.join("a/f")), ["both"]);
        assert_eq!(names(&d.join("b/f")), ["both", "mine", "only", "s"]);
        assert_eq!(names(&d.join("b/f/s")), ["deep", "kept"]);
        assert_eq!(got(&d.join("b/f/both")), "old");
        fs::remove_dir_all(d).unwrap();
    }

    /// Only asked, never tried: these are real places.
    #[test]
    fn what_must_stay() {
        assert!(needed(Path::new("/")));
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        assert!(needed(&home) && home.parent().is_none_or(needed));
        assert!(!needed(&home.join("some file that isn't there")));
    }

    #[test]
    fn what_can_not_be() {
        let d = place("never");
        put(&d.join("a/b/c"), "x");
        let (n, wrong, _) = run(Work::Move(vec![d.join("a")], d.join("a/b")), &[]);
        assert_eq!((n, wrong.len()), (0, 1));
        assert_eq!(run(Work::Copy(vec![d.join("a")], d.join("a")), &[]).1.len(), 1);
        // moving to where it is does nothing at all
        assert_eq!(run(Work::Move(vec![d.join("a")], d.clone()), &[]), (0, vec![], vec![]));
        assert_eq!(got(&d.join("a/b/c")), "x");
        assert_eq!(run(Work::Copy(vec![d.join("gone")], d.join("a")), &[]).1, ["gone: it isn't there any more"]);
        // deleting a link leaves what it leads to
        std::os::unix::fs::symlink(d.join("a"), d.join("l")).unwrap();
        assert_eq!(run(Work::Delete(vec![d.join("l")]), &[]).0, 1);
        assert_eq!(got(&d.join("a/b/c")), "x");
        assert_eq!(run(Work::Delete(vec![d.join("a/b")]), &[]).0, 1);
        assert!(names(&d.join("a")).is_empty());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn to_another_drive_and_stopped() {
        let d = place("far");
        // memory as a drive, where there is that
        let shm = Path::new("/dev/shm");
        if shm.metadata().map(|m| m.dev()).ok() != d.metadata().map(|m| m.dev()).ok() {
            let e = shm.join(format!("dtops-far-{}", std::process::id()));
            if fs::create_dir(&e).is_ok() {
                put(&d.join("a/x"), "one");
                put(&d.join("a/s/y"), &"two".repeat(1_000_000));
                assert_eq!(run(Work::Move(vec![d.join("a")], e.clone()), &[]), (1, vec![], vec![]));
                assert!(!d.join("a").exists());
                assert_eq!((got(&e.join("a/x")), got(&e.join("a/s/y")).len()), ("one".into(), 3_000_000));
                fs::remove_dir_all(e).unwrap();
            }
        }
        // told to stop in the middle of a file: nothing half there, and
        // nothing gone
        fs::create_dir(d.join("to")).unwrap();
        fs::write(d.join("big"), vec![1; 30_000_000]).unwrap();
        let stop = AtomicBool::new(false);
        let tell = |p: &Progress| if p.done > 0 { stop.store(true, Ordering::Relaxed) };
        let mut r = Run::new(&stop, &tell, &|_| panic!());
        r.now.done = 1;
        let ok = r.file(&d.join("big"), &d.join("to/big"), &d.join("big").metadata().unwrap(), false);
        assert!(!ok.unwrap());
        assert!(names(&d.join("to")).is_empty() && d.join("big").metadata().unwrap().len() == 30_000_000);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_new_name() {
        let d = place("name");
        put(&d.join("a.txt"), "a");
        put(&d.join("b.txt"), "b");
        assert!(rename(&d.join("a.txt"), "b.txt").is_err() && rename(&d.join("a.txt"), "x/y").is_err() && rename(&d.join("a.txt"), " ").is_err());
        assert_eq!(rename(&d.join("a.txt"), "c d.txt").unwrap(), d.join("c d.txt"));
        assert_eq!((got(&d.join("b.txt")), got(&d.join("c d.txt"))), ("b".into(), "a".into()));
        for (n, want) in [("x.tar.gz", "x (2).tar.gz"), (".hidden", ".hidden (2)"), ("y (4).png", "y (5).png"), ("none", "none (2)")] {
            put(&d.join(n), "");
            assert_eq!(free_name(&d.join(n)), d.join(want));
        }
        fs::remove_dir_all(d).unwrap();
    }
}
