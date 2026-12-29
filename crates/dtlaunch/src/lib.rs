//! Shortcuts to other programs: finding what is installed, remembering what
//! the user picked, and drawing the icons.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

mod icons;
pub use icons::{is_icon, keep as keep_icon, own_dir as own_icons, Picture};

/// One shortcut. `command` is run by the shell.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Shortcut {
    pub name: String,
    pub command: String,
    /// an icon name, the path of a picture, or `@` and the name of one of
    /// ours; may be empty
    #[serde(default)]
    pub icon: String,
    /// place on the desktop, from its corner without the panel; None = not
    /// on the desktop
    #[serde(default)]
    pub at: Option<(i32, i32)>,
    /// listed in the Dial menu
    #[serde(default)]
    pub menu: bool,
}

pub const ICON_W: i32 = 92;
pub const ICON_H: i32 = 78;

fn store() -> PathBuf {
    dtui::config_dir().join("shortcuts.json")
}

pub fn load() -> Vec<Shortcut> {
    std::fs::read_to_string(store()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save(v: &[Shortcut]) -> std::io::Result<()> {
    let p = store();
    std::fs::create_dir_all(dtui::config_dir())?;
    let tmp = p.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, serde_json::to_string_pretty(v).map_err(std::io::Error::other)?)?;
    std::fs::rename(tmp, p)
}

/// The first free place for an icon: down the left edge, then the next
/// column.
pub fn free_spot(v: &[Shortcut], sw: i32, sh: i32) -> (i32, i32) {
    let (_, room) = dtui::Theme::load().room(sh);
    let rows = ((room - 12) / ICON_H).max(1);
    let cols = ((sw - 12) / ICON_W).max(1);
    for i in 0..rows * cols {
        let (x, y) = (8 + i / rows * ICON_W, 8 + i % rows * ICON_H);
        let taken = v.iter().filter_map(|s| s.at).any(|(a, b)| (a - x).abs() < ICON_W - 8 && (b - y).abs() < ICON_H - 8);
        if !taken {
            return (x, y);
        }
    }
    (8, 8)
}

/// Put a shortcut on the desktop or in the menu, joining it with one for
/// the same command if there is one, whose name and icon stay as they are.
pub fn add(new: Shortcut) -> std::io::Result<()> {
    let mut v = load();
    join(&mut v, new);
    save(&v)
}
fn join(v: &mut Vec<Shortcut>, new: Shortcut) {
    match v.iter_mut().find(|s| s.command == new.command) {
        Some(s) => {
            if s.icon.is_empty() {
                s.icon = new.icon;
            }
            s.menu |= new.menu;
            s.at = s.at.or(new.at);
        }
        None => v.push(new),
    }
}

/// Make the shortcut that ran `was` what `new` says, or add it. One that
/// shows nowhere goes.
pub fn change(was: &str, new: Shortcut) -> std::io::Result<()> {
    let mut v = load();
    alter(&mut v, was, new);
    save(&v)
}
fn alter(v: &mut Vec<Shortcut>, was: &str, new: Shortcut) {
    let i = v.iter().position(|s| s.command == was).unwrap_or_else(|| {
        v.push(Shortcut::default());
        v.len() - 1
    });
    // it may have been moved in the meantime
    v[i] = Shortcut { at: new.at.map(|at| v[i].at.unwrap_or(at)), ..new };
    // there may have been one for that command already
    let s = v[i].clone();
    let mut k = 0;
    v.retain(|o| {
        k += 1;
        if k - 1 == i { s.at.is_some() || s.menu } else { o.command != s.command }
    });
}

/// Quote one word for the shell.
pub fn quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:=,@+".contains(c)) {
        s.into()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// What opens a file: Notepad for text, Paint for a picture if there is
/// nothing else, and whatever the computer has for the rest.
pub fn opener(p: &Path) -> String {
    let q = quote(&p.display().to_string());
    let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    match ext.as_str() {
        "txt" | "md" | "theme" | "log" | "ini" | "conf" => format!("dtnote {q}"),
        "png" | "jpg" | "jpeg" => format!("xdg-open {q} || dtpaint {q}"),
        _ => format!("xdg-open {q}"),
    }
}

/// A shortcut that opens a file or folder.
pub fn for_path(p: &Path) -> Shortcut {
    let q = quote(&p.display().to_string());
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into());
    let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    // the entry of a program stands for the program
    if let Some(s) = (ext == "desktop").then(|| std::fs::read_to_string(p).ok().and_then(|t| parse_entry(&t))).flatten() {
        return s;
    }
    let (command, icon) = if p.is_dir() {
        (format!("dtfiles {q}"), "@folder")
    } else if ext == "appimage" {
        (q, "@computer")
    } else {
        let icon = match ext.as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" => "@paint",
            "mp3" | "ogg" | "flac" | "wav" | "opus" | "m4a" => "@music",
            "mp4" | "mkv" | "webm" | "avi" | "mov" => "@film",
            "pdf" | "epub" => "@book",
            _ => "@file",
        };
        (opener(p), icon)
    };
    Shortcut { name, command, icon: icon.into(), at: None, menu: false }
}

// ---- what is installed ----

fn data_dirs() -> Vec<PathBuf> {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let mut v = vec![std::env::var("XDG_DATA_HOME").ok().filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| home.join(".local/share"))];
    let sys = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    v.extend(sys.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
    v.extend([home.join(".local/share/flatpak/exports/share"), "/var/lib/flatpak/exports/share".into(), "/var/lib/snapd/desktop".into()]);
    let mut seen = HashSet::new();
    v.retain(|p| seen.insert(p.clone()));
    v
}

/// Split an Exec line into words as the desktop entry rules say, dropping
/// the placeholders for files to open.
fn exec_words(exec: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut cur: Option<String> = None;
    let mut quoted = false;
    let mut it = exec.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => {
                quoted = !quoted;
                cur.get_or_insert_with(String::new);
            }
            '\\' if quoted => cur.get_or_insert_with(String::new).extend(it.next()),
            ' ' | '\t' if !quoted => out.extend(cur.take()),
            '%' if !quoted => match it.next() {
                Some('%') => cur.get_or_insert_with(String::new).push('%'),
                // %f, %U and the rest stand for things we don't pass
                _ => {}
            },
            c => cur.get_or_insert_with(String::new).push(c),
        }
    }
    out.extend(cur);
    out
}

/// Undo the escapes a desktop entry's values may hold.
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(o) => out.extend(['\\', o]),
            None => out.push('\\'),
        }
    }
    out
}

/// Read a .desktop file. None if it is not something to show.
pub fn parse_entry(text: &str) -> Option<Shortcut> {
    let mut main = false;
    let (mut name, mut exec, mut icon) = (None, None, String::new());
    let (mut app, mut hidden, mut terminal) = (false, false, false);
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            main = line == "[Desktop Entry]";
            continue;
        }
        let Some((k, v)) = line.split_once('=').filter(|_| main && !line.starts_with('#')) else { continue };
        let v = unescape(v.trim());
        match k.trim() {
            "Name" => name = Some(v),
            "Exec" => exec = Some(v),
            "Icon" => icon = v,
            "Type" => app = v == "Application",
            "NoDisplay" | "Hidden" => hidden |= v == "true",
            "Terminal" => terminal = v == "true",
            _ => {}
        }
    }
    let words = exec_words(&exec?);
    if !app || hidden || words.is_empty() {
        return None;
    }
    let cmd = words.iter().map(|w| quote(w)).collect::<Vec<_>>().join(" ");
    let command = if terminal { format!("xterm -e {cmd} || x-terminal-emulator -e {cmd}") } else { cmd };
    let name: String = name?.chars().filter(|c| !c.is_control()).collect();
    Some(Shortcut { name, command, icon, at: None, menu: false })
}

/// Every application installed on this computer, by name.
pub fn installed() -> Vec<Shortcut> {
    let mut seen = HashSet::new();
    let mut out = vec![];
    for d in data_dirs() {
        let base = d.join("applications");
        let mut todo = vec![base.clone()];
        while let Some(dir) = todo.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for p in rd.flatten().map(|e| e.path()) {
                if p.is_dir() {
                    if p.components().count() < base.components().count() + 4 {
                        todo.push(p);
                    }
                    continue;
                }
                if p.extension().is_none_or(|x| x != "desktop") {
                    continue;
                }
                // the user's own copy of an entry replaces the system's,
                // even when it only hides it
                let id = p.strip_prefix(&base).map(|r| r.display().to_string().replace('/', "-")).unwrap_or_default();
                if seen.insert(id) {
                    out.extend(std::fs::read_to_string(&p).ok().and_then(|t| parse_entry(&t)));
                }
            }
        }
    }
    out.sort_by_key(|s| s.name.to_lowercase());
    out.dedup_by(|a, b| a.name == b.name && a.command == b.command);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn entries() {
        let e = parse_entry("[Desktop Entry]\nType=Application\nName=Web & Mail\nName[de]=Netz\nExec=\"/opt/my app/run\" --new-window %U\nIcon=web\n[Desktop Action x]\nName=Other\nExec=other\n").unwrap();
        assert_eq!((e.name.as_str(), e.command.as_str(), e.icon.as_str()), ("Web & Mail", "'/opt/my app/run' --new-window", "web"));
        assert!(parse_entry("[Desktop Entry]\nType=Application\nName=X\nExec=x\nNoDisplay=true").is_none());
        assert!(parse_entry("[Desktop Entry]\nType=Link\nName=X\nExec=x").is_none());
        let t = parse_entry("[Desktop Entry]\nType=Application\nName=T\nExec=htop\nTerminal=true").unwrap();
        assert!(t.command.starts_with("xterm -e htop"));
        // nothing in an entry may reach the shell as shell
        let e = parse_entry("[Desktop Entry]\nType=Application\nName=X\nExec=a;rm $HOME `id` 100%%").unwrap();
        assert_eq!(e.command, "'a;rm' '$HOME' '`id`' '100%'");
    }
    #[test]
    fn spots() {
        let mut v = vec![];
        for _ in 0..12 {
            let at = free_spot(&v, 1024, 768);
            assert!(!v.iter().any(|s: &Shortcut| s.at == Some(at)));
            v.push(Shortcut { at: Some(at), ..Default::default() });
        }
        assert!(v[11].at.unwrap().0 > 8);
    }
    #[test]
    fn joining() {
        let s = |n: &str, c: &str, i: &str| Shortcut { name: n.into(), command: c.into(), icon: i.into(), ..Default::default() };
        let mut v = vec![s("My web", "web", "@globe"), s("Mail", "mail", "")];
        // putting it in the menu too must not undo its name and icon
        join(&mut v, Shortcut { menu: true, ..s("Web", "web", "web") });
        assert_eq!((v.len(), v[0].name.as_str(), v[0].icon.as_str(), v[0].menu), (2, "My web", "@globe", true));
        v[1].at = Some((3, 4));
        alter(&mut v, "mail", Shortcut { at: Some((9, 9)), ..s("Post", "web", "@mail") });
        assert_eq!(v, vec![Shortcut { at: Some((3, 4)), ..s("Post", "web", "@mail") }]);
        alter(&mut v, "gone", Shortcut { menu: true, ..s("New", "new", "") });
        assert_eq!(v.len(), 2);
        alter(&mut v, "web", s("Post", "web", ""));
        assert_eq!((v.len(), v[0].name.as_str()), (1, "New"));
    }
    #[test]
    fn quoting() {
        assert_eq!(quote("a b"), "'a b'");
        assert_eq!(quote("it's"), "'it'\\''s'");
        assert_eq!(quote(""), "''");
    }
}
