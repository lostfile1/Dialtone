//! Drives that come and go: USB sticks, cards and discs, by way of UDisks,
//! which lets the person at the computer use them without being root.

use dtbus::{dict, Bus, V};
use std::path::PathBuf;
use std::time::Duration;

const UD: &str = "org.freedesktop.UDisks2";
const ROOT: &str = "/org/freedesktop/UDisks2";
const BLOCK: &str = "org.freedesktop.UDisks2.Block";
const FS: &str = "org.freedesktop.UDisks2.Filesystem";
const DRIVE: &str = "org.freedesktop.UDisks2.Drive";

/// One part of a drive that has files on it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Disk {
    /// where UDisks has it
    pub id: String,
    pub name: String,
    pub size: u64,
    /// where its files are, once it is open
    pub at: Option<PathBuf>,
    drive: String,
    can_eject: bool,
    can_stop: bool,
}

pub fn listen(b: &mut Bus) {
    b.listen(&format!("sender='{UD}',path='{ROOT}'"));
}
/// Is this news of drives?
pub fn is_news(m: &dtbus::Msg) -> bool {
    matches!(m.member.as_str(), "InterfacesAdded" | "InterfacesRemoved") && m.path == ROOT
}

/// None if UDisks isn't there.
pub fn list(b: &mut Bus) -> Option<Vec<Disk>> {
    let all = b.call(UD, ROOT, "org.freedesktop.DBus.ObjectManager", "GetManagedObjects", vec![]).ok()?;
    Some(read(all.first()?))
}

/// A path is written as bytes with a zero at the end.
fn path_of(v: &V) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let b: Vec<u8> = v.bytes()?.iter().copied().take_while(|c| *c != 0).collect();
    (!b.is_empty()).then(|| std::ffi::OsString::from_vec(b).into())
}

fn read(all: &V) -> Vec<Disk> {
    let objects: Vec<(&str, &V)> = all.items().iter().filter_map(|p| match p {
        V::Pair(k, v) => Some((k.str()?, &**v)),
        _ => None,
    }).collect();
    let mut out: Vec<Disk> = vec![];
    for (id, o) in &objects {
        let (Some(b), Some(f)) = (o.get(BLOCK), o.get(FS)) else { continue };
        let is = |v: &V, k: &str| v.get(k).and_then(V::bool) == Some(true);
        let drive = b.get("Drive").map(V::text).unwrap_or_default();
        let Some(d) = objects.iter().find(|x| x.0 == drive).and_then(|x| x.1.get(DRIVE)) else { continue };
        let bus = d.get("ConnectionBus").map(V::text).unwrap_or_default();
        // what is built in is no business of ours
        if is(b, "HintIgnore") || is(b, "HintSystem") || !(is(d, "Removable") || matches!(bus.as_str(), "usb" | "sdio" | "ieee1394")) {
            continue;
        }
        let t = |v: &V, k: &str| v.get(k).map(V::text).map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        let size = b.get("Size").and_then(V::int).unwrap_or(0) as u64;
        let maker = [t(d, "Vendor"), t(d, "Model")].into_iter().flatten().collect::<Vec<_>>().join(" ");
        let name = t(b, "HintName").or(t(b, "IdLabel")).or(Some(maker).filter(|m| !m.is_empty())).unwrap_or_else(|| "Drive".into());
        out.push(Disk {
            id: id.to_string(),
            name: name.chars().filter(|c| !c.is_control()).take(40).collect(),
            size,
            at: f.get("MountPoints").and_then(|m| m.items().first()).and_then(path_of),
            drive,
            can_eject: is(d, "Ejectable"),
            can_stop: is(d, "CanPowerOff"),
        });
    }
    out.sort_by(|a, b| (&a.drive, &a.id).cmp(&(&b.drive, &b.id)));
    out
}

/// What went wrong, in words that help.
fn plain(e: String) -> String {
    let l = e.to_lowercase();
    if l.contains("busy") {
        "Something still uses it. Close what you opened from it and try again.".into()
    } else if l.contains("not authorized") || l.contains("notauthorized") {
        "This computer doesn't let you do that.".into()
    } else if l.contains("no answer") {
        "It takes very long. Wait a little and look again.".into()
    } else {
        e
    }
}

/// Make its files reachable, and say where.
pub fn open(b: &mut Bus, d: &Disk) -> Result<PathBuf, String> {
    if let Some(at) = &d.at {
        return Ok(at.clone());
    }
    let r = b.call_for(Duration::from_secs(40), UD, &d.id, FS, "Mount", vec![dict(vec![])]);
    match r {
        Ok(v) => v.first().and_then(V::str).map(PathBuf::from).ok_or("no answer".into()).map_err(plain),
        // someone was quicker
        Err(e) => list(b).unwrap_or_default().into_iter().find(|x| x.id == d.id).and_then(|x| x.at).ok_or_else(|| plain(e)),
    }
}

/// Write out what is left and let go of it, with every other part of the
/// same drive. Then it can be pulled out.
pub fn take_out(b: &mut Bus, d: &Disk) -> Result<(), String> {
    for p in list(b).unwrap_or_default().iter().filter(|p| p.drive == d.drive && p.at.is_some()) {
        // a slow stick can have much to write yet
        b.call_for(Duration::from_secs(600), UD, &p.id, FS, "Unmount", vec![dict(vec![])]).map_err(plain)?;
    }
    // it is safe by now; this turns off its light, or opens the tray
    if d.can_eject {
        let _ = b.call_for(Duration::from_secs(20), UD, &d.drive, DRIVE, "Eject", vec![dict(vec![])]);
    }
    if d.can_stop {
        let _ = b.call_for(Duration::from_secs(20), UD, &d.drive, DRIVE, "PowerOff", vec![dict(vec![])]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dtbus::{path, s};
    #[test]
    fn what_there_is() {
        let pair = |k: V, v: V| V::Pair(Box::new(k), Box::new(v));
        let object = |id: &str, i: Vec<(&str, Vec<(&str, V)>)>| pair(path(id), V::Arr("{sa{sv}}".into(), i.into_iter().map(|(n, p)| pair(s(n), dict(p))).collect()));
        let block = |drive: &str, label: &str, system: bool| vec![("Drive", path(drive)), ("IdLabel", s(label)), ("HintName", s("")), ("HintSystem", V::Bool(system)), ("Size", V::U64(8_000_000_000))];
        let at = |t: &[u8]| vec![("MountPoints", V::Arr("ay".into(), if t.is_empty() { vec![] } else { vec![V::Bytes(t.to_vec())] }))];
        let all = V::Arr("{oa{sa{sv}}}".into(), vec![
            object("/d/stick", vec![(DRIVE, vec![("Removable", V::Bool(true)), ("ConnectionBus", s("usb")), ("Vendor", s("Acme ")), ("Model", s("Stick")), ("CanPowerOff", V::Bool(true))])]),
            object("/d/disk", vec![(DRIVE, vec![("Removable", V::Bool(false)), ("ConnectionBus", s(""))])]),
            object("/b/sda1", vec![(BLOCK, block("/d/disk", "root", true)), (FS, at(b"/\0"))]),
            object("/b/sdb1", vec![(BLOCK, block("/d/stick", "", false)), (FS, at(b""))]),
            object("/b/sdb2", vec![(BLOCK, block("/d/stick", "PHOTOS", false)), (FS, at(b"/media/a b\0"))]),
            object("/b/sdb", vec![(BLOCK, block("/d/stick", "", false))]),
        ]);
        let v = read(&all);
        assert_eq!(v.iter().map(|d| (d.name.as_str(), d.at.clone(), d.can_stop)).collect::<Vec<_>>(), [("Acme Stick", None, true), ("PHOTOS", Some("/media/a b".into()), true)]);
        assert!(read(&V::U8(0)).is_empty());
    }
}
