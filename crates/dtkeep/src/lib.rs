//! The small files all the programs share: settings, shortcuts, friends.
//! Several programs may change one at the same moment, so whoever does holds
//! a lock from reading it until it is written, and nobody ever sees a half.

pub mod trouble;

use std::fs::{File, OpenOptions, TryLockError};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub fn home() -> PathBuf {
    std::env::var("HOME").unwrap_or_else(|_| ".".into()).into()
}
pub fn config_dir() -> PathBuf {
    match std::env::var("XDG_CONFIG_HOME") {
        Ok(x) => PathBuf::from(x).join("dialtone"),
        Err(_) => home().join(".config/dialtone"),
    }
}

/// Held until it is dropped.
pub struct Lock(Option<File>);
/// Wait for the turn to change a file of ours. After two seconds something is
/// wrong with whoever has it, and it is better to go on than to stand still.
pub fn lock() -> Lock {
    let _ = std::fs::create_dir_all(config_dir());
    let Ok(f) = OpenOptions::new().create(true).write(true).truncate(false).mode(0o600).open(config_dir().join(".lock")) else { return Lock(None) };
    let began = Instant::now();
    loop {
        match f.try_lock() {
            Ok(()) => return Lock(Some(f)),
            Err(TryLockError::WouldBlock) if began.elapsed() < Duration::from_secs(2) => std::thread::sleep(Duration::from_millis(3)),
            Err(_) => return Lock(None),
        }
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        if let Some(f) = &self.0 {
            let _ = f.unlock();
        }
    }
}

/// Replace a file in one step, so that nobody reads half of it and a crash
/// can't leave half.
pub fn write(path: &Path, text: &str) -> std::io::Result<()> {
    put(path, text.as_bytes(), 0o666)
}
/// The same, for what only the user may read: keys, letters and friends.
pub fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    put(path, text.as_bytes(), 0o600)
}
fn put(path: &Path, b: &[u8], mode: u32) -> std::io::Result<()> {
    static N: AtomicU32 = AtomicU32::new(0);
    // where it leads, if it is a link to somewhere one keeps such files
    let path = path.canonicalize().unwrap_or(path.to_path_buf());
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(format!(".{}-{}.tmp", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let tmp = path.with_file_name(name);
    let r = OpenOptions::new().write(true).create(true).truncate(true).mode(mode).open(&tmp).and_then(|mut f| f.write_all(b)).and_then(|_| std::fs::rename(&tmp, &path));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn many_at_once() {
        let d = std::env::temp_dir().join(format!("dtkeep-{}", std::process::id()));
        std::env::set_var("XDG_CONFIG_HOME", &d);
        let p = config_dir().join("list");
        std::thread::scope(|s| {
            for t in 0..8 {
                let p = &p;
                s.spawn(move || for i in 0..25 {
                    let _turn = lock();
                    let had = std::fs::read_to_string(p).unwrap_or_default();
                    write(p, &format!("{had}{t}-{i}\n")).unwrap();
                });
            }
        });
        assert_eq!(std::fs::read_to_string(&p).unwrap().lines().count(), 200);
        // a link stays one, and nothing is left lying about
        let l = config_dir().join("link");
        std::os::unix::fs::symlink(&p, &l).unwrap();
        write_private(&l, "new").unwrap();
        assert!(l.is_symlink() && std::fs::read_to_string(&p).unwrap() == "new");
        assert_eq!(std::fs::read_dir(config_dir()).unwrap().count(), 3);
        std::fs::remove_dir_all(d).unwrap();
    }
}
