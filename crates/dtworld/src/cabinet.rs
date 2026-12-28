//! Filing cabinets: what is in one, who shares it, and keeping its folder
//! on this computer. The copying itself is done by `dtsync`.

use super::*;
use dtnet::shared;
use proto::cabinet::{Act, Entry, Old, View};

#[derive(Default)]
pub struct Cab {
    /// the piece of furniture we want to look into, and since when
    want: Option<(u32, Instant)>,
    piece: u32,
    view: Option<View>,
    files: Vec<Entry>,
    spare: Vec<(String, String)>,
    old: Vec<Old>,
    asked: Option<Instant>,
    /// we have gone off to type its name
    naming: bool,
    /// D was pressed once
    sure: bool,
    /// the last trouble we told about
    told: String,
}

impl Cab {
    /// Nothing from the last room or world holds here.
    pub fn moved_on(&mut self) {
        *self = Cab::default();
    }
}

fn first_name(n: &str) -> String {
    clean_text(n.split('#').next().unwrap_or(""), 16)
}

impl App {
    /// The filing cabinet at a tile (it stands two tiles tall).
    pub fn cabinet_at(&self, x: i32, y: i32) -> Option<(u32, i32, i32)> {
        let Screen::World(s) = &self.screen else { return None };
        s.furniture.iter().find(|f| f.kind == "cabinet" && f.x == x && (f.y == y || f.y - 1 == y)).map(|f| (f.id, f.x, f.y))
    }
    pub fn cabinet_near(&self) -> Option<u32> {
        let Screen::World(s) = &self.screen else { return None };
        let p = s.players.get(&s.you)?;
        [(0, -1), (1, 0), (-1, 0), (0, 1)].iter().find_map(|(dx, dy)| self.cabinet_at(p.x + dx, p.y + dy).filter(|c| (c.1, c.2) == (p.x + dx, p.y + dy))).map(|c| c.0)
    }
    /// Look into a cabinet, once we are close enough for the world to agree.
    pub fn open_cabinet(&mut self, piece: u32) {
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
                    if let Some(mut files) = v.files.take() {
                        for f in &mut files {
                            f.path = clean_text(&f.path, 200);
                        }
                        // removed ones last, newest first
                        files.sort_by_key(|f| if f.hash.is_some() { (0, 0, f.path.to_lowercase()) } else { (1, u64::MAX - f.time, String::new()) });
                        self.cab.files = files;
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
            S2C::CabinetOld { path, old, .. } => {
                if matches!(&self.overlay, Overlay::CabOld(p, _) if *p == path) {
                    self.cab.old = old;
                }
            }
            _ => {}
        }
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
                rows.push(row("Set up a new cabinet here...".into(), String::new(), Icon::None));
                rows.extend(self.cab.spare.iter().map(|s| row(format!("Put \"{}\" here", clean_text(&s.1, 40)), "with all its files".into(), Icon::Folder)));
            }
            return List { title: "Filing cabinet".into(), rows, sel, empty: "This cabinet is empty and nobody has set it up yet. Someone who builds here can.", foot: vec!["Enter: do it   Esc: close"] };
        };
        let title = format!("{}, set up by {}", v.name, first_name(&v.by));
        if !v.member {
            let mut rows = vec![];
            if v.open || v.manage {
                rows.push(row("Join, and keep its folder on this computer".into(), String::new(), Icon::Folder));
            }
            return List { title, rows, sel, empty: "Only the people who share this cabinet can look inside. Whoever set it up can add you.", foot: vec!["Enter: do it   Esc: close"] };
        }
        let kept = self.kept(&v.id);
        let top = match &kept {
            Some(_) => row(format!("On this computer: {}", shared::status(&v.id).map_or("starting...".into(), |s| s.text)), String::new(), Icon::Folder),
            None => row("Keep this folder on this computer".into(), "K".into(), Icon::Folder),
        };
        let rows = std::iter::once(top)
            .chain(self.cab.files.iter().map(|f| {
                let by = first_name(&f.by);
                match f.hash {
                    Some(_) => row(f.path.clone(), format!("{by}, {}  {}", dtnet::ago(f.time), human(f.size)), Icon::Thing(KIND_FILE)),
                    None => row(format!("({})", f.path), format!("removed by {by}, {}", dtnet::ago(f.time)), Icon::None),
                }
            }))
            .collect();
        let first = if sel > 0 && self.cab.files.get(sel - 1).is_some_and(|f| f.hash.is_none()) { "U: bring back all they removed then   H: only this one" } else { "Enter: open   H: earlier versions   P: who shares it   Esc: close" };
        List { title, rows, sel, empty: "", foot: vec![first, if kept.is_some() { "O: open the folder   K: stop keeping it on this computer" } else { "K: keep the folder on this computer, always up to date" }] }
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
        let mut rows = vec![Row { left: "Anyone who comes to this cabinet may join".into(), right: if v.open { "yes".into() } else { "no".into() }, icon: Icon::None }];
        rows.extend(self.cab_people().into_iter().map(|(k, n)| Row { right: if k == self.me { "you".into() } else { String::new() }, left: n, icon: Icon::None }));
        let foot = match (v.manage, self.cab.sure) {
            (true, true) => vec!["Press D again to destroy this cabinet and every version in it.", "Folders people keep stay on their computers. Any other key: don't."],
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
                    if sel == 0 {
                        self.overlay = Overlay::None;
                        // the world opens it for us once it has a name
                        self.cab.naming = true;
                        self.chat.input = "/cabinet ".into();
                        self.cab.want = None;
                        self.say(pal::TITLE, "Give the cabinet a name.".into());
                        return self.open_chat(true);
                    }
                    if let Some((id, _)) = self.cab.spare.get(sel - 1).cloned() {
                        self.send(C2S::CabinetPut { piece: self.cab.piece, id });
                    }
                    return;
                };
                if !v.member {
                    self.act(Act::Join);
                    return self.keep_cabinet();
                }
                if sel == 0 {
                    return if self.kept(&v.id).is_some() { self.cabinet_char('o', 0) } else { self.keep_cabinet() };
                }
                let Some(f) = self.cab.files.get(sel - 1).cloned() else { return };
                if f.hash.is_none() {
                    return self.cabinet_char('h', sel);
                }
                let here = self.kept(&v.id).map(|k| k.dir.join(&f.path)).filter(|p| proto::cabinet::path_ok(&f.path) && p.is_file());
                match here {
                    Some(p) => dtui::spawn(&format!("xdg-open '{}'", p.display().to_string().replace('\'', "'\\''"))),
                    None => self.say(pal::TITLE, "That file isn't on this computer yet. K keeps the folder here.".into()),
                }
            }
            Overlay::CabOld(path, sel) => {
                if let Some(hash) = self.cab.old.get(sel).map(|o| o.hash.clone()) {
                    self.act(Act::GetBack { path, hash });
                    self.overlay = Overlay::Cabinet(0);
                }
            }
            Overlay::CabPeople(0) => {
                if let Some(v) = self.cab.view.as_ref().filter(|v| v.manage) {
                    let yes = !v.open;
                    self.act(Act::Open { yes });
                }
            }
            Overlay::CabAdd(sel) => {
                if let Some((who, _)) = self.cab_new_people().get(sel).cloned() {
                    self.act(Act::Add { who });
                }
                self.overlay = Overlay::CabPeople(0);
            }
            _ => {}
        }
    }

    /// Start keeping the folder, and see that something looks after it.
    fn keep_cabinet(&mut self) {
        let (Some(v), Screen::World(s)) = (&self.cab.view, &self.screen) else { return };
        match shared::keep(&self.addr, &s.world_key, &s.name, &v.id, &v.name) {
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
                if let Some(path) = self.cab.files.get(sel - 1).map(|f| f.path.clone()) {
                    self.cab.old.clear();
                    self.overlay = Overlay::CabOld(path.clone(), 0);
                    self.send(C2S::CabinetOld { id: v.id, path });
                }
            }
            (Overlay::Cabinet(_), 'u') if sel > 0 => {
                if let Some(path) = self.cab.files.get(sel - 1).filter(|f| f.hash.is_none()).map(|f| f.path.clone()) {
                    self.act(Act::Undo { path });
                }
            }
            (Overlay::CabPeople(_), 'a') if v.manage => self.overlay = Overlay::CabAdd(0),
            (Overlay::CabPeople(_), 'x') if v.manage && sel > 0 => {
                if let Some((key, _)) = self.cab_people().get(sel - 1).cloned() {
                    self.act(Act::Drop { key });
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
