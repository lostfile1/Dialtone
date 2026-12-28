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
    let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("dialtoned"))).filter(|p| p.exists());
    let program = beside.unwrap_or_else(|| "dialtoned".into());
    let listen = format!("{}:{DEFAULT_PORT}", if open() { "0.0.0.0" } else { "127.0.0.1" });
    // the shell notes the number of the process it then becomes
    let mut c = Command::new("sh");
    c.current_dir(&d).arg("-c").arg("(echo \"$(exec sh -c 'echo $PPID')\" >pid; exec \"$@\" >log 2>&1) &").arg("sh").arg(program).args(["--listen", &listen, "--data", "world.json", "--owner", &me]);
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
    if running() {
        stop();
        start()?;
    }
    Ok(())
}

/// What to give someone who should come: address and key.
pub fn invite() -> Option<String> {
    let key = Identity::load_or_create(&dir().join("world.key")).ok().filter(|_| exists())?.public_hex();
    // the address this computer goes out by; nothing is sent to find it
    let ip = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("192.0.2.1:9").and_then(|_| s.local_addr())).map(|a| a.ip().to_string()).unwrap_or_else(|_| "YOUR-ADDRESS".into());
    Some(format!("{ip}:{DEFAULT_PORT}/{key}"))
}
