//! Filing cabinets: folders a group keeps together, held by a world and
//! copied to a real folder on each person's own computer.

use crate::lock::LockView;
use serde::{Deserialize, Serialize};

pub const CAB_FILE_MAX: u64 = 64 << 20;
/// how many files one cabinet holds, and how many removed ones it recalls
pub const CAB_FILES: usize = 1500;
pub const CAB_GONE: usize = 500;
pub const CAB_PEOPLE: usize = 100;
pub const CABS_MAX: usize = 50;
/// earlier versions kept of each file, and for how long
pub const OLD_MAX: usize = 5;
pub const OLD_SECS: u64 = 30 * 86400;
const DEPTH_MAX: usize = 8;

/// A file in a cabinet. A removed one stays listed for a while, without a
/// hash, so that everyone's copy goes too.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: String,
    pub hash: Option<String>,
    pub size: u64,
    /// when it was put here
    pub time: u64,
    pub by: String,
    /// goes up by one with each change
    pub n: u64,
    /// In a locked cabinet: what the file really is, sealed. `path` is
    /// then only a token, and `hash` and `size` are of the sealed file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<String>,
}

/// An earlier version of a file.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Old {
    pub hash: String,
    pub size: u64,
    pub time: u64,
    pub by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<String>,
}

/// What `dtsync` asks about one cabinet.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "q")]
pub enum Ask {
    /// All that is in it, unless nothing has changed since `mark`.
    List { mark: String },
    Fetch { hash: String, at: u64 },
    /// Put a file in, in place of the version `base`. Answered with Ready
    /// (then send it all in Chunks), or Stored if its contents are here.
    Store {
        path: String,
        base: Option<String>,
        hash: String,
        size: u64,
        /// for a locked cabinet, and the age of the key it is sealed with
        #[serde(default)]
        meta: Option<String>,
        #[serde(default)]
        epoch: u32,
    },
    Chunk { data: String },
    Remove { path: String, base: String },
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "r")]
pub enum Reply {
    Same,
    /// With `more`, another List follows with the rest.
    List {
        mark: String,
        name: String,
        files: Vec<Entry>,
        #[serde(default)]
        more: bool,
        #[serde(default)]
        lock: Option<LockView>,
    },
    Piece { data: String },
    Ready,
    Stored { n: u64 },
    /// Someone else changed that file first.
    Changed,
    No { why: String },
    /// There is no such cabinet, or it is not open to us.
    Shut,
}

/// What people do with a cabinet from inside the world.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "a")]
pub enum Act {
    Join,
    Leave,
    /// may anyone who comes to it join?
    Open { yes: bool },
    Add { who: u32 },
    Drop { key: String },
    GetBack { path: String, hash: String },
    /// Bring back this removed file and all that the same person removed
    /// within a few minutes of it.
    Undo { path: String },
    /// Lock an empty cabinet, or change the key of a locked one. Whoever
    /// is given no key is out.
    Lock { epoch: u32, grants: Vec<(String, String)>, roster: String },
    /// Let someone into a locked cabinet.
    Admit { key: String, grant: String, roster: String },
    Destroy,
}

/// A cabinet as shown to someone standing at it.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct View {
    pub id: String,
    pub name: String,
    pub by: String,
    pub manage: bool,
    pub member: bool,
    pub open: bool,
    /// a calendar, whose files are events
    #[serde(default)]
    pub cal: bool,
    /// keys and names; only for those who belong
    pub people: Vec<(String, String)>,
    pub mark: String,
    #[serde(default)]
    pub lock: Option<LockView>,
    /// None if nothing changed since the mark we gave
    pub files: Option<Vec<Entry>>,
}

/// Is this a path that every computer can hold safely? Relative, with no
/// way up or out, and nothing hidden.
pub fn path_ok(p: &str) -> bool {
    p.len() <= 200
        && p.split('/').count() <= DEPTH_MAX
        && p.split('/').all(|c| !c.is_empty() && !c.starts_with('.') && c.trim() == c && !c.contains('\\') && !c.chars().any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')))
}

/// Cut a long list so that each part fits in one message.
pub fn parts(files: Vec<Entry>) -> Vec<Vec<Entry>> {
    let mut out = vec![vec![]];
    let mut n = 0;
    for f in files {
        n += 300 + f.path.len() * 2 + f.meta.as_ref().map_or(0, String::len);
        if n > 400_000 {
            out.push(vec![]);
            n = 0;
        }
        out.last_mut().unwrap().push(f);
    }
    out
}

/// Would one of these need the other to be a folder?
pub fn clash(a: &str, b: &str) -> bool {
    let inside = |a: &str, b: &str| b.len() > a.len() && b.starts_with(a) && b.as_bytes()[a.len()] == b'/';
    inside(a, b) || inside(b, a)
}

/// What both sides had when they last agreed on a file.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Base {
    pub hash: String,
    pub n: u64,
    /// of our own copy, to see at a glance that it hasn't changed
    pub size: u64,
    pub mtime: i64,
}

#[derive(Debug, PartialEq)]
pub enum Step {
    Nothing,
    /// The two agree: note it.
    Agree,
    /// Gone on both sides.
    Forget,
    Fetch,
    /// Take our own copy away; the world has kept it as an earlier version.
    Discard,
    Store(Option<String>),
    Remove(String),
    /// Both changed: ours moves aside under another name.
    Conflict,
}

/// What to do about one file, from what we last agreed on, what is in our
/// folder, and what the world has. Whenever it is unclear who is right,
/// both copies are kept.
pub fn decide(base: Option<&Base>, local: Option<&str>, remote: Option<&Entry>) -> Step {
    let r = remote.and_then(|e| e.hash.as_deref());
    let b = base.map(|b| b.hash.as_str());
    if local == r {
        return match (local, base) {
            (Some(h), Some(b)) if b.hash == h && remote.is_some_and(|e| e.n == b.n) => Step::Nothing,
            (Some(_), _) => Step::Agree,
            (None, Some(_)) => Step::Forget,
            (None, None) => Step::Nothing,
        };
    }
    // a world put back from an old copy knows less than we do
    let went_back = base.is_some_and(|b| remote.is_none_or(|e| e.n < b.n));
    match (local, r) {
        (None, Some(r)) if b == Some(r) && !went_back => Step::Remove(r.into()),
        (None, _) => Step::Fetch,
        (l, None) if l == b && !went_back => Step::Discard,
        (_, None) => Step::Store(None),
        (l, Some(_)) if l == b && !went_back => Step::Fetch,
        (_, Some(r)) if b == Some(r) => Step::Store(Some(r.into())),
        _ => Step::Conflict,
    }
}

/// `notes.txt` -> `notes (mira's copy).txt`, and `... copy 2)` and so on.
pub fn copy_name(path: &str, who: &str, nth: u32) -> String {
    let (dir, file) = path.rsplit_once('/').map_or(("", path), |(d, f)| (d, f));
    let (stem, ext) = file.rsplit_once('.').filter(|s| !s.0.is_empty()).map_or((file, String::new()), |(s, e)| (s, format!(".{e}")));
    let more = if nth > 1 { format!(" {nth}") } else { String::new() };
    let mut stem = stem.to_string();
    // keep within the length a path may have
    while dir.len() + stem.len() + ext.len() + who.len() + more.len() + 12 > 200 && stem.pop().is_some() {}
    let name = format!("{} ({who}'s copy{more}){ext}", stem.trim_end());
    if dir.is_empty() { name } else { format!("{dir}/{name}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn e(h: Option<&str>, n: u64) -> Entry {
        Entry { path: "f".into(), hash: h.map(String::from), size: 1, time: 0, by: String::new(), n, meta: None }
    }
    fn b(h: &str, n: u64) -> Base {
        Base { hash: h.into(), n, size: 1, mtime: 0 }
    }
    #[test]
    fn paths() {
        for ok in ["a", "a/b.txt", "Plans 2026/über uns.odt", "a/b/c/d/e/f/g/h"] {
            assert!(path_ok(ok), "{ok}");
        }
        for bad in ["", "/a", "a/", "a//b", "..", "../a", "a/../b", ".ssh/x", "a/.b", " a", "a ", "a\nb", "a\\b", "a\u{202e}txt.exe", "a/b/c/d/e/f/g/h/i", &"x".repeat(201)] {
            assert!(!path_ok(bad), "{bad:?}");
        }
        assert!(clash("a", "a/b") && clash("a/b", "a") && !clash("a", "ab") && !clash("a", "a"));
        assert_eq!(copy_name("x/notes.txt", "mira", 1), "x/notes (mira's copy).txt");
        assert_eq!(copy_name("README", "mira", 2), "README (mira's copy 2)");
        assert!(path_ok(&copy_name(&"é".repeat(100), "mira", 3)));
    }
    #[test]
    fn ordinary_changes() {
        // nothing, new here, new there
        assert_eq!(decide(Some(&b("A", 1)), Some("A"), Some(&e(Some("A"), 1))), Step::Nothing);
        assert_eq!(decide(None, Some("A"), None), Step::Store(None));
        assert_eq!(decide(None, None, Some(&e(Some("A"), 1))), Step::Fetch);
        // changed here, changed there
        assert_eq!(decide(Some(&b("A", 1)), Some("B"), Some(&e(Some("A"), 1))), Step::Store(Some("A".into())));
        assert_eq!(decide(Some(&b("A", 1)), Some("A"), Some(&e(Some("B"), 2))), Step::Fetch);
        // removed here, removed there, removed by both
        assert_eq!(decide(Some(&b("A", 1)), None, Some(&e(Some("A"), 1))), Step::Remove("A".into()));
        assert_eq!(decide(Some(&b("A", 1)), Some("A"), Some(&e(None, 2))), Step::Discard);
        assert_eq!(decide(Some(&b("A", 1)), None, Some(&e(None, 2))), Step::Forget);
    }
    #[test]
    fn when_unclear_nothing_is_lost() {
        // both changed it; both made it
        assert_eq!(decide(Some(&b("A", 1)), Some("B"), Some(&e(Some("C"), 2))), Step::Conflict);
        assert_eq!(decide(None, Some("B"), Some(&e(Some("C"), 1))), Step::Conflict);
        // one changed it while the other removed it: the change stays
        assert_eq!(decide(Some(&b("A", 1)), Some("B"), Some(&e(None, 2))), Step::Store(None));
        assert_eq!(decide(Some(&b("A", 1)), None, Some(&e(Some("B"), 2))), Step::Fetch);
        // the world lost its records: that is not a removal
        assert_eq!(decide(Some(&b("A", 7)), Some("A"), None), Step::Store(None));
        assert_eq!(decide(Some(&b("A", 7)), Some("A"), Some(&e(None, 3))), Step::Store(None));
        assert_eq!(decide(Some(&b("A", 7)), Some("A"), Some(&e(Some("old"), 3))), Step::Conflict);
        // and nothing we don't have any more is taken from it then
        assert_eq!(decide(Some(&b("A", 7)), None, Some(&e(Some("A"), 3))), Step::Fetch);
    }
    /// Every combination: our copy only ever goes when the world has it.
    #[test]
    fn never_discards_what_the_world_lacks() {
        let hashes = [None, Some("A"), Some("B"), Some("C")];
        for bh in hashes {
            for bn in 1..4 {
                for l in hashes {
                    for r in hashes {
                        for rn in 1..4 {
                            let base = bh.map(|h| b(h, bn));
                            let s = decide(base.as_ref(), l, Some(&e(r, rn)));
                            // without a second copy, only a version the world
                            // has seen may be replaced or taken away
                            if matches!(s, Step::Discard) || (s == Step::Fetch && l.is_some()) {
                                assert!(l == bh && rn >= bn, "{bh:?} {bn} {l:?} {r:?} {rn}");
                            }
                            if let Step::Store(Some(x)) | Step::Remove(x) = &s {
                                assert!(r == Some(x) && bh == Some(x));
                            }
                        }
                    }
                }
            }
        }
    }
}
