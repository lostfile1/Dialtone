//! Filing cabinets: what is in one, who shares it, and keeping its folder
//! on this computer. The copying itself is done by `dtsync`.

use super::*;
use dtnet::shared;
use proto::cabinet::{Act, Entry, Old, View};
use proto::lock::Opened;

/// A file as we show it; `token` is what the world calls it.
#[derive(Clone)]
struct Shown {
    token: String,
    path: String,
    there: bool,
    size: u64,
    time: u64,
    by: String,
}

/// How things are with a cabinet's lock.
#[derive(Default)]
enum Lock {
    #[default]
    None,
    Open(Box<Opened>),
    /// and why
    Shut(String),
}

#[derive(Default)]
pub struct Cab {
    lock: Lock,
    /// lock the next cabinet we name
    lock_next: bool,
    /// the piece of furniture we want to look into, and since when
    want: Option<(u32, Instant)>,
    piece: u32,
    view: Option<View>,
    files: Vec<Shown>,
    spare: Vec<(String, String)>,
    old: Vec<Old>,
    asked: Option<Instant>,
    /// we have gone off to type its name
    naming: bool,
    /// D was pressed once
    sure: bool,
    /// the last trouble we told about
    told: String,
    /// and the last stranger we warned of
    warned: String,
}

impl Cab {
    /// Nothing from the last room or world holds here.
    pub fn moved_on(&mut self) {
        *self = Cab::default();
    }
}

/// An event's file is named after it, with a few digits to be sure.
fn event_name(path: &str) -> String {
    let p = path.strip_suffix(".ics").unwrap_or(path);
    match p.rsplit_once(' ') {
        Some((t, n)) if n.len() == 6 && n.bytes().all(|b| b.is_ascii_hexdigit()) => t.into(),
        _ => p.into(),
    }
}

fn first_name(n: &str) -> String {
    clean_text(n.split('#').next().unwrap_or(""), 16)
}

impl App {
    /// The filing cabinet at a tile (it stands two tiles tall).
    pub fn cabinet_at(&self, x: i32, y: i32) -> Option<(u32, i32, i32)> {
        let Screen::World(s) = &self.screen else { return None };
        s.furniture.iter().find(|f| (f.kind == "cabinet" || f.kind == "calendar") && f.x == x && (f.y == y || f.y - 1 == y)).map(|f| (f.id, f.x, f.y))
    }
    pub fn cabinet_near(&self) -> Option<u32> {
        let Screen::World(s) = &self.screen else { return None };
        let p = s.players.get(&s.you)?;
        [(0, -1), (1, 0), (-1, 0), (0, 1)].iter().find_map(|(dx, dy)| self.cabinet_at(p.x + dx, p.y + dy).filter(|c| (c.1, c.2) == (p.x + dx, p.y + dy))).map(|c| c.0)
    }
    /// A safe stands two tiles tall as well. It opens our storage here.
    pub fn safe_at(&self, x: i32, y: i32) -> bool {
        let Screen::World(s) = &self.screen else { return false };
        s.furniture.iter().any(|f| f.kind == "safe" && f.x == x && (f.y == y || f.y - 1 == y))
    }
    pub fn safe_near(&self) -> bool {
        let Screen::World(s) = &self.screen else { return false };
        s.players.get(&s.you).is_some_and(|p| s.furniture.iter().any(|f| f.kind == "safe" && (f.x - p.x).abs() + (f.y - p.y).abs() == 1))
    }
    pub fn open_safe(&mut self) {
        self.tried(tour::PLAY);
        dtui::spawn(&format!("dtfiles --storage '{}'", self.addr.replace('\'', "")));
        self.say(pal::TITLE, "Your storage in this world opens in Files. Each person who opens a safe finds their own there.".into());
    }
    /// Look into a cabinet, once we are close enough for the world to agree.
    pub fn open_cabinet(&mut self, piece: u32) {
        self.tried(tour::PLAY);
        self.cab.want = Some((piece, Instant::now()));
        self.ask_cabinet(piece, String::new());
    }
    fn ask_cabinet(&mut self, piece: u32, mark: String) {
        self.cab.asked = Some(Instant::now());
        self.send(C2S::Cabinet { piece, mark });
    }
    fn in_cabinet(&self) -> bool {
        matches!(self.overlay, Overlay::Cabinet(_) | Overlay::CabOld(..) | Overlay::CabPeople(_) | Overlay::CabAdd(_))
    }
    /// Keep what we show fresh. True if something may look different.
    pub fn pump_cabinet(&mut self) -> bool {
        let since = self.cab.asked.map_or(Duration::MAX, |a| a.elapsed());
        if let Some((piece, when)) = self.cab.want {
            if when.elapsed() > Duration::from_secs(8) {
                self.cab.want = None;
            } else if since > Duration::from_millis(300) {
                self.ask_cabinet(piece, String::new());
            }
            return false;
        }
        if !self.in_cabinet() || since < Duration::from_secs(2) {
            return false;
        }
        let mark = self.cab.view.as_ref().map(|v| v.mark.clone()).unwrap_or_default();
        self.ask_cabinet(self.cab.piece, mark);
        // the list has room for only one line of trouble
        let bad = self.cab.view.as_ref().and_then(|v| shared::status(&v.id).filter(|s| !s.ok && self.kept(&v.id).is_some()).map(|s| s.text)).unwrap_or_default();
        if bad != self.cab.told {
            self.cab.told = bad.clone();
            if !bad.is_empty() {
                self.say(pal::HOT, format!("Cabinet: {bad}"));
            }
        }
        true
    }

    pub fn cabinet_msg(&mut self, m: S2C) {
        match m {
            S2C::Cabinet { piece, mut view, spare } => {
                let wanted = self.cab.want.is_some_and(|w| w.0 == piece) || (self.cab.naming && view.is_some());
                if !wanted && !(self.in_cabinet() && self.cab.piece == piece) {
                    return;
                }
                if let Some(v) = &mut view {
                    v.name = clean_text(&v.name, 40);
                    if v.member {
                        self.mind_lock(v);
                    }
                    if let Some(files) = v.files.take() {
                        self.cab.files.clear();
                        self.show_files(files);
                    }
                }
                self.cab.piece = piece;
                self.cab.view = view;
                self.cab.spare = spare;
                if wanted {
                    self.cab.want = None;
                    if std::mem::take(&mut self.cab.naming) {
                        // we were typing in the chat window
                        self.activate(self.win);
                    }
                    self.cab.sure = false;
                    self.overlay = Overlay::Cabinet(0);
                } else if self.cab.view.is_none() && !matches!(self.overlay, Overlay::Cabinet(_)) {
                    self.overlay = Overlay::Cabinet(0);
                }
            }
            S2C::CabinetMore { id, files } => {
                if self.cab.view.as_ref().is_some_and(|v| v.id == id) && self.cab.files.len() < 20_000 {
                    self.show_files(files);
                }
            }
            S2C::CabinetOld { path, mut old, .. } => {
                if matches!(&self.overlay, Overlay::CabOld(p, _) if self.cab.files.iter().any(|f| f.path == *p && f.token == path)) {
                    if let Lock::Open(l) = &self.cab.lock {
                        // what isn't really this file is not offered
                        old.retain_mut(|o| match o.meta.take().and_then(|m| l.meta(&path, &m)) {
                            Some(m) => {
                                o.size = m.size;
                                true
                            }
                            None => false,
                        });
                    }
                    self.cab.old = old;
                }
            }
            _ => {}
        }
    }

    fn show_files(&mut self, files: Vec<Entry>) {
        for mut e in files {
            let token = e.path.clone();
            match &self.cab.lock {
                Lock::Open(l) => match e.meta.take().and_then(|m| l.meta(&token, &m)) {
                    Some(m) => (e.path, e.size) = (m.path, m.size),
                    None => e.path = "(a file our key doesn't open)".into(),
                },
                Lock::Shut(_) => continue,
                Lock::None => {}
            }
            self.cab.files.push(Shown { token, path: clean_text(&e.path, 200), there: e.hash.is_some(), size: e.size, time: e.time, by: e.by });
        }
        // removed ones last, newest first
        self.cab.files.sort_by_key(|f| if f.there { (0, 0, f.path.to_lowercase()) } else { (1, u64::MAX - f.time, String::new()) });
    }

    /// Lock a cabinet we have just set up; open the lock of one that has
    /// one; and keep its key from those who are out.
    fn mind_lock(&mut self, v: &View) {
        let me = self.ident.clone();
        if std::mem::take(&mut self.cab.lock_next) && v.manage && v.lock.is_none() {
            let new = Opened::new(&v.id);
            // from here on, no word of the world's can make us send
            // anything to it unsealed
            let ok = self.give_out(&new, std::slice::from_ref(&self.me.clone()));
            self.cab.lock = Lock::Shut(if ok { "it is just being locked".into() } else { "it could not be locked".into() });
            return;
        }
        let first = shared::pin(&v.id).is_none();
        match shared::open_lock(&me, &v.id, v.lock.as_ref(), true) {
            Ok(None) => self.cab.lock = Lock::None,
            Ok(Some(l)) => {
                let shown = v.lock.as_ref().map(|k| (k.from.clone(), k.roster.clone())).unwrap_or_default();
                if first && shown.0 != self.me {
                    let friend = if self.friends.iter().any(|f| f.key == shown.0) { ", your friend" } else { "" };
                    let name = v.people.iter().find(|p| p.0 == shown.0).map_or("someone", |p| p.1.as_str());
                    self.say(pal::TITLE, format!("{} was locked by {}{friend}, who gave you its key. Only trust it with your files if you trust them.", v.name, dtnet::true_name(name, &shown.0)));
                }
                if shown.0 == self.me {
                    self.mind_roster(v, &l, &shown.1);
                }
                self.cab.lock = Lock::Open(Box::new(l));
            }
            Err(why) => {
                if !matches!(&self.cab.lock, Lock::Shut(w) if *w == why) {
                    self.say(pal::HOT, format!("Cabinet {}: {why}.", v.name));
                }
                self.cab.files.clear();
                self.cab.lock = Lock::Shut(why);
            }
        }
    }

    /// Whom we ourselves let in, whatever the world says.
    fn roster(l: &Opened, sealed: &str) -> Vec<String> {
        l.unseal("roster", sealed).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    fn mind_roster(&mut self, v: &View, l: &Opened, sealed: &str) {
        let ours = Self::roster(l, sealed);
        let there: Vec<String> = ours.iter().filter(|k| v.people.iter().any(|p| p.0 == **k)).cloned().collect();
        if there.len() < ours.len() && there.contains(&self.me) {
            // someone left, or was taken out by the world's owner
            if let Some(next) = l.next() {
                self.give_out(&next, &there);
            }
        }
        if let Some(p) = v.people.iter().find(|p| !ours.contains(&p.0)) {
            let text = format!("{} is listed in {}, though you never let them in. They can't read it.", dtnet::true_name(&p.1, &p.0), v.name);
            if self.cab.warned != text {
                self.cab.warned = text.clone();
                self.say(pal::HOT, text);
            }
        }
    }
    /// Give a new key to these people, and so to nobody else.
    fn give_out(&mut self, l: &Opened, to: &[String]) -> bool {
        let grants: Option<Vec<(String, String)>> = to.iter().map(|k| Some((k.clone(), l.grant(&self.ident, k)?))).collect();
        let roster = serde_json::to_string(to).ok().and_then(|r| l.seal("roster", &r));
        let (Some(grants), Some(roster)) = (grants, roster) else { return false };
        // The first key is noted before the world hears of it, so that no
        // answer can make us treat the cabinet as an open one. Later ones
        // are noted when they come back, in case this never gets there.
        if l.epoch == 1 && shared::set_pin(&l.cab, &self.me, 1).is_err() {
            return false;
        }
        self.send(C2S::CabinetDo { id: l.cab.clone(), act: Act::Lock { epoch: l.epoch, grants, roster } });
        self.cab.asked = Some(Instant::now());
        true
    }

    fn kept(&self, id: &str) -> Option<shared::Kept> {
        shared::kept().into_iter().find(|k| k.id == id)
    }
    fn act(&mut self, act: Act) {
        if let Some(id) = self.cab.view.as_ref().map(|v| v.id.clone()) {
            self.send(C2S::CabinetDo { id, act });
            self.cab.asked = Some(Instant::now());
        }
    }

    // ---- what the lists show ----
    pub fn cabinet_list(&self, sel: usize) -> List {
        let row = |left: String, right: String, icon: Icon| Row { left, right, icon };
        let can_build = matches!(&self.screen, Screen::World(s) if s.can_build);
        let Some(v) = &self.cab.view else {
            let mut rows = vec![];
            if can_build {
                rows.push(row("Set up a new one here...".into(), String::new(), Icon::None));
                rows.push(row("Set up a locked one...".into(), "even the host can't read it".into(), Icon::None));
                rows.extend(self.cab.spare.iter().map(|s| row(format!("Put \"{}\" here", clean_text(&s.1, 40)), "with all its files".into(), Icon::Folder)));
            }
            return List { title: "Not set up yet".into(), rows, sel, empty: "Nobody has set it up yet. Someone who builds here can.", foot: vec!["Enter: do it   Esc: close"] };
        };
        let title = if let Some(l) = &v.lock { format!("{}, locked by {}", v.name, dtnet::true_name(&v.by, &l.from)) } else { format!("{}, set up by {}", v.name, first_name(&v.by)) };
        if let (true, Lock::Shut(why)) = (v.member, &self.cab.lock) {
            let mut why = why.clone();
            why[..1].make_ascii_uppercase();
            return List { title, rows: vec![row(why, String::new(), Icon::None)], sel, empty: "", foot: vec!["P: who shares it   Esc: close"] };
        }
        if !v.member {
            let mut rows = vec![];
            if v.lock.is_none() && (v.open || v.manage) {
                rows.push(row(if v.cal { "Join, and put it in my calendar" } else { "Join, and keep its folder on this computer" }.into(), String::new(), Icon::Folder));
            }
            return List { title, rows, sel, empty: "Only the people who share this cabinet can look inside. Whoever set it up can add you.", foot: vec!["Enter: do it   Esc: close"] };
        }
        let kept = self.kept(&v.id);
        let top = match &kept {
            Some(_) if v.cal => row("Open the calendar".into(), shared::status(&v.id).map_or("starting...".into(), |s| s.text.chars().take(40).collect()), Icon::Folder),
            None if v.cal => row("Put it in my calendar".into(), "K".into(), Icon::Folder),
            Some(_) => row(format!("On this computer: {}", shared::status(&v.id).map_or("starting...".into(), |s| s.text)), String::new(), Icon::Folder),
            None => row("Keep this folder on this computer".into(), "K".into(), Icon::Folder),
        };
        let rows = std::iter::once(top)
            .chain(self.cab.files.iter().map(|f| {
                let by = first_name(&f.by);
                match f.there {
                    true => row(if v.cal { event_name(&f.path) } else { f.path.clone() }, format!("{by}, {}  {}", dtnet::ago(f.time), human(f.size)), Icon::Thing(KIND_FILE)),
                    false => row(format!("({})", if v.cal { event_name(&f.path) } else { f.path.clone() }), format!("removed by {by}, {}", dtnet::ago(f.time)), Icon::None),
                }
            }))
            .collect();
        let second = match (kept.is_some(), v.cal) {
            (true, false) => "O: open the folder   K: stop keeping it on this computer",
            (false, false) => "K: keep the folder on this computer, always up to date",
            (true, true) => "O: open its folder   K: take it out of my calendar",
            (false, true) => "K: put it in my own calendar, with reminders",
        };
        let first = if sel > 0 && self.cab.files.get(sel - 1).is_some_and(|f| !f.there) { "U: bring back all they removed then   H: only this one" } else { "Enter: open   H: earlier versions   P: who shares it   Esc: close" };
        List { title, rows, sel, empty: "", foot: vec![first, second] }
    }

    pub fn cab_old_list(&self, path: &str, sel: usize) -> List {
        let rows = self.cab.old.iter().map(|o| Row { left: format!("As {} left it, {}", first_name(&o.by), dtnet::ago(o.time)), right: human(o.size), icon: Icon::Thing(KIND_FILE) }).collect();
        List { title: format!("Earlier: {path}"), rows, sel, empty: "No earlier versions of this file are kept.", foot: vec!["Enter: bring this version back for everyone   Esc: back"] }
    }

    fn cab_people(&self) -> Vec<(String, String)> {
        self.cab.view.as_ref().map(|v| v.people.iter().map(|(k, n)| (k.clone(), dtnet::true_name(n, k))).collect()).unwrap_or_default()
    }
    pub fn cab_people_list(&self, sel: usize) -> List {
        let Some(v) = &self.cab.view else { return self.cabinet_list(0) };
        let mut rows = vec![if v.lock.is_some() {
            Row { left: "Locked: only those let in, and not the host, can read it".into(), right: String::new(), icon: Icon::None }
        } else {
            Row { left: "Anyone who comes to this cabinet may join".into(), right: if v.open { "yes".into() } else { "no".into() }, icon: Icon::None }
        }];
        rows.extend(self.cab_people().into_iter().map(|(k, n)| Row { right: if k == self.me { "you".into() } else { String::new() }, left: n, icon: Icon::None }));
        let foot = match (v.manage, self.cab.sure) {
            (true, true) => vec!["Press D again to destroy this cabinet and every version in it.", "Folders people keep stay on their computers. Any other key: don't."],
            (true, false) if v.lock.is_some() => vec!["A: add someone in this room", "X: take someone out   D: destroy the cabinet   Esc: back"],
            (true, false) => vec!["Enter: change yes or no   A: add someone in this room", "X: take someone out   D: destroy the cabinet   Esc: back"],
            _ => vec!["L: leave this cabinet   Esc: back"],
        };
        List { title: format!("Who shares {}", v.name), rows, sel, empty: "", foot }
    }
    fn cab_new_people(&self) -> Vec<(u32, String)> {
        let Screen::World(s) = &self.screen else { return vec![] };
        let in_it = self.cab_people();
        self.others().into_iter().filter(|o| s.players.get(&o.0).is_some_and(|p| !in_it.iter().any(|i| i.0 == p.key))).collect()
    }
    pub fn cab_add_list(&self, sel: usize) -> List {
        List { title: "Share the cabinet with...".into(), rows: self.cab_new_people().into_iter().map(|p| Row { left: p.1, right: String::new(), icon: Icon::None }).collect(), sel, empty: "Nobody else is in this room. Ask them to come here first.", foot: vec!["Enter: add them   Esc: back"] }
    }

    // ---- doing things ----
    pub fn cabinet_choose(&mut self) {
        match self.overlay.clone() {
            Overlay::Cabinet(sel) => {
                let Some(v) = self.cab.view.clone() else {
                    if sel < 2 {
                        self.overlay = Overlay::None;
                        self.cab.lock_next = sel == 1;
                        // the world opens it for us once it has a name
                        self.cab.naming = true;
                        let typed: String = "/cabinet ".into();
                        self.cab.want = None;
                        self.say(pal::TITLE, "Give it a name.".into());
                        return self.open_chat(Some(typed));
                    }
                    if let Some((id, _)) = self.cab.spare.get(sel - 2).cloned() {
                        self.send(C2S::CabinetPut { piece: self.cab.piece, id });
                    }
                    return;
                };
                if matches!(self.cab.lock, Lock::Shut(_)) && v.member {
                    return;
                }
                if !v.member {
                    self.act(Act::Join);
                    return self.keep_cabinet();
                }
                if sel == 0 {
                    return if self.kept(&v.id).is_some() && v.cal {
                        self.overlay = Overlay::None;
                        dtui::spawn(&format!("dtcal --show {}", v.id))
                    } else if self.kept(&v.id).is_some() { self.cabinet_char('o', 0) } else { self.keep_cabinet() };
                }
                let Some(f) = self.cab.files.get(sel - 1).cloned() else { return };
                if !f.there {
                    return self.cabinet_char('h', sel);
                }
                let here = self.kept(&v.id).map(|k| k.dir.join(&f.path)).filter(|p| proto::cabinet::path_ok(&f.path) && p.is_file());
                match here {
                    Some(_) if v.cal => dtui::spawn(&format!("dtcal --show {}", v.id)),
                    Some(p) => dtui::spawn(&format!("dtopen '{}'", p.display().to_string().replace('\'', "'\\''"))),
                    None => self.say(pal::TITLE, "That file isn't on this computer yet. K keeps the folder here.".into()),
                }
            }
            Overlay::CabOld(path, sel) => {
                if let Some(hash) = self.cab.old.get(sel).map(|o| o.hash.clone()) {
                    let token = self.cab.files.iter().find(|f| f.path == path).map_or(path, |f| f.token.clone());
                    self.act(Act::GetBack { path: token, hash });
                    self.overlay = Overlay::Cabinet(0);
                }
            }
            Overlay::CabPeople(0) => {
                if let Some(v) = self.cab.view.as_ref().filter(|v| v.manage && v.lock.is_none()) {
                    let yes = !v.open;
                    self.act(Act::Open { yes });
                }
            }
            Overlay::CabAdd(sel) => {
                if let Some((who, _)) = self.cab_new_people().get(sel).cloned() {
                    let key = match &self.screen {
                        Screen::World(s) => s.players.get(&who).map(|p| p.key.clone()),
                        Screen::Menu => None,
                    };
                    let sealed = self.cab.view.as_ref().and_then(|v| v.lock.as_ref()).map(|l| l.roster.clone());
                    match (&self.cab.lock, sealed, key) {
                        (Lock::Open(l), Some(sealed), Some(key)) => {
                            // sealed for the key we see here, not for one
                            // the world might name
                            let mut all = Self::roster(l, &sealed);
                            all.push(key.clone());
                            let roster = serde_json::to_string(&all).ok().and_then(|r| l.seal("roster", &r));
                            if let (Some(grant), Some(roster)) = (l.grant(&self.ident, &key), roster) {
                                self.act(Act::Admit { key, grant, roster });
                            }
                        }
                        (Lock::None, None, _) => self.act(Act::Add { who }),
                        _ => self.say(pal::HOT, "This cabinet's lock isn't open to you, so you can't let anyone in.".into()),
                    }
                }
                self.overlay = Overlay::CabPeople(0);
            }
            _ => {}
        }
    }

    /// Start keeping the folder, and see that something looks after it.
    fn keep_cabinet(&mut self) {
        let (Some(v), Screen::World(s)) = (&self.cab.view, &self.screen) else { return };
        match shared::keep(&self.addr, &s.world_key, &s.name, &v.id, &v.name, v.cal) {
            Ok(k) if v.cal => {
                dtui::spawn("dtsync");
                self.say(pal::TITLE, format!("{} is in your calendar now, with its reminders. The clock on the panel opens it.", k.name));
            }
            Ok(k) => {
                dtui::spawn("dtsync");
                self.say(pal::TITLE, format!("{} is now kept in {}. Whatever anyone changes there, everyone gets.", k.name, k.dir.display()));
            }
            Err(e) => self.say(pal::HOT, format!("Could not make a folder for it: {e}")),
        }
    }

    pub fn cabinet_char(&mut self, c: char, sel: usize) {
        let Some(v) = self.cab.view.clone().filter(|v| v.member || v.manage) else { return };
        let sure = std::mem::take(&mut self.cab.sure);
        match (self.overlay.clone(), c) {
            (Overlay::Cabinet(_), 'p') => self.overlay = Overlay::CabPeople(0),
            (Overlay::Cabinet(_), 'k') if v.member => match self.kept(&v.id) {
                None => self.keep_cabinet(),
                Some(k) => {
                    let _ = shared::unkeep(&v.id);
                    self.say(pal::TITLE, format!("{} is no longer kept up to date. The files stay in {}.", v.name, k.dir.display()));
                }
            },
            (Overlay::Cabinet(_), 'o') => {
                if let Some(k) = self.kept(&v.id) {
                    dtui::spawn(&format!("dtfiles '{}'", k.dir.display().to_string().replace('\'', "'\\''")));
                }
            }
            (Overlay::Cabinet(_), 'h') if sel > 0 => {
                if let Some((path, token)) = self.cab.files.get(sel - 1).map(|f| (f.path.clone(), f.token.clone())) {
                    self.cab.old.clear();
                    self.overlay = Overlay::CabOld(path.clone(), 0);
                    self.send(C2S::CabinetOld { id: v.id, path: token });
                }
            }
            (Overlay::Cabinet(_), 'u') if sel > 0 => {
                if let Some(path) = self.cab.files.get(sel - 1).filter(|f| !f.there).map(|f| f.token.clone()) {
                    self.act(Act::Undo { path });
                }
            }
            (Overlay::CabPeople(_), 'a') if v.manage => self.overlay = Overlay::CabAdd(0),
            (Overlay::CabPeople(_), 'x') if v.manage && sel > 0 => {
                if let Some((key, _)) = self.cab_people().get(sel - 1).cloned() {
                    match (&self.cab.lock, self.cab.view.as_ref().and_then(|v| v.lock.as_ref())) {
                        // a new key for all the others
                        (Lock::Open(l), Some(shown)) if shown.from == self.me && key != self.me => {
                            let rest: Vec<String> = Self::roster(l, &shown.roster).into_iter().filter(|k| *k != key).collect();
                            match l.next() {
                                Some(next) => drop(self.give_out(&next, &rest)),
                                None => self.say(pal::HOT, "This cabinet's key has changed too often. Make a new one.".into()),
                            }
                        }
                        _ => self.act(Act::Drop { key }),
                    }
                }
            }
            (Overlay::CabPeople(_), 'l') if v.member => {
                self.act(Act::Leave);
                self.overlay = Overlay::Cabinet(0);
            }
            (Overlay::CabPeople(_), 'd') if v.manage => {
                if sure {
                    self.act(Act::Destroy);
                    self.overlay = Overlay::None;
                } else {
                    self.cab.sure = true;
                }
            }
            _ => {}
        }
    }
}
