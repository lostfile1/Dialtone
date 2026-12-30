//! What is in a folder, in the Trash, or was found.

use dtops::trash;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

#[derive(Clone, PartialEq, Debug)]
pub enum Where {
    Folder(PathBuf),
    Trash,
    /// on the server of a world
    Stored(crate::store::Spot),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sort {
    Name,
    Date,
    Size,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub path: PathBuf,
    /// as it is shown
    pub name: String,
    pub dir: bool,
    pub size: u64,
    /// when it was changed last, in seconds
    pub when: i64,
    pub item: Option<trash::Item>,
    /// what is known of it, if it is on a server
    pub kept: Option<Box<dtnet::store::Kept>>,
}
impl Entry {
    fn of(path: PathBuf, name: String) -> Entry {
        let m = path.metadata().or_else(|_| path.symlink_metadata()).ok();
        Entry { dir: m.as_ref().is_some_and(|m| m.is_dir()), size: m.as_ref().map_or(0, |m| m.len()), when: m.map_or(0, |m| m.mtime()), path, name, item: None, kept: None }
    }
}

pub fn folder(dir: &Path, hidden: bool, by: Sort) -> std::io::Result<Vec<Entry>> {
    let mut v: Vec<Entry> = std::fs::read_dir(dir)?.flatten().filter(|e| {
        let n = e.file_name();
        // what is being copied isn't to be touched yet
        let part = n.as_bytes().starts_with(b".dialtone-") && n.as_bytes().ends_with(b".part");
        !part && (hidden || !n.as_bytes().starts_with(b"."))
    }).map(|e| Entry::of(e.path(), e.file_name().to_string_lossy().into_owned())).collect();
    sort(&mut v, by);
    Ok(v)
}
pub fn sort(v: &mut [Entry], by: Sort) {
    v.sort_by(|a, b| {
        let first = match by {
            Sort::Name => std::cmp::Ordering::Equal,
            Sort::Date => b.when.cmp(&a.when),
            Sort::Size => b.size.cmp(&a.size),
        };
        b.dir.cmp(&a.dir).then(first).then_with(|| natural(&a.name, &b.name))
    });
}
/// Numbers in names by what they are worth: 2 before 10.
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let key = |s: &str| {
        let mut out: Vec<(bool, u64, String)> = vec![];
        let mut rest = s;
        while let Some(c) = rest.chars().next() {
            let digit = c.is_ascii_digit();
            let n = rest.find(|x: char| x.is_ascii_digit() != digit).unwrap_or(rest.len());
            let (part, more) = rest.split_at(n);
            out.push(if digit { (false, part.parse().unwrap_or(u64::MAX), String::new()) } else { (true, 0, part.to_lowercase()) });
            rest = more;
        }
        out
    };
    key(a).cmp(&key(b)).then(a.cmp(b))
}

pub fn thrown_away(drives: &[PathBuf]) -> Vec<Entry> {
    trash::list(drives).into_iter().map(|i| {
        let n = i.from.file_name().unwrap_or_default().to_string_lossy().into_owned();
        Entry { item: Some(i.clone()), ..Entry::of(i.file, n) }
    }).collect()
}

/// A search that goes on by itself: what it has found comes a little at a
/// time, and it ends when nobody wants it any more.
pub struct Hunt {
    pub rx: Receiver<Vec<Entry>>,
    stop: Arc<AtomicBool>,
    pub over: bool,
}
pub const MOST: usize = 2000;
impl Hunt {
    pub fn new(base: PathBuf, what: &str, hidden: bool) -> Hunt {
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (s, q) = (stop.clone(), what.to_lowercase());
        std::thread::spawn(move || {
            let mut todo = std::collections::VecDeque::from([base.clone()]);
            let (mut got, mut n) = (vec![], 0);
            let mut told = std::time::Instant::now();
            while let Some(d) = todo.pop_front() {
                for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                    if s.load(Ordering::Relaxed) {
                        return;
                    }
                    let name = e.file_name();
                    if !hidden && name.as_bytes().starts_with(b".") {
                        continue;
                    }
                    // a link to a folder could lead round and round
                    if e.file_type().is_ok_and(|t| t.is_dir()) {
                        todo.push_back(e.path());
                    }
                    if name.to_string_lossy().to_lowercase().contains(&q) {
                        let p = e.path();
                        let short = p.strip_prefix(&base).unwrap_or(&p).display().to_string();
                        got.push(Entry::of(p, short));
                        n += 1;
                    }
                    if n >= MOST {
                        let _ = tx.send(got);
                        return;
                    }
                }
                if !got.is_empty() && told.elapsed().as_millis() > 150 {
                    told = std::time::Instant::now();
                    if tx.send(std::mem::take(&mut got)).is_err() {
                        return;
                    }
                }
            }
            let _ = tx.send(got);
        });
        Hunt { rx, stop, over: false }
    }
}
impl Drop for Hunt {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

// ---- lists of files as programs hand them to each other ----

pub fn to_uris(v: &[PathBuf]) -> String {
    v.iter().map(|p| {
        let t: String = p.as_os_str().as_bytes().iter().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(b) { (*b as char).to_string() } else { format!("%{b:02X}") }).collect();
        if crate::store::is_stored(p) { format!("{}{}\r\n", crate::store::SCHEME, &t[crate::store::SCHEME.len() + 2..]) } else { format!("file://{t}\r\n") }
    }).collect()
}
/// The files of this computer among them.
pub fn from_uris(t: &str) -> Vec<PathBuf> {
    t.lines().map(str::trim).filter_map(|l| {
        let (l, mut out) = match l.strip_prefix(crate::store::SCHEME) {
            Some(l) => (l, crate::store::SCHEME.as_bytes().to_vec()),
            None => {
                let l = l.strip_prefix("file://")?;
                // there may be the name of a computer first
                (&l[l.find('/')?..], vec![])
            }
        };
        let (b, mut i) = (l.as_bytes(), 0);
        while i < b.len() {
            let n = (b[i] == b'%').then(|| l.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
            out.push(n.unwrap_or(b[i]));
            i += if n.is_some() { 3 } else { 1 };
        }
        Some(std::ffi::OsString::from_vec(out).into())
    }).collect()
}

/// `29 Dec 14:02`, or with the year if it was another.
pub fn day(t: i64) -> String {
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let (mut a, mut b): (libc::tm, libc::tm) = (std::mem::zeroed(), std::mem::zeroed());
        let t = t as libc::time_t;
        libc::localtime_r(&t, &mut a);
        libc::localtime_r(&now, &mut b);
        let m = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][a.tm_mon.clamp(0, 11) as usize];
        if a.tm_year == b.tm_year { format!("{:2} {m} {:02}:{:02}", a.tm_mday, a.tm_hour, a.tm_min) } else { format!("{:2} {m}  {}", a.tm_mday, a.tm_year + 1900) }
    }
}
/// The same from `2026-12-29T18:00:00`.
pub fn day_of(t: &str) -> String {
    let n: Vec<i32> = t.split(['-', 'T', ':']).filter_map(|p| p.parse().ok()).collect();
    let [y, mo, d, h, mi, ..] = n[..] else { return String::new() };
    unsafe {
        let mut m: libc::tm = std::mem::zeroed();
        (m.tm_year, m.tm_mon, m.tm_mday, m.tm_hour, m.tm_min, m.tm_isdst) = (y - 1900, mo - 1, d, h, mi, -1);
        day(libc::mktime(&mut m) as i64)
    }
}
pub fn human(n: u64) -> String {
    match n {
        0..=999 => format!("{n} B"),
        1000..=999_999 => format!("{:.1} KB", n as f64 / 1e3),
        1_000_000..=999_999_999 => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{:.1} GB", n as f64 / 1e9),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handing_over() {
        let v: Vec<PathBuf> = vec!["/a b/é%.txt".into(), "/x#?".into()];
        let t = to_uris(&v);
        assert_eq!(t, "file:///a%20b/%C3%A9%25.txt\r\nfile:///x%23%3F\r\n");
        assert_eq!(from_uris(&t), v);
        assert_eq!(from_uris("copy\nfile://pc/a%20b\n# note\nhttp://x/y\nfile:///c"), [PathBuf::from("/a b"), "/c".into()]);
    }
    #[test]
    fn days() {
        assert_eq!(day_of("2001-02-03T04:05:06"), " 3 Feb  2001");
        assert_eq!(day_of("junk"), "");
    }
    #[test]
    fn in_order() {
        let e = |n: &str, dir: bool, size: u64, when: i64| Entry { path: n.into(), name: n.into(), dir, size, when, item: None, kept: None };
        let mut v = vec![e("b10", false, 1, 3), e("B2", false, 9, 1), e("a", false, 5, 2), e("z", true, 0, 0)];
        let names = |v: &[Entry]| v.iter().map(|e| e.name.clone()).collect::<Vec<_>>().join(" ");
        sort(&mut v, Sort::Name);
        assert_eq!(names(&v), "z a B2 b10");
        sort(&mut v, Sort::Size);
        assert_eq!(names(&v), "z B2 a b10");
        sort(&mut v, Sort::Date);
        assert_eq!(names(&v), "z b10 a B2");
    }
    #[test]
    fn hunting() {
        let d = std::env::temp_dir().join(format!("dthunt{}", std::process::id()));
        std::fs::create_dir_all(d.join("in/Deep Notes/.x")).unwrap();
        for f in ["note.txt", "in/other", "in/Deep Notes/my NOTE", "in/Deep Notes/.x/note"] {
            std::fs::write(d.join(f), "").unwrap();
        }
        std::os::unix::fs::symlink(&d, d.join("in/round")).unwrap();
        let h = Hunt::new(d.clone(), "Note", false);
        let mut v: Vec<String> = h.rx.iter().flatten().map(|e| e.name).collect();
        v.sort();
        assert_eq!(v, ["in/Deep Notes", "in/Deep Notes/my NOTE", "note.txt"]);
        std::fs::remove_dir_all(d).unwrap();
    }
}
