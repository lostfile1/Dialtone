//! What there is to find, and what of it fits what was typed.

use dtui::Ui;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use x11rb::protocol::xproto::*;

#[derive(Clone, PartialEq, Debug)]
pub enum What {
    Run(String),
    File(PathBuf),
    Window(u32),
}
#[derive(Clone, Debug)]
pub struct Hit {
    pub name: String,
    pub note: String,
    pub icon: String,
    pub what: What,
    /// other words for it
    also: &'static str,
}

const OURS: [(&str, &str, &str); 29] = [
    ("World Browser", "dtworld", "metaverse play worlds"),
    ("Chat", "dtchat", "talk messages channels friends"),
    ("Mail", "dtmail", "letters messages"),
    ("Contacts", "dtpeople", "friends people address book keys"),
    ("Calendar", "dtcal", "dates events appointments"),
    ("Files", "dtfiles", "folders explorer documents"),
    ("Storage", "dtfiles --storage", "shared cloud"),
    ("Notepad", "dtnote", "text editor write"),
    ("Paint", "dtpaint", "draw picture"),
    ("Music", "dttunes", "songs player playlist"),
    ("Furniture Maker", "dtfurn", "make items"),
    ("Terminal", "dtterm", "shell console command line"),
    ("Calculator", "dtcalc", "sums numbers maths"),
    ("System Monitor", "dttop", "memory processor tasks processes"),
    ("Clipboard", "dtclip", "copied paste"),
    ("Record the Screen", "dtrec", "video capture film"),
    ("Clock", "dtclock", "alarm timer stopwatch wake"),
    ("Sound Recorder", "dtmemo", "microphone voice memo record audio"),
    ("Keyboard Layout", "dtsettings --keyboard", "language keys german french"),
    ("Login Screen (look at it)", "dtgreet --try", "lightdm greeter password sign in"),
    ("Take a Picture of the Screen", "sleep 0.4; dtshot", "screenshot capture"),
    ("Magnifier", "dtlens", "zoom larger bigger lens"),
    ("Add a Shortcut", "dtapps", "icon desktop"),
    ("Network", "dtlink", "wifi internet connection"),
    ("Bluetooth", "dtblue", "headphones wireless"),
    ("Update Dialtone", "dtupdate", "version new"),
    ("Lock the Screen", "dtsaver --lock", "password away"),
    ("Problem Reports", "dtreport", "crash error bug stopped"),
    ("Welcome Tour", "dtworld --tour", "help guide learn"),
];
const SETTINGS: [(&str, &str, &str); 34] = [
    ("Themes", "themes", "colours look style dark light"),
    ("Seasons", "themes", "christmas winter halloween autumn"),
    ("Background", "background", "wallpaper picture desktop"),
    ("Colours", "colours", "colors theme own"),
    ("Mouse pointer", "cursor", "cursor arrow animated"),
    ("Title bars", "windows", "windows look"),
    ("Where the panel is", "windows", "taskbar top bottom"),
    ("Clock", "windows", "time 24 hours date"),
    ("Desktops", "windows", "workspaces virtual"),
    ("Windows that snap to the edges", "windows", "tile half"),
    ("Close button left or right", "windows", "maximise minimise"),
    ("Terminal colours", "terminal", "console shell font words size"),
    ("Sound theme", "sounds", "chime login notice"),
    ("Sounds in worlds", "sounds", "footsteps rain effects voices"),
    ("Screensaver", "screen", "idle"),
    ("Lock and passphrase", "screen", "password security"),
    ("Size of everything", "seeing", "scale resolution large hidpi double screen"),
    ("Size of the words", "seeing", "font text bigger larger letters"),
    ("Night light", "seeing", "warm evening blue eyes colour red"),
    ("Magnifier", "seeing", "zoom larger lens"),
    ("Which program opens what", "apps", "default browser open with"),
    ("Start at login", "apps", "autostart startup"),
    ("Pictures: open with", "apps", "default viewer"),
    ("Web browser", "apps", "default internet links"),
    ("Widgets on the desktop", "extras", "clock weather notes music friends"),
    ("Sticky notes", "extras", "notes widget"),
    ("Weather", "extras", "widget town"),
    ("A pet", "extras", "cat dog animal"),
    ("Notices", "general", "notifications pop-ups"),
    ("Nickname", "general", "name"),
    ("Back up your key", "general", "backup restore save"),
    ("Updates", "general", "new version"),
    ("Files at login", "apps", "startup"),
    ("Voices", "sounds", "microphone talk"),
];

/// Everything but files: it is read once, as the window opens.
pub fn programs(ui: &Ui) -> Vec<Hit> {
    let mut v: Vec<Hit> = OURS.iter().map(|(n, c, also)| Hit { name: n.to_string(), note: "Program".into(), icon: dtui::OURS.iter().find(|o| o.0 == *c).map_or("@computer".into(), |o| format!("@{}", o.1)), what: What::Run(c.to_string()), also }).collect();
    v.extend(SETTINGS.iter().map(|(n, page, also)| Hit { name: n.to_string(), note: "Setting".into(), icon: "@gear".into(), what: What::Run(format!("dtsettings --{page}")), also }));
    v.extend(dtlaunch::load().into_iter().chain(dtlaunch::installed()).map(|s| Hit { name: s.name, note: "Program".into(), icon: s.icon, what: What::Run(s.command), also: "" }));
    let mut seen = std::collections::HashSet::new();
    v.retain(|h| if let What::Run(c) = &h.what { seen.insert((h.name.clone(), c.clone())) } else { true });
    v.extend(windows(ui));
    v
}
fn windows(ui: &Ui) -> Vec<Hit> {
    let get = |w: u32, a: Atom, n: u32| ui.conn.get_property(false, w, a, AtomEnum::ANY, 0, n).ok().and_then(|c| c.reply().ok());
    let list: Vec<u32> = get(ui.root, ui.atom("_NET_CLIENT_LIST"), 1024).and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default();
    list.into_iter().filter_map(|w| {
        let t = get(w, ui.atom("_NET_WM_NAME"), 100).filter(|r| !r.value.is_empty()).or_else(|| get(w, AtomEnum::WM_NAME.into(), 100))?;
        let name = String::from_utf8_lossy(&t.value).into_owned();
        (!name.is_empty()).then(|| Hit { name, note: "Open window".into(), icon: "@computer".into(), what: What::Window(w), also: "" })
    }).collect()
}

/// Files and folders of one's home, the near ones first, handed over in
/// pieces: the name in small letters, where it is, and whether it is a folder.
pub fn walk(home: &Path, tx: &Sender<Vec<(String, PathBuf, bool)>>) {
    const MOST: usize = 400_000;
    let mut todo = std::collections::VecDeque::from([(home.to_path_buf(), 0)]);
    let (mut out, mut n) = (vec![], 0);
    while let Some((d, deep)) = todo.pop_front() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || n >= MOST {
                continue;
            }
            // what a link leads to is somewhere else
            let dir = e.file_type().is_ok_and(|t| t.is_dir());
            if dir && deep < 14 && !["node_modules", "target", "__pycache__"].contains(&name.as_str()) {
                todo.push_back((e.path(), deep + 1));
            }
            out.push((name.to_lowercase(), e.path(), dir));
            n += 1;
        }
        if out.len() > 2000 && tx.send(std::mem::take(&mut out)).is_err() {
            return;
        }
    }
    let _ = tx.send(out);
}

/// How well all the words fit a name, if they do.
fn fits(name: &str, also: &str, words: &[String]) -> Option<i32> {
    let mut all = 0;
    for (i, w) in words.iter().enumerate() {
        let start = |s: &str| s.split(|c: char| !c.is_alphanumeric()).any(|p| p.starts_with(w.as_str()));
        all += if i == 0 && name == w { 120 } else if i == 0 && name.starts_with(w.as_str()) { 100 } else if start(name) { 70 } else if name.contains(w.as_str()) { 40 } else if start(also) { 30 } else { return None };
    }
    Some(all / words.len().max(1) as i32 * 10 - name.chars().count().min(60) as i32)
}
fn icon_of(p: &Path, dir: bool) -> String {
    if dir { "@folder".into() } else { dtlaunch::for_path(p).icon }
}
pub fn find(line: &str, programs: &[Hit], files: &[(String, PathBuf, bool)]) -> Vec<Hit> {
    let words: Vec<String> = line.to_lowercase().split_whitespace().map(String::from).collect();
    if words.is_empty() {
        return first(programs);
    }
    let used = used();
    let mut a: Vec<(i32, &Hit)> = programs.iter().filter_map(|h| {
        let s = fits(&h.name.to_lowercase(), h.also, &words)?;
        let kind = match h.what { What::Window(_) => 60, _ if h.note == "Setting" => 0, _ => 90 };
        Some((s + kind + if used.contains(&h.name) { 80 } else { 0 }, h))
    }).collect();
    a.sort_by_key(|(s, h)| (-s, h.name.to_lowercase()));
    let mut out: Vec<Hit> = a.into_iter().take(20).map(|x| x.1.clone()).collect();
    let home = dtui::home();
    let mut f: Vec<(i32, &PathBuf, bool)> = files.iter().filter_map(|(n, p, d)| Some((fits(n, "", &words)? - 4 * p.components().count() as i32, p, *d))).collect();
    f.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    out.extend(f.into_iter().take(40).map(|(_, p, d)| Hit {
        name: p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        note: p.parent().map_or(String::new(), |q| q.strip_prefix(&home).map_or(q.display().to_string(), |r| if r.as_os_str().is_empty() { "Home".into() } else { r.display().to_string() })),
        icon: icon_of(p, d),
        what: What::File(p.clone()),
        also: "",
    }));
    out
}

/// What was started from here lately, the last first.
fn used() -> Vec<String> {
    dtui::setting("searched").unwrap_or_default().split('|').filter(|s| !s.is_empty()).map(String::from).collect()
}
pub fn remember(name: &str) {
    let mut v = used();
    v.retain(|n| n != name);
    v.insert(0, name.replace(['|', '\n'], " "));
    v.truncate(8);
    dtui::set_setting("searched", &v.join("|"));
}
pub fn first(programs: &[Hit]) -> Vec<Hit> {
    used().iter().filter_map(|n| programs.iter().find(|h| h.name == *n)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hit(n: &str, note: &str, also: &'static str) -> Hit {
        Hit { name: n.into(), note: note.into(), icon: String::new(), what: What::Run(n.into()), also }
    }
    #[test]
    fn the_best_comes_first() {
        let p = [hit("Colours", "Setting", ""), hit("Calculator", "Program", "sums"), hit("Calendar", "Program", ""), hit("Night light", "Setting", "warm evening")];
        let f = vec![("cal notes.txt".to_string(), PathBuf::from("/h/cal notes.txt"), false), ("local".into(), PathBuf::from("/h/local"), true)];
        let n = |q: &str| find(q, &p, &f).into_iter().map(|h| h.name).collect::<Vec<_>>();
        assert_eq!(n("cal"), ["Calendar", "Calculator", "cal notes.txt", "local"]);
        assert_eq!(n("sums"), ["Calculator"]);
        assert_eq!(n("light NIGHT"), ["Night light"]);
        assert!(n("zzz").is_empty());
    }
    #[test]
    fn every_page_of_settings_is_there() {
        let s = include_str!("../../dtsettings/src/main.rs");
        for (n, page, _) in SETTINGS {
            assert!(s.contains(&format!("\"--{page}\"")), "{n} leads to {page}");
        }
    }
}
