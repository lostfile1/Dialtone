//! Playlists: plain M3U files in a folder of our own, so that other
//! programs can read them too.

use std::path::{Path, PathBuf};

pub const ENDINGS: [&str; 7] = ["mp3", "ogg", "oga", "flac", "wav", "m4a", "aac"];
/// more than this many in one list are not read
pub const MOST: usize = 20_000;

pub fn is_song(p: &Path) -> bool {
    p.extension().is_some_and(|e| ENDINGS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}
pub fn is_list(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("m3u") || e.eq_ignore_ascii_case("m3u8"))
}
pub fn dir() -> PathBuf {
    dtkeep::config_dir().join("playlists")
}
pub fn music() -> PathBuf {
    dtkeep::home().join("Music")
}
pub fn good_name(n: &str) -> bool {
    !n.trim().is_empty() && n.chars().count() <= 40 && !n.starts_with('.') && !n.contains(['/', '\0'])
}

/// Every song in a folder and those in it, by where they are.
pub fn in_folder(d: &Path) -> Vec<PathBuf> {
    fn walk(d: &Path, deep: usize, out: &mut Vec<PathBuf>) {
        let mut v: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).map(|e| e.path()).collect();
        v.sort_by_key(|p| p.to_string_lossy().to_lowercase());
        for p in v {
            if out.len() >= MOST {
                return;
            }
            if is_song(&p) && p.is_file() {
                out.push(p);
            } else if deep < 8 && p.is_dir() {
                walk(&p, deep + 1, out);
            }
        }
    }
    let mut v = vec![];
    walk(d, 0, &mut v);
    v
}
/// What a file, folder or playlist stands for.
pub fn songs_of(p: &Path) -> Vec<PathBuf> {
    if p.is_dir() {
        in_folder(p)
    } else if is_list(p) {
        std::fs::read(p).map(|b| read(&String::from_utf8_lossy(&b), p.parent().unwrap_or(Path::new("/")))).unwrap_or_default()
    } else {
        vec![p.to_path_buf()]
    }
}
pub fn read(text: &str, at: &Path) -> Vec<PathBuf> {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('\u{feff}') && !l.contains("://")).take(MOST).map(|l| at.join(l)).collect()
}

/// The names of all of one's own.
pub fn all() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir()).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.strip_suffix(".m3u").map(str::to_string)).filter(|n| good_name(n)).collect();
    v.sort_by_key(|n| n.to_lowercase());
    v
}
fn file(name: &str) -> PathBuf {
    dir().join(format!("{name}.m3u"))
}
pub fn load(name: &str) -> Vec<PathBuf> {
    songs_of(&file(name))
}
/// Change one as it is on disk, for two windows could.
pub fn change(name: &str, f: impl FnOnce(&mut Vec<PathBuf>)) -> std::io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir())?;
    let _l = dtkeep::lock();
    let mut v = load(name);
    f(&mut v);
    let text: String = std::iter::once("#EXTM3U\n".to_string()).chain(v.iter().filter_map(|p| p.to_str()).filter(|p| !p.contains('\n')).map(|p| format!("{p}\n"))).collect();
    dtkeep::write(&file(name), &text)?;
    Ok(v)
}
pub fn drop_list(name: &str) {
    let _ = std::fs::remove_file(file(name));
}

/// The order to play in: every one once, by chance, the first one first.
pub fn mixed(n: usize, first: Option<usize>, mut seed: u64) -> Vec<usize> {
    let mut v: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        v.swap(i, (seed % (i as u64 + 1)) as usize);
    }
    if let Some(at) = first.and_then(|f| v.iter().position(|x| *x == f)) {
        v.swap(0, at);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lists_are_read_from_where_they_are() {
        let v = read("#EXTM3U\n#EXTINF:3,A\na b.mp3\n/x/c.ogg\n\nhttp://radio/x\n../d.flac\r\n", Path::new("/m"));
        assert_eq!(v, [Path::new("/m/a b.mp3"), Path::new("/x/c.ogg"), Path::new("/m/../d.flac")]);
    }
    #[test]
    fn mixed_has_every_one_once() {
        for n in [0, 1, 2, 50] {
            let v = mixed(n, Some(n / 2), 77);
            assert!(n == 0 || v[0] == n / 2);
            let mut s = v.clone();
            s.sort();
            assert_eq!(s, (0..n).collect::<Vec<_>>());
        }
    }
    #[test]
    fn names_cant_lead_elsewhere() {
        assert!(good_name("Road trip") && !good_name("../x") && !good_name(".hid") && !good_name("  "));
    }
}
