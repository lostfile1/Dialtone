//! Shortcuts to other programs: finding what is installed, remembering what
//! the user picked, and drawing the icons.

use dtui::{pal, Ui};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use x11rb::protocol::xproto::*;

/// One shortcut. `command` is run by the shell.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Shortcut {
    pub name: String,
    pub command: String,
    /// an icon name or the path of a picture; may be empty
    #[serde(default)]
    pub icon: String,
    /// place on the desktop; None = not on the desktop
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
    let rows = ((sh - dtui::PANEL_H as i32 - 12) / ICON_H).max(1);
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
/// the same command if there is one.
pub fn add(new: Shortcut) -> std::io::Result<()> {
    let mut v = load();
    match v.iter_mut().find(|s| s.command == new.command) {
        Some(s) => {
            s.name = new.name;
            s.menu |= new.menu;
            s.at = s.at.or(new.at);
        }
        None => v.push(new),
    }
    save(&v)
}

/// Quote one word for the shell.
pub fn quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:=,@+".contains(c)) {
        s.into()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// A shortcut that opens a file or folder.
pub fn for_path(p: &Path) -> Shortcut {
    let q = quote(&p.display().to_string());
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into());
    let dir = p.is_dir();
    Shortcut { name, command: if dir { format!("dtfiles {q}") } else { format!("xdg-open {q}") }, icon: if dir { "@folder" } else { "@file" }.into(), at: None, menu: false }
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

// ---- icons ----

fn find_icon(name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.starts_with('@') {
        return None;
    }
    if name.starts_with('/') {
        return Some(PathBuf::from(name)).filter(|p| p.extension().is_some_and(|x| x == "png"));
    }
    let file = if name.ends_with(".png") { name.to_string() } else { format!("{name}.png") };
    for d in data_dirs() {
        for theme in ["hicolor", "Adwaita", "gnome", "breeze", "Papirus"] {
            // the size we draw at first, then larger ones, then small
            for size in ["32x32", "48x48", "64x64", "128x128", "256x256", "512x512", "24x24", "16x16"] {
                for kind in ["apps", "legacy", "categories"] {
                    let p = d.join("icons").join(theme).join(size).join(kind).join(&file);
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }
        }
        let p = d.join("pixmaps").join(&file);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Load a picture as 32x32 pixels of (r, g, b, alpha).
fn load_png(p: &Path) -> Option<Vec<[u32; 4]>> {
    let mut d = png::Decoder::new(std::fs::File::open(p).ok()?);
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut r = d.read_info().ok()?;
    let (w, h) = (r.info().width as usize, r.info().height as usize);
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return None;
    }
    let mut buf = vec![0; r.output_buffer_size()];
    let i = r.next_frame(&mut buf).ok()?;
    let n = i.color_type.samples();
    let at = |x: usize, y: usize| -> [u32; 4] {
        let q = &buf[(y * w + x) * n..];
        let a = if n == 2 || n == 4 { q[n - 1] as u32 } else { 255 };
        if n >= 3 { [q[0] as u32, q[1] as u32, q[2] as u32, a] } else { [q[0] as u32, q[0] as u32, q[0] as u32, a] }
    };
    let mut out = Vec::with_capacity(1024);
    for y in 0..32 {
        for x in 0..32 {
            // average the block of source pixels under this one
            let (x0, x1) = (x * w / 32, ((x + 1) * w / 32).max(x * w / 32 + 1).min(w));
            let (y0, y1) = (y * h / 32, ((y + 1) * h / 32).max(y * h / 32 + 1).min(h));
            let mut s = [0u32; 4];
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let p = at(xx, yy);
                    for k in 0..3 {
                        s[k] += p[k] * p[3];
                    }
                    s[3] += p[3];
                }
            }
            let cells = ((x1 - x0) * (y1 - y0)) as u32;
            out.push(if s[3] == 0 { [0; 4] } else { [s[0] / s[3], s[1] / s[3], s[2] / s[3], s[3] / cells] });
        }
    }
    Some(out)
}

/// A 32x32 icon, ready to draw.
pub struct Picture(Option<Vec<[u32; 4]>>);

impl Picture {
    pub fn of(s: &Shortcut) -> Picture {
        Picture(find_icon(&s.icon).and_then(|p| load_png(&p)))
    }

    /// Draw over a background of one colour.
    pub fn draw(&self, ui: &Ui, d: Drawable, x: i32, y: i32, bg: u32, s: &Shortcut) {
        if let Some(px) = &self.0 {
            let mix = |p: &[u32; 4]| {
                let ch = |k: usize, sh: u32| (p[k] * p[3] + (bg >> sh & 255) * (255 - p[3])) / 255;
                (ch(0, 16), ch(1, 8), ch(2, 0))
            };
            if ui.plain_pixels() {
                let data: Vec<u8> = px.iter().flat_map(|p| { let (r, g, b) = mix(p); [b as u8, g as u8, r as u8, 0] }).collect();
                let _ = ui.conn.put_image(ImageFormat::Z_PIXMAP, d, ui.gc, 32, 32, x as i16, y as i16, 0, ui.depth, &data);
                return;
            }
        }
        let f = |c: u32, dx: i32, dy: i32, w: i32, h: i32| ui.fill(d, c, x + dx, y + dy, w, h);
        match s.icon.as_str() {
            "@folder" => {
                f(pal::DARK, 1, 7, 30, 21);
                f(pal::DARK, 1, 3, 14, 6);
                f(ui.theme.accent, 2, 8, 28, 19);
                f(ui.theme.accent, 2, 4, 12, 5);
                f(pal::LIGHT, 2, 9, 28, 1);
            }
            "@file" => {
                f(pal::DARK, 5, 1, 22, 30);
                f(pal::WHITE, 6, 2, 20, 28);
                for r in 0..6 {
                    f(pal::SHADE, 9, 6 + r * 4, 14, 1);
                }
            }
            _ => {
                // no picture we can read: a tile with its first letter
                let h = s.name.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
                let c = [ui.theme.title, 0xb8402c, 0x208040, 0x2050c0, 0xc06020, 0x7a30a0, 0x187878][h as usize % 7];
                ui.bevel(d, x, y, 32, 32, true, pal::FACE);
                f(c, 4, 4, 24, 24);
                let l: String = s.name.chars().next().unwrap_or('?').to_uppercase().collect();
                ui.text(d, x + 16 - ui.text_w(&l) / 2, y + 16 - ui.ch as i32 / 2, pal::WHITE, c, &l);
            }
        }
    }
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
    fn quoting() {
        assert_eq!(quote("a b"), "'a b'");
        assert_eq!(quote("it's"), "'it'\\''s'");
        assert_eq!(quote(""), "''");
    }
}
