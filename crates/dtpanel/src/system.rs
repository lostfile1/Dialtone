//! The computer itself: battery, brightness, sleep and the way out, and
//! whether there is a network. By way of logind and NetworkManager.

use dtbus::{s, Bus, V};
use dtlink::Link;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

const LOGIN: &str = "org.freedesktop.login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const AT: &str = "/org/freedesktop/login1";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    Sleep,
    Restart,
    Off,
}
pub enum Ask {
    Do(Way),
    Bright(i32),
}
pub enum Told {
    Link(Link),
    Blue(Option<dtblue::Glance>),
    /// one was plugged in
    Drive(dtdisks::Disk),
    /// which of the ways out there are here
    Can([bool; 3]),
    Failed(Way, String),
}

/// A desktop in a window is for trying things: it must not take the
/// computer down.
pub fn in_a_window() -> bool {
    std::env::var_os("DIALTONE_WINDOW").is_some()
}

fn sys() -> PathBuf {
    std::env::var_os("DIALTONE_SYS").map_or_else(|| "/sys".into(), PathBuf::from)
}
fn read(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok().map(|t| t.trim().to_string())
}
fn number(p: &Path) -> Option<i64> {
    read(p)?.parse().ok()
}
fn each(dir: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(sys().join(dir)).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.sort();
    v
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Battery {
    pub full: i32,
    pub charging: bool,
    /// plugged in and not filling any more
    pub rests: bool,
    /// minutes until it is empty, or full
    pub left: Option<i32>,
}

/// All that this computer runs on, taken together. Those of a mouse or a
/// headset are not among them.
pub fn battery() -> Option<Battery> {
    let (mut n, mut parts, mut now, mut most, mut flow) = (0, 0, 0, 0, 0);
    let mut b = Battery { rests: true, ..Battery::default() };
    for p in each("class/power_supply") {
        let get = |k: &str| number(&p.join(k));
        if read(&p.join("type")).as_deref() != Some("Battery") || read(&p.join("scope")).as_deref() == Some("Device") || get("present") == Some(0) {
            continue;
        }
        let Some(c) = get("capacity") else { continue };
        n += 1;
        parts += c;
        let state = read(&p.join("status")).unwrap_or_default();
        b.charging |= state == "Charging";
        b.rests &= matches!(state.as_str(), "Full" | "Not charging");
        now += get("energy_now").or_else(|| get("charge_now")).unwrap_or(0);
        most += get("energy_full").or_else(|| get("charge_full")).unwrap_or(0);
        flow += get("power_now").or_else(|| get("current_now")).unwrap_or(0).abs();
    }
    if n == 0 {
        return None;
    }
    b.full = if n > 1 && most > 0 { now * 100 / most } else { parts / n }.clamp(0, 100) as i32;
    b.rests &= !b.charging;
    let far = if b.charging { most - now } else { now };
    b.left = (flow > 0 && far > 0 && !b.rests).then(|| (far * 60 / flow) as i32).filter(|m| (1..60 * 48).contains(m));
    Some(b)
}

/// The light of the screen: which one, how bright, of how much.
fn lamp() -> Option<(String, i64, i64)> {
    let all: Vec<_> = each("class/backlight").into_iter().filter_map(|p| Some((read(&p.join("type")).unwrap_or_default(), p.file_name()?.to_string_lossy().into_owned(), number(&p.join("brightness"))?, number(&p.join("max_brightness")).filter(|m| *m > 0)?))).collect();
    // the kernel's advice on which to use when there are several
    ["firmware", "platform", "raw", ""].iter().find_map(|k| all.iter().find(|l| l.0 == *k || k.is_empty())).map(|l| (l.1.clone(), l.2, l.3))
}
pub fn bright() -> Option<i32> {
    lamp().map(|(_, n, most)| ((n * 100 + most / 2) / most) as i32)
}
fn set_bright(bus: Option<&mut Bus>, to: i32) {
    let Some((name, _, most)) = lamp() else { return };
    // never quite dark, or one couldn't see to turn it up again
    let n = (most * to.clamp(1, 100) as i64 / 100).max(1);
    if std::fs::write(sys().join("class/backlight").join(&name).join("brightness"), n.to_string()).is_ok() {
        return;
    }
    if let Some(b) = bus {
        let _ = b.call(LOGIN, &format!("{AT}/session/auto"), "org.freedesktop.login1.Session", "SetBrightness", vec![s("backlight"), s(name), V::U32(n as u32)]);
    }
}

/// Have the computer wait for the lock before it sleeps. It lets go when
/// it is dropped, or when we are gone.
struct Wait(Child);
impl Wait {
    fn new() -> Option<Wait> {
        let args = ["--what=sleep", "--mode=delay", "--who=Dialtone", "--why=To lock the screen first", "cat"];
        Command::new("systemd-inhibit").args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok().map(Wait)
    }
}
impl Drop for Wait {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        std::thread::sleep(Duration::from_millis(100));
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn start() -> (Sender<Ask>, Receiver<Told>) {
    let (tx, asks) = channel::<Ask>();
    let (told, rx) = channel();
    std::thread::spawn(move || {
        let ours = !in_a_window();
        let mut bus: Option<Bus> = None;
        let mut wait: Option<Wait> = None;
        // the drives there are, and when to look again
        let (mut drives, mut news): (Option<Vec<dtdisks::Disk>>, Option<Instant>) = (None, None);
        let (mut tried, mut looked) = (None::<Instant>, None::<Instant>);
        loop {
            if bus.as_ref().is_some_and(|b| b.dead()) {
                bus = None;
            }
            if bus.is_none() && tried.is_none_or(|t| t.elapsed() > Duration::from_secs(20)) {
                tried = Some(Instant::now());
                bus = Bus::system();
                if let Some(b) = &mut bus {
                    let can = if ours { ["CanSuspend", "CanReboot", "CanPowerOff"].map(|m| b.call(LOGIN, AT, MANAGER, m, vec![]).is_ok_and(|r| matches!(r.first().and_then(V::str), Some("yes" | "challenge")))) } else { [false; 3] };
                    let _ = told.send(Told::Can(can));
                    b.listen(&format!("interface='{MANAGER}',member='PrepareForSleep',path='{AT}'"));
                    if ours && dtsaver::has_lock() {
                        wait = Wait::new();
                    }
                    if ours {
                        dtdisks::listen(b);
                        drives = dtdisks::list(b);
                    }
                }
            }
            if let Some(b) = bus.as_mut().filter(|_| news.is_some_and(|t| t.elapsed() > Duration::from_millis(700))) {
                news = None;
                let now = dtdisks::list(b).unwrap_or_default();
                // of a drive with several parts, each has files of its own
                for d in now.iter().filter(|d| d.at.is_none() && !drives.iter().flatten().any(|o| o.id == d.id)) {
                    let _ = told.send(Told::Drive(d.clone()));
                }
                drives = Some(now);
            }
            if looked.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
                looked = Some(Instant::now());
                let l = bus.as_mut().and_then(dtlink::link).unwrap_or_else(dtlink::plain_link);
                if told.send(Told::Link(l)).is_err() {
                    return;
                }
                let _ = told.send(Told::Blue(bus.as_mut().and_then(dtblue::glance)));
                if ours && bus.is_some() && wait.is_none() && dtsaver::has_lock() {
                    wait = Wait::new();
                }
            }
            let mut to = None;
            for a in asks.try_iter() {
                match a {
                    Ask::Bright(n) => to = Some(n),
                    Ask::Do(w) if ours => {
                        let m = match w { Way::Sleep => "Suspend", Way::Restart => "Reboot", Way::Off => "PowerOff" };
                        let r = match &mut bus {
                            // it may have to ask for a password
                            Some(b) => b.call_for(Duration::from_secs(30), LOGIN, AT, MANAGER, m, vec![V::Bool(true)]).map(|_| ()),
                            None => Err("The part of the system that does it isn't running.".into()),
                        };
                        if let Err(e) = r {
                            let _ = told.send(Told::Failed(w, e));
                        }
                    }
                    Ask::Do(_) => {}
                }
            }
            if let Some(n) = to {
                set_bright(bus.as_mut(), n);
            }
            let Some(b) = &mut bus else {
                std::thread::sleep(Duration::from_millis(120));
                continue;
            };
            let Some(m) = b.next(Duration::from_millis(120)) else { continue };
            if ours && dtdisks::is_news(&m) {
                news = Some(Instant::now());
            }
            if m.is(MANAGER, "PrepareForSleep") {
                if m.arg(0).bool() == Some(true) && ours && dtsaver::has_lock() {
                    let _ = Command::new("dtsaver").arg("--lock").status();
                    std::thread::sleep(Duration::from_millis(500));
                }
                wait = None; // go ahead; the next look asks again
                looked = Some(Instant::now());
            }
        }
    });
    (tx, rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batteries() {
        let d = std::env::temp_dir().join(format!("dtsys{}", std::process::id()));
        std::env::set_var("DIALTONE_SYS", &d);
        let put = |p: &str, v: &[(&str, &str)]| {
            let p = d.join("class").join(p);
            std::fs::create_dir_all(&p).unwrap();
            v.iter().for_each(|(k, t)| std::fs::write(p.join(k), format!("{t}\n")).unwrap());
        };
        assert_eq!((battery(), bright()), (None, None));
        put("power_supply/AC", &[("type", "Mains"), ("online", "1")]);
        put("power_supply/mouse", &[("type", "Battery"), ("scope", "Device"), ("capacity", "3")]);
        assert_eq!(battery(), None);
        put("power_supply/BAT0", &[("type", "Battery"), ("capacity", "50"), ("status", "Discharging"), ("energy_now", "20000000"), ("energy_full", "40000000"), ("power_now", "10000000")]);
        assert_eq!(battery(), Some(Battery { full: 50, charging: false, rests: false, left: Some(120) }));
        put("power_supply/BAT1", &[("type", "Battery"), ("capacity", "100"), ("status", "Full"), ("energy_now", "10000000"), ("energy_full", "10000000"), ("power_now", "0")]);
        assert_eq!(battery().map(|b| (b.full, b.rests)), Some((60, false)));
        put("power_supply/BAT0", &[("status", "Charging")]);
        assert_eq!(battery().map(|b| (b.charging, b.left)), Some((true, Some(120))));
        put("backlight/b_raw", &[("type", "raw"), ("brightness", "10"), ("max_brightness", "1000")]);
        put("backlight/a_fw", &[("type", "firmware"), ("brightness", "5"), ("max_brightness", "15")]);
        assert_eq!(bright(), Some(33));
        set_bright(None, 100);
        assert_eq!(bright(), Some(100));
        set_bright(None, 0);
        assert_eq!(number(&d.join("class/backlight/a_fw/brightness")), Some(1));
        let _ = std::fs::remove_dir_all(d);
    }
}
