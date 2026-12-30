//! What this computer is connected to, by way of NetworkManager, which
//! nearly every desktop Linux has. Without it one can still see whether
//! there is a connection, but not change it.

use dtbus::{dict, path, s, var, Bus, V};
use std::path::Path;
use std::time::{Duration, Instant};

const NM: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIFI: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const KEPT: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";

/// What the panel shows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Link {
    /// there is nothing here to connect with
    Nothing,
    Off,
    Joining,
    Wired,
    /// with how strong it is, of a hundred
    Wifi(u8),
}

/// How one gets in.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lock {
    Open,
    Password,
    /// the newest kind only
    Sae,
    Wep,
    /// a name and a password of an office or a school
    Work,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Net {
    pub name: String,
    ssid: Vec<u8>,
    pub strength: u8,
    pub lock: Lock,
    pub here: bool,
    /// it was joined before
    pub kept: bool,
    saved: Vec<String>,
    ap: String,
    dev: String,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct State {
    /// can anything be changed?
    pub managed: bool,
    pub has_wifi: bool,
    pub wifi_on: bool,
    /// cables that are there, and whether each is connected
    pub wired: Vec<(String, bool)>,
    pub nets: Vec<Net>,
    pub address: String,
    pub joining: bool,
}

fn real(p: Option<V>) -> Option<String> {
    p.map(|v| v.text()).filter(|p| p.len() > 1)
}

/// What the kernel says, for when nobody looks after the network.
pub fn plain_link() -> Link {
    let sys = std::env::var("DIALTONE_SYS").unwrap_or_else(|_| "/sys".into());
    let mut any = false;
    for d in std::fs::read_dir(Path::new(&sys).join("class/net")).into_iter().flatten().flatten() {
        let p = d.path();
        // only what is a real thing, or stands for one
        if d.file_name() == "lo" || !p.join("device").exists() {
            continue;
        }
        any = true;
        if std::fs::read_to_string(p.join("operstate")).is_ok_and(|t| t.trim() == "up") {
            return if p.join("wireless").exists() { Link::Wifi(100) } else { Link::Wired };
        }
    }
    if any { Link::Off } else { Link::Nothing }
}

pub fn link(b: &mut Bus) -> Option<Link> {
    b.owner(NM)?; // asking it would try to start it, time and again
    let state = b.prop(NM, ROOT, NM, "State")?.int()?;
    if state == 40 {
        return Some(Link::Joining);
    }
    let main = real(b.prop(NM, ROOT, NM, "PrimaryConnection"));
    let Some(main) = main.filter(|_| state >= 50) else {
        return Some(if devices(b).is_empty() { Link::Nothing } else { Link::Off });
    };
    if b.prop(NM, &main, ACTIVE, "Type").map(|t| t.text()).as_deref() != Some("802-11-wireless") {
        return Some(Link::Wired);
    }
    let ap = real(b.prop(NM, &main, ACTIVE, "SpecificObject"));
    let strong = ap.and_then(|ap| b.prop(NM, &ap, AP, "Strength")?.int()).unwrap_or(100);
    Some(Link::Wifi(strong.clamp(0, 100) as u8))
}

/// Cables and radios: where each is, and what it says of itself.
fn devices(b: &mut Bus) -> Vec<(String, V)> {
    let all = b.call(NM, ROOT, NM, "GetDevices", vec![]).unwrap_or_default();
    let all: Vec<String> = all.first().map(|v| v.items().iter().map(V::text).collect()).unwrap_or_default();
    all.into_iter().filter_map(|d| b.props(NM, &d, DEVICE).map(|p| (d, p))).filter(|(_, p)| matches!(p.get("DeviceType").and_then(V::int), Some(1 | 2))).collect()
}

/// Networks that were joined before, with where each is kept.
fn kept(b: &mut Bus) -> Vec<(Vec<u8>, String)> {
    let all = b.call(NM, &format!("{ROOT}/Settings"), SETTINGS, "ListConnections", vec![]).unwrap_or_default();
    let all: Vec<String> = all.first().map(|v| v.items().iter().map(V::text).collect()).unwrap_or_default();
    all.into_iter().filter_map(|p| {
        let r = b.call(NM, &p, KEPT, "GetSettings", vec![]).ok()?;
        let id = r.first()?.get("802-11-wireless")?.get("ssid")?.bytes()?.to_vec();
        Some((id, p))
    }).collect()
}

fn lock_of(flags: i64, wpa: i64, rsn: i64) -> Lock {
    let how = wpa | rsn;
    if how & 0x100 != 0 {
        Lock::Password
    } else if how & 0x400 != 0 {
        Lock::Sae
    } else if how & 0x200 != 0 {
        Lock::Work
    } else if how == 0 && flags & 1 != 0 {
        Lock::Wep
    } else {
        Lock::Open
    }
}

pub fn state(b: &mut Bus) -> State {
    let Some(wifi_on) = b.prop(NM, ROOT, NM, "WirelessEnabled").and_then(|v| v.bool()) else {
        return State { wired: if plain_link() == Link::Wired { vec![("Cable".into(), true)] } else { vec![] }, ..State::default() };
    };
    let mut st = State { managed: true, wifi_on, ..State::default() };
    let kept = kept(b);
    for (dev, p) in devices(b) {
        let get = |k: &str| p.get(k).and_then(V::int).unwrap_or(0);
        let now = get("State");
        if now == 100 && st.address.is_empty() {
            if let Some(ip) = real(p.get("Ip4Config").cloned()) {
                st.address = b.prop(NM, &ip, "org.freedesktop.NetworkManager.IP4Config", "AddressData").and_then(|a| a.items().first()?.get("address").map(V::text)).unwrap_or_default();
            }
        }
        st.joining |= (40..100).contains(&now);
        if get("DeviceType") == 1 {
            st.wired.push((p.get("Interface").map(V::text).unwrap_or_default(), now == 100));
            continue;
        }
        st.has_wifi = true;
        let here = real(b.prop(NM, &dev, WIFI, "ActiveAccessPoint"));
        let aps = b.prop(NM, &dev, WIFI, "AccessPoints");
        let aps: Vec<String> = aps.map(|v| v.items().iter().map(V::text).collect()).unwrap_or_default();
        for ap in aps {
            let Some(a) = b.props(NM, &ap, AP) else { continue };
            let n = |k: &str| a.get(k).and_then(V::int).unwrap_or(0);
            let ssid = a.get("Ssid").and_then(V::bytes).unwrap_or_default().to_vec();
            // those that hide their name can't be told apart
            if ssid.iter().all(|c| *c == 0) {
                continue;
            }
            let net = Net {
                name: String::from_utf8_lossy(&ssid).chars().filter(|c| !c.is_control()).collect(),
                strength: n("Strength").clamp(0, 100) as u8,
                lock: lock_of(n("Flags"), n("WpaFlags"), n("RsnFlags")),
                here: now == 100 && here.as_ref() == Some(&ap),
                kept: false,
                saved: kept.iter().filter(|k| k.0 == ssid).map(|k| k.1.clone()).collect(),
                ap,
                dev: dev.clone(),
                ssid,
            };
            let net = Net { kept: !net.saved.is_empty(), ..net };
            // the same one from several masts is one: the best, or the one we are on
            match st.nets.iter_mut().find(|o| o.ssid == net.ssid && o.lock == net.lock) {
                Some(o) if (net.here, net.strength) > (o.here, o.strength) => *o = net,
                Some(_) => {}
                None => st.nets.push(net),
            }
        }
    }
    st.nets.sort_by_key(|n| (!n.here, !n.kept, std::cmp::Reverse(n.strength), n.name.clone()));
    st
}

pub fn look_again(b: &mut Bus) {
    for (dev, p) in devices(b) {
        if p.get("DeviceType").and_then(V::int) == Some(2) {
            // it says no if it has just looked, and that is well
            let _ = b.call(NM, &dev, WIFI, "RequestScan", vec![dict(vec![])]);
        }
    }
}

pub fn set_wifi(b: &mut Bus, on: bool) -> Result<(), String> {
    b.call(NM, ROOT, dtbus::PROPS, "Set", vec![s(NM), s("WirelessEnabled"), var(V::Bool(on))]).map(|_| ())
}

pub fn leave(b: &mut Bus, n: &Net) -> Result<(), String> {
    b.call(NM, &n.dev, DEVICE, "Disconnect", vec![]).map(|_| ())
}

pub fn forget(b: &mut Bus, n: &Net) -> Result<(), String> {
    n.saved.iter().try_for_each(|p| b.call(NM, p, KEPT, "Delete", vec![]).map(|_| ()))
}

/// Can this be a password there? Else the computer would try for long.
pub fn good_password(lock: Lock, p: &str) -> bool {
    match lock {
        Lock::Password => (8..=63).contains(&p.len()) || p.len() == 64 && p.bytes().all(|c| c.is_ascii_hexdigit()),
        Lock::Wep => matches!(p.len(), 5 | 13) || matches!(p.len(), 10 | 26) && p.bytes().all(|c| c.is_ascii_hexdigit()),
        Lock::Sae => !p.is_empty(),
        Lock::Open => true,
        Lock::Work => false,
    }
}

/// Join one, with a password if it is new or the old one was wrong. Comes
/// back when that has worked, or not.
pub fn join(b: &mut Bus, n: &Net, password: Option<&str>) -> Result<(), String> {
    let at = |p: &str| path(p);
    let (new, active) = match (password, n.saved.first()) {
        (None, Some(old)) => {
            let r = b.call(NM, ROOT, NM, "ActivateConnection", vec![at(old), at(&n.dev), at(&n.ap)])?;
            (None, r.first().map(V::text))
        }
        _ => {
            // one that didn't let us in is of no more use
            if password.is_some() {
                let _ = forget(b, n);
            }
            let secret = |v| V::Pair(Box::new(s("802-11-wireless-security")), Box::new(dict(v)));
            let how = match (n.lock, password) {
                (Lock::Password, Some(p)) => vec![secret(vec![("key-mgmt", s("wpa-psk")), ("psk", s(p))])],
                (Lock::Sae, Some(p)) => vec![secret(vec![("key-mgmt", s("sae")), ("psk", s(p))])],
                (Lock::Wep, Some(p)) => vec![secret(vec![("key-mgmt", s("none")), ("wep-key0", s(p))])],
                _ => vec![],
            };
            let r = b.call_for(Duration::from_secs(20), NM, ROOT, NM, "AddAndActivateConnection", vec![V::Arr("{sa{sv}}".into(), how), at(&n.dev), at(&n.ap)])?;
            (r.first().map(V::text), r.get(1).map(V::text))
        }
    };
    let active = active.ok_or("no answer")?;
    let until = Instant::now() + Duration::from_secs(45);
    loop {
        // 1 on the way, 2 there; what has failed is taken away
        match b.prop(NM, &active, ACTIVE, "State").and_then(|v| v.int()) {
            Some(2) => return Ok(()),
            Some(0 | 1) if Instant::now() < until => std::thread::sleep(Duration::from_millis(300)),
            _ => break,
        }
    }
    if let Some(p) = new {
        let _ = b.call(NM, &p, KEPT, "Delete", vec![]);
    }
    Err(if n.lock == Lock::Open { "It didn't let us in.".into() } else { "It didn't let us in. Is the password right?".into() })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locks() {
        assert_eq!(lock_of(0, 0, 0), Lock::Open);
        assert_eq!(lock_of(1, 0, 0), Lock::Wep);
        assert_eq!(lock_of(1, 0x100, 0x188), Lock::Password);
        assert_eq!(lock_of(1, 0, 0x508), Lock::Password); // old and new kind
        assert_eq!(lock_of(1, 0, 0x408), Lock::Sae);
        assert_eq!(lock_of(1, 0, 0x208), Lock::Work);
        assert_eq!(lock_of(0, 0, 0x808), Lock::Open); // sealed, but no password
        assert!(good_password(Lock::Password, "12345678") && !good_password(Lock::Password, "1234567"));
        assert!(!good_password(Lock::Password, &"g".repeat(64)) && good_password(Lock::Password, &"a".repeat(64)));
    }
}
