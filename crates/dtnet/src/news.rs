//! Is there a newer Dialtone? Asked at most once a day, of the page where
//! new versions are put. Nothing about us is sent, and it can be turned off
//! in Settings.

use crate::*;
use std::process::{Command, Stdio};

const ASK: &str = "https://api.github.com/repos/lostfile1/Dialtone/releases/latest";
pub const PAGE: &str = "github.com/lostfile1/Dialtone/releases";
pub const HERE: &str = env!("CARGO_PKG_VERSION");
const DAY: u64 = 86_400;
/// Worlds anyone may drop in on, for people who know none yet. The list is a
/// suggestion that comes with the program, and is looked at anew once a day.
const LIST: &str = "https://raw.githubusercontent.com/lostfile1/Dialtone/main/worlds.txt";
const CAME_WITH: &str = include_str!("../../../worlds.txt");

pub struct Starter {
    pub addr: String,
    /// so that nobody else can answer for it
    pub key: String,
    pub name: String,
}

fn read_starters(text: &str) -> Vec<Starter> {
    text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| {
        let (a, n) = l.split_once(char::is_whitespace)?;
        let (host, key) = a.split_once('/')?;
        let ok = key.len() == 64 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) && !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:[]@".contains(&b));
        let name = clean_text(n.trim(), 40);
        (ok && !name.is_empty()).then(|| Starter { addr: parse_addr(host).0, key: key.into(), name })
    }).take(8).collect()
}
/// The worlds suggested to newcomers.
pub fn starters() -> Vec<Starter> {
    std::fs::read_to_string(config_dir().join("starters")).ok().map(|s| read_starters(&s)).unwrap_or_else(|| read_starters(CAME_WITH))
}

fn file() -> PathBuf {
    config_dir().join("newest")
}

fn numbers(v: &str) -> Option<Vec<u32>> {
    let v: Option<Vec<u32>> = v.trim().trim_start_matches('v').split('.').map(|n| n.parse().ok()).collect();
    v.filter(|v| (1..=4).contains(&v.len()))
}

/// The version that is out, if it is newer than this one.
fn newer(out: &str) -> Option<String> {
    (numbers(out)? > numbers(HERE)?).then(|| out.trim().trim_start_matches('v').to_string())
}

/// What we heard last, without asking.
pub fn known() -> Option<String> {
    newer(std::fs::read_to_string(file()).ok()?.lines().nth(1)?)
}

/// Ask, if a day has gone by. Takes a while when the network is slow.
pub fn check() -> Option<String> {
    let old = std::fs::read_to_string(file()).unwrap_or_default();
    let mut l = old.lines();
    let (at, last) = (l.next().and_then(|t| t.parse::<u64>().ok()).unwrap_or(0), l.next().unwrap_or("").to_string());
    if now().abs_diff(at) < DAY {
        return newer(&last);
    }
    let url = std::env::var("DIALTONE_NEWS").unwrap_or_else(|_| ASK.into());
    let out = fetch(&url).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| Some(v["tag_name"].as_str()?.to_string())).filter(|v| numbers(v).is_some());
    // a failure counts too, so that a machine without a network isn't busy
    let v = out.unwrap_or(last);
    let _ = write_file(&file(), &format!("{}\n{v}\n", now()));
    if let Some(l) = fetch(&std::env::var("DIALTONE_WORLDS").unwrap_or_else(|_| LIST.into())).filter(|l| l.starts_with("# Dialtone")) {
        let _ = write_file(&config_dir().join("starters"), &l);
    }
    newer(&v)
}

// ---- getting it ----

const GET: &str = "https://github.com/lostfile1/Dialtone/releases/latest/download";
const NOTES: &str = "https://raw.githubusercontent.com/lostfile1/Dialtone/";

/// A version that is ready to be fetched for this kind of machine.
#[derive(Clone, Debug, PartialEq)]
pub struct Ready {
    pub version: String,
    pub file: String,
    sum: String,
}

/// Find ours in the list that comes with each version: a sum and a file on
/// each line.
fn ours(list: &str, arch: &str) -> Option<Ready> {
    list.lines().find_map(|l| {
        let (sum, file) = l.split_once(char::is_whitespace)?;
        let file = file.trim_start_matches([' ', '*']);
        let v = file.strip_prefix("dialtone-")?.strip_suffix(&format!("-linux-{arch}.tar.gz"))?;
        (numbers(v).is_some() && sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit())).then(|| Ready { version: v.into(), file: file.into(), sum: sum.to_lowercase() })
    })
}
fn from() -> String {
    std::env::var("DIALTONE_RELEASES").unwrap_or_else(|_| GET.into())
}
/// Is there a newer one to fetch? Asks now, however lately we asked.
pub fn ready() -> Result<Option<Ready>, String> {
    let list = fetch(&format!("{}/SHA256SUMS", from())).ok_or("The page with new versions could not be reached, or a new one is still being made. Try again in a few minutes.")?;
    let r = ours(&list, std::env::consts::ARCH).ok_or("There is nothing there for this kind of machine.")?;
    let _ = write_file(&file(), &format!("{}\n{}\n", now(), r.version));
    Ok(newer(&r.version).map(|_| r))
}
/// What is new in a version, as plain lines.
pub fn notes(version: &str) -> Vec<String> {
    let at = std::env::var("DIALTONE_NOTES").unwrap_or_else(|_| format!("{NOTES}v{version}/CHANGELOG.md"));
    let t = fetch(&at).unwrap_or_default();
    // everything since the version we have
    t.lines().skip_while(|l| !l.starts_with("## ")).take_while(|l| l.strip_prefix("## ").is_none_or(|v| newer(v).is_some())).take(200).map(|l| clean_text(&l.replace("**", "").replace('`', ""), 400)).collect()
}
/// Fetch it into a folder and see that it came whole. `so_far` is told how
/// many bytes there are, now and then.
pub fn get(r: &Ready, dir: &Path, so_far: impl Fn(u64)) -> Result<PathBuf, String> {
    let to = dir.join(&r.file);
    let _ = std::fs::remove_file(&to);
    let url = format!("{}/{}", from(), r.file);
    let out = to.display().to_string();
    let ways: [(&str, Vec<&str>); 2] = [("curl", vec!["-fsSL", "--max-time", "1800", "--max-filesize", "200000000", "-o", &out, &url]), ("wget", vec!["-q", "--timeout=60", "--tries=2", "-O", &out, &url])];
    let mut child = ways.iter().find_map(|(p, a)| Command::new(p).args(a).stdin(Stdio::null()).stderr(Stdio::null()).spawn().ok()).ok_or("It needs curl or wget.")?;
    loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            if !s.success() {
                return Err("The download was broken off. Try again.".into());
            }
            break;
        }
        so_far(std::fs::metadata(&to).map_or(0, |m| m.len()));
        std::thread::sleep(Duration::from_millis(200));
    }
    let data = std::fs::read(&to).map_err(|e| e.to_string())?;
    if sha256_hex(&data) != r.sum {
        let _ = std::fs::remove_file(&to);
        return Err("What came is not what was sent, so it was thrown away. Try again.".into());
    }
    Ok(to)
}

/// With whichever program for it is there.
pub fn fetch(url: &str) -> Option<String> {
    let agent = format!("Dialtone/{HERE}");
    let ways: [(&str, Vec<&str>); 2] = [("curl", vec!["-fsSL", "--max-time", "15", "--max-filesize", "1000000", "-A", &agent, url]), ("wget", vec!["-qO-", "--timeout=15", "--tries=1", "-U", &agent, url])];
    ways.iter().find_map(|(p, a)| {
        let o = Command::new(p).args(a).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
        (o.status.success() && o.stdout.len() < 1_000_000).then(|| String::from_utf8_lossy(&o.stdout).into_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_list_to_begin_with() {
        assert!(CAME_WITH.starts_with("# Dialtone"));
        // whatever is in the one we ship can be read
        assert_eq!(read_starters(CAME_WITH).len(), CAME_WITH.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).count());
        let k = "ab".repeat(32);
        let l = read_starters(&format!("# Dialtone\nhost.example:4040/{k}  Greenwood\nhost:1/short x\nho st/{k} y\nh;x/{k} z\nh:1/{k}\n"));
        assert_eq!(l.iter().map(|s| (s.addr.as_str(), s.name.as_str())).collect::<Vec<_>>(), [("host.example:4040", "Greenwood")]);
    }
    #[test]
    fn ours_in_the_list() {
        let s = "ab".repeat(32);
        let l = format!("{s}  dialtone-9.1.0-linux-aarch64.tar.gz\n{s}  dialtone-server-9.1.0-linux-x86_64.tar.gz\nshort  dialtone-9.1.0-linux-x86_64.tar.gz\n{s} *dialtone-9.2.0-linux-x86_64.tar.gz\n");
        assert_eq!(ours(&l, "x86_64").map(|r| (r.version, r.file)), Some(("9.2.0".into(), "dialtone-9.2.0-linux-x86_64.tar.gz".into())));
        assert_eq!(ours(&l, "riscv64"), None);
        assert_eq!(ours(&format!("{s}  dialtone-1/../x-linux-x86_64.tar.gz"), "x86_64"), None);
    }
    #[test]
    fn which_is_newer() {
        assert_eq!(newer("v99.0.1"), Some("99.0.1".into()));
        assert!(newer(HERE).is_none() && newer("0.0.9").is_none() && newer("").is_none() && newer("v9.x").is_none() && newer("nightly").is_none());
        assert!(numbers("0.10.0") > numbers("0.9.9"));
    }
}
