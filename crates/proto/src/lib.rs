//! Dialtone wire protocol and key identity.
//!
//! Transport: TCP, one message per line. The two Hello lines are plain JSON;
//! everything after them is JSON sealed with ChaCha20-Poly1305 under keys
//! from an X25519 exchange that both Hello signatures cover.
//! Identity: an ed25519 keypair. There are no accounts and no central
//! directory; a player *is* their public key, and so is a world.

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

pub const DEFAULT_PORT: u16 = 4040;
pub const MAX_LINE: usize = 1 << 20;

// ---- tiles ----
pub const T_GRASS: u8 = 0;
pub const T_WATER: u8 = 1;
pub const T_WALL: u8 = 2;
pub const T_FLOOR: u8 = 3;
pub const T_PATH: u8 = 4;
pub const T_TREE: u8 = 5;
pub const T_SAND: u8 = 6;
pub const T_FLOWERS: u8 = 7;
pub const TILE_COUNT: u8 = 8;
pub const TILE_NAMES: [&str; 8] = ["grass", "water", "wall", "floor", "path", "tree", "sand", "flowers"];

pub fn walkable(t: u8) -> bool {
    !matches!(t, T_WATER | T_WALL | T_TREE)
}

// ---- avatars ----
pub const SKINS: u8 = 6;
pub const HAIRS: u8 = 5;
pub const COLORS: u8 = 8;
pub const HATS: u8 = 5;

/// How an avatar looks. Every field is an index into a small fixed palette,
/// so a look is tiny on the wire and every client can draw every avatar.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    pub skin: u8,
    pub hair: u8,
    pub hair_col: u8,
    /// 0 = a colour taken from your key
    pub shirt: u8,
    pub pants: u8,
    pub hat: u8,
}

impl Look {
    pub fn clamped(self) -> Look {
        Look { skin: self.skin % SKINS, hair: self.hair % HAIRS, hair_col: self.hair_col % COLORS, shirt: self.shirt % (COLORS + 1), pants: self.pants % COLORS, hat: self.hat % HATS }
    }
}

// ---- items ----
pub const ITEM_NAMES: [&str; 8] = ["key", "flower", "gem", "star", "cup", "book", "disk", "coin"];

/// An item you own. It is a certificate: the world that gave it to you
/// signed (kind, name, itself, your key). Any other world can check that
/// signature without asking anyone, so your things travel with you and
/// can't be forged or copied onto another key.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: u8,
    pub name: String,
    pub world: String,
    pub world_name: String,
    pub owner: String,
    pub sig: String,
}

pub fn item_msg(kind: u8, name: &str, world: &str, world_name: &str, owner: &str) -> Vec<u8> {
    format!("dialtone-item-v1|{kind}|{}|{name}|{world}|{}|{world_name}|{owner}", name.len(), world_name.len()).into_bytes()
}

pub fn item_valid(i: &Item) -> bool {
    (i.kind as usize) < ITEM_NAMES.len() && i.name.len() <= 40 && i.world_name.len() <= 60 && verify(&i.world, &item_msg(i.kind, &i.name, &i.world, &i.world_name, &i.owner), &i.sig)
}

/// What everyone else sees of the item a player is holding.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Held {
    pub kind: u8,
    pub name: String,
    pub from: String,
}

/// An item lying in a world; everyone who visits can take their own copy.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct WorldItem {
    pub x: i32,
    pub y: i32,
    pub kind: u8,
    pub name: String,
}

// ---- messages ----
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Player {
    pub id: u32,
    /// Display name, always `nick#keytag`; the tag comes from the public key
    /// so a nickname cannot be impersonated.
    pub name: String,
    pub key: String,
    pub x: i32,
    pub y: i32,
    #[serde(default)]
    pub look: Look,
    #[serde(default)]
    pub held: Option<Held>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Portal {
    pub x: i32,
    pub y: i32,
    pub addr: String,
    pub label: String,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "t")]
pub enum C2S {
    Hello { nonce: String, eph: String },
    Login { key: String, nick: String, sig: String, look: Look },
    Move { x: i32, y: i32 },
    Chat { text: String },
    SetTile { x: i32, y: i32, tile: u8 },
    SetLook { look: Look },
    /// Take a copy of the item you are standing on.
    Take,
    /// Hold one of your items (or nothing) for others to see.
    Hold { item: Option<Item> },
    /// Offer a file to another player (by their id in this world).
    FileOffer { to: u32, name: String, size: u64, eph: String, sig: String },
    FileAnswer { xfer: u32, accept: bool, eph: String, sig: String },
    /// `data` is hex of a chunk sealed with the two players' own key; the
    /// world relays it but cannot read it.
    FileChunk { xfer: u32, data: String, last: bool },
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "t")]
pub enum S2C {
    Hello { world_key: String, nonce: String, eph: String, sig: String },
    Welcome {
        you: u32,
        owner: bool,
        can_build: bool,
        name: String,
        w: i32,
        h: i32,
        /// hex, one byte per tile, row-major
        tiles: String,
        players: Vec<Player>,
        portals: Vec<Portal>,
        items: Vec<WorldItem>,
    },
    Join { player: Player },
    Leave { id: u32 },
    Move { id: u32, x: i32, y: i32 },
    Chat { from: String, text: String },
    Tile { x: i32, y: i32, tile: u8 },
    Portals { portals: Vec<Portal> },
    Items { items: Vec<WorldItem> },
    Whisper { from: String, to: String, text: String },
    Look { id: u32, look: Look },
    Held { id: u32, held: Option<Held> },
    Grant { item: Item },
    Role { can_build: bool },
    FileOffer { xfer: u32, from: u32, name: String, size: u64, eph: String, sig: String },
    /// Tells the sender their offer was delivered, and its transfer number.
    FileSent { xfer: u32 },
    FileAnswer { xfer: u32, accept: bool, eph: String, sig: String },
    FileChunk { xfer: u32, data: String, last: bool },
    /// The transfer was dropped (someone left, or it broke the rules).
    FileEnd { xfer: u32, why: String },
    Info { text: String },
    Error { text: String },
}

pub fn write_msg<T: Serialize>(w: &mut impl Write, m: &T) -> std::io::Result<()> {
    let mut s = serde_json::to_string(m).map_err(std::io::Error::other)?;
    s.push('\n');
    w.write_all(s.as_bytes())?;
    w.flush()
}

pub fn read_msg<T: DeserializeOwned>(r: &mut impl BufRead) -> std::io::Result<T> {
    let mut line = String::new();
    let n = std::io::Read::take(&mut *r, MAX_LINE as u64).read_line(&mut line)?;
    if n == 0 {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    serde_json::from_str(&line).map_err(std::io::Error::other)
}

// ---- hex / random ----
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

pub fn nonce() -> String {
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).expect("system randomness");
    hex(&b)
}

// ---- identity ----
pub struct Identity {
    key: SigningKey,
}

impl Identity {
    /// Load the key at `path`, creating a fresh one (mode 0600) if missing.
    pub fn load_or_create(path: &Path) -> std::io::Result<Identity> {
        if let Ok(s) = std::fs::read_to_string(path) {
            let b = unhex(s.trim()).filter(|b| b.len() == 32).ok_or_else(|| std::io::Error::other("corrupt key file"))?;
            let mut a = [0u8; 32];
            a.copy_from_slice(&b);
            return Ok(Identity { key: SigningKey::from_bytes(&a) });
        }
        let mut a = [0u8; 32];
        getrandom::getrandom(&mut a).map_err(|e| std::io::Error::other(e.to_string()))?;
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        {
            use std::os::unix::fs::OpenOptionsExt;
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
            f.write_all(hex(&a).as_bytes())?;
        }
        Ok(Identity { key: SigningKey::from_bytes(&a) })
    }

    pub fn public_hex(&self) -> String {
        hex(self.key.verifying_key().as_bytes())
    }

    pub fn sign(&self, msg: &[u8]) -> String {
        hex(&self.key.sign(msg).to_bytes())
    }
}

pub fn verify(pub_hex: &str, msg: &[u8], sig_hex: &str) -> bool {
    let (Some(p), Some(s)) = (unhex(pub_hex), unhex(sig_hex)) else { return false };
    let (Ok(p), Ok(s)) = (<[u8; 32]>::try_from(p), <[u8; 64]>::try_from(s)) else { return false };
    let Ok(vk) = VerifyingKey::from_bytes(&p) else { return false };
    vk.verify(msg, &Signature::from_bytes(&s)).is_ok()
}

/// Short key preview shown after every nickname.
pub fn tag(pub_hex: &str) -> String {
    pub_hex.chars().take(8).collect()
}

/// What a player signs to log in: bound to this world's key, its nonce and
/// both sides' session keys, so a signature cannot be replayed to another
/// world or another session, or relayed by someone in the middle.
pub fn login_msg(server_nonce: &str, world_key: &str, client_eph: &str, world_eph: &str) -> Vec<u8> {
    format!("dialtone-login-v2|{server_nonce}|{world_key}|{client_eph}|{world_eph}").into_bytes()
}

/// What a world signs to prove it holds its key and owns this session.
pub fn world_msg(client_nonce: &str, client_eph: &str, world_eph: &str) -> Vec<u8> {
    format!("dialtone-world-v2|{client_nonce}|{client_eph}|{world_eph}").into_bytes()
}

// ---- player-to-player files ----
pub const FILE_MAX: u64 = 16 << 20;
pub const FILE_CHUNK: usize = 32 * 1024;

/// What the sender signs: their one-off key, the file, and exactly who it
/// is from and for. The receiver checks it against the sender's identity.
pub fn file_offer_msg(eph: &str, name: &str, size: u64, from_key: &str, to_key: &str) -> Vec<u8> {
    format!("dialtone-file-v1|offer|{eph}|{size}|{}|{name}|{from_key}|{to_key}", name.len()).into_bytes()
}

/// What the receiver signs when accepting.
pub fn file_accept_msg(eph: &str, offer_eph: &str, from_key: &str, to_key: &str) -> Vec<u8> {
    format!("dialtone-file-v1|accept|{eph}|{offer_eph}|{from_key}|{to_key}").into_bytes()
}

// ---- encrypted session ----
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use sha2::{Digest, Sha256};

/// A one-session X25519 key.
pub struct EphKey(x25519_dalek::StaticSecret);

impl EphKey {
    pub fn new() -> EphKey {
        let mut b = [0u8; 32];
        getrandom::getrandom(&mut b).expect("system randomness");
        EphKey(x25519_dalek::StaticSecret::from(b))
    }
    pub fn public_hex(&self) -> String {
        hex(x25519_dalek::PublicKey::from(&self.0).as_bytes())
    }
    /// Derive the two directional keys. `client_eph`/`world_eph` are the
    /// public halves as sent in the Hello lines.
    pub fn session(self, client_eph: &str, world_eph: &str, i_am_client: bool) -> Option<(Sealer, Opener)> {
        let theirs = unhex(if i_am_client { world_eph } else { client_eph })?;
        let theirs: [u8; 32] = theirs.try_into().ok()?;
        let shared = self.0.diffie_hellman(&x25519_dalek::PublicKey::from(theirs));
        if !shared.was_contributory() {
            return None;
        }
        let key = |label: &str| {
            let mut h = Sha256::new();
            h.update(b"dialtone-session-v1");
            h.update(shared.as_bytes());
            h.update(client_eph.as_bytes());
            h.update(world_eph.as_bytes());
            h.update(label.as_bytes());
            ChaCha20Poly1305::new(Key::from_slice(&h.finalize()))
        };
        let (c2s, s2c) = (key("c2s"), key("s2c"));
        Some(if i_am_client { (Sealer { c: c2s, n: 0 }, Opener { c: s2c, n: 0 }) } else { (Sealer { c: s2c, n: 0 }, Opener { c: c2s, n: 0 }) })
    }
}

impl Default for EphKey {
    fn default() -> Self {
        Self::new()
    }
}

fn counter_nonce(n: u64) -> Nonce {
    let mut b = [0u8; 12];
    b[4..].copy_from_slice(&n.to_le_bytes());
    *Nonce::from_slice(&b)
}

pub struct Sealer {
    c: ChaCha20Poly1305,
    n: u64,
}
pub struct Opener {
    c: ChaCha20Poly1305,
    n: u64,
}

impl Sealer {
    pub fn seal(&mut self, plain: &[u8]) -> Option<Vec<u8>> {
        let ct = self.c.encrypt(&counter_nonce(self.n), plain).ok()?;
        self.n += 1;
        Some(ct)
    }
    /// Encrypt one message and write it as a line.
    pub fn send_raw(&mut self, w: &mut impl Write, plain: &[u8]) -> std::io::Result<()> {
        let ct = self.seal(plain).ok_or_else(|| std::io::Error::other("seal failed"))?;
        let mut line = hex(&ct);
        line.push('\n');
        w.write_all(line.as_bytes())?;
        w.flush()
    }
    pub fn send<T: Serialize>(&mut self, w: &mut impl Write, m: &T) -> std::io::Result<()> {
        let s = serde_json::to_vec(m).map_err(std::io::Error::other)?;
        self.send_raw(w, &s)
    }
}

impl Opener {
    /// Decrypt the next chunk; fails on tampering, reordering or replay.
    pub fn open(&mut self, ct: &[u8]) -> Option<Vec<u8>> {
        let plain = self.c.decrypt(&counter_nonce(self.n), ct).ok()?;
        self.n += 1;
        Some(plain)
    }

    /// Read and decrypt one message. Any tampering, reordering or replay
    /// fails the tag check and ends the session.
    pub fn recv<T: DeserializeOwned>(&mut self, r: &mut impl BufRead) -> std::io::Result<T> {
        let mut line = String::new();
        let n = std::io::Read::take(&mut *r, 2 * MAX_LINE as u64).read_line(&mut line)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        let ct = unhex(line.trim_end()).ok_or_else(|| std::io::Error::other("bad frame"))?;
        let plain = self.open(&ct).ok_or_else(|| std::io::Error::other("message failed authentication"))?;
        serde_json::from_slice(&plain).map_err(std::io::Error::other)
    }
}

pub fn config_dir() -> PathBuf {
    if let Ok(x) = std::env::var("XDG_CONFIG_HOME") {
        return PathBuf::from(x).join("dialtone");
    }
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".config/dialtone")
}

pub fn clean_text(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sign_verify() {
        let p = std::env::temp_dir().join(format!("dt-test-{}.key", nonce()));
        let id = Identity::load_or_create(&p).unwrap();
        let again = Identity::load_or_create(&p).unwrap();
        assert_eq!(id.public_hex(), again.public_hex());
        let m = login_msg("abc", "def", "e1", "e2");
        let sig = id.sign(&m);
        assert!(verify(&id.public_hex(), &m, &sig));
        assert!(!verify(&id.public_hex(), &login_msg("abc", "other", "e1", "e2"), &sig));
        // items: valid only for the key they were issued to
        let w = id.public_hex();
        let mut it = Item { kind: 2, name: "Pearl".into(), world: w.clone(), world_name: "W".into(), owner: "aa".into(), sig: String::new() };
        it.sig = id.sign(&item_msg(2, "Pearl", &w, "W", "aa"));
        assert!(item_valid(&it));
        it.owner = "bb".into();
        assert!(!item_valid(&it));
        std::fs::remove_file(p).ok();
    }

    #[test]
    fn sealed_session() {
        let (c, w) = (EphKey::new(), EphKey::new());
        let (cp, wp) = (c.public_hex(), w.public_hex());
        let (mut cs, mut co) = c.session(&cp, &wp, true).unwrap();
        let (mut ws, mut wo) = w.session(&cp, &wp, false).unwrap();
        let mut wire = Vec::new();
        cs.send(&mut wire, &C2S::Chat { text: "secret".into() }).unwrap();
        cs.send(&mut wire, &C2S::Take).unwrap();
        assert!(!String::from_utf8_lossy(&wire).contains("secret"));
        let mut r = &wire[..];
        assert!(matches!(wo.recv::<C2S>(&mut r).unwrap(), C2S::Chat { text } if text == "secret"));
        assert!(matches!(wo.recv::<C2S>(&mut r).unwrap(), C2S::Take));
        // a replayed line must be rejected
        let mut r = &wire[..];
        assert!(wo.recv::<C2S>(&mut r).is_err());
        let mut back = Vec::new();
        ws.send(&mut back, &S2C::Info { text: "hi".into() }).unwrap();
        assert!(matches!(co.recv::<S2C>(&mut &back[..]).unwrap(), S2C::Info { .. }));
    }
}
