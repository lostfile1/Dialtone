//! The Trash, as all Linux desktops share it: things go into `files`, and
//! where each was is written down in `info`. Each drive has one of its own.

use crate::{free_name, there, Run};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// where it is now, and what is written about it
    pub file: PathBuf,
    pub info: PathBuf,
    /// where it was
    pub from: PathBuf,
    /// when it went, as `2026-12-29T18:00:00`
    pub when: String,
}

fn me() -> u32 {
    unsafe { libc::getuid() }
}
fn home_trash() -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"));
    data.join("Trash")
}
fn on_drive(top: &Path) -> PathBuf {
    top.join(format!(".Trash-{}", me()))
}
/// The drive of the nearest folder that is there.
fn dev(p: &Path) -> Option<u64> {
    p.ancestors().find_map(|a| a.metadata().ok()).map(|m| m.dev())
}
/// The folder that the drive of this one begins at.
fn top_of(p: &Path) -> PathBuf {
    let d = dev(p);
    p.ancestors().take_while(|a| dev(a) == d).last().unwrap_or(p).into()
}

fn encode(p: &Path) -> String {
    p.as_os_str().as_bytes().iter().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~!$&'()*+,=:@".contains(b) { (*b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
fn decode(t: &str) -> PathBuf {
    let (b, mut out, mut i) = (t.as_bytes(), vec![], 0);
    while i < b.len() {
        let n = (b[i] == b'%').then(|| t.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(n.unwrap_or(b[i]));
        i += if n.is_some() { 3 } else { 1 };
    }
    OsString::from_vec(out).into()
}
fn now() -> String {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut m: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut m);
        format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", m.tm_year + 1900, m.tm_mon + 1, m.tm_mday, m.tm_hour, m.tm_min, m.tm_sec)
    }
}

/// Have the folders of one ready. Only a folder of our own will do: on a
/// drive that others can write to it could lead anywhere.
fn ready(t: &Path) -> io::Result<()> {
    for d in [t.to_path_buf(), t.join("files"), t.join("info")] {
        if !there(&d) {
            fs::DirBuilder::new().recursive(true).mode(0o700).create(&d)?;
        }
        let m = d.symlink_metadata()?;
        if !m.is_dir() || m.uid() != me() {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
    }
    Ok(())
}
fn note_of(at: &Path, file: &Path) -> PathBuf {
    let mut n = file.file_name().unwrap_or_default().to_os_string();
    n.push(".trashinfo");
    at.join("info").join(n)
}

/// Put something in it. True if all of it went.
pub(crate) fn put(p: &Path, r: &mut Run) -> io::Result<bool> {
    // the folder it is in may be reached by a link; the thing itself may be one
    let p = p.parent().unwrap_or(p).canonicalize()?.join(p.file_name().unwrap_or_default());
    p.symlink_metadata()?;
    let home = home_trash();
    if home.canonicalize().is_ok_and(|h| p.starts_with(&h) || h.starts_with(&p)) {
        return Err(io::Error::other("that is the Trash itself"));
    }
    let near = p.parent().unwrap_or(&p);
    let (mut at, mut said) = (home.clone(), p.clone());
    if dev(near) != dev(&home) {
        let top = top_of(near);
        let own = on_drive(&top);
        // a drive that can't have one uses the one at home
        if ready(&own).is_ok() {
            said = p.strip_prefix(&top).unwrap_or(&p).into();
            at = own;
        }
    }
    ready(&at)?;
    // the note first, so that nothing is ever in there without one
    let first = at.join("files").join(p.file_name().unwrap_or_default());
    let mut file = free_name(&first);
    let mut k = 0;
    let (info, mut note) = loop {
        let info = note_of(&at, &file);
        match fs::OpenOptions::new().write(true).create_new(true).open(&info) {
            Ok(f) if !there(&file) => break (info, f),
            Ok(_) => { let _ = fs::remove_file(&info); }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        // one that was left behind has it: on to a name of another sort
        k += 1;
        let mut n = first.file_name().unwrap_or_default().to_os_string();
        n.push(format!("~{k}"));
        file = first.with_file_name(n);
    };
    let done = note.write_all(format!("[Trash Info]\nPath={}\nDeletionDate={}\n", encode(&said), now()).as_bytes()).and_then(|_| r.put(&p, &file, true));
    if !matches!(done, Ok(true)) && !there(&file) {
        let _ = fs::remove_file(&info);
    }
    done
}

fn read(t: &Path, top: Option<&Path>) -> Vec<Item> {
    let mut v = vec![];
    for e in fs::read_dir(t.join("info")).into_iter().flatten().flatten() {
        let info = e.path();
        let n = e.file_name();
        let Some(n) = n.as_bytes().strip_suffix(b".trashinfo") else { continue };
        let file = t.join("files").join(OsStr::from_bytes(n));
        let Ok(text) = fs::read_to_string(&info) else { continue };
        let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(str::trim);
        let Some(from) = get("Path=").map(decode).filter(|_| there(&file)) else { continue };
        // on another drive it is written from where that begins
        let from = if from.is_absolute() { from } else { top.unwrap_or(Path::new("/")).join(from) };
        // a note can say anything: one that leads up and away isn't followed
        if from.components().any(|c| c == Component::ParentDir) {
            continue;
        }
        v.push(Item { file, info, from, when: get("DeletionDate=").unwrap_or("").into() });
    }
    v
}
/// All that is in it, at home and on these drives, the latest first.
pub fn list(drives: &[PathBuf]) -> Vec<Item> {
    let mut v = read(&home_trash(), None);
    for d in drives {
        let t = on_drive(d);
        if t.symlink_metadata().is_ok_and(|m| m.is_dir() && m.uid() == me()) {
            v.extend(read(&t, Some(d)));
        }
    }
    v.sort_by(|a, b| (&b.when, &a.from).cmp(&(&a.when, &b.from)));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::place;
    use crate::{Answer, Work};
    use std::sync::atomic::AtomicBool;

    fn run(w: Work, a: Option<Answer>) -> (usize, Vec<String>) {
        let stop = AtomicBool::new(false);
        let ask = |_: &crate::Clash| (a.expect("nothing to ask"), false);
        let mut r = Run::new(&stop, &|_| {}, &ask);
        r.go(w);
        (r.went, r.wrong)
    }
    // one test, since where it is comes from the environment
    #[test]
    fn there_and_back() {
        let d = place("trash");
        std::env::set_var("XDG_DATA_HOME", d.join("data"));
        fs::create_dir_all(d.join("w/dir 1/é")).unwrap();
        fs::write(d.join("w/a b%.txt"), "one").unwrap();
        fs::write(d.join("w/dir 1/é/x"), "deep").unwrap();
        assert!(list(&[]).is_empty());
        assert_eq!(run(Work::Trash(vec![d.join("w/a b%.txt"), d.join("w/dir 1")]), None), (2, vec![]));
        assert_eq!(fs::read_dir(d.join("w")).unwrap().count(), 0);
        // another of the same name, and a note that was left behind
        fs::write(d.join("data/Trash/info/a b% (2).txt.trashinfo"), "junk").unwrap();
        fs::write(d.join("w/a b%.txt"), "two").unwrap();
        assert_eq!(run(Work::Trash(vec![d.join("w/a b%.txt")]), None).0, 1);
        let v = list(&[]);
        assert_eq!(v.len(), 3, "{v:?}");
        assert!(v.iter().all(|i| i.from.starts_with(d.join("w")) && i.when.len() == 19));
        let note = fs::read_to_string(d.join("data/Trash/info/a b%.txt.trashinfo")).unwrap();
        assert!(note.starts_with("[Trash Info]\nPath=/") && note.contains("/a%20b%25.txt\n"), "{note}");
        // back, where another has come meanwhile
        fs::write(d.join("w/a b%.txt"), "three").unwrap();
        let of = |t: &str| v.iter().find(|i| i.file.is_file() && fs::read_to_string(&i.file).unwrap() == t).unwrap().clone();
        let (one, two) = (of("one"), of("two"));
        assert_eq!(run(Work::Restore(vec![one.clone()]), Some(Answer::Skip)).0, 0);
        assert!(one.file.exists() && one.info.exists());
        assert_eq!(run(Work::Restore(vec![one]), Some(Answer::Both)).0, 1);
        assert_eq!(fs::read_to_string(d.join("w/a b% (2).txt")).unwrap(), "one");
        // into a folder that is gone, too
        fs::remove_dir_all(d.join("w")).unwrap();
        let dir = v.iter().find(|i| i.file.is_dir()).unwrap().clone();
        assert_eq!(run(Work::Restore(vec![dir]), None).0, 1);
        assert_eq!(fs::read_to_string(d.join("w/dir 1/é/x")).unwrap(), "deep");
        assert_eq!(run(Work::Drop(vec![two.clone()]), None).0, 1);
        assert!(!two.info.exists() && list(&[]).is_empty());
        // the Trash can't be put in itself, and a note can't lead away
        assert_eq!(run(Work::Trash(vec![d.join("data/Trash")]), None).1.len(), 1);
        fs::write(d.join("data/Trash/files/z"), "").unwrap();
        fs::write(d.join("data/Trash/info/z.trashinfo"), "[Trash Info]\nPath=/a/../../etc/x\n").unwrap();
        assert!(list(&[]).is_empty());
        // another drive has its own
        let shm = Path::new("/dev/shm");
        if dev(shm) != dev(&d) && !there(&on_drive(shm)) {
            let far = shm.join(format!("dtops-t{}", std::process::id()));
            if fs::write(&far, "far").is_ok() {
                assert_eq!(run(Work::Trash(vec![far.clone()]), None).0, 1);
                let v: Vec<Item> = list(&[shm.into()]);
                assert_eq!((v.len(), &v[0].from), (1, &far));
                assert!(v[0].file.starts_with(on_drive(shm)));
                assert_eq!(run(Work::Restore(v), None).0, 1);
                assert_eq!(fs::read_to_string(&far).unwrap(), "far");
                fs::remove_file(far).unwrap();
                // only if there is nothing in it
                for f in ["files", "info", ""] {
                    let _ = fs::remove_dir(on_drive(shm).join(f));
                }
            }
        }
        fs::remove_dir_all(d).unwrap();
    }
}
