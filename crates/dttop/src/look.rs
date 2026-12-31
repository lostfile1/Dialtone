//! What the system says about itself, from /proc.

use std::collections::HashMap;
use std::time::Instant;

#[derive(Clone, Debug, PartialEq)]
pub struct Prog {
    pub pid: u32,
    pub name: String,
    pub mine: bool,
    /// of one processor, in hundredths
    pub cpu: f32,
    pub mem: u64,
    pub state: char,
}
#[derive(Default)]
pub struct Looker {
    /// what each had used the last time
    had: HashMap<u32, (u64, u64)>,
    all: Option<(u64, u64)>,
    net: Option<(u64, u64, Instant)>,
    when: Option<Instant>,
}
#[derive(Default, Clone)]
pub struct Now {
    /// from 0 to 1
    pub cpu: f32,
    pub cores: usize,
    pub mem: (u64, u64),
    pub swap: (u64, u64),
    /// bytes a second, in and out
    pub net: (f32, f32),
    pub disk: Option<(u64, u64)>,
    pub up: u64,
    pub progs: Vec<Prog>,
}

fn read(p: &str) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}
/// Busy and all time of the processors.
pub fn times(stat: &str) -> (u64, u64) {
    let v: Vec<u64> = stat.lines().next().unwrap_or("").split_whitespace().skip(1).take(8).filter_map(|n| n.parse().ok()).collect();
    let all: u64 = v.iter().sum();
    (all - v.get(3).copied().unwrap_or(0) - v.get(4).copied().unwrap_or(0), all)
}
/// Name, state, time used, when it began, and how much memory.
pub fn one(stat: &str) -> Option<(String, char, u64, u64, u64)> {
    // the name is in brackets, and may have any in it
    let (a, b) = (stat.find('(')?, stat.rfind(')')?);
    let f: Vec<&str> = stat.get(b + 1..)?.split_whitespace().collect();
    let n = |i: usize| f.get(i).and_then(|v| v.parse::<u64>().ok());
    Some((stat.get(a + 1..b)?.to_string(), f.first()?.chars().next()?, n(11)? + n(12)?, n(19)?, n(21)? * unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64))
}
fn kb(t: &str, k: &str) -> u64 {
    t.lines().find_map(|l| l.strip_prefix(k)?.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0) * 1024
}
fn disk() -> Option<(u64, u64)> {
    let home = std::ffi::CString::new(std::env::var("HOME").unwrap_or_else(|_| "/".into())).ok()?;
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(home.as_ptr(), &mut s) == 0).then(|| {
            let b = s.f_frsize as u64;
            ((s.f_blocks as u64 - s.f_bfree as u64) * b, (s.f_blocks as u64 - s.f_bfree as u64 + s.f_bavail as u64) * b)
        })
    }
}

impl Looker {
    pub fn look(&mut self) -> Now {
        use std::os::unix::fs::MetadataExt;
        let took = self.when.replace(Instant::now()).map_or(0.0, |w| w.elapsed().as_secs_f32()).max(0.05);
        let stat = read("/proc/stat");
        let (busy, all) = times(&stat);
        let cpu = self.all.replace((busy, all)).map_or(0.0, |(b, a)| if all > a { (busy.saturating_sub(b)) as f32 / (all - a) as f32 } else { 0.0 });
        let m = read("/proc/meminfo");
        let (total, free) = (kb(&m, "MemTotal:"), kb(&m, "MemAvailable:"));
        let (st, sf) = (kb(&m, "SwapTotal:"), kb(&m, "SwapFree:"));
        let (mut rx, mut tx) = (0, 0);
        for l in read("/proc/net/dev").lines().skip(2) {
            let Some((n, v)) = l.split_once(':') else { continue };
            if n.trim() != "lo" {
                let v: Vec<u64> = v.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                rx += v.first().copied().unwrap_or(0);
                tx += v.get(8).copied().unwrap_or(0);
            }
        }
        let net = self.net.replace((rx, tx, Instant::now())).map_or((0.0, 0.0), |(r, t, w)| { let s = w.elapsed().as_secs_f32().max(0.05); (rx.saturating_sub(r) as f32 / s, tx.saturating_sub(t) as f32 / s) });
        let tick = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f32;
        let me = unsafe { libc::getuid() };
        let mut had = HashMap::new();
        let mut progs = vec![];
        for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
            let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
            let Some((mut name, state, used, began, mem)) = one(&read(&format!("/proc/{pid}/stat"))) else { continue };
            // the system's own threads have no memory
            if mem == 0 && state != 'Z' {
                continue;
            }
            // names are cut off at fifteen letters there
            if name.len() >= 15 {
                let c = read(&format!("/proc/{pid}/cmdline"));
                let first = c.split('\0').next().unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
                if first.starts_with(&name) {
                    name = first;
                }
            }
            let cpu = self.had.get(&pid).filter(|h| h.1 == began).map_or(0.0, |h| used.saturating_sub(h.0) as f32 / tick / took * 100.0);
            had.insert(pid, (used, began));
            progs.push(Prog { pid, name, mine: e.metadata().is_ok_and(|m| m.uid() == me), cpu, mem, state });
        }
        self.had = had;
        Now {
            cpu: cpu.clamp(0.0, 1.0),
            cores: stat.lines().filter(|l| l.starts_with("cpu") && l.as_bytes().get(3).is_some_and(|b| b.is_ascii_digit())).count().max(1),
            mem: (total.saturating_sub(free), total),
            swap: (st.saturating_sub(sf), st),
            net,
            disk: disk(),
            up: read("/proc/uptime").split('.').next().and_then(|s| s.parse().ok()).unwrap_or(0),
            progs,
        }
    }
}

pub fn size(n: f64) -> String {
    let mut n = n;
    for u in ["B", "KB", "MB", "GB"] {
        if n < 1000.0 {
            return if u == "B" || n >= 100.0 { format!("{n:.0} {u}") } else { format!("{n:.1} {u}") };
        }
        n /= 1024.0;
    }
    format!("{n:.1} TB")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reading() {
        assert_eq!(times("cpu  10 0 5 80 5 0 0 0 0 0\ncpu0 1"), (15, 100));
        let s = "42 (a ) (b) S 1 2 3 4 5 6 7 8 9 10 30 12 13 14 15 16 17 18 900 5 100 0";
        let (n, st, used, began, mem) = one(s).unwrap();
        assert_eq!((n.as_str(), st, used, began), ("a ) (b", 'S', 42, 900));
        assert!(mem >= 4096 * 100);
        assert!(one("").is_none() && one("1 )x( S").is_none());
        assert_eq!([size(5.0), size(1536.0), size(2e12)], ["5 B", "1.5 KB", "1.8 TB"]);
        // we ourselves are there
        let mut l = Looker::default();
        assert!(l.look().progs.iter().any(|p| p.pid == std::process::id() && p.mine && p.mem > 0));
    }
}
