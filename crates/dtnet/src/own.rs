//! A world of one's own on this computer, without knowing anything about
//! servers. It is private until its owner lets others in.

use crate::*;
use std::process::Command;

pub const ADDR: &str = "localhost:4040";

fn dir() -> PathBuf {
    home().join(".local/share/dialtone/world")
}

pub fn exists() -> bool {
    dir().join("world.json").exists()
}

/// May others come in?
pub fn open() -> bool {
    dir().join("open").exists()
}

/// Another world that passes calls on to ours, if we go through one.
pub fn through() -> Option<String> {
    std::fs::read_to_string(dir().join("through")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Choose how people get here, and start again so that it is so.
pub fn set_through(addr: Option<&str>) -> Result<(), String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    std::fs::write(dir().join("through"), addr.unwrap_or("")).map_err(|e| e.to_string())?;
    if running() && open() {
        stop();
        start()?;
    }
    Ok(())
}

/// Can people get here from far away?
#[derive(Debug, PartialEq)]
pub enum Reach {
    /// still finding out
    Wait,
    /// the address to give them, without the key unless it is part of it
    Yes(String),
    No(String),
}

pub fn reach() -> Reach {
    let s = std::fs::read_to_string(dir().join("world.reach")).unwrap_or_default();
    let f: Vec<&str> = s.trim_end_matches('\n').split('\t').collect();
    match f[..] {
        ["yes", a, _] => Reach::Yes(a.into()),
        ["no", _, why] => Reach::No(why.into()),
        _ => Reach::Wait,
    }
}

fn running_pid() -> Option<String> {
    let pid = std::fs::read_to_string(dir().join("pid")).ok()?.trim().parse::<u32>().ok()?;
    let is = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    (is.trim() == "dialtoned").then(|| pid.to_string())
}

pub fn running() -> bool {
    running_pid().is_some()
}

fn answers() -> bool {
    TcpStream::connect_timeout(&([127, 0, 0, 1], DEFAULT_PORT).into(), Duration::from_millis(300)).is_ok()
}

/// Start it if it isn't running, making it the first time.
pub fn start() -> Result<(), String> {
    if running() {
        return Ok(());
    }
    if answers() {
        return Err("another world is already running on this computer".into());
    }
    let d = dir();
    std::fs::create_dir_all(&d).map_err(|e| format!("can't make a folder for it: {e}"))?;
    let me = identity().map_err(|e| e.to_string())?.public_hex();
    let listen = format!("{}:{DEFAULT_PORT}", if open() { "0.0.0.0" } else { "127.0.0.1" });
    // the shell notes the number of the process it then becomes
    let mut c = Command::new("sh");
    c.current_dir(&d).arg("-c").arg("(echo \"$(exec sh -c 'echo $PPID')\" >pid; exec \"$@\" >log 2>&1) &").arg("sh").arg(program()).args(["--listen", &listen, "--data", "world.json", "--owner", &me]);
    let _ = std::fs::remove_file(d.join("world.reach"));
    match through() {
        _ if !open() => {}
        Some(a) => {
            c.args(["--through", &a]);
        }
        None => {
            c.arg("--open-router");
        }
    }
    if !exists() {
        c.arg("--name").arg(format!("{}'s place", nick()));
    }
    c.stdin(std::process::Stdio::null()).status().map_err(|e| e.to_string())?;
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        if answers() {
            return Ok(());
        }
    }
    let why = std::fs::read_to_string(d.join("log")).unwrap_or_default();
    Err(format!("it did not start: {}", clean_text(why.lines().last().unwrap_or("is dialtoned installed?"), 160)))
}

/// Ask it to save and stop, and wait until it has.
pub fn stop() {
    let Some(pid) = running_pid() else { return };
    let _ = Command::new("kill").arg(&pid).status();
    for _ in 0..50 {
        if running_pid().is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Let others in, or keep them out. Those inside are cut off.
pub fn set_open(yes: bool) -> Result<(), String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let f = dir().join("open");
    let r = if yes { std::fs::write(f, "") } else { std::fs::remove_file(f) };
    r.map_err(|e| e.to_string())?;
    let was = running();
    stop();
    if was || yes {
        start()?;
    }
    Ok(())
}

/// What to give someone who should come: address and key.
pub fn invite() -> Option<String> {
    let key = Identity::load_or_create(&dir().join("world.key")).ok().filter(|_| exists())?.public_hex();
    match reach() {
        Reach::Yes(a) if a.contains('@') => return Some(a),
        Reach::Yes(a) => return Some(format!("{a}/{key}")),
        _ => {}
    }
    // only for people nearby: the address this computer goes out by; nothing is sent to find it
    let ip = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("192.0.2.1:9").and_then(|_| s.local_addr())).map(|a| a.ip().to_string()).unwrap_or_else(|_| "YOUR-ADDRESS".into());
    Some(format!("{ip}:{DEFAULT_PORT}/{key}"))
}

fn program() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("dialtoned"))).filter(|p| p.exists()).unwrap_or_else(|| "dialtoned".into())
}

/// Its backups, newest first: what each is called, and when it was made.
pub fn backups() -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = std::fs::read_dir(dir().join("world.backups")).into_iter().flatten().flatten().filter_map(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        let m: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(e.path().join("manifest.json")).ok()?).ok()?;
        (!name.ends_with(".partial")).then_some((name, m["made"].as_u64()?))
    }).collect();
    v.sort_by(|a, b| (b.1, &b.0).cmp(&(a.1, &a.0)));
    v
}

/// Ask for a backup now. It is made in the background.
pub fn backup() -> Result<(), String> {
    start()?;
    let pid = running_pid().ok_or("it isn't running")?;
    Command::new("kill").args(["-USR1", &pid]).status().map_err(|e| e.to_string())?;
    Ok(())
}

/// Go back to one. What there is now is set aside, not lost; the text says
/// where.
pub fn restore(name: &str) -> Result<String, String> {
    let was = running();
    stop();
    let o = Command::new(program()).current_dir(dir()).args(["--data", "world.json", "--restore", name]).output().map_err(|e| e.to_string());
    if was {
        start()?;
    }
    let o = o?;
    let text = |b: &[u8]| clean_text(String::from_utf8_lossy(b).trim(), 300);
    if o.status.success() { Ok(text(&o.stdout)) } else { Err(text(&o.stderr).trim_start_matches("dialtoned: ").into()) }
}
