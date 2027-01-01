//! The pop-up lists: inventory, person menu, friends, explore.

use super::*;

#[derive(Clone, PartialEq)]
pub enum Overlay {
    None,
    Wardrobe(usize),
    Bag,
    /// choosing who gets the selected thing
    GiveTo(usize),
    /// a player's id, and the selected action
    Person(u32, usize),
    Friends(usize),
    Explore(usize),
    Jukebox(usize),
    /// the first thing a newcomer sees
    Welcome,
    /// the whole of the room we are in
    Map,
    /// the directory of homes, and the settings of our own
    Homes(usize),
    Plan(usize),
    /// a board, a home from outside, and who rings at ours
    Pin(usize),
    House(usize),
    Bell(usize),
    /// what one found on the land; a swap shelf, what of ours to put there,
    /// and a picture from its frame
    Finds(usize),
    Shelf(usize),
    ShelfPut(usize),
    Picture,
    /// what to do with one's body; a picture that was taken; a shop
    Emotes(usize),
    Photo(usize),
    Shop(usize),
    /// swapping things with someone; and who is best here
    Trade(usize),
    Top(usize),
    /// the stove, the museum, the auctions and starting one, whom a present is for, and a list to read
    Cook(usize),
    Museum(usize),
    Lots(usize),
    LotStart(usize),
    GiftTo(usize),
    Page(usize),
    /// a filing cabinet; the earlier versions of a file in it; who shares
    /// it; and choosing whom to add
    Cabinet(usize),
    CabOld(String, usize),
    CabPeople(usize),
    CabAdd(usize),
    /// the ranks of this world, or those of one person; and one of them
    Ranks(usize),
    Rank(String, usize),
    /// the furniture picker, which draws itself
    Furnish,
}

pub enum Icon {
    None,
    Thing(u8),
    Folder,
    /// a few colours
    Tint(Vec<u32>),
}

pub struct Row {
    pub left: String,
    pub right: String,
    pub icon: Icon,
}

pub struct List {
    pub title: String,
    pub rows: Vec<Row>,
    pub sel: usize,
    pub empty: &'static str,
    pub foot: Vec<&'static str>,
}

pub struct Boxed {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub full_h: i32,
    pub row_h: i32,
    pub rows: i32,
    pub top: usize,
}

#[derive(Clone, PartialEq)]
pub enum BagRow {
    Item(PathBuf, Item),
    Up,
    Dir(PathBuf),
    File(PathBuf, u64),
}

/// The inventory: a view of the user's own disk. At home it starts with the
/// items worlds have given you; below them are your folders and files.
#[derive(Default)]
pub struct Bag {
    pub dir: PathBuf,
    pub rows: Vec<BagRow>,
    pub sel: usize,
    pub note: String,
}

const PERSON: [&str; 5] = ["Private message", "Leave a letter", "Give or send something...", "Add as friend", "Show their full key in chat"];

fn file_name(p: &std::path::Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into())
}

impl App {
    // ---- inventory ----
    pub fn open_bag(&mut self) {
        if self.bag.dir.as_os_str().is_empty() {
            self.bag.dir = dtnet::home();
        }
        self.fill_bag();
        self.overlay = Overlay::Bag;
    }

    fn fill_bag(&mut self) {
        let home = dtnet::home();
        let mut rows: Vec<BagRow> = vec![];
        let items = dtnet::items_dir();
        let top = self.bag.dir == home || self.bag.dir == items;
        if top || self.bag.dir.parent() == Some(items.as_path()) {
            let from = if top { &items } else { &self.bag.dir };
            rows.extend(dtnet::items_in(from, &self.me).into_iter().map(|(p, i)| BagRow::Item(p, i)));
        }
        if self.bag.dir.parent().is_some() {
            rows.push(BagRow::Up);
        }
        // at home the folders of items are there too: Fish, Dug up and so on
        if self.bag.dir == home {
            rows.extend(dtnet::item_folders().into_iter().filter(|d| !dtnet::items_in(d, &self.me).is_empty()).map(BagRow::Dir));
        }
        self.bag.note.clear();
        match std::fs::read_dir(&self.bag.dir) {
            Ok(rd) => {
                let (mut dirs, mut files) = (vec![], vec![]);
                for p in rd.flatten().map(|e| e.path()).filter(|p| !file_name(p).starts_with('.')) {
                    match std::fs::metadata(&p) {
                        Ok(m) if m.is_dir() => dirs.push(p),
                        Ok(m) if m.is_file() && !rows.iter().any(|r| matches!(r, BagRow::Item(q, _) if *q == p)) => files.push((p, m.len())),
                        _ => {}
                    }
                }
                dirs.sort_by_key(|p| file_name(p).to_lowercase());
                files.sort_by_key(|(p, _)| file_name(p).to_lowercase());
                rows.extend(dirs.into_iter().map(BagRow::Dir));
                rows.extend(files.into_iter().map(|(p, n)| BagRow::File(p, n)));
            }
            Err(e) => self.bag.note = format!(" - can't open: {e}"),
        }
        self.bag.rows = rows;
        self.bag.sel = self.bag.sel.min(self.bag.rows.len().saturating_sub(1));
    }

    fn cd(&mut self, to: PathBuf) {
        let from = std::mem::replace(&mut self.bag.dir, to);
        self.bag.sel = 0;
        self.fill_bag();
        // coming back up, stay on the folder we were in
        if let Some(i) = self.bag.rows.iter().position(|r| *r == BagRow::Dir(from.clone())) {
            self.bag.sel = i;
        }
    }

    pub fn hold(&mut self, h: Holding) {
        let m = match &h {
            Holding::Nothing => C2S::Hold { item: None },
            Holding::Item(id) => C2S::Hold { item: dtnet::items(&self.me).into_iter().map(|(_, i)| i).find(|i| i.id == *id) },
            // only the name goes out; the file stays here
            Holding::File(p) => C2S::HoldFile { name: file_name(p) },
        };
        self.holding = h;
        self.send(m);
    }

    // ---- what each list shows ----
    pub fn list(&self) -> List {
        let row = |left: String, right: String, icon: Icon| Row { left, right, icon };
        match &self.overlay {
            Overlay::Bag => List {
                title: format!("Inventory: {}{}", self.bag.dir.display(), self.bag.note),
                rows: self
                    .bag
                    .rows
                    .iter()
                    .map(|r| match r {
                        BagRow::Item(_, i) => {
                            let held = if self.holding == Holding::Item(i.id.clone()) { " (holding)" } else { "" };
                            row(format!("{}{held}", i.name), format!("from {}", i.world_name), Icon::Thing(i.kind))
                        }
                        BagRow::Up => row("..".into(), "up".into(), Icon::Folder),
                        BagRow::Dir(p) => row(file_name(p), String::new(), Icon::Folder),
                        BagRow::File(p, n) => {
                            let held = if self.holding == Holding::File(p.clone()) { " (holding)" } else { "" };
                            row(format!("{}{held}", file_name(p)), human(*n), Icon::Thing(KIND_FILE))
                        }
                    })
                    .collect(),
                sel: self.bag.sel,
                empty: "Nothing here.",
                foot: vec!["Enter: hold up / open folder   Backspace: up   Esc: close", "G: give   W: wrap as a present   A: auction   D: drop a copy here   J: into the jukebox   O: open"],
            },
            Overlay::Ranks(sel) => self.ranks_list(*sel),
            Overlay::Rank(n, sel) => self.rank_list(n, *sel),
            Overlay::GiveTo(sel) => List {
                title: format!("Give {} to...", self.bag_name()),
                rows: self.others().into_iter().map(|(_, n)| row(n, String::new(), Icon::None)).collect(),
                sel: *sel,
                empty: "Nobody else is in this room.",
                foot: vec!["Enter: give   Esc: back"],
            },
            Overlay::Person(id, sel) => {
                let name = match &self.screen {
                    Screen::World(s) => s.players.get(id).map(|p| p.name.clone()),
                    Screen::Menu => None,
                };
                List {
                    title: name.unwrap_or_else(|| "They have left".into()),
                    rows: self.person_rows(*id).into_iter().map(|p| row(p.into(), String::new(), Icon::None)).collect(),
                    sel: *sel,
                    empty: "",
                    foot: vec!["Enter or click: do it   Esc: close"],
                }
            }
            Overlay::Friends(sel) => List {
                title: if self.peeking { "Friends (looking...)".into() } else { "Friends".into() },
                rows: self
                    .friends
                    .iter()
                    .map(|f| {
                        let at = self.whereabouts.iter().find(|(k, _)| *k == f.key).map(|(_, a)| self.bookmarks.iter().find(|b| b.0 == *a).map(|b| b.1.clone()).unwrap_or_else(|| a.clone()));
                        row(f.name.clone(), at.map(|w| format!("in {w}")).unwrap_or_default(), Icon::None)
                    })
                    .collect(),
                sel: *sel,
                empty: "No friends yet. Click someone in a world, then Add as friend.",
                foot: vec!["Enter: go to them   L: letter   X: remove   R: look again", "Drag files onto a name to give them", if self.share { "S: friends CAN see where you are (from your next visit)" } else { "S: friends can NOT see where you are" }],
            },
            Overlay::Jukebox(sel) => self.jukebox_list(*sel),
            Overlay::Homes(sel) => self.homes_list(*sel),
            Overlay::Pin(sel) => self.board_list(*sel),
            Overlay::House(sel) => self.porch_list(*sel),
            Overlay::Bell(sel) => self.bell_list(*sel),
            Overlay::Finds(sel) => self.finds_list(*sel),
            Overlay::Shelf(sel) => self.shelf_list(*sel),
            Overlay::ShelfPut(sel) => self.put_list(*sel),
            Overlay::Emotes(sel) => self.emote_list(*sel),
            Overlay::Photo(sel) => self.photo_list(*sel),
            Overlay::Shop(sel) => self.shop_list(*sel),
            Overlay::Trade(sel) => self.trade_list(*sel),
            Overlay::Top(sel) => self.top_list(*sel),
            Overlay::Cook(sel) => self.cook_list(*sel),
            Overlay::Museum(sel) => self.museum_list(*sel),
            Overlay::Lots(sel) => self.lots_list(*sel),
            Overlay::LotStart(sel) => self.start_list(*sel),
            Overlay::GiftTo(sel) => self.gift_list(*sel),
            Overlay::Page(sel) => self.page_list(*sel),
            Overlay::Cabinet(sel) => self.cabinet_list(*sel),
            Overlay::CabOld(path, sel) => self.cab_old_list(path, *sel),
            Overlay::CabPeople(sel) => self.cab_people_list(*sel),
            Overlay::CabAdd(sel) => self.cab_add_list(*sel),
            Overlay::Explore(sel) => List {
                title: if self.exploring { "Explore (following portals...)".into() } else { format!("Explore: {} worlds", self.found.len()) },
                rows: self.found.iter().map(|f| row(f.name.clone(), format!("{} here  via {}", f.here, f.via.chars().take(16).collect::<String>()), Icon::None)).collect(),
                sel: *sel,
                empty: "Worlds your bookmarks lead to will show up here.",
                foot: vec!["Enter: go there   R: look again   Esc: close"],
            },
            Overlay::None | Overlay::Wardrobe(_) | Overlay::Furnish | Overlay::Welcome | Overlay::Map | Overlay::Picture | Overlay::Plan(_) => List { title: String::new(), rows: vec![], sel: 0, empty: "", foot: vec![] },
        }
    }

    pub fn list_box(&self, l: &List) -> Boxed {
        let ch = self.ui.ch as i32;
        let row_h = ch + 10;
        let w = 540.min(self.w - 16);
        let chrome = ch + 14 + 14 + self.list_foot(l, w).len() as i32 * (ch + 2) + 6;
        let max = ((self.h - chrome - 20) / row_h).clamp(3, 12);
        let rows = (l.rows.len() as i32).clamp(3, max);
        let full_h = chrome + rows * row_h;
        let (x, y) = ((self.w - w) / 2, (self.h - full_h) / 2);
        Boxed { x, y: y + ch + 14, w, full_h, row_h, rows, top: (l.sel + 1).saturating_sub(rows as usize) }
    }

    /// The hints under a list, broken where they don't fit its width; a
    /// hint itself stays whole.
    pub fn list_foot(&self, l: &List, w: i32) -> Vec<String> {
        let cols = ((w - 24) / self.ui.cw as i32).max(10) as usize;
        let mut out: Vec<String> = vec![];
        for line in l.foot.iter().copied() {
            if !line.contains("   ") {
                out.extend(dtui::wrap(line, cols));
                continue;
            }
            let mut cur = String::new();
            for h in line.split("   ").filter(|h| !h.is_empty()) {
                if !cur.is_empty() && cur.chars().count() + 3 + h.chars().count() > cols {
                    out.push(std::mem::take(&mut cur));
                }
                if !cur.is_empty() {
                    cur.push_str("   ");
                }
                cur.push_str(h);
            }
            out.push(cur);
        }
        out
    }

    /// What can be done about a person; more for those who keep order.
    fn person_rows(&self, id: u32) -> Vec<&'static str> {
        let mut v = PERSON.to_vec();
        if let Screen::World(s) = &self.screen {
            // one that lives here has no key to write to
            if s.players.get(&id).is_some_and(|p| p.bot == 2) {
                return vec!["Talk to it", "Give or send something..."];
            }
            v.push(if s.players.get(&id).is_some_and(|p| self.voice.ignores(&p.key)) { "Stop ignoring them" } else { "Ignore them" });
            v.push("Report them...");
            if s.staff {
                v.extend(["Mute them for an hour", "Put them out"]);
            }
            if s.bans {
                v.push("Ban them...");
            }
            if s.ranks {
                v.push("Their rank...");
            }
            if s.ver >= 13 {
                v.push("Give coins...");
            }
            if s.ver >= 15 && s.players.get(&id).is_some_and(|p| p.badges > 0) {
                v.push("Their badges");
            }
            if s.ver >= 14 && s.players.get(&id).is_some_and(|p| p.bot == 0) {
                v.push(if self.fair.asked.contains(&id) { "Trade: say yes" } else { "Trade..." });
            }
        }
        v
    }

    pub fn others(&self) -> Vec<(u32, String)> {
        let Screen::World(s) = &self.screen else { return vec![] };
        let mut v: Vec<(u32, String)> = s.players.values().filter(|p| p.id != s.you && !p.away).map(|p| (p.id, p.name.clone())).collect();
        v.sort_by(|a, b| a.1.cmp(&b.1));
        v
    }

    fn bag_name(&self) -> String {
        match self.bag.rows.get(self.bag.sel) {
            Some(BagRow::Item(_, i)) => i.name.clone(),
            Some(BagRow::File(p, _)) => file_name(p),
            _ => String::new(),
        }
    }

    // ---- input ----
    fn set_sel(&mut self, i: usize) {
        match &mut self.overlay {
            Overlay::Bag => self.bag.sel = i,
            Overlay::GiveTo(s) | Overlay::Person(_, s) | Overlay::Friends(s) | Overlay::Explore(s) | Overlay::Jukebox(s) | Overlay::Homes(s) | Overlay::Pin(s) | Overlay::House(s) | Overlay::Bell(s) | Overlay::Finds(s) | Overlay::Shelf(s) | Overlay::ShelfPut(s) | Overlay::Emotes(s) | Overlay::Photo(s) | Overlay::Shop(s) | Overlay::Trade(s) | Overlay::Top(s) | Overlay::Cook(s) | Overlay::Museum(s) | Overlay::Lots(s) | Overlay::LotStart(s) | Overlay::GiftTo(s) | Overlay::Page(s) | Overlay::Cabinet(s) | Overlay::CabOld(_, s) | Overlay::CabPeople(s) | Overlay::CabAdd(s) | Overlay::Ranks(s) | Overlay::Rank(_, s) => *s = i,
            Overlay::None | Overlay::Wardrobe(_) | Overlay::Furnish | Overlay::Welcome | Overlay::Map | Overlay::Picture | Overlay::Plan(_) => {}
        }
    }

    /// Which row of the list is there?
    pub fn list_row_at(&self, x: i32, y: i32) -> Option<usize> {
        let l = self.list();
        let g = self.list_box(&l);
        let i = g.top + ((y - g.y).max(0) / g.row_h) as usize;
        (x >= g.x && x < g.x + g.w && y >= g.y && y < g.y + g.rows * g.row_h && i < l.rows.len()).then_some(i)
    }
    pub fn list_click(&mut self, x: i32, y: i32) {
        let l = self.list();
        let g = self.list_box(&l);
        let top_y = g.y - self.ui.ch as i32 - 14;
        if x < g.x || x >= g.x + g.w || y < top_y || y >= top_y + g.full_h {
            if matches!(self.overlay, Overlay::Ranks(_) | Overlay::Rank(..)) {
                return self.close_ranks();
            }
            if matches!(self.overlay, Overlay::Pin(_)) {
                return self.close_board();
            }
            if matches!(self.overlay, Overlay::Shelf(_) | Overlay::ShelfPut(_)) {
                return self.close_shelf();
            }
            self.overlay = Overlay::None;
            return;
        }
        let i = g.top + ((y - g.y).max(0) / g.row_h) as usize;
        if y >= g.y && y < g.y + g.rows * g.row_h && i < l.rows.len() {
            // first click selects, a click on the selection does it; short
            // menus of actions do it straight away
            if i == l.sel || matches!(self.overlay, Overlay::Person(..) | Overlay::Emotes(_) | Overlay::Photo(_) | Overlay::Bell(_) | Overlay::GiveTo(_) | Overlay::CabAdd(_)) {
                self.set_sel(i);
                self.choose();
            } else {
                self.set_sel(i);
            }
        }
    }

    pub fn list_key(&mut self, k: Key) {
        if let Overlay::Trade(sel) = self.overlay {
            if self.trade_key(sel, &k) {
                return;
            }
        }
        let l = self.list();
        let n = l.rows.len();
        match k {
            Key::Up => self.set_sel(l.sel.saturating_sub(1)),
            Key::Down => self.set_sel((l.sel + 1).min(n.saturating_sub(1))),
            Key::Enter if n > 0 => self.choose(),
            Key::Escape if self.overlay == Overlay::Picture || matches!(self.overlay, Overlay::Shelf(_)) => self.close_shelf(),
            Key::Escape if matches!(self.overlay, Overlay::ShelfPut(_)) && self.shelf_is_frame() => self.close_shelf(),
            Key::Escape if matches!(self.overlay, Overlay::Ranks(_)) => self.close_ranks(),
            Key::Escape if matches!(self.overlay, Overlay::Shop(_)) => self.left_shop(),
            Key::Escape => {
                self.overlay = match self.overlay {
                    Overlay::Rank(..) => Overlay::Ranks(0),
                    Overlay::ShelfPut(_) => Overlay::Shelf(0),
                    Overlay::GiveTo(_) | Overlay::LotStart(_) | Overlay::GiftTo(_) => Overlay::Bag,
                    Overlay::CabOld(..) | Overlay::CabPeople(_) => Overlay::Cabinet(0),
                    Overlay::CabAdd(_) => Overlay::CabPeople(0),
                    _ => Overlay::None,
                }
            }
            Key::Backspace if self.overlay == Overlay::Bag => {
                if let Some(p) = self.bag.dir.parent().map(|p| p.to_path_buf()) {
                    self.cd(p);
                }
            }
            Key::Char(c) => self.list_char(c.to_ascii_lowercase(), l.sel),
            _ => {}
        }
    }

    fn list_char(&mut self, c: char, sel: usize) {
        match (&self.overlay, c) {
            (Overlay::Bag, 'g') => {
                if matches!(self.bag.rows.get(sel), Some(BagRow::Item(..) | BagRow::File(..))) {
                    self.overlay = Overlay::GiveTo(0);
                }
            }
            (Overlay::Bag, c @ ('a' | 'w')) => self.bag_market(c),
            (Overlay::Lots(_), 'r') => self.shop_ask(proto::shop::Ask::Auctions),
            (Overlay::Bag, 'd') => {
                self.overlay = Overlay::None;
                match self.bag.rows.get(sel) {
                    Some(BagRow::File(p, _)) => {
                        let p = p.clone();
                        self.drop_file(&p);
                    }
                    _ => self.say(pal::HOT, "Only files can be dropped. Items can be given (G).".into()),
                }
            }
            (Overlay::Bag, 'o') => {
                if let Some(BagRow::File(p, _) | BagRow::Dir(p)) = self.bag.rows.get(sel) {
                    let quoted = p.display().to_string().replace('\'', "'\\''");
                    dtui::spawn(&if p.is_dir() { format!("dtfiles '{quoted}'") } else { format!("dtopen '{quoted}'") });
                }
            }
            (Overlay::Bag, 'j') => {
                self.overlay = Overlay::None;
                match self.bag.rows.get(sel) {
                    Some(BagRow::File(p, _)) => {
                        let p = p.clone();
                        self.add_song(&p);
                    }
                    _ => self.say(pal::HOT, "Choose a sound file for the jukebox.".into()),
                }
            }
            (Overlay::Bag, 'i') => self.overlay = Overlay::None,
            (Overlay::Ranks(_), c) => self.ranks_char(c, sel),
            (Overlay::Jukebox(_), c) => self.jukebox_char(c, sel),
            (Overlay::Shelf(_) | Overlay::Picture, c) => self.shelf_char(c, sel),
            (Overlay::Finds(_), 'c') => self.overlay = Overlay::None,
            (Overlay::Finds(_), 's' | 'a') => self.finds_sell(sel, c == 'a'),
            (Overlay::Emotes(_), '1'..='8') => self.emote_choose(c as usize - '1' as usize),
            (Overlay::Emotes(_), 'q') => self.overlay = Overlay::None,
            (Overlay::Cabinet(_) | Overlay::CabOld(..) | Overlay::CabPeople(_) | Overlay::CabAdd(_), c) => self.cabinet_char(c, sel),
            (Overlay::Friends(_), 's') => {
                self.share = !self.share;
                dtui::set_setting("share", if self.share { "on" } else { "off" });
            }
            (Overlay::Friends(_), 'x') if sel < self.friends.len() => {
                let gone = self.friends[sel].key.clone();
                self.friends = dtnet::change_friends(|v| v.retain(|f| f.key != gone));
                dtnet::store::friends_changed();
                self.set_sel(sel.saturating_sub(1));
            }
            (Overlay::Friends(_), 'l') if sel < self.friends.len() => {
                let key = self.friends[sel].key.clone();
                self.overlay = Overlay::None;
                dtui::spawn(&format!("dtmail --to {key}"));
            }
            (Overlay::Friends(_), 'r') => self.peek(),
            (Overlay::Explore(_), 'r') => self.explore(),
            _ => {}
        }
    }

    /// Do the selected thing.
    fn choose(&mut self) {
        match self.overlay.clone() {
            Overlay::Bag => match self.bag.rows.get(self.bag.sel).cloned() {
                Some(BagRow::Up) => {
                    if let Some(p) = self.bag.dir.parent().map(|p| p.to_path_buf()) {
                        self.cd(p);
                    }
                }
                Some(BagRow::Dir(p)) => self.cd(p),
                Some(r) => {
                    let h = match r {
                        BagRow::Item(_, i) => Holding::Item(i.id),
                        BagRow::File(p, _) => Holding::File(p),
                        _ => Holding::Nothing,
                    };
                    let h = if h == self.holding { Holding::Nothing } else { h };
                    self.hold(h);
                    self.overlay = Overlay::None;
                }
                None => {}
            },
            Overlay::GiveTo(sel) => {
                let Some((id, _)) = self.others().get(sel).cloned() else { return };
                self.overlay = Overlay::None;
                match self.bag.rows.get(self.bag.sel).cloned() {
                    Some(BagRow::Item(_, item)) => self.send(C2S::Give { to: id, item }),
                    Some(BagRow::File(p, _)) => self.give_to(id, vec![p]),
                    _ => {}
                }
            }
            Overlay::Person(id, sel) => {
                self.overlay = Overlay::None;
                let Screen::World(s) = &self.screen else { return };
                let what = self.person_rows(id).get(sel).copied().unwrap_or("");
                let Some((key, name, bot)) = s.players.get(&id).map(|p| (p.key.clone(), p.name.clone(), p.bot)) else { return };
                if bot == 2 {
                    return if sel == 0 { self.open_chat(None) } else { self.open_bag() };
                }
                // what the world is told, it finds by the first part
                let name = name.trim_end_matches(" (bot)").to_string();
                match sel {
                    _ if what == "Their rank..." => self.open_ranks(Some((key, name))),
                    _ if what.starts_with("Trade") => self.trade_with(id),
                    _ if what == "Their badges" => self.shop_ask(proto::shop::Ask::Badges { of: id }),
                    // an owner hands out new ones; what is their own goes by /pay
                    _ if what == "Give coins..." => {
                        let line = if s.owner { "/coins give" } else { "/pay" };
                        self.open_chat(Some(format!("{line} {name} ")));
                    }
                    5 => self.ignore(&key, &name),
                    // these want a reason, and a moment's thought
                    _ if sel == 6 || what == "Ban them..." => {
                        self.open_chat(Some(format!("/{} {name} ", if sel == 6 { "report" } else { "ban" })));
                    }
                    7 => self.send(C2S::Chat { text: format!("/mute {name} 60") }),
                    8 => self.send(C2S::Chat { text: format!("/kick {name}") }),
                    0 | 1 => {
                        self.open_chat(Some(format!("/{} {name} ", if sel == 0 { "msg" } else { "mail" })));
                    }
                    2 => self.open_bag(),
                    3 => self.befriend(key, name),
                    _ => self.say(pal::TITLE, format!("{name} is {key}")),
                }
            }
            Overlay::Friends(sel) => {
                let Some(f) = self.friends.get(sel) else { return };
                match self.whereabouts.iter().find(|(k, _)| *k == f.key).map(|(_, a)| a.clone()) {
                    Some(a) => self.go(&a, None),
                    None => {
                        self.overlay = Overlay::None;
                        let n = f.name.clone();
                        self.say(pal::TITLE, format!("{n} isn't showing up in any of your worlds. L in the friends list writes them a letter."));
                    }
                }
            }
            Overlay::Ranks(sel) => self.ranks_choose(sel),
            Overlay::Rank(n, sel) => self.rank_choose(n, sel),
            Overlay::Jukebox(sel) => self.jukebox_choose(sel),
            Overlay::Homes(sel) => self.homes_choose(sel),
            Overlay::Pin(sel) => self.board_choose(sel),
            Overlay::House(sel) => self.porch_choose(sel),
            Overlay::Bell(sel) => self.bell_choose(sel),
            Overlay::Finds(sel) => self.finds_choose(sel),
            Overlay::Shelf(sel) => self.shelf_choose(sel),
            Overlay::ShelfPut(sel) => self.put_choose(sel),
            Overlay::Emotes(sel) => self.emote_choose(sel),
            Overlay::Photo(sel) => self.photo_choose(sel),
            Overlay::Shop(sel) => self.shop_choose(sel),
            Overlay::Trade(sel) => { self.trade_key(sel, &Key::Enter); }
            Overlay::Top(_) => self.overlay = Overlay::None,
            Overlay::Cook(s) | Overlay::Museum(s) | Overlay::Lots(s) | Overlay::LotStart(s) | Overlay::GiftTo(s) | Overlay::Page(s) => self.market_choose(s),
            Overlay::Cabinet(_) | Overlay::CabOld(..) | Overlay::CabPeople(_) | Overlay::CabAdd(_) => self.cabinet_choose(),
            Overlay::Explore(sel) => {
                if let Some(f) = self.found.get(sel).cloned() {
                    self.go(&f.addr, Some(&f.key));
                }
            }
            Overlay::None | Overlay::Wardrobe(_) | Overlay::Furnish | Overlay::Welcome | Overlay::Map | Overlay::Picture | Overlay::Plan(_) => {}
        }
    }
}
