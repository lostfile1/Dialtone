//! Dialtone wire protocol and key identity.
//!
//! Transport: TCP, one JSON message per line.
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
    Hello { nonce: String },
    Login { key: String, nick: String, sig: String },
    Move { x: i32, y: i32 },
    Chat { text: String },
    SetTile { x: i32, y: i32, tile: u8 },
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "t")]
pub enum S2C {
    Hello { world_key: String, nonce: String, sig: String },
    Welcome {
        you: u32,
        owner: bool,
        name: String,
        w: i32,
        h: i32,
        /// hex, one byte per tile, row-major
        tiles: String,
        players: Vec<Player>,
        portals: Vec<Portal>,
    },
    Join { player: Player },
    Leave { id: u32 },
    Move { id: u32, x: i32, y: i32 },
    Chat { from: String, text: String },
    Tile { x: i32, y: i32, tile: u8 },
    Portals { portals: Vec<Portal> },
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

/// What a player signs to log in: bound to this world's key and its nonce,
/// so a signature cannot be replayed to another world or another session.
pub fn login_msg(server_nonce: &str, world_key: &str) -> Vec<u8> {
    format!("dialtone-login-v1|{server_nonce}|{world_key}").into_bytes()
}

/// What a world signs to prove it holds its key.
pub fn world_msg(client_nonce: &str) -> Vec<u8> {
    format!("dialtone-world-v1|{client_nonce}").into_bytes()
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
        let m = login_msg("abc", "def");
        let sig = id.sign(&m);
        assert!(verify(&id.public_hex(), &m, &sig));
        assert!(!verify(&id.public_hex(), &login_msg("abc", "other"), &sig));
        std::fs::remove_file(p).ok();
    }
}
