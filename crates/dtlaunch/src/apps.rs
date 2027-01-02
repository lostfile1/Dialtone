//! Which program opens what, and which start at login, in the files that
//! all Linux desktops share.

use crate::{data_dirs, exec_words, quote, unescape, Shortcut};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// What a .desktop file says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub name: String,
    pub icon: String,
    exec: String,
    app: bool,
    /// it isn't to be listed, or is as good as not there
    pub unlisted: bool,
    pub hidden: bool,
    terminal: bool,
    pub kinds: Vec<String>,
    only: Vec<String>,
    never: Vec<String>,
    needs: String,
    off: bool,
    pub ours: bool,
    pub wait: u64,
}

impl Entry {
    pub fn read(text: &str) -> Entry {
        let mut e = Entry::default();
        let mut main = false;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                main = line == "[Desktop Entry]";
                continue;
            }
            let Some((k, v)) = line.split_once('=').filter(|_| main && !line.starts_with('#')) else { continue };
            let v = unescape(v.trim());
            let list = || v.split(';').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect::<Vec<_>>();
            match k.trim() {
                "Name" => e.name = v.chars().filter(|c| !c.is_control()).collect(),
                "Exec" => e.exec = v,
                "Icon" => e.icon = v,
                "Type" => e.app = v == "Application",
                "NoDisplay" => e.unlisted = v == "true",
                "Hidden" => e.hidden = v == "true",
                "Terminal" => e.terminal = v == "true",
                "MimeType" => e.kinds = list(),
                "OnlyShowIn" => e.only = list(),
                "NotShowIn" => e.never = list(),
                "TryExec" => e.needs = v,
                "X-GNOME-Autostart-enabled" => e.off = v == "false",
                "X-GNOME-Autostart-Delay" => e.wait = v.parse().unwrap_or(0),
                "X-Dialtone" => e.ours = v == "true",
                _ => {}
            }
        }
        e
    }
    /// The command, with files or addresses for it to open.
    pub fn command(&self, with: &[&str]) -> Option<String> {
        let mut words: Vec<String> = vec![];
        let mut put = with.is_empty();
        for w in exec_words(&self.exec) {
            // the places for a file or address, or for several
            match w.as_str() {
                "%f" | "%u" | "%F" | "%U" => {
                    if !put {
                        words.extend(with.iter().map(|w| quote(w)));
                    }
                    put = true;
                }
                w => {
                    let one = with.first().copied().unwrap_or("");
                    let mut t = w.replace("%%", "\u{1}");
                    for k in ["%f", "%u", "%F", "%U"] {
                        if t.contains(k) {
                            t = t.replace(k, one);
                            put = true;
                        }
                    }
                    words.push(quote(&t.replace('\u{1}', "%")));
                }
            }
        }
        if words.is_empty() {
            return None;
        }
        if !put {
            words.extend(with.iter().map(|w| quote(w)));
        }
        let cmd = words.join(" ");
        Some(if self.terminal { format!("dtterm -e {cmd} || xterm -e {cmd} || x-terminal-emulator -e {cmd}") } else { cmd })
    }
    /// Is it a program that a list of programs should have?
    pub fn lists(&self) -> bool {
        self.app && !self.hidden && !self.unlisted && !self.name.is_empty()
    }
    /// Something that can be run, here, on this desktop?
    pub fn runs(&self) -> bool {
        let us = |v: &[String]| v.iter().any(|d| d.eq_ignore_ascii_case("Dialtone"));
        self.app && !self.hidden && !self.exec.trim().is_empty() && (self.only.is_empty() || us(&self.only)) && !us(&self.never) && (self.needs.is_empty() || there(&self.needs))
    }
}

/// Is there a program of that name?
fn there(p: &str) -> bool {
    if p.contains('/') {
        return Path::new(p).is_file();
    }
    std::env::var("PATH").unwrap_or_default().split(':').any(|d| Path::new(d).join(p).is_file())
}

/// Every entry of a folder and below, with its name as the lists have it.
fn entries(base: &Path) -> Vec<(String, PathBuf)> {
    let mut out = vec![];
    let mut todo = vec![(base.to_path_buf(), 0)];
    while let Some((dir, deep)) = todo.pop() {
        for p in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if p.is_dir() {
                if deep < 3 {
                    todo.push((p, deep + 1));
                }
            } else if p.extension().is_some_and(|x| x == "desktop") {
                let id = p.strip_prefix(base).map(|r| r.display().to_string().replace('/', "-")).unwrap_or_default();
                out.push((id, p));
            }
        }
    }
    out.sort();
    out
}

/// All programs that are installed, by the names of their files.
pub fn all() -> Vec<(String, Entry)> {
    let mut seen = HashSet::new();
    let mut out = vec![];
    for d in data_dirs() {
        for (id, p) in entries(&d.join("applications")) {
            // one's own copy replaces the system's, even if it only hides it
            if seen.insert(id.clone()) {
                if let Ok(t) = std::fs::read_to_string(&p) {
                    out.push((id, Entry::read(&t)));
                }
            }
        }
    }
    out
}

// ---- what opens what ----

/// A group that is chosen for together: its name, and its kinds of file.
pub struct Sort {
    pub name: &'static str,
    pub kinds: &'static [&'static str],
    /// one of ours, for when there is nothing else
    ours: &'static str,
}
pub const SORTS: [Sort; 8] = [
    Sort { name: "Web links", kinds: &["x-scheme-handler/https", "x-scheme-handler/http", "text/html"], ours: "" },
    Sort { name: "Mail links", kinds: &["x-scheme-handler/mailto"], ours: "" },
    Sort { name: "Pictures", kinds: &["image/png", "image/jpeg", "image/gif", "image/webp", "image/bmp", "image/svg+xml", "image/tiff", "image/avif"], ours: "dtview" },
    Sort { name: "Videos", kinds: &["video/mp4", "video/x-matroska", "video/webm", "video/x-msvideo", "video/quicktime", "video/mpeg", "video/ogg", "video/x-ms-wmv", "video/x-flv", "video/3gpp", "video/mp2t"], ours: "dtvideo" },
    Sort { name: "Music", kinds: &["audio/mpeg", "audio/ogg", "audio/flac", "audio/x-wav", "audio/mp4", "audio/x-opus+ogg"], ours: "dttunes" },
    Sort { name: "PDF files", kinds: &["application/pdf"], ours: "dtdoc" },
    Sort { name: "Documents", kinds: &[DOCX, ODT], ours: "dtdoc" },
    Sort { name: "Text", kinds: &["text/plain", "text/markdown", "text/x-log"], ours: "dtnote" },
];
/// Our own that open files, and what they are called.
const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
const ODT: &str = "application/vnd.oasis.opendocument.text";
const OURS: [(&str, &str, &str); 8] = [("dtview", "Picture Viewer", "@picture"), ("dttunes", "Music", "@music"), ("dtvideo", "Video Player", "@film"), ("dtdoc", "Document Viewer", "@book"), ("dtnote", "Notepad", "@file"), ("dtpaint", "Paint", "@paint"), ("dtfiles", "Files", "@folder"), ("dtpack", "Archive Viewer", "@file")];

/// Files with files in them: zip, tar, and tar that is packed.
const ARCHIVES: [&str; 3] = ["application/zip", "application/x-tar", "application/x-compressed-tar"];

/// The kind of a file by the end of its name, for those we know.
pub fn kind_of(p: &Path) -> Option<&'static str> {
    if p.is_dir() {
        return Some("inode/directory");
    }
    // a tar file says so before its last ending
    let name = p.file_name()?.to_string_lossy().to_lowercase();
    if [".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".tar.lz"].iter().any(|e| name.ends_with(e)) {
        return Some(ARCHIVES[2]);
    }
    Some(match p.extension()?.to_string_lossy().to_lowercase().as_str() {
        "zip" => ARCHIVES[0],
        "tar" => ARCHIVES[1],
        "tgz" | "tbz2" | "txz" => ARCHIVES[2],
        "txt" | "theme" | "ini" | "conf" | "cfg" | "toml" | "yaml" | "yml" | "csv" | "list" => "text/plain",
        "md" => "text/markdown",
        "log" => "text/x-log",
        "html" | "htm" => "text/html",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "tif" | "tiff" => "image/tiff",
        "avif" => "image/avif",
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        "mov" => "video/quicktime",
        "mpg" | "mpeg" => "video/mpeg",
        "ogv" => "video/ogg",
        "wmv" => "video/x-ms-wmv",
        "flv" => "video/x-flv",
        "3gp" => "video/3gpp",
        "ts" | "m2ts" => "video/mp2t",
        "mp3" => "audio/mpeg",
        "ogg" | "oga" => "audio/ogg",
        "flac" => "audio/flac",
        "wav" => "audio/x-wav",
        "m4a" => "audio/mp4",
        "opus" => "audio/x-opus+ogg",
        "pdf" => "application/pdf",
        "docx" => DOCX,
        "odt" => ODT,
        _ => return None,
    })
}
fn sort_of(kind: &str) -> Option<&'static Sort> {
    SORTS.iter().find(|s| s.kinds.contains(&kind))
}

fn config() -> PathBuf {
    dtui::config_dir().parent().map(Path::to_path_buf).unwrap_or_default()
}
fn chosen_file() -> PathBuf {
    config().join("mimeapps.list")
}
/// The lists that say what opens what, the most our own first.
fn lists() -> Vec<PathBuf> {
    let mut v = vec![config().join("dialtone-mimeapps.list"), chosen_file(), "/etc/xdg/dialtone-mimeapps.list".into(), "/etc/xdg/mimeapps.list".into()];
    for d in data_dirs() {
        v.extend(["dialtone-mimeapps.list", "mimeapps.list", "defaults.list"].map(|n| d.join("applications").join(n)));
    }
    v
}
/// What a list gives for a kind, the best first.
fn given(text: &str, kind: &str) -> Vec<String> {
    let mut on = false;
    for l in text.lines().map(str::trim) {
        if l.starts_with('[') {
            on = l == "[Default Applications]";
        } else if let Some((k, v)) = l.split_once('=').filter(|_| on) {
            if k.trim() == kind {
                return v.split(';').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
            }
        }
    }
    vec![]
}
/// The list with another program for some kinds; all else stays as it is.
fn give(text: &str, kinds: &[&str], id: &str) -> String {
    const HEAD: &str = "[Default Applications]";
    let new: String = kinds.iter().map(|k| format!("{k}={id}\n")).collect();
    let (mut out, mut on, mut done) = (String::new(), false, false);
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            on = t == HEAD;
            out += &format!("{l}\n");
            if on && !done {
                out += &new;
                done = true;
            }
            continue;
        }
        if on && t.split_once('=').is_some_and(|(k, _)| kinds.contains(&k.trim())) {
            continue;
        }
        out += &format!("{l}\n");
    }
    if !done {
        if !out.is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }
        out += &format!("{HEAD}\n{new}");
    }
    out
}

fn as_entry(ours: &str) -> Option<(String, Entry)> {
    let (id, name, icon) = OURS.iter().find(|o| o.0 == ours)?;
    Some((format!("{id}.desktop"), Entry { name: name.to_string(), icon: icon.to_string(), exec: format!("{id} %f"), app: true, ..Entry::default() }))
}

/// Everything that says it can open one of a group, with ours last.
pub fn can_open(sort: &Sort, all: &[(String, Entry)]) -> Vec<(String, Entry)> {
    let mut v: Vec<(String, Entry)> = all.iter().filter(|(_, e)| e.runs() && !e.unlisted && e.kinds.iter().any(|k| sort.kinds.contains(&k.as_str()))).cloned().collect();
    v.sort_by_key(|(_, e)| e.name.to_lowercase());
    v.dedup_by(|a, b| a.1.name == b.1.name && a.1.exec == b.1.exec);
    v.extend(as_entry(sort.ours));
    if sort.ours == "dtview" {
        v.extend(as_entry("dtpaint"));
    }
    v
}

/// What opens a kind of file: what was chosen, or else what there is.
pub fn opens(kind: &str, all: &[(String, Entry)]) -> Option<(String, Entry)> {
    let by_id = |id: &str| as_entry(id.strip_suffix(".desktop").unwrap_or("")).or_else(|| all.iter().find(|(i, e)| i == id && e.runs()).cloned());
    for l in lists() {
        let Ok(t) = std::fs::read_to_string(&l) else { continue };
        if let Some(e) = given(&t, kind).iter().find_map(|id| by_id(id)) {
            return Some(e);
        }
    }
    if kind == "inode/directory" {
        return as_entry("dtfiles");
    }
    let sort = sort_of(kind);
    // what ours can do they do, unless somebody says otherwise
    let can = |s: &&Sort| s.ours == "dtnote" || ["image/png", "image/jpeg", "image/gif", "image/webp", "audio/mpeg", "audio/ogg", "audio/flac", "audio/x-wav", "audio/mp4"].contains(&kind);
    if let Some(e) = sort.filter(can).and_then(|s| as_entry(s.ours)) {
        return Some(e);
    }
    // a browser says it can open nearly everything, so it comes last
    let web = |e: &Entry| kind != "text/html" && e.kinds.iter().any(|k| k == "text/html");
    all.iter().filter(|(_, e)| e.runs() && e.kinds.iter().any(|k| k == kind)).min_by_key(|(_, e)| web(e)).cloned().or_else(|| sort.and_then(|s| as_entry(s.ours))).or_else(|| ARCHIVES.contains(&kind).then(|| as_entry("dtpack")).flatten())
}

pub fn choose(sort: &Sort, id: &str) -> std::io::Result<()> {
    let p = chosen_file();
    std::fs::create_dir_all(config())?;
    let _turn = dtkeep::lock();
    let had = std::fs::read_to_string(&p).unwrap_or_default();
    dtkeep::write(&p, &give(&had, sort.kinds, id))
}

/// The path in a `file://` address: some letters are written as numbers.
fn from_address(a: &str) -> String {
    // there may be the name of a computer first, which is this one
    let a = &a[a.find('/').unwrap_or(0)..];
    let (b, mut out, mut i) = (a.as_bytes(), vec![], 0);
    while i < b.len() {
        let n = (b[i] == b'%').then(|| a.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(n.unwrap_or(b[i]));
        i += if n.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The command that opens a file or an address.
pub fn open_command(what: &str) -> String {
    let plain = what.strip_prefix("file://").map(from_address);
    let what = plain.as_deref().unwrap_or(what);
    let scheme = what.split_once(':').map(|s| s.0).filter(|s| s.len() > 1 && s.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)));
    let q = quote(what);
    let rest = |q: &str| format!("xdg-open {q}");
    let kind = match scheme {
        Some(s) if !Path::new(what).exists() => format!("x-scheme-handler/{}", s.to_lowercase()),
        _ => match kind_of(Path::new(what)) {
            Some(k) => k.into(),
            None => return rest(&q),
        },
    };
    // one that begins with a dash must not be taken for an option
    let what = if what.starts_with('-') { format!("./{what}") } else { what.into() };
    opens(&kind, &all()).and_then(|(_, e)| e.command(&[&what])).unwrap_or_else(|| rest(&q))
}

// ---- at login ----

/// Something that can start with the session.
#[derive(Clone, Debug)]
pub struct Starter {
    pub id: String,
    pub entry: Entry,
    /// it came with the system, not from this person
    pub system: bool,
    pub on: bool,
    pub file: PathBuf,
}

/// Those that do what the panel does already.
const NOT_NEEDED: [&str; 9] = ["nm-applet", "blueman", "notification-daemon", "xfce4-notifyd", "mate-volume-control", "pasystray", "light-locker", "xscreensaver", "xfce4-screensaver"];

fn picked(key: &str) -> Vec<String> {
    dtui::setting(key).unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(String::from).collect()
}

pub fn starters() -> Vec<Starter> {
    let own = config().join("autostart");
    let sys = std::env::var("XDG_CONFIG_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/etc/xdg".into());
    let dirs = std::iter::once((own, false)).chain(sys.split(':').map(|d| (Path::new(d).join("autostart"), true)));
    let (off, on) = (picked("login_off"), picked("login_on"));
    let mut seen = HashSet::new();
    let mut out: Vec<Starter> = vec![];
    for (d, system) in dirs {
        for (id, file) in entries(&d) {
            if !seen.insert(id.clone()) {
                continue;
            }
            let Ok(t) = std::fs::read_to_string(&file) else { continue };
            let entry = Entry::read(&t);
            if !entry.runs() {
                continue;
            }
            let unless = !entry.off && !(system && NOT_NEEDED.iter().any(|n| id.starts_with(n)));
            let is = if on.contains(&id) { true } else if off.contains(&id) { false } else { unless };
            out.push(Starter { id, entry, system, on: is, file });
        }
    }
    out.sort_by_key(|s| (s.system, s.entry.name.to_lowercase()));
    out
}
/// Whether one starts here. Other desktops go on as they are.
pub fn set_starter(id: &str, on: bool) {
    if id.contains(',') {
        return;
    }
    let (mut yes, mut no) = (picked("login_on"), picked("login_off"));
    yes.retain(|i| i != id);
    no.retain(|i| i != id);
    if on { yes.push(id.into()) } else { no.push(id.into()) }
    dtui::set_setting("login_on", &yes.join(","));
    dtui::set_setting("login_off", &no.join(","));
}
fn starter_text(s: &Shortcut) -> String {
    let line = |t: &str| t.replace('\\', "\\\\").replace('\n', " ");
    // the shell is asked, since that is what our shortcuts are written for
    let exec = s.command.replace('\\', "\\\\").replace('"', "\\\"").replace('`', "\\`").replace('$', "\\$").replace('%', "%%");
    format!("[Desktop Entry]\nType=Application\nName={}\nIcon={}\nExec=sh -c \"{}\"\nOnlyShowIn=Dialtone;\nX-Dialtone=true\n", line(&s.name), line(&s.icon), line(&exec))
}
/// Have a program start at login, on this desktop only.
pub fn add_starter(s: &Shortcut) -> std::io::Result<()> {
    let text = starter_text(s);
    let dir = config().join("autostart");
    std::fs::create_dir_all(&dir)?;
    if starters().iter().any(|x| x.entry.name == s.name && !x.system) {
        return Ok(());
    }
    let base: String = s.name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).take(40).collect();
    for i in 1..100 {
        let p = dir.join(if i == 1 { format!("dialtone-{base}.desktop") } else { format!("dialtone-{base}-{i}.desktop") });
        if !p.exists() {
            return std::fs::write(p, text);
        }
    }
    Err(std::io::Error::other("there are too many of that name"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands() {
        let e = |x: &str| Entry::read(&format!("[Desktop Entry]\nType=Application\nName=X\nExec={x}\n"));
        assert_eq!(e("view --file=%f -x").command(&["/a b"]).unwrap(), "view '--file=/a b' -x");
        assert_eq!(e("view %U").command(&["/a b", "c"]).unwrap(), "view '/a b' c");
        assert_eq!(e("view %U").command(&[]).unwrap(), "view");
        assert_eq!(e("view").command(&["/a"]).unwrap(), "view /a");
        assert_eq!(e("view %i 50%% %f").command(&["$(x)"]).unwrap(), "view '50%' '$(x)'");
        assert!(e("").command(&[]).is_none());
    }
    #[test]
    fn who_runs_here() {
        let e = |x: &str| Entry::read(&format!("[Desktop Entry]\nType=Application\nName=X\nExec=x\n{x}\n")).runs();
        assert!(e("") && e("OnlyShowIn=GNOME;Dialtone;") && e("NotShowIn=KDE;") && e("TryExec=sh"));
        assert!(!e("OnlyShowIn=GNOME;") && !e("NotShowIn=Dialtone;") && !e("Hidden=true") && !e("TryExec=no-such-thing-here"));
    }
    #[test]
    fn a_list() {
        let was = "# mine\n[Added Associations]\nimage/png=a.desktop;\n[Default Applications]\nimage/png=old.desktop;b.desktop;\ntext/html=web.desktop\n";
        let now = give(was, &["image/png", "image/gif"], "new.desktop");
        assert_eq!(now, "# mine\n[Added Associations]\nimage/png=a.desktop;\n[Default Applications]\nimage/png=new.desktop\nimage/gif=new.desktop\ntext/html=web.desktop\n");
        assert_eq!(given(&now, "image/png"), ["new.desktop"]);
        assert_eq!(given(was, "image/png"), ["old.desktop", "b.desktop"]);
        assert_eq!(give("", &["a/b"], "x.desktop"), "[Default Applications]\na/b=x.desktop\n");
        assert!(given("[Added Associations]\na/b=c", "a/b").is_empty());
    }
    #[test]
    fn at_login() {
        for c in ["discord --quiet", "sh -c 'echo \"$HOME\" `id` 50% \\\\ %f'", "'/opt/my app/x'"] {
            let e = Entry::read(&starter_text(&Shortcut { name: "A\nb".into(), command: c.into(), ..Default::default() }));
            assert!(e.ours && e.runs() && e.name == "A b");
            assert_eq!(e.command(&[]).unwrap(), format!("sh -c {}", quote(c)));
        }
        assert_eq!(from_address("/a%20b%2"), "/a b%2");
        assert_eq!(from_address("pc/%C3%A9"), "/é");
    }
    #[test]
    fn kinds() {
        assert_eq!(kind_of(Path::new("/nowhere/A.JPG")), Some("image/jpeg"));
        assert_eq!(kind_of(Path::new("/")), Some("inode/directory"));
        assert_eq!(kind_of(Path::new("x.7z")), None);
        // files with files in them are looked into, where nothing else opens them
        assert_eq!(["x.zip", "x.tar", "a.b.tar.gz", "X.TGZ", "x.gz"].map(|n| kind_of(Path::new(n))), [Some("application/zip"), Some("application/x-tar"), Some("application/x-compressed-tar"), Some("application/x-compressed-tar"), None]);
        assert_eq!(opens("application/x-tar", &[]).map(|e| e.1.exec), Some("dtpack %f".into()));
        assert!(["txt", "png", "mp4", "mp3", "pdf", "html"].iter().all(|e| sort_of(kind_of(Path::new(&format!("a.{e}"))).unwrap()).is_some()));
    }
}
