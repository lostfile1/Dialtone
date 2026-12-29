//! Is there a newer Dialtone? Asked at most once a day, of the page where
//! new versions are put. Nothing about us is sent, and it can be turned off
//! in Settings.

use crate::*;
use std::process::{Command, Stdio};

const ASK: &str = "https://api.github.com/repos/lostfile1/Dialtone/releases/latest";
pub const PAGE: &str = "github.com/lostfile1/Dialtone/releases";
pub const HERE: &str = env!("CARGO_PKG_VERSION");
const DAY: u64 = 86_400;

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
    newer(&v)
}

/// With whichever program for it is there.
fn fetch(url: &str) -> Option<String> {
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
    fn which_is_newer() {
        assert_eq!(newer("v99.0.1"), Some("99.0.1".into()));
        assert!(newer(HERE).is_none() && newer("0.0.9").is_none() && newer("").is_none() && newer("v9.x").is_none() && newer("nightly").is_none());
        assert!(numbers("0.10.0") > numbers("0.9.9"));
    }
}
