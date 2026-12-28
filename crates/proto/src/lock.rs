//! Locked cabinets: what the people who share one know and its world does
//! not.
//!
//! Whoever sets a cabinet up makes its key, and hands it to each person
//! sealed to their identity key. The world stores those, and passes on
//! files, names and lists of people that it can't read.
//!
//! The key changes when someone is taken out. Keys form a chain: from the
//! present one, all earlier ones can be worked out (old files must stay
//! readable), but no later ones.

use crate::*;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use sha2::{Digest, Sha256};

/// how often a key can change
pub const EPOCHS: u32 = 1000;
pub const GRANT_MAX: usize = 2048;
pub const META_MAX: usize = 2048;
pub const ROSTER_MAX: usize = 20_000;
/// what sealing adds to a file
pub const SEAL: u64 = 16;

/// What a world shows someone of a cabinet's lock.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LockView {
    /// key of whoever locked it, who sealed `grant` for us
    pub from: String,
    pub epoch: u32,
    pub grant: String,
    /// who they let in, sealed with the cabinet's key
    pub roster: String,
}

/// The key as it is handed over.
#[derive(Serialize, Deserialize)]
struct Grant {
    cab: String,
    epoch: u32,
    step: String,
    names: String,
    /// where the chain starts; only in the copy its maker keeps
    seed: Option<String>,
}

/// An opened lock.
#[derive(Clone, PartialEq)]
pub struct Opened {
    pub cab: String,
    pub epoch: u32,
    step: [u8; 32],
    names: [u8; 32],
    seed: Option<[u8; 32]>,
}

/// What we need to know about a file, sealed next to it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Meta {
    pub path: String,
    /// of the file itself, not of what the world stores
    pub hash: String,
    pub size: u64,
    pub key: String,
}

fn mix(what: &str, parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(what.as_bytes());
    for p in parts {
        h.update((p.len() as u64).to_le_bytes());
        h.update(p);
    }
    h.finalize().into()
}

fn down(mut k: [u8; 32], times: u32) -> [u8; 32] {
    for _ in 0..times {
        k = mix("dialtone-cab-down", &[&k]);
    }
    k
}

fn random() -> [u8; 32] {
    let mut b = [0; 32];
    getrandom::getrandom(&mut b).expect("system randomness");
    b
}

fn key32(s: &str) -> Option<[u8; 32]> {
    unhex(s)?.try_into().ok()
}

impl Opened {
    pub fn new(cab: &str) -> Opened {
        let seed = random();
        Opened { cab: cab.into(), epoch: 1, step: down(seed, EPOCHS - 1), names: random(), seed: Some(seed) }
    }
    /// The next key, after someone was taken out. Only its maker can.
    pub fn next(&self) -> Option<Opened> {
        let (seed, epoch) = (self.seed?, self.epoch + 1);
        (epoch <= EPOCHS).then(|| Opened { epoch, step: down(seed, EPOCHS - epoch), ..self.clone() })
    }
    /// Seal it for someone.
    pub fn grant(&self, me: &Identity, to: &str) -> Option<String> {
        let mine = me.public_hex() == to;
        let g = Grant { cab: self.cab.clone(), epoch: self.epoch, step: hex(&self.step), names: hex(&self.names), seed: self.seed.filter(|_| mine).map(|s| hex(&s)) };
        seal_for(me, to, "dialtone-cab-grant", &serde_json::to_string(&g).ok()?)
    }
    /// Open what `from` sealed for us, if it is for this very cabinet.
    pub fn open(me: &Identity, cab: &str, v: &LockView) -> Option<Opened> {
        let (_, text) = open_from(me, &v.from, "dialtone-cab-grant", &v.grant)?;
        let g: Grant = serde_json::from_str(&text).ok()?;
        let ok = g.cab == cab && g.epoch == v.epoch && (1..=EPOCHS).contains(&g.epoch);
        let seed = match &g.seed {
            Some(s) => Some(key32(s)?),
            None => None,
        };
        ok.then_some(())?;
        Some(Opened { cab: g.cab, epoch: g.epoch, step: key32(&g.step)?, names: key32(&g.names)?, seed })
    }
    fn cipher(&self, epoch: u32) -> Option<ChaCha20Poly1305> {
        let back = self.epoch.checked_sub(epoch).filter(|_| epoch > 0)?;
        Some(ChaCha20Poly1305::new(Key::from_slice(&mix("dialtone-cab-key", &[&down(self.step, back)]))))
    }
    /// What the world calls a file, which tells it nothing but whether two
    /// files have the same name.
    pub fn token(&self, path: &str) -> String {
        hex(&mix("dialtone-cab-name", &[&self.names, &mix("dialtone-cab-name", &[&self.names, path.as_bytes()])]))
    }
    /// Seal a text that only fits in one place, named by `slot`.
    pub fn seal(&self, slot: &str, text: &str) -> Option<String> {
        let n = &random()[..12];
        let aad = format!("{}|{slot}|{}", self.cab, self.epoch);
        let ct = self.cipher(self.epoch)?.encrypt(Nonce::from_slice(n), Payload { msg: text.as_bytes(), aad: aad.as_bytes() }).ok()?;
        Some(format!("{}:{}{}", self.epoch, hex(n), hex(&ct)))
    }
    pub fn unseal(&self, slot: &str, data: &str) -> Option<String> {
        let (epoch, h) = data.split_once(':')?;
        let (epoch, raw) = (epoch.parse().ok()?, unhex(h).filter(|r| r.len() > 28)?);
        let aad = format!("{}|{slot}|{epoch}", self.cab);
        String::from_utf8(self.cipher(epoch)?.decrypt(Nonce::from_slice(&raw[..12]), Payload { msg: &raw[12..], aad: aad.as_bytes() }).ok()?).ok()
    }
    /// Seal a file: what the world gets of it, and its sealed description.
    pub fn seal_file(&self, path: &str, hash: &str, data: &[u8]) -> Option<(Vec<u8>, String)> {
        // a key of its own, used once, so the nonce can stay the same
        let k = random();
        let ct = ChaCha20Poly1305::new(Key::from_slice(&k)).encrypt(&Nonce::default(), data).ok()?;
        let m = Meta { path: path.into(), hash: hash.into(), size: data.len() as u64, key: hex(&k) };
        Some((ct, self.seal(&self.token(path), &serde_json::to_string(&m).ok()?)?))
    }
    /// Read a description, which must be of the file it is found with.
    pub fn meta(&self, token: &str, sealed: &str) -> Option<Meta> {
        let m: Meta = serde_json::from_str(&self.unseal(token, sealed)?).ok()?;
        (self.token(&m.path) == token && cabinet::path_ok(&m.path)).then_some(m)
    }
}

pub fn open_file(m: &Meta, data: &[u8]) -> Option<Vec<u8>> {
    let v = ChaCha20Poly1305::new(Key::from_slice(&key32(&m.key)?)).decrypt(&Nonce::default(), data).ok()?;
    (v.len() as u64 == m.size && sha256_hex(&v) == m.hash).then_some(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn who(n: &str) -> Identity {
        let p = std::env::temp_dir().join(format!("dt-lock-{n}-{}", std::process::id()));
        let i = Identity::load_or_create(&p).unwrap();
        let _ = std::fs::remove_file(p);
        i
    }
    fn view(o: &Opened, from: &Identity, to: &Identity) -> LockView {
        LockView { from: from.public_hex(), epoch: o.epoch, grant: o.grant(from, &to.public_hex()).unwrap(), roster: String::new() }
    }
    #[test]
    fn sharing_and_taking_out() {
        let (zed, mira, host) = (who("z"), who("m"), who("h"));
        let one = Opened::new("c1");
        let m1 = Opened::open(&mira, "c1", &view(&one, &zed, &mira)).unwrap();
        assert!(m1.next().is_none() && m1.seed.is_none());
        let (ct, meta) = m1.seal_file("plans/secret.txt", &sha256_hex(b"hello"), b"hello").unwrap();
        assert!(ct.len() as u64 == 5 + SEAL && meta.len() < META_MAX);
        let t = one.token("plans/secret.txt");
        let m = one.meta(&t, &meta).unwrap();
        assert_eq!((m.path.as_str(), open_file(&m, &ct).unwrap()), ("plans/secret.txt", b"hello".to_vec()));
        // the world, or anyone else, gets nowhere with what it holds
        assert!(Opened::open(&host, "c1", &view(&one, &zed, &mira)).is_none());
        // after a change of key: new things are closed to the old key, old
        // things open to the new one, and it is the same name
        let own = Opened::open(&zed, "c1", &view(&one, &zed, &zed)).unwrap();
        let two = own.next().unwrap();
        assert_eq!(two.epoch, 2);
        let new = two.seal(&t, "x").unwrap();
        assert!(m1.unseal(&t, &new).is_none() && two.meta(&t, &meta).is_some() && two.token("a") == m1.token("a"));
        // claiming it is of the old key doesn't help
        assert!(m1.unseal(&t, &new.replacen("2:", "1:", 1)).is_none());
        let m2 = Opened::open(&mira, "c1", &view(&two, &zed, &mira)).unwrap();
        assert!(m2.unseal(&t, &new).is_some() && m2.meta(&t, &meta).is_some());
    }
    #[test]
    fn nothing_can_be_swapped() {
        let (zed, mira, host) = (who("z2"), who("m2"), who("h2"));
        let o = Opened::new("c1");
        let v = view(&o, &zed, &mira);
        // for another cabinet, as another age, or as from someone else
        assert!(Opened::open(&mira, "c2", &v).is_none());
        assert!(Opened::open(&mira, "c1", &LockView { epoch: 2, ..v.clone() }).is_none());
        assert!(Opened::open(&mira, "c1", &LockView { from: host.public_hex(), ..v.clone() }).is_none());
        // a private message is not a key, nor the other way round
        assert!(pm_open(&mira, &zed.public_hex(), &v.grant).is_none());
        let g = serde_json::to_string(&Grant { cab: "c1".into(), epoch: 1, step: "00".repeat(32), names: "00".repeat(32), seed: None }).unwrap();
        assert!(Opened::open(&mira, "c1", &LockView { grant: pm_seal(&zed, &mira.public_hex(), &g).unwrap(), ..v }).is_none());
        // one file's description put with another
        let (a, ma) = o.seal_file("a", &sha256_hex(b"1"), b"1").unwrap();
        let (b, _) = o.seal_file("b", &sha256_hex(b"2"), b"2").unwrap();
        assert!(o.meta(&o.token("b"), &ma).is_none());
        let m = o.meta(&o.token("a"), &ma).unwrap();
        assert!(open_file(&m, &b).is_none() && open_file(&m, &a).is_some());
        let mut bent = a.clone();
        bent[0] ^= 1;
        assert!(open_file(&m, &bent).is_none() && open_file(&m, &a[..5]).is_none());
        // a member who writes a path that leads outside
        let (_, bad) = o.seal_file("../x", "h", b"1").unwrap();
        assert!(o.meta(&o.token("../x"), &bad).is_none());
    }
    #[test]
    fn longest_description_fits() {
        let o = Opened::new(&"c".repeat(32));
        let p = format!("{}/{}", "\"".repeat(99), "\"".repeat(100));
        assert!(cabinet::path_ok(&p));
        let (_, m) = o.seal_file(&p, &"f".repeat(64), b"").unwrap();
        assert!(m.len() <= META_MAX, "{}", m.len());
        assert!(o.grant(&who("g"), &who("g3").public_hex()).unwrap().len() <= GRANT_MAX);
        let roster = serde_json::to_string(&vec!["f".repeat(64); cabinet::CAB_PEOPLE]).unwrap();
        assert!(o.seal("roster", &roster).unwrap().len() <= ROSTER_MAX);
    }
}
