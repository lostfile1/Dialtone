//! What Settings and the saver both need: which savers there are, and the
//! passphrase of the lock.

pub mod night;

use std::path::PathBuf;

pub const SAVERS: [(&str, &str); 11] = [("phones", "Phones"), ("stars", "Stars"), ("lines", "Lines"), ("world", "World"), ("clock", "Clock"), ("petals", "Petals"), ("fireflies", "Fireflies"), ("leaves", "Leaves"), ("snow", "Snow"), ("blank", "Blank"), ("off", "None")];
pub const MINUTES: [u64; 6] = [1, 3, 5, 10, 20, 60];

pub fn saver() -> String {
    dtui::setting("saver").filter(|s| SAVERS.iter().any(|x| x.0 == s)).unwrap_or_else(|| SAVERS[0].0.into())
}
pub fn minutes() -> u64 {
    dtui::setting("savermins").and_then(|m| m.parse().ok()).filter(|m| (1..=600).contains(m)).unwrap_or(10)
}

fn file() -> PathBuf {
    dtui::config_dir().join("lock")
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn unhex(s: &str) -> Option<Vec<u8>> {
    (s.len() % 2 == 0 && s.is_ascii()).then(|| (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()).flatten()
}
fn mill(pass: &str, salt: &[u8]) -> [u8; 32] {
    let mut out = [0; 32];
    let p = scrypt::Params::new(14, 8, 1, 32).expect("sound parameters");
    scrypt::scrypt(pass.as_bytes(), salt, &p, &mut out).expect("a good length");
    out
}
fn kept() -> Option<(Vec<u8>, Vec<u8>)> {
    let t = std::fs::read_to_string(file()).ok()?;
    let (a, b) = t.trim().split_once(' ')?;
    Some((unhex(a)?, unhex(b).filter(|b| b.len() == 32)?))
}
/// Is there a passphrase?
pub fn has_lock() -> bool {
    kept().is_some()
}
pub fn set_lock(pass: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut salt = [0; 16];
    getrandom::getrandom(&mut salt).map_err(|e| std::io::Error::other(e.to_string()))?;
    std::fs::create_dir_all(dtui::config_dir())?;
    let tmp = file().with_extension("new");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(format!("{} {}\n", hex(&salt), hex(&mill(pass, &salt))).as_bytes())?;
    std::fs::rename(tmp, file())
}
pub fn drop_lock() {
    let _ = std::fs::remove_file(file());
}
/// Does this open it?
pub fn opens(pass: &str) -> bool {
    kept().is_some_and(|(salt, want)| mill(pass, &salt).iter().zip(&want).fold(0, |a, (x, y)| a | (x ^ y)) == 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_lock() {
        let d = std::env::temp_dir().join(format!("dtlock{}", std::process::id()));
        std::env::set_var("XDG_CONFIG_HOME", &d);
        assert!(!has_lock() && !opens(""));
        set_lock("open sesame").unwrap();
        assert!(has_lock() && opens("open sesame") && !opens("open Sesame") && !opens(""));
        std::fs::write(file(), "zz").unwrap();
        assert!(!has_lock() && !opens("open sesame"));
        drop_lock();
        let _ = std::fs::remove_dir_all(d);
    }
}
