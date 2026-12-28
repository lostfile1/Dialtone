//! One cabinet's folder: seeing what changed in it, and changing it
//! without ever losing something only we have.

use dtnet::shared::{marker, Kept};
use proto::cabinet::{path_ok, Base, CAB_FILES, CAB_FILE_MAX};
use proto::{nonce, Sum};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{File, Metadata};
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// What we remember between runs.
#[derive(Serialize, Deserialize, Default)]
pub struct Memory {
    /// which folder this is about
    folder: String,
    pub files: BTreeMap<String, Base>,
}

/// One of our files, as it was when we looked.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub hash: String,
    pub size: u64,
    pub mtime: i64,
}

#[derive(Default, Debug)]
pub struct Scan {
    pub files: BTreeMap<String, Seen>,
    /// Paths (and all below them) we can't judge just now: being written,
    /// unreadable, too big. They must not be taken for removed.
    pub unsure: Vec<String>,
    /// what the person should know about
    pub problems: Vec<String>,
    /// something was still being written, so look again soon
    pub busy: bool,
}

impl Scan {
    pub fn is_unsure(&self, path: &str) -> bool {
        self.unsure.iter().any(|u| u.is_empty() || path == u || path.strip_prefix(u.as_str()).is_some_and(|r| r.starts_with('/')))
    }
}

pub struct Folder {
    pub dir: PathBuf,
    memory_path: PathBuf,
    pub memory: Memory,
}

fn mtime(m: &Metadata) -> i64 {
    m.mtime().saturating_mul(1_000_000_000).saturating_add(m.mtime_nsec())
}

fn hash_file(p: &Path) -> std::io::Result<(String, u64)> {
    let mut f = File::open(p)?;
    let (mut sum, mut n, mut buf) = (Sum::default(), 0, vec![0; 1 << 16]);
    loop {
        match f.read(&mut buf)? {
            0 => return Ok((sum.hex(), n)),
            k => {
                sum.add(&buf[..k]);
                n += k as u64;
            }
        }
    }
}

impl Folder {
    /// None if the folder is not there, or is not this cabinet's.
    pub fn open(k: &Kept) -> Option<Folder> {
        Folder::at(k.dir.clone(), &k.id, dtnet::shared::dir().join(format!("{}.json", k.id)))
    }
    pub fn at(dir: PathBuf, id: &str, memory_path: PathBuf) -> Option<Folder> {
        let m = marker(&dir).filter(|m| m.cabinet == id)?;
        let memory: Memory = std::fs::read_to_string(&memory_path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        // what we knew about another folder says nothing about this one
        let memory = if memory.folder == m.folder { memory } else { Memory { folder: m.folder, files: BTreeMap::new() } };
        Some(Folder { dir, memory_path, memory })
    }
    /// Is it still the folder we opened?
    pub fn there(&self) -> bool {
        marker(&self.dir).is_some_and(|m| m.folder == self.memory.folder)
    }
    pub fn save(&self) -> std::io::Result<()> {
        dtnet::write_file(&self.memory_path, &serde_json::to_string(&self.memory)?)
    }

    /// See what is in the folder now. Files we have seen before and that
    /// look the same are not read again.
    pub fn scan(&self, settle: Duration) -> Scan {
        let mut s = Scan::default();
        self.walk(&self.dir, "", 0, settle, &mut s);
        s
    }
    fn walk(&self, dir: &Path, under: &str, depth: usize, settle: Duration, s: &mut Scan) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            s.problems.push(format!("can't look into {}", if under.is_empty() { "the folder" } else { under }));
            return s.unsure.push(under.into());
        };
        for e in rd {
            let Ok(e) = e else {
                return s.unsure.push(under.into());
            };
            let os = e.file_name();
            let Some(name) = os.to_str() else {
                s.problems.push(format!("{} has a name that can't be shared", os.to_string_lossy()));
                continue;
            };
            // our own half-finished downloads, from a run that was cut off
            if name.starts_with(".dt-") && name.ends_with(".part") {
                let _ = std::fs::remove_file(e.path());
                continue;
            }
            if name.starts_with('.') || name.ends_with('~') {
                continue;
            }
            let path = if under.is_empty() { name.to_string() } else { format!("{under}/{name}") };
            let Ok(m) = std::fs::symlink_metadata(e.path()) else {
                s.busy = true;
                s.unsure.push(path);
                continue;
            };
            if m.is_dir() {
                if depth > 16 {
                    s.unsure.push(path);
                } else {
                    self.walk(&e.path(), &path, depth + 1, settle, s);
                }
                continue;
            }
            if !m.is_file() {
                s.problems.push(format!("{path} is a link, so it stays only here"));
                s.unsure.push(path);
                continue;
            }
            if !path_ok(&path) {
                s.problems.push(format!("{path} has a name that can't be shared"));
                s.unsure.push(path);
                continue;
            }
            if m.len() > CAB_FILE_MAX {
                s.problems.push(format!("{path} is over {} MB", CAB_FILE_MAX >> 20));
                s.unsure.push(path);
                continue;
            }
            if s.files.len() >= CAB_FILES * 2 {
                s.problems.push("there are too many files in it".into());
                return s.unsure.push(String::new());
            }
            let (size, at) = (m.len(), mtime(&m));
            if let Some(b) = self.memory.files.get(&path).filter(|b| b.size == size && b.mtime == at) {
                s.files.insert(path, Seen { hash: b.hash.clone(), size, mtime: at });
                continue;
            }
            // give a program time to finish writing it
            let fresh = m.modified().ok().and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|age| age < settle);
            let steady = |h: std::io::Result<(String, u64)>| h.ok().filter(|h| h.1 == size && std::fs::symlink_metadata(e.path()).is_ok_and(|m| m.len() == size && mtime(&m) == at));
            match if fresh { None } else { steady(hash_file(&e.path())) } {
                Some((hash, _)) => {
                    s.files.insert(path, Seen { hash, size, mtime: at });
                }
                None => {
                    s.busy |= fresh;
                    if !fresh {
                        s.problems.push(format!("can't read {path} just now"));
                    }
                    s.unsure.push(path);
                }
            }
        }
    }

    /// The real place of a path, if every folder on the way is a real one
    /// inside ours and not a link leading out of it.
    fn place(&self, path: &str, make: bool) -> Result<PathBuf, String> {
        if !path_ok(path) {
            return Err(format!("the world sent a bad file name: {path:?}"));
        }
        let mut at = self.dir.clone();
        let parts: Vec<&str> = path.split('/').collect();
        for p in &parts[..parts.len() - 1] {
            at.push(p);
            match std::fs::symlink_metadata(&at) {
                Ok(m) if m.is_dir() => {}
                Ok(_) => return Err(format!("{path} needs a folder where there is a file")),
                Err(_) if make => std::fs::create_dir(&at).map_err(|e| format!("can't make a folder for {path}: {e}"))?,
                Err(e) => return Err(format!("{path}: {e}")),
            }
        }
        Ok(at.join(parts[parts.len() - 1]))
    }

    /// Is our file still just as we saw it (or still not there)?
    fn unchanged(&self, at: &Path, seen: Option<&Seen>) -> bool {
        match (std::fs::symlink_metadata(at), seen) {
            (Ok(m), Some(s)) => m.is_file() && m.len() == s.size && mtime(&m) == s.mtime,
            (Err(e), None) => e.kind() == std::io::ErrorKind::NotFound,
            _ => false,
        }
    }

    /// Read a file to send. None if it is no longer what we saw.
    pub fn read(&self, path: &str, seen: &Seen) -> Option<Vec<u8>> {
        let at = self.place(path, false).ok()?;
        let data = std::fs::read(&at).ok()?;
        (self.unchanged(&at, Some(seen)) && proto::sha256_hex(&data) == seen.hash).then_some(data)
    }

    /// Put a version from the world in place, whole or not at all. Ok(false)
    /// if ours changed meanwhile, in which case it stays.
    pub fn write(&mut self, path: &str, data: &[u8], hash: &str, n: u64, time: u64, seen: Option<&Seen>) -> Result<bool, String> {
        let at = self.place(path, true)?;
        let tmp = at.with_file_name(format!(".dt-{}.part", &nonce()[..12]));
        let put = || -> std::io::Result<Option<Metadata>> {
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
            f.write_all(data)?;
            let when = SystemTime::UNIX_EPOCH + Duration::from_secs(time.min(proto::now()));
            let _ = f.set_modified(when);
            f.sync_all()?;
            // keep whether it may be run, which is ours to say
            if seen.is_some() {
                let _ = std::fs::set_permissions(&tmp, std::fs::metadata(&at)?.permissions());
            }
            if !self.unchanged(&at, seen) {
                return Ok(None);
            }
            if seen.is_some() {
                std::fs::rename(&tmp, &at)?;
            } else {
                // never over something that has just appeared
                std::fs::hard_link(&tmp, &at).or_else(|e| if e.kind() == std::io::ErrorKind::AlreadyExists || at.symlink_metadata().is_ok() { Err(e) } else { std::fs::rename(&tmp, &at) })?;
            }
            std::fs::symlink_metadata(&at).map(Some)
        };
        let r = put();
        let _ = std::fs::remove_file(&tmp);
        match r {
            Ok(Some(m)) => {
                self.memory.files.insert(path.into(), Base { hash: hash.into(), n, size: m.len(), mtime: mtime(&m) });
                Ok(true)
            }
            Ok(None) => Ok(false),
            Err(e) => Err(format!("can't write {path}: {e}")),
        }
    }

    pub fn agree(&mut self, path: &str, seen: &Seen, n: u64) {
        self.memory.files.insert(path.into(), Base { hash: seen.hash.clone(), n, size: seen.size, mtime: seen.mtime });
    }

    /// Take away our copy of something that was removed elsewhere, and any
    /// folders that leaves empty.
    pub fn discard(&mut self, path: &str, seen: &Seen) -> bool {
        let Ok(at) = self.place(path, false) else { return false };
        if !self.unchanged(&at, Some(seen)) || std::fs::remove_file(&at).is_err() {
            return false;
        }
        self.memory.files.remove(path);
        self.prune(&at);
        true
    }
    /// Remove the folders that taking a file away has left empty.
    fn prune(&self, at: &Path) {
        let mut up = at.parent();
        while let Some(d) = up.filter(|d| *d != self.dir) {
            if std::fs::remove_dir(d).is_err() {
                break;
            }
            up = d.parent();
        }
    }

    /// Move our version out of the way under a name of its own. `at` is
    /// the part of the path that must change: the file, or a folder it is
    /// in when that is what the name is needed for.
    pub fn set_aside(&mut self, path: &str, at: &str, seen: &Seen, who: &str) -> Option<String> {
        let from = self.place(path, false).ok()?;
        let rest = path.strip_prefix(at)?;
        for nth in 1..100 {
            let name = format!("{}{rest}", proto::cabinet::copy_name(at, who, nth));
            let Ok(to) = self.place(&name, true) else { continue };
            if to.symlink_metadata().is_ok() {
                continue;
            }
            if !self.unchanged(&from, Some(seen)) {
                return None;
            }
            std::fs::rename(&from, &to).ok()?;
            self.memory.files.remove(path);
            self.prune(&from);
            return Some(name);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dtnet::shared::{Marker, MARKER};
    fn folder(name: &str) -> Folder {
        let d = std::env::temp_dir().join(format!("dtsync-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(MARKER), serde_json::to_string(&Marker { cabinet: "c".into(), folder: "f".into() }).unwrap()).unwrap();
        let mem = d.with_extension("json");
        let _ = std::fs::remove_file(&mem);
        Folder::at(d, "c", mem).unwrap()
    }
    const NOW: Duration = Duration::ZERO;

    #[test]
    fn sees_and_writes() {
        let mut f = folder("a");
        std::fs::create_dir(f.dir.join("sub")).unwrap();
        std::fs::write(f.dir.join("sub/x.txt"), "one").unwrap();
        std::fs::write(f.dir.join(".hidden"), "no").unwrap();
        std::fs::write(f.dir.join("draft~"), "no").unwrap();
        std::fs::write(f.dir.join(".dt-0.part"), "no").unwrap();
        let s = f.scan(NOW);
        assert_eq!(s.files.keys().collect::<Vec<_>>(), ["sub/x.txt"]);
        assert!(!f.dir.join(".dt-0.part").exists() && s.problems.is_empty());
        let seen = s.files["sub/x.txt"].clone();
        assert_eq!(f.read("sub/x.txt", &seen).unwrap(), b"one");
        assert_eq!(f.write("sub/x.txt", b"two", "h2", 2, 1000, Some(&seen)), Ok(true));
        assert_eq!(std::fs::read(f.dir.join("sub/x.txt")).unwrap(), b"two");
        // what we saw is out of date now, so nothing touches the file
        assert_eq!(f.write("sub/x.txt", b"three", "h3", 3, 1000, Some(&seen)), Ok(false));
        assert!(!f.discard("sub/x.txt", &seen) && f.read("sub/x.txt", &seen).is_none());
        assert!(f.write("sub/x.txt", b"three", "h3", 3, 1000, None) == Ok(false));
        assert_eq!(std::fs::read(f.dir.join("sub/x.txt")).unwrap(), b"two");
        // remembered, so not read again: the hash is what we were told
        let seen = f.scan(NOW).files["sub/x.txt"].clone();
        assert_eq!(seen.hash, "h2");
        f.save().unwrap();
        let g = Folder::at(f.dir.clone(), "c", f.dir.with_extension("json")).unwrap();
        assert_eq!(g.memory.files.len(), 1);
        assert_eq!(f.set_aside("sub/x.txt", "sub/x.txt", &seen, "mira").unwrap(), "sub/x (mira's copy).txt");
        let seen = f.scan(NOW).files["sub/x (mira's copy).txt"].clone();
        assert!(f.discard("sub/x (mira's copy).txt", &seen));
        assert!(!f.dir.join("sub").exists() && f.dir.exists());
        // a folder steps aside for a file of the same name
        std::fs::create_dir_all(f.dir.join("c/d")).unwrap();
        std::fs::write(f.dir.join("c/d/x"), "one").unwrap();
        let seen = f.scan(NOW).files["c/d/x"].clone();
        assert_eq!(f.set_aside("c/d/x", "c", &seen, "mira").unwrap(), "c (mira's copy)/d/x");
        assert!(!f.dir.join("c").exists());
    }
    #[test]
    fn stays_inside() {
        let mut f = folder("b");
        let out = f.dir.with_extension("outside");
        let _ = std::fs::create_dir_all(&out);
        std::os::unix::fs::symlink(&out, f.dir.join("way")).unwrap();
        for p in ["way/x", "../x", "/tmp/x", ".bashrc", "a/../../x"] {
            assert!(f.write(p, b"!", "h", 1, 0, None).is_err(), "{p}");
        }
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
        // a link is neither followed nor taken for a removed file
        let s = f.scan(NOW);
        assert!(s.files.is_empty() && s.is_unsure("way") && s.is_unsure("way/x") && !s.is_unsure("ways"));
    }
    #[test]
    fn missing_or_strange_folders_are_left_alone() {
        let f = folder("c");
        let mem = f.dir.with_extension("json");
        assert!(Folder::at(f.dir.clone(), "other", mem.clone()).is_none());
        std::fs::remove_file(f.dir.join(MARKER)).unwrap();
        assert!(!f.there() && Folder::at(f.dir.clone(), "c", mem).is_none());
    }
    #[test]
    fn being_written() {
        let f = folder("d");
        std::fs::write(f.dir.join("big"), "half").unwrap();
        let s = f.scan(Duration::from_secs(60));
        assert!(s.busy && s.is_unsure("big") && s.files.is_empty() && s.problems.is_empty());
    }
}
