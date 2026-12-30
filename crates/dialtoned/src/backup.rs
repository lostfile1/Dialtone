//! Backups: a whole copy of the world, made once a day while it runs.
//!
//! Each is a folder that could be a world by itself. What hasn't changed
//! since the one before is shared with it on disk, so a week of them takes
//! little more space than one. Every file's checksum is noted, and checked
//! before a backup is put back.

use proto::{now, Sum};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Error, Read, Result};
use std::path::{Path, PathBuf};

const LIST: &str = "manifest.json";
/// what belongs to a world, by what follows its name
const PARTS: [&str; 12] = ["changes", "json", "key", "land", "field", "homes", "files", "looks", "music", "furniture", "history", "cabinets"];

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Manifest {
    pub made: u64,
    pub world: String,
    pub key: String,
    /// path, size and SHA-256 of everything in it
    files: BTreeMap<String, (u64, String)>,
}

impl Manifest {
    pub fn size(&self) -> u64 {
        self.files.values().map(|f| f.0).sum()
    }
}

/// 2026-12-28_1449, in UTC.
fn stamp(t: u64) -> String {
    let (days, secs) = ((t / 86_400) as i64, t % 86_400);
    // the calendar, by Howard Hinnant's method
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + (m <= 2) as i64;
    format!("{y:04}-{m:02}-{d:02}_{:02}{:02}", secs / 3600, secs % 3600 / 60)
}

fn hash(p: &Path) -> Result<(u64, String)> {
    let mut f = std::fs::File::open(p)?;
    let (mut s, mut n, mut buf) = (Sum::default(), 0, vec![0; 1 << 16]);
    loop {
        match f.read(&mut buf)? {
            0 => return Ok((n, s.hex())),
            k => {
                s.add(&buf[..k]);
                n += k as u64;
            }
        }
    }
}

/// All files below a folder, as paths within it.
fn walk(dir: &Path, under: &str, out: &mut Vec<String>) -> Result<()> {
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        // half-written things belong to nobody yet
        if name.ends_with(".tmp") || name.starts_with("new-") {
            continue;
        }
        let path = if under.is_empty() { name } else { format!("{under}/{name}") };
        match e.file_type()? {
            t if t.is_dir() => walk(&e.path(), &path, out)?,
            t if t.is_file() => out.push(path),
            _ => {}
        }
    }
    Ok(())
}

fn folder_of(p: &Path) -> &Path {
    p.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."))
}

/// Everything of a world as it is at this moment. Only names are made, so
/// it is quick; the caller holds the world still meanwhile, and has just
/// saved it.
pub fn stage(world: &Path) -> Result<PathBuf> {
    let to = world.with_extension("staging");
    let _ = std::fs::remove_dir_all(&to);
    std::fs::create_dir_all(&to)?;
    let put = |from: &Path, at: &str| -> Result<()> {
        let dest = to.join(at);
        std::fs::create_dir_all(folder_of(&dest))?;
        // files are never changed in place, only replaced, so another name
        // for one keeps it as it is now
        std::fs::hard_link(from, &dest).or_else(|_| std::fs::copy(from, &dest).map(|_| ()))
    };
    for part in PARTS {
        let from = world.with_extension(part);
        let at = format!("world.{part}");
        if from.is_file() {
            put(&from, &at)?;
        } else if from.is_dir() {
            let mut all = vec![];
            walk(&from, "", &mut all)?;
            for f in all {
                put(&from.join(&f), &format!("{at}/{f}"))?;
            }
        }
    }
    Ok(to)
}

/// The backups in a folder, newest first. Unfinished ones don't count.
pub fn list(root: &Path) -> Vec<(String, Manifest)> {
    let mut v: Vec<(String, Manifest)> = std::fs::read_dir(root).into_iter().flatten().flatten().filter_map(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        let m = std::fs::read_to_string(e.path().join(LIST)).ok()?;
        (!name.ends_with(".partial")).then_some((name, serde_json::from_str(&m).ok()?))
    }).collect();
    v.sort_by(|a, b| (b.1.made, &b.0).cmp(&(a.1.made, &a.0)));
    v
}

/// Turn what was staged into a backup.
pub fn make(staged: &Path, root: &Path, world: &str, key: &str) -> Result<(String, u64)> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(root)?;
    // it holds the world's key
    let _ = std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o700));
    let before = list(root).into_iter().next();
    if before.as_ref().is_some_and(|b| b.1.key != key) {
        return Err(Error::other("that folder holds another world's backups"));
    }
    for e in std::fs::read_dir(root)?.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".partial")) {
        let _ = std::fs::remove_dir_all(e.path());
    }
    let made = now();
    let mut name = stamp(made);
    let mut n = 1;
    while root.join(&name).exists() {
        n += 1;
        name = format!("{}-{n}", stamp(made));
    }
    let to = root.join(format!("{name}.partial"));
    let r = (|| {
        std::fs::create_dir(&to)?;
        let mut all = vec![];
        walk(staged, "", &mut all)?;
        let mut files = BTreeMap::new();
        for f in all {
            let (from, dest) = (staged.join(&f), to.join(&f));
            std::fs::create_dir_all(folder_of(&dest))?;
            let is = hash(&from)?;
            // the same as last time: share it
            let same = before.as_ref().filter(|b| b.1.files.get(&f) == Some(&is)).map(|b| root.join(&b.0).join(&f));
            if !same.is_some_and(|s| std::fs::metadata(&s).is_ok_and(|m| m.len() == is.0) && std::fs::hard_link(s, &dest).is_ok()) {
                std::fs::copy(&from, &dest)?;
                std::fs::File::open(&dest)?.sync_all()?;
            }
            files.insert(f, is);
        }
        let m = Manifest { made, world: world.into(), key: key.into(), files };
        std::fs::write(to.join(LIST), serde_json::to_vec(&m).map_err(Error::other)?)?;
        std::fs::File::open(to.join(LIST))?.sync_all()?;
        std::fs::rename(&to, root.join(&name))?;
        Ok(m.size())
    })();
    if r.is_err() {
        let _ = std::fs::remove_dir_all(&to);
    }
    r.map(|size| (name, size))
}

/// Which to keep: the last three, one for each of the last seven days, and
/// one for each of the last four weeks.
fn worth_keeping(times: &[u64], now: u64) -> Vec<bool> {
    let (mut days, mut weeks) = (vec![], vec![]);
    times.iter().enumerate().map(|(i, t)| {
        let (d, w) = (t / 86_400, t / 604_800);
        let day = now.saturating_sub(*t) < 7 * 86_400 && !days.contains(&d);
        let week = now.saturating_sub(*t) < 28 * 86_400 && !weeks.contains(&w);
        days.push(d);
        weeks.push(w);
        i < 3 || day || week
    }).collect()
}

pub fn prune(root: &Path) {
    let all = list(root);
    let keep = worth_keeping(&all.iter().map(|b| b.1.made).collect::<Vec<_>>(), now());
    for ((name, _), k) in all.iter().zip(keep) {
        if !k {
            let _ = std::fs::remove_dir_all(root.join(name));
        }
    }
}

/// Put a backup in place of a world that isn't running. What was there
/// moves aside; its new place is returned.
pub fn restore(world: &Path, root: &Path, which: &str) -> std::result::Result<(String, PathBuf), String> {
    let all = list(root);
    let (name, m) = all.iter().find(|b| which == "latest" || b.0 == which).ok_or_else(|| format!("there is no backup called {which} in {}", root.display()))?;
    let from = root.join(name);
    // all of it has to be sound before anything is touched
    for (f, is) in &m.files {
        if f.split('/').any(|c| c == ".." || c.is_empty()) || hash(&from.join(f)).ok().as_ref() != Some(is) {
            return Err(format!("the backup {name} is damaged ({f}), so nothing was changed. Try another"));
        }
    }
    let aside = world.with_extension(format!("before-{}", stamp(now())));
    let e = |x: Error| format!("{x}; what was there is in {}", aside.display());
    std::fs::create_dir_all(&aside).map_err(e)?;
    for part in PARTS {
        let p = world.with_extension(part);
        if p.symlink_metadata().is_ok() {
            std::fs::rename(&p, aside.join(format!("world.{part}"))).map_err(e)?;
        }
    }
    for f in m.files.keys() {
        let rest = f.strip_prefix("world.").unwrap_or(f);
        let (part, more) = rest.split_once('/').map_or((rest, None), |(a, b)| (a, Some(b)));
        let mut to = world.with_extension(part);
        if let Some(more) = more {
            to = to.join(more);
        }
        std::fs::create_dir_all(folder_of(&to)).map_err(e)?;
        std::fs::copy(from.join(f), &to).map_err(e)?;
    }
    Ok((name.clone(), aside))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    #[test]
    fn dates() {
        assert_eq!(stamp(0), "1970-01-01_0000");
        assert_eq!(stamp(1_798_483_740), "2026-12-28_1849");
        assert_eq!(stamp(1_709_164_800), "2024-02-29_0000");
    }
    #[test]
    fn a_month_of_days() {
        let now = 1_800_000_000;
        let times: Vec<u64> = (0..60).map(|d| now - d * 86_400).collect();
        let k = worth_keeping(&times, now);
        assert!(k[..7].iter().all(|k| *k));
        let n = k.iter().filter(|k| **k).count();
        assert!((9..=11).contains(&n), "{n}");
        assert!(!k[28..].iter().any(|k| *k));
        // many in an hour: only the newest few and one for the day
        let k = worth_keeping(&(0..20).map(|m| now - m * 60).collect::<Vec<_>>(), now);
        assert!(k.iter().filter(|k| **k).count() <= 4);
    }
    #[test]
    fn there_and_back() {
        let d = std::env::temp_dir().join(format!("dt-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("w.cabinets/c")).unwrap();
        let (w, root) = (d.join("w.json"), d.join("b"));
        let put = |f: &str, s: &str| {
            // replaced, never written into, as the server does
            std::fs::write(d.join("t.tmp"), s).unwrap();
            std::fs::rename(d.join("t.tmp"), d.join(f)).unwrap();
        };
        put("w.json", "one");
        put("w.key", "k");
        put("w.cabinets/c/blob", "same");
        put("w.cabinets/c/new-half", "no");
        let s = stage(&w).unwrap();
        // changes after this moment are not in it
        put("w.json", "two");
        let (a, size) = make(&s, &root, "W", "k").unwrap();
        assert_eq!(size, 8);
        let (b, _) = make(&stage(&w).unwrap(), &root, "W", "k").unwrap();
        assert_eq!(list(&root).iter().map(|x| x.0.clone()).collect::<Vec<_>>(), [b.clone(), a.clone()]);
        let ino = |n: &str, f: &str| std::fs::metadata(root.join(n).join(f)).unwrap().ino();
        assert_eq!(ino(&a, "world.cabinets/c/blob"), ino(&b, "world.cabinets/c/blob"));
        assert_ne!(ino(&b, "world.json"), std::fs::metadata(&w).unwrap().ino());
        assert!(make(&stage(&w).unwrap(), &root, "Other", "x").is_err());
        // back to the first; what was there is kept
        put("w.json", "three");
        put("w.cabinets/c/extra", "later");
        let (_, aside) = restore(&w, &root, &a).unwrap();
        assert_eq!(std::fs::read_to_string(&w).unwrap(), "one");
        assert!(d.join("w.cabinets/c/blob").exists() && !d.join("w.cabinets/c/extra").exists());
        assert_eq!(std::fs::read_to_string(aside.join("world.json")).unwrap(), "three");
        // a damaged one is refused and changes nothing
        std::fs::write(root.join(&b).join("world.json"), "tw0").unwrap();
        assert!(restore(&w, &root, &b).unwrap_err().contains("damaged") && restore(&w, &root, "nope").is_err());
        assert_eq!(std::fs::read_to_string(&w).unwrap(), "one");
        let _ = std::fs::remove_dir_all(&d);
    }
}
