//! The directory of a world's homes, the settings of our own, the houses
//! on the map, and land that has no end.

use super::draw::hash;
use super::lists::{Icon, List, Row};
use super::*;
use proto::homes::{slug, STARTS, Card, House, Plan, Who, ABOUT_MAX, HOUSE_DOOR, HOUSE_H, HOUSE_W, NAME_MAX, ROOFS, WALLS};
use proto::land::{CHUNK, FAR_H, FAR_STEPS, FAR_W, REACH};

const SORTS: [&str; 4] = ["who is in", "name", "newest", "lately used"];

/// The land as seen from above.
pub struct Far {
    pub step: i32,
    pub x: i32,
    pub y: i32,
    pub tiles: Vec<u8>,
}

#[derive(Default)]
pub struct Homes {
    all: Vec<Card>,
    can_make: bool,
    /// or another
    more: bool,
    search: String,
    sort: usize,
    /// the home whose rooms are shown under it
    open: Option<String>,
    /// just arrived: show the list if there is anything in it
    greet: bool,
    plan: Plan,
    new: bool,
    guests: Vec<String>,
    rooms: Vec<String>,
    /// we want to point out the place for the house
    choose: bool,
    /// a home that only waits for its place to be clicked
    pub placing: Option<Plan>,
    pub far: Option<Far>,
    pub zoom: usize,
}

impl Homes {
    /// The names of ours.
    pub fn mine(&self) -> Vec<String> {
        self.all.iter().filter(|c| c.mine).map(|c| c.name.clone()).collect()
    }
}

impl Session {
    /// Can we go onto such a tile? Water takes a boat.
    pub fn goes(&self, t: u8) -> bool {
        walkable(t) || (t == T_WATER && self.boat)
    }
    /// The tile at a place, or None where there is nothing, or nothing yet.
    pub fn tile(&self, x: i32, y: i32) -> Option<u8> {
        if let Some(l) = &self.land {
            if let Some(c) = l.get(&(x.div_euclid(CHUNK), y.div_euclid(CHUNK))) {
                return c.get((y.rem_euclid(CHUNK) * CHUNK + x.rem_euclid(CHUNK)) as usize).copied();
            }
        }
        (x >= 0 && y >= 0 && x < self.w && y < self.h).then(|| self.tiles[(y * self.w + x) as usize])
    }
    pub fn set_tile(&mut self, x: i32, y: i32, t: u8) {
        if let Some(c) = self.land.as_mut().and_then(|l| l.get_mut(&(x.div_euclid(CHUNK), y.div_euclid(CHUNK)))) {
            c[(y.rem_euclid(CHUNK) * CHUNK + x.rem_euclid(CHUNK)) as usize] = t;
        }
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.tiles[(y * self.w + x) as usize] = t;
        }
    }
    fn me(&self) -> (i32, i32) {
        self.players.get(&self.you).map_or((0, 0), |p| (p.x, p.y))
    }
}

fn who_words(w: Who) -> &'static str {
    match w {
        Who::Public => "everyone",
        Who::Friends => "friends only",
        Who::Hidden => "not in the list, by address",
    }
}

impl App {
    /// True if it was a message for us.
    pub fn homes_msg(&mut self, m: S2C) {
        let Screen::World(s) = &mut self.screen else { return };
        match m {
            S2C::Land => s.land = Some(HashMap::new()),
            S2C::Chunk { cx, cy, tiles } => {
                let at = s.me();
                let Some(l) = &mut s.land else { return };
                if let Some(t) = unhex(&tiles).filter(|t| t.len() == (CHUNK * CHUNK) as usize) {
                    // only what is near is kept, however far we walk
                    let (mx, my) = (at.0.div_euclid(CHUNK), at.1.div_euclid(CHUNK));
                    l.retain(|(x, y), _| (x - mx).abs() <= REACH + 1 && (y - my).abs() <= REACH + 1);
                    if l.len() < 200 {
                        l.insert((cx, cy), t);
                    }
                }
            }
            S2C::Houses { houses } => s.houses = houses.into_iter().filter(|h| h.ok()).take(2000).collect(),
            S2C::HouseLit { room, lit } => {
                for h in s.houses.iter_mut().filter(|h| h.room == room) {
                    h.lit = lit;
                }
            }
            S2C::Far { step, x, y, tiles } => {
                if let Some(tiles) = unhex(&tiles).filter(|t| t.len() == (FAR_W * FAR_H) as usize && step > 0) {
                    self.homes.far = Some(Far { step, x, y, tiles });
                }
            }
            S2C::Homes { homes, can_make, more } => {
                (self.homes.all, self.homes.can_make, self.homes.more) = (homes.into_iter().take(5000).collect(), can_make, more);
                for c in &mut self.homes.all {
                    (c.name, c.about) = (clean_text(&c.name, 24), clean_text(&c.about, ABOUT_MAX));
                    c.by = if c.by.is_empty() { String::new() } else { dtnet::true_name(&c.by, &c.key) };
                    c.rooms.iter_mut().for_each(|r| *r = clean_text(r, 44));
                }
                if std::mem::take(&mut self.homes.greet) {
                    // on arriving, only where people live, and not over the tour
                    if self.homes.all.iter().any(|h| !h.by.is_empty()) && !self.tour.on && self.overlay == Overlay::None && dtui::setting("directory").as_deref() != Some("off") {
                        self.overlay = Overlay::Homes(0);
                    }
                }
            }
            S2C::HomePlan { plan, new, guests, rooms } => {
                let clean = |v: Vec<String>| v.iter().take(600).map(|t| clean_text(t, 60)).collect::<Vec<_>>();
                (self.homes.plan, self.homes.new, self.homes.guests, self.homes.rooms) = (Plan { name: clean_text(&plan.name, NAME_MAX), about: clean_text(&plan.about, ABOUT_MAX), ..plan }, new, clean(guests), clean(rooms));
                self.homes.choose = false;
                self.overlay = Overlay::Plan(0);
                // asked for in the chat, but typed into here
                self.activate(self.win);
            }
            _ => {}
        }
    }
    /// We are somewhere else now. Without a place of our own to go to, the
    /// list of homes may come up.
    pub fn homes_arrived(&mut self, place: Option<&str>) {
        let zoom = self.homes.zoom;
        self.homes = Homes { zoom, greet: place.is_none(), ..Homes::default() };
        match place {
            Some(p) => self.send(C2S::Visit { place: p.into() }),
            None => self.send(C2S::Homes),
        }
    }

    // ---- the directory ----

    pub fn open_homes(&mut self) {
        self.homes.greet = false;
        self.homes.search.clear();
        self.send(C2S::Homes);
        self.overlay = Overlay::Homes(0);
    }
    /// What the list shows now: what to go to, and how it is written.
    fn directory(&self) -> Vec<(String, Row)> {
        let mut v = vec![];
        let q = self.homes.search.to_lowercase();
        if q.is_empty() {
            v.push((String::new(), Row { left: "The start".into(), right: "Home key".into(), icon: Icon::None }));
        }
        let mut homes: Vec<&Card> = self.homes.all.iter().filter(|h| q.split_whitespace().all(|w| [&h.name, &h.by, &h.about].iter().any(|t| t.to_lowercase().contains(w)) || h.rooms.iter().any(|r| r.to_lowercase().contains(w)))).collect();
        homes.sort_by(|a, b| {
            b.mine.cmp(&a.mine).then(match self.homes.sort {
                0 => b.here.cmp(&a.here),
                2 => b.made.cmp(&a.made),
                3 => b.seen.cmp(&a.seen),
                _ => std::cmp::Ordering::Equal,
            }).then(a.name.cmp(&b.name))
        });
        for h in homes {
            let here = match h.here { 0 => String::new(), n => format!("{n} in") };
            let how = match h.who { Who::Public => "", Who::Friends => "friends", Who::Hidden => "not listed" };
            let by = if h.mine { "yours".into() } else { h.by.split('#').next().unwrap_or("").to_string() };
            let right = [here.as_str(), how, if h.page { "page" } else { "" }, &by].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("  ");
            let more = if h.rooms.is_empty() { "" } else if self.homes.open.as_ref() == Some(&h.name) { " -" } else { " +" };
            let about = if h.about.is_empty() { String::new() } else { format!("  {}", h.about) };
            v.push((h.name.clone(), Row { left: format!("{}{more}{about}", h.name), right, icon: Icon::Folder }));
            if self.homes.open.as_ref() == Some(&h.name) {
                // who made a room stands behind its name
                v.extend(h.rooms.iter().map(|r| (format!("{}/{}", h.name, r.rsplit_once(" (").map_or(r.as_str(), |x| x.0)), Row { left: format!("     {r}"), right: String::new(), icon: Icon::None })));
            }
        }
        v
    }
    pub fn homes_list(&self, sel: usize) -> List {
        let name = match &self.screen { Screen::World(s) => s.name.clone(), Screen::Menu => String::new() };
        let title = if self.homes.search.is_empty() { format!("Homes in {name}, by {}", SORTS[self.homes.sort]) } else { format!("Homes with \"{}\"", self.homes.search) };
        let auto = if dtui::setting("directory").as_deref() == Some("off") { "F5: show on arrival" } else { "F5: don't show on arrival" };
        List { title, rows: self.directory().into_iter().map(|r| r.1).collect(), sel, empty: "Nothing here is called that.", foot: vec!["Type to search   Enter: go there   Left, Right: its rooms   Tab: sort   Esc: close", "F3: about it, its bell and guestbook   F4: its page", auto, if self.homes.all.iter().any(|h| h.mine) { if self.homes.more { "F2: change your home   F6: make another" } else { "F2: change your home" } } else if self.homes.can_make { "F2: make a home here" } else { "Builders can make a home here." }] }
    }
    /// True if the key was for the list of homes.
    pub fn homes_key(&mut self, k: Key, sel: usize) -> bool {
        match k {
            Key::Char(c) if self.homes.search.chars().count() < 30 => {
                self.homes.search.push(c);
                self.overlay = Overlay::Homes(0);
            }
            Key::Backspace => {
                self.homes.search.pop();
                self.overlay = Overlay::Homes(0);
            }
            Key::Tab => self.homes.sort = (self.homes.sort + 1) % SORTS.len(),
            Key::Left | Key::Right => {
                let at = self.directory().get(sel).map(|r| r.0.split('/').next().unwrap_or("").to_string()).unwrap_or_default();
                self.homes.open = (k == Key::Right).then_some(at.clone());
                // keep the same home in hand when the lines move
                let i = self.directory().iter().position(|r| r.0 == at).unwrap_or(0);
                self.overlay = Overlay::Homes(i);
            }
            Key::F(2) => {
                // the one in hand, if it is ours
                let at = self.directory().get(sel).map(|r| r.0.split('/').next().unwrap_or("").to_string()).filter(|n| self.homes.all.iter().filter(|h| h.mine).count() > 1 && self.homes.all.iter().any(|h| h.mine && h.name == *n));
                self.overlay = Overlay::None;
                self.send(C2S::Chat { text: at.map_or("/home".into(), |n| format!("/home {n}")) });
            }
            Key::F(6) if self.homes.more && self.homes.all.iter().any(|h| h.mine) => {
                self.overlay = Overlay::None;
                self.send(C2S::Chat { text: "/home new".into() });
            }
            Key::F(3) => {
                if let Some(h) = self.directory().get(sel).map(|r| r.0.split('/').next().unwrap_or("").to_string()).filter(|h| self.homes.all.iter().any(|c| c.name == *h && !c.by.is_empty())) {
                    self.look_at_home(&h);
                }
            }
            Key::F(4) => {
                if let Some(h) = self.directory().get(sel).map(|r| r.0.split('/').next().unwrap_or("").to_string()).filter(|h| !h.is_empty()) {
                    self.look_at_page(&h);
                }
            }
            Key::F(5) => {
                let off = dtui::setting("directory").as_deref() == Some("off");
                dtui::set_setting("directory", if off { "on" } else { "off" });
            }
            Key::Home => self.go_start(),
            _ => return false,
        }
        true
    }
    pub fn homes_choose(&mut self, sel: usize) {
        let Some((place, _)) = self.directory().into_iter().nth(sel) else { return };
        self.overlay = Overlay::None;
        self.send(C2S::Visit { place });
    }
    pub fn go_start(&mut self) {
        self.overlay = Overlay::None;
        self.send(C2S::Visit { place: String::new() });
    }
    /// Where we are, as it goes behind a world's address.
    pub fn here_place(&self) -> Option<String> {
        let Screen::World(s) = &self.screen else { return None };
        if s.room == "main" {
            return None;
        }
        Some(s.room.split('/').map(slug).collect::<Vec<_>>().join("/"))
    }

    // ---- our own home ----

    /// The lines of the settings: what they are, and what they say now.
    fn plan_rows(&self) -> Vec<(&'static str, String)> {
        let h = &self.homes;
        let p = &h.plan;
        let map = matches!(&self.screen, Screen::World(s) if s.land.is_some()) || p.house || !h.new;
        let mut v = vec![("Name", p.name.clone()), ("About it", p.about.clone()), ("Who can come", who_words(p.who).into()), ("House on the map", if p.house { "yes" } else { "no" }.into())];
        if h.new {
            v.insert(3, ("Starts as", STARTS[p.like as usize % STARTS.len()].into()));
        }
        if p.house && map {
            v.push(("Walls", WALLS[p.walls as usize % WALLS.len()].0.into()));
            v.push(("Roof", ROOFS[p.roof as usize % ROOFS.len()].0.into()));
            v.push(("Where", if h.choose { "I'll point it out" } else if h.new { "in the village" } else { "where it is" }.into()));
        }
        v.push((if h.choose && p.house { "Next: point out the place" } else if h.new { "Make it" } else { "Save" }, String::new()));
        v
    }
    pub fn plan_key(&mut self, row: usize, k: Key) {
        let rows = self.plan_rows();
        let row = row.min(rows.len() - 1);
        let what = rows[row].0;
        let typing = match what { "Name" if self.homes.new => Some((&mut self.homes.plan.name, NAME_MAX)), "About it" => Some((&mut self.homes.plan.about, ABOUT_MAX)), _ => None };
        match k {
            Key::Escape => self.overlay = Overlay::None,
            Key::Up => self.overlay = Overlay::Plan(row.saturating_sub(1)),
            Key::Down | Key::Tab => self.overlay = Overlay::Plan((row + 1).min(rows.len() - 1)),
            Key::Enter if row + 1 == rows.len() => self.plan_done(),
            Key::Enter => self.overlay = Overlay::Plan(row + 1),
            Key::Char(c) if typing.is_some() => {
                let (t, max) = typing.unwrap();
                let name = max == NAME_MAX;
                let c = if name { match c { ' ' | '_' => '-', c => c.to_ascii_lowercase() } } else { c };
                if t.chars().count() < max && (!name || c.is_alphanumeric() || c == '-') {
                    t.push(c);
                }
            }
            Key::Backspace if typing.is_some() => {
                typing.unwrap().0.pop();
            }
            Key::Left | Key::Right | Key::Char(' ') => {
                let d = if k == Key::Left { -1 } else { 1 };
                let step = |v: u8, n: usize| (v as i32 + d).rem_euclid(n as i32) as u8;
                let p = &mut self.homes.plan;
                match what {
                    "Who can come" => p.who = [Who::Public, Who::Friends, Who::Hidden][step(p.who as u8, 3) as usize],
                    "House on the map" => p.house = !p.house,
                    "Starts as" => p.like = step(p.like, STARTS.len()),
                    "Walls" => p.walls = step(p.walls, WALLS.len()),
                    "Roof" => p.roof = step(p.roof, ROOFS.len()),
                    "Where" => self.homes.choose = !self.homes.choose,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    fn plan_done(&mut self) {
        let plan = self.homes.plan.clone();
        self.overlay = Overlay::None;
        if plan.house && self.homes.choose {
            self.homes.placing = Some(plan);
            let out = matches!(&self.screen, Screen::World(s) if s.land.is_some());
            return self.say(pal::TITLE, if out { "Click where your house should stand. Green fits. Esc leaves it." } else { "Go outside, and click where your house should stand. Esc leaves it." }.into());
        }
        self.send(C2S::HomeSet { plan, at: None });
    }
    fn plan_box(&self) -> (i32, i32, i32, i32) {
        let rh = self.ui.ch as i32 + 10;
        let w = 600.min(self.w - 16);
        let extra = if self.homes.new { 0 } else { 3 };
        let h = (self.plan_rows().len() as i32 + extra) * rh + 3 * self.ui.ch as i32 + 50;
        ((self.w - w) / 2, (self.h - h) / 2, w, h)
    }
    pub fn draw_plan(&self, sel: usize) {
        let (x, _, w, h) = self.plan_box();
        let title = if self.homes.new { "A home here".to_string() } else { format!("Your home: {}", self.homes.plan.name) };
        let (_, y) = self.dialog(w, h, &title);
        let (ui, b, ch, cw) = (&self.ui, self.buf, self.ui.ch as i32, self.ui.cw as i32);
        let rh = ch + 10;
        let rows = self.plan_rows();
        let sel = sel.min(rows.len() - 1);
        let vx = x + 14 + 19 * cw;
        let pic = rows.iter().position(|r| r.0 == "House on the map").unwrap_or(3);
        for (i, (name, val)) in rows.iter().enumerate() {
            let ry = y + 2 + i as i32 * rh;
            if i + 1 == rows.len() {
                ui.button(b, x + 12, ry + 2, 27 * cw, rh - 2, name, i == sel);
                continue;
            }
            // the picture of the house stands beside the last lines
            let rw = if i >= pic { w - 24 - 190 } else { w - 24 };
            let (fg, bg) = if i == sel { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::FACE) };
            ui.fill(b, bg, x + 12, ry, rw, rh - 2);
            ui.text(b, x + 18, ry + 4, fg, bg, name);
            let typed = matches!(*name, "Name" if self.homes.new) || *name == "About it";
            let room = ((x + 12 + rw - vx - 6) / cw).max(8) as usize;
            let text = if typed && i == sel { format!("{val}_") } else if typed || *name == "Name" { val.clone() } else { format!("< {val} >") };
            let n = text.chars().count();
            ui.text(b, vx, ry + 4, if text.is_empty() { pal::SHADE } else { fg }, bg, &if text.is_empty() { "a line for the list, if you like".chars().take(room).collect::<String>() } else { text.chars().skip(n.saturating_sub(room)).collect() });
        }
        if self.homes.plan.house {
            let p = &self.homes.plan;
            let (hx, hy) = (x + w - 190, y + pic as i32 * rh);
            ui.bevel(b, hx, hy, 176, 5 * rh, false, 0x3c9a44);
            // at three quarters of its size it wouldn't be crisp, so only
            // its front is shown
            let _ = ui.conn.set_clip_rectangles(ClipOrdering::UNSORTED, ui.gc, 0, 0, &[Rectangle { x: hx as i16 + 2, y: hy as i16 + 2, width: 172, height: (5 * rh - 4) as u16 }]);
            self.house_at(&House { room: String::new(), x: 0, y: 0, w: HOUSE_W, h: HOUSE_H, door: HOUSE_DOOR, walls: p.walls, roof: p.roof, lit: true }, hx + 88 - HOUSE_W * TS / 2, hy + 5 * rh - HOUSE_H * TS - 6);
            let _ = ui.conn.change_gc(ui.gc, &ChangeGCAux::new().clip_mask(x11rb::NONE));
        }
        let mut ly = y + 8 + rows.len() as i32 * rh;
        let cols = ((w - 28) / cw) as usize;
        if !self.homes.new {
            let list = |v: &[String]| if v.is_empty() { "none".to_string() } else { v.join(", ") };
            for t in [format!("Friends: {}  (/guest NAME, /roommate NAME)", list(&self.homes.guests)), format!("Rooms: {}  (/room NAME, /stairs up)", list(&self.homes.rooms))] {
                for l in dtui::wrap(&t, cols).iter().take(2) {
                    ui.text(b, x + 14, ly, pal::BLACK, pal::FACE, l);
                    ly += ch + 3;
                }
            }
        }
        ui.text(b, x + 14, ly + 2, pal::SHADE, pal::FACE, &dtui::hints(&["Up/Down: choose", "Left/Right: change", "Esc: close"], cols));
    }
    pub fn click_plan(&mut self, x: i32, y: i32) {
        let (bx, by, w, h) = self.plan_box();
        if x < bx || x >= bx + w || y < by || y >= by + h {
            self.overlay = Overlay::None;
            return;
        }
        let ch = self.ui.ch as i32;
        let n = self.plan_rows().len();
        let i = (y - by - ch - 16).div_euclid(ch + 10);
        if (0..n as i32).contains(&i) {
            self.overlay = Overlay::Plan(i as usize);
            if i as usize + 1 == n {
                self.plan_done();
            } else if x > bx + 14 + 19 * self.ui.cw as i32 {
                self.plan_key(i as usize, Key::Right);
            }
        }
    }

    // ---- pointing out where it goes ----

    fn place_aim(&self, s: &Session) -> (i32, i32) {
        let (cx, cy) = self.camera(s);
        let (mx, my) = self.furnish.mouse;
        ((mx + cx).div_euclid(TS) - HOUSE_DOOR, (my + cy).div_euclid(TS) - HOUSE_H + 1)
    }
    /// The world has the last word; this is so that the outline is right.
    fn place_fits(&self, s: &Session, x: i32, y: i32) -> bool {
        let mine = self.homes.placing.as_ref().map_or("", |p| p.name.as_str());
        let own = s.houses.iter().find(|h| h.room == mine);
        (y - 1..y + HOUSE_H + 2).all(|ty| (x - 1..x + HOUSE_W + 1).all(|tx| {
            let under = (x..x + HOUSE_W).contains(&tx) && (y..y + HOUSE_H).contains(&ty);
            let first = tx >= 0 && ty >= 0 && tx < s.w && ty < s.h;
            own.is_some_and(|h| h.covers(tx, ty)) || match s.tile(tx, ty) {
                _ if first && !s.can_build => false,
                Some(T_GRASS | T_FLOWERS | T_SAND | T_TREE) => !s.blocked.contains(&(tx, ty)) && !s.items.iter().any(|i| (i.x, i.y) == (tx, ty)) && !s.portals.iter().any(|i| (i.x, i.y) == (tx, ty)),
                Some(T_WALL) | None => false,
                Some(_) => !under,
            }
        }))
    }
    pub fn draw_placing(&self, s: &Session, cx: i32, cy: i32) {
        let Some(p) = self.homes.placing.as_ref().filter(|_| s.land.is_some()) else { return };
        let (x, y) = self.place_aim(s);
        let h = House { room: p.name.clone(), x, y, w: HOUSE_W, h: HOUSE_H, door: HOUSE_DOOR, walls: p.walls, roof: p.roof, lit: false };
        let (px, py) = (x * TS - cx, y * TS - cy);
        self.house_at(&h, px, py);
        let col = if self.place_fits(s, x, y) { 0x30e060 } else { 0xf03030 };
        let (w, d) = (HOUSE_W * TS, HOUSE_H * TS);
        for (a, b, ww, hh) in [(-3, -3, w + 6, 3), (-3, d, w + 6, 3), (-3, -3, 3, d + 6), (w, -3, 3, d + 6)] {
            self.ui.fill(self.buf, col, px + a, py + b, ww, hh);
        }
    }
    /// A click while pointing out a place. False if it was for something else.
    pub fn place_click(&mut self, x: i32, y: i32) -> bool {
        let Screen::World(s) = &self.screen else { return false };
        if self.homes.placing.is_none() || s.land.is_none() || y >= self.map_h() {
            return false;
        }
        self.furnish.mouse = (x, y);
        let Screen::World(s) = &self.screen else { return false };
        let at = self.place_aim(s);
        if !self.place_fits(s, at.0, at.1) {
            self.say(pal::HOT, "It doesn't fit there: a house needs open ground with a bit of space round it.".into());
            return true;
        }
        let plan = self.homes.placing.take().unwrap();
        self.send(C2S::HomeSet { plan, at: Some(at) });
        true
    }

    // ---- houses ----

    pub fn draw_houses(&self, s: &Session, cx: i32, cy: i32) {
        for h in &s.houses {
            let (x, y) = (h.x * TS - cx, h.y * TS - cy);
            if self.in_view(x, y, h.w * TS, h.h * TS) {
                self.house_at(h, x, y);
            }
        }
    }
    /// Is any of this within the window, or nearly? What is far off must not
    /// be drawn: the screen counts only so far, and it would come round
    /// again on the other side.
    pub fn in_view(&self, x: i32, y: i32, w: i32, h: i32) -> bool {
        x > -w - 160 && y > -h - 96 && x < self.w + 160 && y < self.h + 96
    }

    fn house_at(&self, h: &House, x: i32, y: i32) {
        let (ui, b) = (&self.ui, self.buf);
        let (w, d) = (h.w * TS, h.h * TS);
        let (_, wall, wall2) = WALLS[h.walls as usize % WALLS.len()];
        let (_, roof, roof2) = ROOFS[h.roof as usize % ROOFS.len()];
        // walls: the lower two tiles
        let wy = y + d - 2 * TS + 4;
        let wh = 2 * TS - 4;
        ui.fill(b, 0x1c1a18, x + 5, wy, w - 10, wh);
        ui.fill(b, wall, x + 7, wy, w - 14, wh - 2);
        if h.walls == 0 {
            for r in 0..wh / 8 {
                ui.fill(b, wall2, x + 7, wy + r * 8 + 7, w - 14, 1);
                for k in 0..w / 20 {
                    let bx = x + 9 + k * 20 + (r % 2) * 10;
                    if bx < x + w - 10 {
                        ui.fill(b, wall2, bx, wy + r * 8, 1, 7);
                    }
                }
            }
        } else {
            for r in 1..wh / 10 {
                ui.fill(b, wall2, x + 7, wy + r * 10, w - 14, 1);
            }
        }
        ui.fill(b, wall2, x + 7, y + d - 7, w - 14, 5);
        // chimney, with smoke when somebody is at home
        let (hx, hy) = (x + w - 58, y + 2);
        ui.fill(b, 0x1c1a18, hx - 2, hy - 2, 20, 34);
        ui.fill(b, 0x8a5a4a, hx, hy, 16, 32);
        ui.fill(b, 0x5a3a30, hx, hy, 16, 4);
        if h.lit {
            for k in 0..3 {
                let t = ((self.frame as i32 + k * 7) % 21) * 2;
                let size = 5 + t / 7;
                ui.fill(b, 0xd8dce0, hx + 5 + (t / 6) % 4, hy - 8 - t, size, size - 1);
            }
        }
        // roof: rows of shingles, wider towards the eaves
        let (top, rows) = (y + 8, (wy + 6 - y - 8) / 8);
        for r in 0..rows {
            let inset = (rows - 1 - r) * 22 / rows.max(1);
            let (rx, ry, rw) = (x + inset, top + r * 8, w - 2 * inset);
            ui.fill(b, 0x1c1a18, rx - 2, ry - if r == 0 { 2 } else { 0 }, rw + 4, 8 + if r == 0 { 2 } else { 0 });
            ui.fill(b, roof, rx, ry, rw, 8);
            ui.fill(b, roof2, rx, ry + 6, rw, 2);
            for k in 0..=rw / 14 {
                let sx = rx + k * 14 + (r % 2) * 7;
                if sx < rx + rw - 1 {
                    ui.fill(b, roof2, sx, ry, 1, 6);
                }
            }
        }
        ui.fill(b, 0x1c1a18, x - 2, top + rows * 8, w + 4, 3);
        // windows on both sides of the door
        for c in (1..h.w - 1).filter(|c| (c - h.door).abs() >= 2 && (c - h.door) % 2 == 0) {
            let (wx, wy) = (x + c * TS + 2, y + d - TS - 14);
            ui.fill(b, 0x1c1a18, wx - 2, wy - 2, 32, 28);
            ui.fill(b, 0xf0ead8, wx, wy, 28, 24);
            let glass = if h.lit { 0xffd870 } else { 0x34465e };
            for (a, e) in [(2, 2), (15, 2), (2, 13), (15, 13)] {
                ui.fill(b, glass, wx + a, wy + e, 11, 9);
            }
        }
        // a letterbox on a post
        let (px, py) = (x + (h.door - 1) * TS + 14, y + d - 8);
        ui.fill(b, 0x1c1a18, px + 5, py - 8, 4, 18);
        ui.fill(b, 0x1c1a18, px, py - 18, 15, 11);
        ui.fill(b, 0xc8402c, px + 2, py - 16, 11, 7);
        ui.fill(b, 0xf0ead8, px + 4, py - 14, 7, 2);
        // the door, a step, and whose it is
        let dx = x + h.door * TS;
        let dy = y + d - 46;
        ui.fill(b, 0x1c1a18, dx + 1, dy - 2, TS - 2, 48);
        ui.fill(b, 0x7a4a26, dx + 3, dy, TS - 6, 44);
        ui.fill(b, 0x5a3418, dx + 6, dy + 4, TS - 12, 15);
        ui.fill(b, 0x5a3418, dx + 6, dy + 23, TS - 12, 16);
        ui.fill(b, ui.theme.accent, dx + TS - 9, dy + 20, 3, 3);
        ui.fill(b, 0xb0a890, dx - 2, y + d - 3, TS + 4, 5);
        if !h.room.is_empty() {
            let n: String = clean_text(&h.room, 20);
            let tw = ui.text_w(&n);
            let ny = top + rows * 8 - ui.ch as i32 - 4;
            ui.fill(b, 0x1c1a18, dx + TS / 2 - tw / 2 - 5, ny - 3, tw + 10, ui.ch as i32 + 6);
            ui.text(b, dx + TS / 2 - tw / 2, ny, pal::BLACK, pal::PAPER, &n);
        }
    }

    /// Stairs seen from above, getting lighter upwards.
    pub fn draw_stairs(&self, up: bool, x: i32, y: i32) {
        let (ui, b) = (&self.ui, self.buf);
        ui.fill(b, 0x241c14, x + 1, y + 1, TS - 2, TS - 2);
        for k in 0..6 {
            let shade = if up { 5 - k } else { k };
            let c = 0x54 + shade * 0x14;
            ui.fill(b, ((c as u32) << 16) | (((c * 3 / 4) as u32) << 8) | (c / 2) as u32, x + 3, y + 3 + k * 5 - k / 3, TS - 6, 4);
        }
        // an arrow, for which way they go
        for k in 0..5 {
            let r = if up { k } else { 4 - k };
            ui.fill(b, ui.theme.accent, x + TS / 2 - r - 1, y + 12 + k, 2 * r + 2, 1);
        }
    }

    // ---- far away ----

    pub fn look_far(&mut self) {
        let step = FAR_STEPS[self.homes.zoom.min(FAR_STEPS.len() - 1)];
        self.send(C2S::Far { step });
    }
    pub fn endless(&self) -> bool {
        matches!(&self.screen, Screen::World(s) if s.land.is_some())
    }
    fn far_place(&self) -> (i32, i32, i32) {
        let z = ((self.w - 28) / FAR_W).min((self.h - 3 * self.ui.ch as i32 - 40) / FAR_H).max(1);
        ((self.w - FAR_W * z) / 2, (self.h - FAR_H * z) / 2 - 2, z)
    }
    pub fn draw_far(&self) {
        let (Screen::World(s), (x0, y0, z)) = (&self.screen, self.far_place()) else { return };
        let (ui, b, ch) = (&self.ui, self.buf, self.ui.ch as i32);
        let (w, h) = (FAR_W * z, FAR_H * z);
        ui.bevel(b, x0 - 8, y0 - ch - 14, w + 16, h + 2 * ch + 30, true, pal::FACE);
        ui.fill(b, ui.theme.title, x0 - 4, y0 - ch - 10, w + 8, ch + 6);
        let me = s.me();
        ui.text(b, x0 + 4, y0 - ch - 7, pal::WHITE, ui.theme.title, &dtui::Ui::cut(&format!("{}   you are at {} {}", s.name, me.0, me.1), (w / ui.cw as i32) as usize));
        let hints = dtui::hints(&["+ and -: nearer, further", "Click: walk there", "Home: back to the start", "Esc: close"], (w / ui.cw as i32) as usize);
        ui.text(b, x0, y0 + h + 7, pal::SHADE, pal::FACE, &hints);
        ui.fill(b, 0x1e2a3a, x0, y0, w, h);
        let Some(f) = &self.homes.far else { return };
        let mut runs: Vec<Vec<Rectangle>> = vec![vec![]; TILE_COUNT as usize];
        for y in 0..FAR_H {
            let mut x = 0;
            while x < FAR_W {
                let (a, t) = (x, f.tiles[(y * FAR_W + x) as usize]);
                while x < FAR_W && f.tiles[(y * FAR_W + x) as usize] == t {
                    x += 1;
                }
                if let Some(r) = runs.get_mut(t as usize) {
                    r.push(Rectangle { x: (x0 + a * z) as i16, y: (y0 + y * z) as i16, width: ((x - a) * z) as u16, height: z as u16 });
                }
            }
        }
        for (t, r) in runs.iter().enumerate() {
            let _ = ui.conn.change_gc(ui.gc, &ChangeGCAux::new().foreground(sky::MAP_COLOURS[t]));
            for part in r.chunks(1000) {
                let _ = ui.conn.poly_fill_rectangle(b, ui.gc, part);
            }
        }
        let on = |x: i32, y: i32| {
            let (a, e) = ((x as i64 - f.x as i64) / f.step as i64, (y as i64 - f.y as i64) / f.step as i64);
            ((0..FAR_W as i64).contains(&a) && (0..FAR_H as i64).contains(&e)).then(|| (x0 + a as i32 * z + z / 2, y0 + e as i32 * z + z / 2))
        };
        let dot = |at: (i32, i32), r: i32, c: u32| {
            ui.fill(b, pal::DARK, at.0 - r - 1, at.1 - r - 1, 2 * r + 2, 2 * r + 2);
            ui.fill(b, c, at.0 - r, at.1 - r, 2 * r, 2 * r);
        };
        for house in &s.houses {
            if let Some(p) = on(house.x + house.w / 2, house.y + house.h / 2) {
                dot(p, 3, ROOFS[house.roof as usize % ROOFS.len()].1);
                if f.step == 1 {
                    let n = clean_text(&house.room, 20);
                    let tw = ui.text_w(&n);
                    if p.0 - tw / 2 > x0 && p.0 + tw / 2 < x0 + w && p.1 + ch + 6 < y0 + h {
                        ui.text(b, p.0 - tw / 2, p.1 + 5, pal::WHITE, pal::DARK, &n);
                    }
                }
            }
        }
        for p in s.portals.iter().filter_map(|p| on(p.x, p.y)) {
            dot(p, 3, pal::HOT);
        }
        for d in s.doors.iter().filter(|d| !s.houses.iter().any(|h| h.covers(d.x, d.y))) {
            if let Some(p) = on(d.x, d.y) {
                dot(p, 3, 0x8a5a2c);
            }
        }
        for p in s.players.values().filter(|p| p.id != s.you) {
            if let Some(at) = on(p.x, p.y) {
                dot(at, 3, if p.bot != 0 { ui.theme.title2 } else { pal::WHITE });
            }
        }
        if let Some(at) = on(me.0, me.1) {
            dot(at, 4, pal::ACCENT);
        }
        // which way the start is, when it is off the edge
        let start = (s.w / 2, s.h / 2);
        match on(start.0, start.1) {
            Some(p) => ui.text(b, p.0 - ui.text_w("start") / 2, p.1 - ch - 5, pal::BLACK, pal::ACCENT, "start"),
            None => {
                let (dx, dy) = ((start.0 as f64 - me.0 as f64), (start.1 as f64 - me.1 as f64));
                let k = (w as f64 / 2.0 - 34.0) / dx.abs().max(1.0);
                let k = k.min((h as f64 / 2.0 - 16.0) / dy.abs().max(1.0));
                let p = (x0 + w / 2 + (dx * k) as i32, y0 + h / 2 + (dy * k) as i32);
                ui.text(b, p.0 - ui.text_w("start") / 2, p.1 - ch / 2, pal::BLACK, pal::ACCENT, "start");
            }
        }
    }
    pub fn far_key(&mut self, k: Key) {
        match k {
            Key::Char('+' | '=') => self.homes.zoom = self.homes.zoom.saturating_sub(1),
            Key::Char('-' | '_') => self.homes.zoom = (self.homes.zoom + 1).min(FAR_STEPS.len() - 1),
            Key::Home => return self.go_start(),
            _ => {
                self.overlay = Overlay::None;
                return;
            }
        }
        self.look_far();
    }
    pub fn far_click(&mut self, x: i32, y: i32) {
        let (x0, y0, z) = self.far_place();
        let Some(f) = &self.homes.far else { return };
        let (a, b) = ((x - x0).div_euclid(z), (y - y0).div_euclid(z));
        if !(0..FAR_W).contains(&a) || !(0..FAR_H).contains(&b) {
            self.overlay = Overlay::None;
            return;
        }
        let to = (f.x + a * f.step, f.y + b * f.step);
        let Screen::World(s) = &self.screen else { return };
        let me = s.me();
        // a long way is walked bit by bit: as near as we can see from here
        let near = |v: i32, m: i32| v.clamp(m - 58, m + 58);
        let aim = (near(to.0, me.0), near(to.1, me.1));
        let path = (0..14i32).flat_map(|d| [(d, 0), (-d, 0), (0, d), (0, -d), (d, d), (-d, -d), (d, -d), (-d, d)]).map(|(p, q)| route(s, aim.0 + p, aim.1 + q)).find(|p| !p.is_empty());
        self.overlay = Overlay::None;
        match path {
            Some(p) => {
                if let Screen::World(s) = &mut self.screen {
                    s.path = p.into();
                }
                if aim != to {
                    self.say(pal::SHADE, "It's a long way. This is the first stretch; look at the map again from there.".into());
                }
            }
            None => self.say(pal::SHADE, "There is no way there from here.".into()),
        }
    }
    /// Grass, or whatever else, where a house covers the ground.
    pub fn ground_under(&self, x: i32, y: i32) -> u8 {
        if hash(x, y) % 9 == 0 { T_FLOWERS } else { T_GRASS }
    }
}
