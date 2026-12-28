//! Which filing cabinets we keep a copy of on this computer, and where.
//! The world browser writes this list; `dtsync` does what it says.

use crate::*;
use proto::lock::{LockView, Opened};
use serde::Serialize;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Kept {
    pub addr: String,
    pub world_key: String,
    pub world: String,
    pub id: String,
    pub name: String,
    pub dir: PathBuf,
    /// it is a calendar: a folder of events
    #[serde(default)]
    pub cal: bool,
}

/// How a folder is doing, as `dtsync` last saw it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub ok: bool,
    pub text: String,
}

/// The file that marks a folder as a cabinet's copy. Without it nothing is
/// synced, so a folder that was thrown away, or a disk that isn't mounted,
/// is never taken for a cabinet that someone has emptied.
pub const MARKER: &str = ".dialtone-cabinet";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Marker {
    pub cabinet: String,
    /// tells this folder from an earlier one for the same cabinet
    pub folder: String,
}

pub fn marker(dir: &Path) -> Option<Marker> {
    serde_json::from_str(&std::fs::read_to_string(dir.join(MARKER)).ok()?).ok()
}

pub fn dir() -> PathBuf {
    config_dir().join("shared")
}

fn id_ok(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn kept() -> Vec<Kept> {
    let all: Vec<Kept> = std::fs::read_to_string(dir().join("kept.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    all.into_iter().filter(|k| id_ok(&k.id)).collect()
}

fn save(k: &[Kept]) -> std::io::Result<()> {
    write_file(&dir().join("kept.json"), &serde_json::to_string_pretty(k)?)
}

/// Start keeping a cabinet: makes its folder, or takes up the one it had.
pub fn keep(addr: &str, world_key: &str, world: &str, id: &str, name: &str, cal: bool) -> std::io::Result<Kept> {
    if !id_ok(id) {
        return Err(std::io::Error::other("the world sent a bad cabinet number"));
    }
    let mut all = kept();
    if let Some(k) = all.iter().find(|k| k.id == id) {
        return Ok(k.clone());
    }
    let up = home().join("Dialtone").join("Shared").join(safe_name(world));
    let base = safe_name(name);
    let mut n = 1;
    let at = loop {
        let d = up.join(if n == 1 { base.clone() } else { format!("{base} {n}") });
        if d.symlink_metadata().is_err() || marker(&d).is_some_and(|m| m.cabinet == id) {
            break d;
        }
        n += 1;
    };
    std::fs::create_dir_all(&at)?;
    if marker(&at).is_none() {
        std::fs::write(at.join(MARKER), serde_json::to_string(&Marker { cabinet: id.into(), folder: nonce() })?)?;
    }
    let k = Kept { addr: addr.into(), world_key: world_key.into(), world: world.into(), id: id.into(), name: name.into(), dir: at, cal };
    all.push(k.clone());
    save(&all)?;
    Ok(k)
}

/// Stop keeping it. The folder stays, as ordinary files.
pub fn unkeep(id: &str) -> std::io::Result<()> {
    save(&kept().into_iter().filter(|k| k.id != id).collect::<Vec<_>>())
}

/// We have found a world at a new address: look for its cabinets there.
pub fn found_at(world_key: &str, addr: &str) {
    let mut all = kept();
    let mut any = false;
    for k in all.iter_mut().filter(|k| k.world_key == world_key && k.addr != addr) {
        k.addr = addr.into();
        any = true;
    }
    if any {
        let _ = save(&all);
    }
}

pub fn status(id: &str) -> Option<Status> {
    serde_json::from_str(&std::fs::read_to_string(dir().join(format!("{id}.status"))).ok()?).ok()
}

pub fn set_status(id: &str, s: &Status) {
    let _ = write_file(&dir().join(format!("{id}.status")), &serde_json::to_string(s).unwrap_or_default());
}

/// What we hold a world to about a locked cabinet: who locked it, and the
/// newest key we have seen.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Pin {
    pub from: String,
    pub epoch: u32,
}

fn pin_path(id: &str) -> PathBuf {
    dir().join(format!("{id}.lock"))
}

pub fn pin(id: &str) -> Option<Pin> {
    serde_json::from_str(&std::fs::read_to_string(pin_path(id)).ok()?).ok()
}

/// Open a cabinet's lock as the world shows it, if it is the one we know.
/// `meet`: we may take a lock's maker at their word the first time, since
/// someone is looking and is told who it was.
pub fn open_lock(me: &Identity, id: &str, shown: Option<&LockView>, meet: bool) -> Result<Option<Opened>, String> {
    if !id_ok(id) {
        return Err("the world sent a bad cabinet number".into());
    }
    // a file that is there but can't be read must not count as none
    let known = pin(id);
    if known.is_none() && pin_path(id).exists() {
        return Err("our own note of who locked it can't be read".into());
    }
    let Some(v) = shown else {
        return match known {
            None => Ok(None),
            Some(_) => Err("the world says this cabinet isn't locked, though it was. Nothing is sent to it".into()),
        };
    };
    match &known {
        Some(p) if p.from != v.from => return Err("someone else has changed its lock. Nothing is sent to it".into()),
        Some(p) if v.epoch < p.epoch => return Err("the world offers an old key for it. Nothing is sent to it".into()),
        None if !meet => return Err("it is locked: open it in the world once, to see who locked it".into()),
        _ => {}
    }
    let o = Opened::open(me, id, v).ok_or("it is locked, and we have no key that fits")?;
    let new = Pin { from: v.from.clone(), epoch: v.epoch };
    if known.as_ref() != Some(&new) {
        write_file(&pin_path(id), &serde_json::to_string(&new).unwrap_or_default()).map_err(|e| format!("can't note who locked it: {e}"))?;
    }
    Ok(Some(o))
}

/// Note a lock of our own making.
pub fn set_pin(id: &str, from: &str, epoch: u32) -> std::io::Result<()> {
    write_file(&pin_path(id), &serde_json::to_string(&Pin { from: from.into(), epoch })?)
}
