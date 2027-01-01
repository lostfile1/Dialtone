//! Out on the land: fishing, digging, what grows, and the book of finds.
//! And the pets that come along.

use super::*;
use proto::field::{self, Act, Find, Group, News, Plant, CROPS, RIPE, SEEDS, THINGS};

#[derive(Default)]
pub struct Outside {
    pub plants: Vec<Plant>,
    pub marks: Vec<(i32, i32)>,
    /// who fishes, and where
    lines: HashMap<u32, (i32, i32)>,
    bite: Option<Instant>,
    pub finds: Vec<Find>,
    /// what was found last, shown over our head for a moment
    got: Option<(u8, Instant)>,
    /// to do when we get there
    then: Option<(i32, i32)>,
}

fn beside(a: (i32, i32), b: (i32, i32)) -> bool {
    (a.0 - b.0).abs() + (a.1 - b.1).abs() <= 1
}

impl App {
    pub fn field_msg(&mut self, news: News) {
        let Screen::World(s) = &self.screen else { return };
        let you = s.you;
        match news {
            News::Near { plants, marks } => (self.out.plants, self.out.marks) = (plants, marks),
            News::Plant { plant } => {
                self.out.plants.retain(|p| (p.x, p.y) != (plant.x, plant.y));
                self.sound_at(dtsound::Fx::StepSand, plant.x, plant.y, 0.5);
                self.out.plants.push(plant);
            }
            News::Gone { x, y } => {
                self.out.plants.retain(|p| (p.x, p.y) != (x, y));
                self.out.marks.retain(|m| *m != (x, y));
                self.sound_at(dtsound::Fx::StepSand, x, y, 0.6);
            }
            News::Line { id, at } => {
                match at {
                    Some(a) => {
                        self.out.lines.insert(id, a);
                        self.sound_at(dtsound::Fx::Lift, a.0, a.1, 0.3);
                    }
                    None => {
                        self.out.lines.remove(&id);
                    }
                }
                if id == you {
                    self.out.bite = None;
                }
            }
            News::Bite => {
                self.out.bite = Some(Instant::now());
                self.sound_here(dtsound::Fx::ToneHigh, 0.7);
                self.say(pal::HOT, "A bite! Space pulls it in.".into());
            }
            News::Got { what, size, first, best } => {
                let Some(t) = THINGS.get(what as usize) else { return };
                self.out.got = Some((what, Instant::now()));
                self.sound_here(dtsound::Fx::Take, 0.6);
                let long = if size > 0 { format!(", {size} cm") } else { String::new() };
                let more = if first { " It is your first! C opens your book of finds." } else if best { " Your longest yet." } else { "" };
                let say = match t.1 {
                    Group::Fish => format!("You caught: {}{long}.{more}", t.0),
                    Group::Seed => format!("You have a {}. C opens your book: plant it from there.", t.0.to_lowercase()),
                    Group::Crop => format!("You picked: {}.{more}", t.0),
                    Group::Dug => format!("You dug up: {}.{more}", t.0),
                    Group::Meal => format!("You cooked: {}.", t.0),
                };
                self.say(pal::TITLE, say);
            }
            News::Book { finds } => {
                self.out.finds = finds;
            }
        }
    }
    pub fn outside_moved_on(&mut self) {
        self.out = Outside::default();
        if matches!(self.overlay, Overlay::Finds(_)) {
            self.overlay = Overlay::None;
        }
    }
    /// What Space does out here. False if there is nothing.
    /// What Space does on the land where we are, and what to call it.
    pub fn field_here(&self) -> Option<(Act, &'static str)> {
        let Screen::World(s) = &self.screen else { return None };
        let p = s.players.get(&s.you).map(|p| (p.x, p.y))?;
        if self.out.lines.contains_key(&s.you) {
            Some((Act::Reel, "Space: pull it in"))
        } else if let Some(q) = self.out.plants.iter().find(|q| beside(p, (q.x, q.y))) {
            Some((Act::Tend, if q.stage >= RIPE { "Space: pick it" } else { "Space: water it" }))
        } else if self.out.marks.iter().any(|m| beside(p, *m)) {
            Some((Act::Dig, "Space: dig"))
        } else if [(0, 1), (0, -1), (1, 0), (-1, 0)].iter().any(|(a, b)| s.tile(p.0 + a, p.1 + b) == Some(T_WATER)) {
            Some((Act::Cast, "Space: fish"))
        } else {
            None
        }
    }
    pub fn field_use(&mut self) -> bool {
        let Some((act, _)) = self.field_here() else { return false };
        self.send(C2S::Field { act });
        true
    }
    /// A click on something of the land: go there and do it.
    pub fn field_click(&mut self, x: i32, y: i32) -> bool {
        let Screen::World(s) = &self.screen else { return false };
        let water = s.tile(x, y) == Some(T_WATER);
        if !water && !self.out.marks.contains(&(x, y)) && !self.out.plants.iter().any(|p| (p.x, p.y) == (x, y)) {
            return false;
        }
        let near = s.players.get(&s.you).is_some_and(|p| beside((p.x, p.y), (x, y)));
        if near {
            return self.field_use();
        }
        self.out.then = Some((x, y));
        // and the walk there is as for any other place
        false
    }
    pub fn mind_outside(&mut self) {
        let Some(to) = self.out.then else { return };
        let Screen::World(s) = &self.screen else { return };
        let at = s.players.get(&s.you).map_or((0, 0), |p| (p.x, p.y));
        if beside(at, to) && s.ahead.is_empty() && s.last_step.elapsed() > Duration::from_millis(250) {
            self.out.then = None;
            if let Screen::World(s) = &mut self.screen {
                s.path.clear();
            }
            self.field_use();
        } else if s.path.is_empty() && s.last_step.elapsed() > Duration::from_secs(1) {
            self.out.then = None;
        }
    }

    // ---- the book ----
    /// Ask what we have, for something else to show.
    pub fn open_finds_quietly(&mut self) {
        self.send(C2S::Field { act: Act::Book });
    }
    pub fn open_finds(&mut self) {
        self.send(C2S::Field { act: Act::Book });
        self.overlay = Overlay::Finds(0);
    }
    /// Seeds first, since they are for doing something with.
    fn find_order() -> impl Iterator<Item = u8> {
        (SEEDS..THINGS.len() as u8).chain(0..SEEDS)
    }
    fn find_rows(&self) -> Vec<(u8, Option<Find>)> {
        Self::find_order().map(|w| (w, self.out.finds.iter().find(|f| f.what == w && f.ever > 0).cloned())).filter(|(w, f)| *w < SEEDS || f.as_ref().is_some_and(|f| f.n > 0)).collect()
    }
    pub fn finds_list(&self, sel: usize) -> List {
        let known = self.out.finds.iter().filter(|f| f.ever > 0 && f.what < SEEDS).count();
        let rows = self.find_rows().into_iter().map(|(w, f)| {
            let icon = Icon::Thing(field::item_kind(w).unwrap_or(KIND_CROP));
            match f {
                None => Row { left: "? ? ?".into(), right: match field::group(w) { Some(Group::Fish) => "swims", Some(Group::Dug) => "is dug up", _ => "grows" }.into(), icon: Icon::None },
                Some(f) => Row {
                    left: format!("{}{}", THINGS[w as usize].0, if f.n > 1 { format!(" x{}", f.n) } else { String::new() }),
                    right: match (f.n, f.best) { (_, b) if b > 0 && f.n == 0 => format!("none left, best {b} cm"), (_, b) if b > 0 => format!("best {b} cm"), (0, _) => "none left".into(), _ if w >= SEEDS => "plant it".into(), _ => String::new() } + &match proto::shop::worth(w).filter(|_| f.n > 0) { Some(n) if f.best > 0 => format!(", {}", shop::coins(n as u64)), Some(n) => shop::coins(n as u64), None => String::new() },
                    icon,
                },
            }
        }).collect();
        List { title: format!("Your finds: {known} of {SEEDS}. You have {}", shop::coins(self.shop.coins)), rows, sel, empty: "", foot: vec!["Enter: plant a seed here, or make a find an item to give   S: sell one   A: sell all of it   Esc: close", "Space beside water fishes, and on a cross in the ground digs. Seeds turn up when you dig."] }
    }
    pub fn finds_sell(&mut self, sel: usize, all: bool) {
        let Some((what, Some(f))) = self.find_rows().into_iter().nth(sel) else { return };
        if f.n > 0 {
            self.shop_ask(proto::shop::Ask::Sell { what, n: if all { f.n } else { 1 } });
        }
    }
    pub fn finds_choose(&mut self, sel: usize) {
        let Some((what, f)) = self.find_rows().into_iter().nth(sel) else { return };
        if f.is_none_or(|f| f.n == 0) {
            return;
        }
        if (SEEDS..proto::cook::MEALS).contains(&what) {
            self.overlay = Overlay::None;
            return self.send(C2S::Field { act: Act::Plant { what } });
        }
        self.send(C2S::Field { act: Act::Take { what } });
    }

    // ---- drawing ----
    /// What lies in the ground and grows, under the people.
    pub fn draw_outside(&self, cx: i32, cy: i32) {
        let (ui, b) = (&self.ui, self.buf);
        for (x, y) in self.out.marks.iter().filter(|m| self.in_view(m.0 * TS - cx, m.1 * TS - cy, TS, TS)) {
            let (x, y) = (x * TS - cx, y * TS - cy);
            ui.fill(b, 0x8a6a3c, x + 7, y + 9, 18, 14);
            ui.fill(b, 0x9c7a48, x + 9, y + 10, 14, 10);
            for k in 0..5 {
                ui.fill(b, 0x4a3418, x + 11 + k * 2, y + 11 + k * 2, 2, 2);
                ui.fill(b, 0x4a3418, x + 19 - k * 2, y + 11 + k * 2, 2, 2);
            }
        }
        for p in self.out.plants.iter().filter(|p| self.in_view(p.x * TS - cx, p.y * TS - cy, TS, 2 * TS)) {
            self.draw_plant(p, p.x * TS - cx, p.y * TS - cy);
        }
    }
    fn draw_plant(&self, p: &Plant, x: i32, y: i32) {
        let (ui, b) = (&self.ui, self.buf);
        let f = |c: u32, dx: i32, dy: i32, w: i32, h: i32| ui.fill(b, c, x + dx, y + dy, w, h);
        let (leaf, dark) = (0x3a9a3c, 0x246a2c);
        f(if p.dry { 0xa07c4c } else { 0x6a4c2c }, 6, 22, 20, 7);
        f(if p.dry { 0x8a6838 } else { 0x54381c }, 8, 24, 16, 3);
        let h = match p.stage { 0 => return f(0x3a2410, 14, 23, 4, 2), 1 => 7, 2 => 14, _ => 20 };
        let what = p.what.saturating_sub(CROPS);
        f(dark, 15, 24 - h, 2, h);
        for k in 0..h / 5 {
            let side = if k % 2 == 0 { 9 } else { 17 };
            f(leaf, side, 20 - k * 5, 6, 3);
        }
        let ripe = p.stage >= RIPE;
        let bud = |c: u32| if ripe { c } else { dtui::mix(leaf, c, 0.35) };
        let s = if ripe { 0 } else { 2 };
        let t = 24 - h;
        match what {
            // tulip
            0 => { f(bud(0xe04868), 12 + s, t - 4, 8 - 2 * s, 7); f(bud(0xff8098), 13 + s, t - 4, 2, 5) }
            // bluebell
            1 => (0..3).for_each(|k| { f(bud(0x5068d8), 10 + k * 4, t + k % 2 * 4, 4, 5); f(bud(0x90a0f8), 11 + k * 4, t + k % 2 * 4, 1, 3) }),
            // tomato
            2 => [(9, 12), (18, 9), (12, 5), (19, 15)].iter().for_each(|(a, d)| if ripe || (a + d) % 2 == 0 { f(bud(0xd83828), *a, *d + t / 2, 6 - s, 6 - s); f(bud(0xff8068), *a + 1, *d + 1 + t / 2, 2, 1) }),
            // sunflower
            3 => { f(bud(0xf2c230), 9 + s, t - 7, 14 - 2 * s, 12 - s); f(bud(0xf2c230), 11 + s, t - 9, 10 - 2 * s, 16 - 2 * s); f(0x5a3418, 12 + s, t - 5, 8 - 2 * s, 8 - 2 * s) }
            // pumpkin
            4 => { f(bud(0xc86014), 6 + 2 * s, 15 + s, 20 - 4 * s, 12 - s); f(bud(0xf08828), 8 + 2 * s, 14 + s, 4, 12 - s); f(bud(0xf08828), 15, 14 + s, 4, 12 - s); f(dark, 14, 11 + s, 3, 4) }
            // telephone tree
            _ => {
                f(0x6a4424, 14, 24 - h, 4, h);
                f(leaf, 6, t - 8, 20, 10);
                f(dark, 6, t, 20, 2);
                if ripe {
                    for (a, d) in [(6, 0), (14, 4), (22, 0)] {
                        f(0x5a3418, a + 1, t + d, 1, 4);
                        f(0xc83c30, a - 1, t + d + 4, 6, 3);
                        f(0xc83c30, a, t + d + 7, 4, 3);
                    }
                }
            }
        }
        if ripe && self.frame / 3 % 5 == 0 {
            f(0xffffff, 24, t - 4, 2, 2);
        }
    }
    /// Lines in the water and what was just found, over the people.
    pub fn draw_lines(&self, s: &Session, cx: i32, cy: i32) {
        let (ui, b) = (&self.ui, self.buf);
        for (id, (wx, wy)) in &self.out.lines {
            let Some(p) = s.players.get(id) else { continue };
            let bite = *id == s.you && self.out.bite.is_some();
            let (px, py) = self.stands(s, p, cx, cy);
            let (x0, y0) = (px + 24, py + 2);
            let bob = if bite { [0, 5, 2, 6][(self.frame % 4) as usize] } else { (self.frame / 4 % 2) as i32 };
            let (x1, y1) = (wx * TS - cx + 16, wy * TS - cy + 14 + bob);
            let _ = ui.conn.change_gc(ui.gc, &ChangeGCAux::new().foreground(0x6a4424).line_width(2));
            let _ = ui.conn.poly_line(CoordMode::ORIGIN, b, ui.gc, &[Point { x: (x0 - 6) as i16, y: (y0 + 14) as i16 }, Point { x: x0 as i16, y: (y0 - 4) as i16 }]);
            let _ = ui.conn.change_gc(ui.gc, &ChangeGCAux::new().foreground(0xf0f0f0).line_width(0));
            let _ = ui.conn.poly_line(CoordMode::ORIGIN, b, ui.gc, &[Point { x: x0 as i16, y: (y0 - 4) as i16 }, Point { x: x1 as i16, y: y1 as i16 }]);
            ui.fill(b, 0xb8d8ff, x1 - 6, y1 + 5, 12, 1);
            ui.fill(b, 0xf0f0f0, x1 - 2, y1 + 1, 4, 3);
            ui.fill(b, 0xd83828, x1 - 2, y1 - 3, 4, 4);
            if bite {
                ui.fill(b, pal::HOT, px + 14, py - 46, 5, 10);
                ui.fill(b, pal::HOT, px + 14, py - 34, 5, 4);
            }
        }
        if let (Some((what, t)), Some(p)) = (self.out.got, s.players.get(&s.you)) {
            if t.elapsed() < Duration::from_millis(1800) {
                let up = (t.elapsed().as_millis() / 60).min(14) as i32;
                let (px, py) = self.stands(s, p, cx, cy);
                self.draw_icon(field::item_kind(what).unwrap_or(KIND_CROP), px + 10, py - 34 - up);
            }
        }
    }

    // ---- pets ----
    /// What follows someone: a step behind, asleep once they stand long.
    pub fn draw_pet(&self, s: &Session, p: &Player, cx: i32, cy: i32) {
        let l = p.look.clamped();
        if l.pet == 0 {
            return;
        }
        let ((tx, ty), (ax, ay)) = (s.pet_at(p), s.at(p));
        let now = s.moment;
        let step = match s.motion.get(&p.id) {
            Some(m) if m.going(now) => (self.frame % 2) as usize,
            Some(m) if m.still(now) < Duration::from_secs(24) => 0,
            _ => 2,
        };
        let px = match p.look.shine {
            n @ 1..=4 => dtui::pet_in(l.pet as usize - 1, dtui::SHINES[n as usize - 1], step, ax > tx),
            _ => dtui::pet(l.pet as usize - 1, l.coat as usize, step, ax > tx),
        };
        // right behind someone, it looks round them
        let aside = if tx == ax && ty < ay { (ay - ty).min(TS) * 14 / TS } else { 0 };
        let (x, y) = (tx - cx + aside, ty - cy + 8);
        self.ui.fill(self.buf, 0x1a3a22, x + 6, y + 21, 20, 3);
        for (i, row) in px.chunks(16).enumerate() {
            let mut c = 0;
            while c < 16 {
                let mut e = c + 1;
                while e < 16 && row[e] == row[c] {
                    e += 1;
                }
                if row[c] >> 24 > 0 {
                    self.ui.fill(self.buf, row[c] & 0xffffff, x + c as i32 * 2, y + i as i32 * 2, (e - c) as i32 * 2, 2);
                }
                c = e;
            }
        }
    }
    /// The pet that Settings has for us goes into how we look.
    pub fn call_pet(&mut self) {
        let kind = dtui::setting("pet").and_then(|p| dtui::PETS.iter().position(|x| x.0.eq_ignore_ascii_case(&p))).map_or(0, |i| i as u8 + 1);
        let coat = dtui::setting("petcoat").and_then(|c| dtui::COATS.iter().position(|x| x.0 == c)).unwrap_or(0) as u8;
        if (self.look.pet, self.look.coat) != (kind, coat) {
            (self.look.pet, self.look.coat) = (kind, coat);
            self.send(C2S::SetLook { look: self.look, sprite: self.sprite.clone() });
        }
    }
}
