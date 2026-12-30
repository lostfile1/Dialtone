//! Storage: files that people keep on a world's server. They are locked on
//! the way there, each with a key of its own, so the server holds what it
//! can't read. Who a file is shared with gets its key, sealed for them; a
//! file for everyone has its key lying open next to it.
//!
//! A file travels in parts, each locked by itself, so that a big one never
//! has to be in memory and can go on where it broke off.

use crate::*;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};

/// of the file itself
pub const PART: usize = 256 << 10;
/// and as it is stored
pub const LOCKED_PART: usize = PART + 16;
pub const FILE_MAX: u64 = 2 << 30;
/// how many files and folders one person can have
pub const FILES_MAX: usize = 5000;
pub const PEOPLE_MAX: usize = 100;
/// how many shelves a file can be on
pub const SHELVES_MAX: usize = 8;
pub const META_MAX: usize = 2048;
/// parts asked for at once
pub const PARTS_MAX: u32 = 32;

pub fn parts_of(size: u64) -> u64 {
    size.div_ceil(PART as u64).max(1)
}
/// What a file takes up once it is locked.
pub fn locked(size: u64) -> u64 {
    size + 16 * parts_of(size)
}
/// Could something locked be this long?
pub fn locked_ok(n: u64) -> bool {
    let parts = n.div_ceil(LOCKED_PART as u64);
    n >= 16 && n <= locked(FILE_MAX) && locked(n - 16 * parts) == n
}

/// What is known of a file by those who may open it. A folder has no key.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Meta {
    pub id: String,
    /// with the folders it is in
    pub name: String,
    pub size: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// when it was last changed where it came from
    #[serde(default)]
    pub time: u64,
}

const OWN: &str = "dialtone-store-own";
const GIVE: &str = "dialtone-store-give";

impl Meta {
    /// A new file, or a folder if it has no size.
    pub fn new(name: &str, size: Option<u64>, time: u64) -> Meta {
        Meta { id: nonce()[..32].into(), name: name.into(), size: size.unwrap_or(0), key: if size.is_some() { nonce() } else { String::new() }, time }
    }
    pub fn is_dir(&self) -> bool {
        self.key.is_empty()
    }
    fn ok(self, id: &str) -> Option<Meta> {
        (self.id == id && cabinet::path_ok(&self.name) && self.size <= FILE_MAX && (self.key.is_empty() || self.key.len() == 64)).then_some(self)
    }
    /// Lock it for ourselves.
    pub fn for_me(&self, me: &Identity) -> Option<String> {
        seal_for(me, &me.public_hex(), OWN, &serde_json::to_string(self).ok()?)
    }
    /// Lock it for someone else, who sees it under this name.
    pub fn for_them(&self, me: &Identity, to: &str, name: &str) -> Option<String> {
        seal_for(me, to, GIVE, &serde_json::to_string(&Meta { name: name.into(), ..self.clone() }).ok()?)
    }
    /// Open one of ours, or one that `by` gave us.
    pub fn open(me: &Identity, by: &str, id: &str, sealed: &str) -> Option<Meta> {
        let sort = if me.public_hex() == by { OWN } else { GIVE };
        let (_, t) = open_from(me, by, sort, sealed)?;
        serde_json::from_str::<Meta>(&t).ok()?.ok(id)
    }
    /// One that lies open to everyone.
    pub fn public(p: &Public, id: &str) -> Option<Meta> {
        Meta { id: id.into(), name: p.name.clone(), size: p.size, key: p.key.clone(), time: p.time }.ok(id)
    }
    fn cipher(&self) -> Option<ChaCha20Poly1305> {
        let k: [u8; 32] = unhex(&self.key)?.try_into().ok()?;
        Some(ChaCha20Poly1305::new(Key::from_slice(&k)))
    }
    /// Its number, and whether it is the last, go into how a part is locked:
    /// so parts can't change places, and none can be missing at the end.
    fn nonce(&self, i: u64) -> [u8; 12] {
        let mut n = [0; 12];
        n[..8].copy_from_slice(&i.to_be_bytes());
        n[8] = (i + 1 == parts_of(self.size)) as u8;
        n
    }
    pub fn lock(&self, i: u64, part: &[u8]) -> Option<Vec<u8>> {
        self.cipher()?.encrypt(Nonce::from_slice(&self.nonce(i)), part).ok()
    }
    pub fn unlock(&self, i: u64, part: &[u8]) -> Option<Vec<u8>> {
        let v = self.cipher()?.decrypt(Nonce::from_slice(&self.nonce(i)), part).ok()?;
        let want = if i + 1 == parts_of(self.size) { self.size - i * PART as u64 } else { PART as u64 };
        (v.len() as u64 == want).then_some(v)
    }
}

/// A file for everyone: the server can read it too.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Public {
    pub name: String,
    pub size: u64,
    pub key: String,
    #[serde(default)]
    pub time: u64,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Which {
    Mine,
    /// given to us
    Given,
    Everyone,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "q")]
pub enum Ask {
    List { which: Which },
    /// What is on a shelf that we have opened in the world.
    Shelf { shelf: String },
    /// A new file of this size, locked, or a folder if it is 0. Answered
    /// with Go, or Done for a folder.
    New { id: String, size: u64, meta: String },
    /// Go on with one that broke off.
    More { id: String },
    /// Parts from the one numbered `at`. Answered with Here, and then that
    /// many bytes in frames.
    Get { by: String, id: String, at: u64, parts: u32 },
    /// Another name, or other people. What isn't there stays.
    Set {
        id: String,
        #[serde(default)]
        meta: Option<String>,
        /// keys, and what is locked for each
        #[serde(default)]
        with: Option<Vec<(String, String)>>,
        /// one for everyone, none for not
        #[serde(default)]
        public: Option<Vec<Public>>,
        /// shelves it is on, and what those who open them see
        #[serde(default)]
        shelves: Option<Vec<(String, Public)>>,
        /// nobody needs to be told
        #[serde(default)]
        quiet: bool,
    },
    Drop { ids: Vec<String> },
    /// No longer for everyone, for those who keep order; or off a shelf,
    /// for those who build where it stands.
    Hide {
        by: String,
        id: String,
        #[serde(default)]
        shelf: Option<String>,
    },
    /// Someone who was here, by the start of their name.
    Who { name: String },
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "r")]
pub enum Reply {
    /// With `more`, the rest follows.
    List { items: Vec<Item>, more: bool, room: Room },
    /// Send it from this byte on, in frames of a part each. Then comes Done.
    Go { at: u64 },
    Here { bytes: u64 },
    Done,
    Person { key: String, name: String },
    No { why: String },
}

/// What someone can have here.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Room {
    pub world: String,
    /// may we put in more?
    pub may: bool,
    pub used: u64,
    /// at most; 0 for as much as there is
    pub each: u64,
    /// may we take down what others show everyone?
    #[serde(default)]
    pub staff: bool,
    /// shelves that hold something of ours, and where they are
    #[serde(default)]
    pub shelves: Vec<(String, String)>,
    /// may we add to the shelf that was asked for?
    #[serde(default)]
    pub adds: bool,
}

/// A file as the server knows it.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Item {
    pub id: String,
    pub by: String,
    pub name: String,
    pub size: u64,
    /// how much of it is there
    pub got: u64,
    /// when it came, or when it was first shared with us
    pub time: u64,
    /// locked for us; empty for one that is everyone's
    pub meta: String,
    #[serde(default)]
    pub public: Option<Public>,
    /// for the owner: whom it is shared with, keys and names
    #[serde(default)]
    pub with: Vec<(String, String)>,
    #[serde(default)]
    pub shelves: Vec<String>,
}

/// Cut a long list so that each part fits in one message.
pub fn pages(items: Vec<Item>) -> Vec<Vec<Item>> {
    let mut out = vec![vec![]];
    let mut n = 0;
    for i in items {
        n += 400 + i.meta.len() + i.with.len() * 130 + i.public.as_ref().map_or(0, |p| 200 + p.name.len() * 2);
        if n > 400_000 {
            out.push(vec![]);
            n = 0;
        }
        out.last_mut().unwrap().push(i);
    }
    out
}

pub fn shelf_ok(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
pub fn id_ok(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

// ---- parts on the line ----
// They go as they are, not as text: a file is big enough as it is.

impl Sealer {
    pub fn send_frame(&mut self, w: &mut impl Write, b: &[u8]) -> std::io::Result<()> {
        let ct = self.seal(b).ok_or_else(|| std::io::Error::other("seal failed"))?;
        w.write_all(&(ct.len() as u32).to_be_bytes())?;
        w.write_all(&ct)
    }
}
impl Opener {
    pub fn recv_frame(&mut self, r: &mut impl std::io::Read) -> std::io::Result<Vec<u8>> {
        let mut n = [0; 4];
        r.read_exact(&mut n)?;
        let n = u32::from_be_bytes(n) as usize;
        if n > LOCKED_PART + 16 {
            return Err(std::io::Error::other("bad frame"));
        }
        let mut ct = vec![0; n];
        r.read_exact(&mut ct)?;
        self.open(&ct).ok_or_else(|| std::io::Error::other("message failed authentication"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn who() -> Identity {
        let p = std::env::temp_dir().join(format!("dt-store-{}", nonce()));
        let i = Identity::load_or_create(&p).unwrap();
        let _ = std::fs::remove_file(p);
        i
    }
    #[test]
    fn sizes() {
        for n in [0, 1, PART as u64 - 1, PART as u64, PART as u64 + 1, 3 * PART as u64, FILE_MAX] {
            assert!(locked_ok(locked(n)), "{n}");
        }
        assert!(!locked_ok(0) && !locked_ok(15) && !locked_ok(LOCKED_PART as u64 + 5) && !locked_ok(locked(FILE_MAX) + 1) && !locked_ok(u64::MAX));
    }
    #[test]
    fn who_can_open_what() {
        let (me, ann, eve) = (who(), who(), who());
        let m = Meta::new("Trip/a.jpg", Some(5), 7);
        let (mine, my_key) = (m.for_me(&me).unwrap(), me.public_hex());
        assert_eq!(Meta::open(&me, &my_key, &m.id, &mine), Some(m.clone()));
        assert!(mine.len() <= META_MAX);
        let hers = m.for_them(&me, &ann.public_hex(), "a.jpg").unwrap();
        assert_eq!(Meta::open(&ann, &my_key, &m.id, &hers).unwrap().name, "a.jpg");
        assert!(Meta::open(&eve, &my_key, &m.id, &hers).is_none());
        // not as from someone else, for another file, or as one's own
        assert!(Meta::open(&ann, &eve.public_hex(), &m.id, &hers).is_none());
        assert!(Meta::open(&ann, &my_key, &"0".repeat(32), &hers).is_none());
        assert!(Meta::open(&ann, &ann.public_hex(), &m.id, &hers).is_none());
        let bad = Meta { name: "../../x".into(), ..m };
        assert!(Meta::open(&ann, &my_key, &bad.id, &bad.for_them(&me, &ann.public_hex(), "../../x").unwrap()).is_none());
        let long = Meta::new(&format!("{}/{}", "\"".repeat(99), "\"".repeat(100)), Some(FILE_MAX), u64::MAX);
        assert!(long.for_me(&me).unwrap().len() <= META_MAX);
    }
    #[test]
    fn parts_stay_in_place() {
        let m = Meta::new("a", Some(PART as u64 + 3), 0);
        let (a, b) = (m.lock(0, &vec![7; PART]).unwrap(), m.lock(1, b"end").unwrap());
        assert_eq!((a.len(), a.len() as u64 + b.len() as u64), (LOCKED_PART, locked(m.size)));
        assert_eq!(m.unlock(1, &b).unwrap(), b"end");
        assert!(m.unlock(0, &a).is_some() && m.unlock(1, &a).is_none() && m.unlock(0, &b).is_none());
        // cut off after the first part: the first can't pass for the last
        assert!(Meta { size: PART as u64, ..m.clone() }.unlock(0, &a).is_none());
        let none = Meta::new("e", Some(0), 0);
        assert_eq!(none.unlock(0, &none.lock(0, b"").unwrap()).unwrap(), b"");
    }
}
