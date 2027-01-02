//! Fishing, digging and growing things, out on the land (proto::field).

use super::*;
use proto::field::{self, bites_in, bites_with, grows_at, Act, Find, Group, News, Plant, CROPS, DAY, FRESH, NIGHT, RAIN, RIPE, SEA, SEEDS, THINGS};
use proto::land::{CHUNK, REACH};

const PLANTS_MAX: usize = 5000;
const PLANTS_EACH: usize = 24;
const BOOKS_MAX: usize = 5000;
/// what is ripe is kept for whoever planted it this long, then it is anyone's
const THEIRS: u64 = 3 * 86_400;
/// and after this it is gone
const WITHERS: u64 = 40 * 86_400;
/// one watering is worth this much time, and is no use again sooner than that
const DRINK: u64 = 2 * 3600;
const AGAIN: u64 = 4 * 3600;
/// how long a fish stays on the hook
const HOOKED: Duration = Duration::from_millis(2600);

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Grown {
    x: i32,
    y: i32,
    what: u8,
    by: String,
    key: String,
    at: u64,
    /// time that watering has added, and when that was last done
    #[serde(default)]
    more: u64,
    #[serde(default)]
    wet: u64,
}

/// What a person found: how many are left, how many ever, the longest.
type Book = BTreeMap<u8, (u32, u32, u32)>;

#[derive(Serialize, Deserialize, Default)]
struct Kept {
    plants: Vec<Grown>,
    books: BTreeMap<String, Book>,
    /// squares that were dug today, and which day that is
    dug: HashSet<(i32, i32)>,
    day: u64,
    /// when the season and the rain last did their part
    #[serde(default)]
    tended: u64,
}

struct Line {
    at: (i32, i32),
    bite: Instant,
    told: bool,
}

#[derive(Default)]
pub struct Field {
    kept: Kept,
    pub changed: bool,
    lines: HashMap<u32, Line>,
}

fn mix(a: u64, b: u64) -> u64 {
    let mut h = a.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ b.wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
    h ^= h >> 29;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^ h >> 32
}
/// A number below `n` that nobody can guess.
/// How often something comes up with a good tool: what is rare, twice as often.
fn rarer(often: u32, tool: bool) -> u32 {
    if tool && often <= 10 { often * 2 } else { often }
}
fn roll(n: u32) -> u32 {
    u32::from_str_radix(&nonce()[..8], 16).unwrap_or(0) % n.max(1)
}
/// One of these, by how often each comes up.
fn pick(v: &[(u8, u32)]) -> u8 {
    let mut r = roll(v.iter().map(|x| x.1).sum());
    v.iter().find(|x| { let here = r < x.1; r = r.saturating_sub(x.1); here }).or(v.first()).map_or(0, |x| x.0)
}

impl Grown {
    fn need(&self) -> u64 {
        THINGS.get(self.what as usize).map_or(1, |t| t.4 .0 as u64) * 3600
    }
    fn age(&self, t: u64) -> u64 {
        t.saturating_sub(self.at) + self.more
    }
    fn stage(&self, t: u64) -> u8 {
        (self.age(t) * RIPE as u64 / self.need()).min(RIPE as u64) as u8
    }
    fn dry(&self, t: u64) -> bool {
        self.stage(t) < RIPE && t.saturating_sub(self.wet) >= AGAIN
    }
    /// What a while of a season and of rain does to it; true if that was
    /// something.
    fn tend(&mut self, t: u64, dt: u64, season: proto::sky::Season, rain: bool) -> bool {
        if self.stage(t) >= RIPE {
            return false;
        }
        let pace = grows_at(self.what, season);
        match pace {
            4 => self.more += dt,
            1 => self.at = (self.at + dt / 2).min(t),
            _ => {}
        }
        let wet = rain && self.dry(t);
        if wet {
            (self.wet, self.more) = (t, self.more + DRINK.min(self.need() / 6));
        }
        wet || dt > 0 && pace != 2
    }
    /// how long it has been ripe
    fn over(&self, t: u64) -> u64 {
        self.age(t).saturating_sub(self.need())
    }
    fn seen(&self, key: &str, t: u64) -> Plant {
        Plant { x: self.x, y: self.y, what: self.what, stage: self.stage(t), by: self.by.clone(), mine: self.key == key, dry: self.dry(t) }
    }
}

impl State {
    fn field_file(&self) -> PathBuf {
        self.path.with_extension("field")
    }
    pub fn load_field(&mut self) -> Result<(), String> {
        let p = self.field_file();
        match std::fs::read_to_string(&p) {
            Ok(s) => self.field.kept = serde_json::from_str(&s).map_err(|e| format!("{}: {e}", p.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", p.display())),
        }
        self.field.kept.plants.retain(|p| field::group(p.what) == Some(Group::Crop));
        Ok(())
    }
    pub fn save_field(&mut self) {
        if !self.field.changed {
            return;
        }
        match serde_json::to_string(&self.field.kept).map_err(std::io::Error::other).and_then(|s| homes::put(&self.field_file(), &s)) {
            Ok(()) => self.field.changed = false,
            Err(e) => eprintln!("could not save what grows and what was found: {e}"),
        }
    }
    fn field_dirty(&mut self) {
        self.field.changed = true;
        self.dirty = true;
    }

    /// Where there is something to dig up in a square of land today.
    fn mark(&self, cx: i32, cy: i32) -> Option<(i32, i32)> {
        let main = &self.world.rooms[MAIN];
        main.land.as_ref()?;
        let day = now() / 86_400;
        if self.field.kept.day == day && self.field.kept.dug.contains(&(cx, cy)) {
            return None;
        }
        let h = mix(mix(self.seed(), day), (cx as u32 as u64) << 32 | cy as u32 as u64);
        if h % 100 >= 34 {
            return None;
        }
        // not in the middle, where people arrive
        let (mx, my) = (main.w / 2, main.h / 2);
        (0..10u64).map(|i| { let r = mix(h, i); (cx * CHUNK + (r % CHUNK as u64) as i32, cy * CHUNK + (r >> 20 & 31) as i32) }).find(|(x, y)| {
            ((x - mx).abs() > 24 || (y - my).abs() > 18) && matches!(main.tile(*x, *y), Some(T_GRASS | T_SAND | T_FLOWERS | T_FLOOR)) && main.free(*x, *y) && !self.in_a_house(*x, *y) && !self.field.kept.plants.iter().any(|p| (p.x, p.y) == (*x, *y))
        })
    }
    /// What grows and what can be dug up round someone.
    pub fn field_near(&self, id: u32) {
        let c = &self.clients[&id];
        if c.ver < 6 || c.room != MAIN || self.world.rooms[MAIN].land.is_none() {
            return;
        }
        let (cx, cy) = (c.player.x.div_euclid(CHUNK), c.player.y.div_euclid(CHUNK));
        let t = now();
        let near = |x: i32, y: i32| (x.div_euclid(CHUNK) - cx).abs() <= REACH && (y.div_euclid(CHUNK) - cy).abs() <= REACH;
        let plants = self.field.kept.plants.iter().filter(|p| near(p.x, p.y)).take(600).map(|p| p.seen(&c.player.key, t)).collect();
        let marks = (cy - REACH..=cy + REACH).flat_map(|y| (cx - REACH..=cx + REACH).map(move |x| (x, y))).filter_map(|(x, y)| self.mark(x, y)).collect();
        self.tell(id, &S2C::Field { news: News::Near { plants, marks } });
    }
    /// To those who can see that place.
    fn field_cast(&self, x: i32, y: i32, m: impl Fn(&str) -> News) {
        for c in self.clients.values().filter(|c| c.ver >= 6 && c.room == MAIN && (c.player.x - x).abs() < CHUNK * (REACH + 1) && (c.player.y - y).abs() < CHUNK * (REACH + 1)) {
            self.tell(c.player.id, &S2C::Field { news: m(&c.player.key) });
        }
    }
    fn show_plant(&self, i: usize) {
        let (p, t) = (&self.field.kept.plants[i], now());
        self.field_cast(p.x, p.y, |k| News::Plant { plant: p.seen(k, t) });
    }
    /// Something else is there now: a plant can't stay.
    pub fn field_cover(&mut self, room: &str, x: i32, y: i32) {
        if room != MAIN {
            return;
        }
        let n = self.field.kept.plants.len();
        self.field.kept.plants.retain(|p| (p.x, p.y) != (x, y));
        if self.field.kept.plants.len() != n {
            self.field_dirty();
            self.field_cast(x, y, |_| News::Gone { x, y });
        }
    }

    // ---- the line ----
    fn show_line(&self, id: u32, at: Option<(i32, i32)>) {
        let room = &self.clients[&id].room;
        for c in self.clients.values().filter(|c| c.ver >= 6 && c.room == *room) {
            self.tell(c.player.id, &S2C::Field { news: News::Line { id, at } });
        }
    }
    /// They walked off, or left.
    pub fn line_in(&mut self, id: u32) {
        if self.field.lines.remove(&id).is_some() {
            self.show_line(id, None);
        }
    }
    pub fn mind_field(&mut self, slow: bool) {
        let t = Instant::now();
        let mut lost = vec![];
        for (id, l) in &mut self.field.lines {
            if t >= l.bite && !l.told {
                l.told = true;
                if let Some(c) = self.clients.get(id) {
                    c.tx.send(serde_json::to_string(&S2C::Field { news: News::Bite }).unwrap());
                }
            } else if t >= l.bite + HOOKED {
                lost.push(*id);
            }
        }
        for id in lost {
            self.line_in(id);
            self.info(id, "It got away.");
        }
        if !slow {
            return;
        }
        let t = now();
        self.tend(t);
        let gone: Vec<(i32, i32)> = self.field.kept.plants.iter().filter(|p| p.over(t) > WITHERS).map(|p| (p.x, p.y)).collect();
        for (x, y) in gone {
            self.field_cover(MAIN, x, y);
        }
    }
    /// What the season and the weather do to what is planted, since the
    /// last time: in its own season a plant gets as much time again, in
    /// winter half is taken away, and rain waters whatever is dry.
    fn tend(&mut self, t: u64) {
        let (season, rain) = (self.season(), self.weather() == proto::sky::Weather::Rain);
        let kept = &mut self.field.kept;
        // a world that was off for long doesn't make up for it
        let dt = if kept.tended == 0 { 0 } else { t.saturating_sub(kept.tended).min(3600) };
        kept.tended = t;
        let mut any = false;
        for g in kept.plants.iter_mut() {
            any |= g.tend(t, dt, season, rain);
        }
        if any {
            self.field.changed = true;
            self.field_again();
        }
    }
    /// Those who stand by see things grow, and a new day's marks.
    pub fn field_again(&self) {
        for c in self.clients.values() {
            self.field_near(c.player.id);
        }
    }
    fn water_by(&self, id: u32) -> Option<(i32, i32)> {
        let (p, r) = (&self.clients[&id].player, self.room(id));
        [(0, 1), (0, -1), (1, 0), (-1, 0)].iter().map(|(a, b)| (p.x + a, p.y + b)).find(|(x, y)| r.tile(*x, *y) == Some(T_WATER))
    }
    fn a_fish(&self, id: u32, (x, y): (i32, i32), rod: bool) -> u8 {
        let r = self.room(id);
        let wet = (0..17 * 17).filter(|i| r.tile(x - 8 + i % 17, y - 8 + i / 17) == Some(T_WATER)).count();
        let (minute, _) = self.time();
        let place = if wet > 17 * 17 * 62 / 100 { SEA } else { FRESH };
        let hour = if (330..1260).contains(&minute) { DAY } else { NIGHT };
        let (sky, season) = (self.weather(), self.season());
        let rain = sky == proto::sky::Weather::Rain;
        let all: Vec<(u8, u32)> = THINGS.iter().enumerate().filter(|(i, t)| t.1 == Group::Fish && t.3 & place > 0 && t.3 & hour > 0 && (t.3 & RAIN == 0 || rain) && bites_in(*i as u8, season)).map(|(i, t)| (i as u8, bites_with(i as u8, rarer(t.2, rod), sky))).collect();
        pick(&all)
    }

    // ---- what people have ----
    fn found(&mut self, id: u32, what: u8, size: u32) {
        let key = self.clients[&id].player.key.clone();
        let books = &mut self.field.kept.books;
        if !books.contains_key(&key) && books.len() >= BOOKS_MAX {
            // the thinnest goes
            if let Some(k) = books.iter().min_by_key(|(_, b)| b.values().map(|f| f.1).sum::<u32>()).map(|(k, _)| k.clone()) {
                books.remove(&k);
            }
        }
        let f = books.entry(key).or_default().entry(what).or_default();
        let (first, best) = (f.1 == 0, size > f.2 && f.1 > 0);
        (f.0, f.1, f.2) = (f.0.saturating_add(1), f.1.saturating_add(1), f.2.max(size));
        self.field_dirty();
        self.tell(id, &S2C::Field { news: News::Got { what, size, first, best } });
        if THINGS[what as usize].1 == Group::Fish && what != 11 {
            self.contest_fish(id, size);
        }
        let key = self.clients[&id].player.key.clone();
        self.found_badges(&key, what);
        // something that rare is worth telling the others
        let rare = THINGS[what as usize].2 <= 3 && THINGS[what as usize].1 != Group::Crop && THINGS[what as usize].1 != Group::Seed;
        if first && rare {
            let who = self.clients[&id].player.name.clone();
            self.cast_from(id, &S2C::Info { text: format!("{who} found a {}!", THINGS[what as usize].0) });
        }
    }
    fn has(&mut self, key: &str, what: u8) -> Option<&mut (u32, u32, u32)> {
        self.field.kept.books.get_mut(key)?.get_mut(&what).filter(|f| f.0 > 0)
    }
    /// Did they ever have one?
    pub fn field_ever(&self, key: &str, what: u8) -> bool {
        self.field.kept.books.get(key).and_then(|b| b.get(&what)).is_some_and(|f| f.1 > 0)
    }
    /// How many of a find they have.
    pub fn field_has(&self, key: &str, what: u8) -> u32 {
        self.field.kept.books.get(key).and_then(|b| b.get(&what)).map_or(0, |f| f.0)
    }
    /// Some that came from someone else.
    pub fn field_add(&mut self, key: &str, what: u8, n: u32) {
        if n == 0 || what as usize >= THINGS.len() {
            return;
        }
        let f = self.field.kept.books.entry(key.into()).or_default().entry(what).or_default();
        (f.0, f.1) = (f.0.saturating_add(n), f.1.max(1));
        self.field_dirty();
    }
    /// Take so many of a find away, or as many as there are. Says how many.
    pub fn give_up(&mut self, key: &str, what: u8, n: u32) -> u32 {
        let Some(f) = self.has(key, what) else { return 0 };
        let n = n.min(f.0);
        f.0 -= n;
        self.field_dirty();
        n
    }
    /// Everyone's biggest fish: whose, which, and how long.
    pub fn biggest_fish(&self) -> Vec<(String, String, u32)> {
        self.field.kept.books.iter().filter_map(|(k, b)| b.iter().filter(|(w, f)| THINGS[**w as usize].1 == Group::Fish && **w != 11 && f.2 > 0).max_by_key(|(_, f)| f.2).map(|(w, f)| (k.clone(), THINGS[*w as usize].0.to_string(), f.2))).collect()
    }
    pub fn show_book(&self, id: u32) {
        let none = Book::new();
        let b = self.field.kept.books.get(&self.clients[&id].player.key).unwrap_or(&none);
        let ver = self.clients[&id].ver;
        self.tell(id, &S2C::Field { news: News::Book { finds: b.iter().filter(|(w, _)| !Self::meals_hidden(ver, **w)).map(|(w, f)| Find { what: *w, n: f.0, ever: f.1, best: f.2 }).collect() } });
    }

    pub fn field_act(&mut self, id: u32, act: Act) {
        let me = self.clients[&id].player.clone();
        let room = self.clients[&id].room.clone();
        let t = now();
        let wild = room == MAIN && self.world.rooms[MAIN].land.is_some();
        match act {
            Act::Book => self.show_book(id),
            Act::Cast => {
                if self.field.lines.contains_key(&id) {
                    return;
                }
                let Some(at) = self.water_by(id) else { return self.info(id, "Stand beside water to fish.") };
                self.field.lines.insert(id, Line { at, bite: Instant::now() + Duration::from_millis(2500 + roll(7500) as u64), told: false });
                self.show_line(id, Some(at));
            }
            Act::Reel => {
                let Some(l) = self.field.lines.get(&id) else { return };
                let (at, on) = (l.at, l.told && l.bite.elapsed() < HOOKED);
                self.line_in(id);
                if !on {
                    return self.info(id, "You pull the line in. Nothing had bitten yet.");
                }
                let rod = self.has_tool(id, proto::wear::ROD);
                let what = self.a_fish(id, at, rod);
                let (a, b) = THINGS[what as usize].4;
                // long ones are rarer: the smaller of two, and with a good rod the better of two such
                let one = || roll(b - a + 1).min(roll(b - a + 1));
                let size = a + if rod { one().max(one()) } else { one() };
                self.found(id, what, size);
            }
            Act::Dig => {
                if !wild {
                    return;
                }
                let near = [(0, 0), (0, 1), (0, -1), (1, 0), (-1, 0)].iter().map(|(a, b)| (me.x + a, me.y + b)).find(|(x, y)| self.mark(x.div_euclid(CHUNK), y.div_euclid(CHUNK)) == Some((*x, *y)));
                let Some((x, y)) = near else { return self.info(id, "There is nothing to dig up here. Look for a cross on the ground.") };
                let day = t / 86_400;
                let k = &mut self.field.kept;
                if k.day != day {
                    k.day = day;
                    k.dug.clear();
                }
                k.dug.insert((x.div_euclid(CHUNK), y.div_euclid(CHUNK)));
                self.field_cast(x, y, |_| News::Gone { x, y });
                let g = if roll(100) < 45 { Group::Seed } else { Group::Dug };
                let shovel = g == Group::Dug && self.has_tool(id, proto::wear::SHOVEL);
                let all: Vec<(u8, u32)> = THINGS.iter().enumerate().filter(|(_, t)| t.1 == g).map(|(i, t)| (i as u8, rarer(t.2, shovel))).collect();
                self.found(id, pick(&all), 0);
            }
            Act::Plant { what } => {
                if field::group(what) != Some(Group::Seed) || self.muted(&me.key).is_some() {
                    return;
                }
                let main = &self.world.rooms[MAIN];
                let (x, y) = (me.x, me.y);
                let why = if !wild {
                    Some("Seeds go in the ground out on the land.")
                } else if !matches!(main.tile(x, y), Some(T_GRASS | T_FLOWERS)) {
                    Some("Seeds need grass to grow in.")
                } else if (x - main.w / 2).abs() < 16 && (y - main.h / 2).abs() < 13 || self.in_a_house(x, y) || main.special(x, y) {
                    Some("Not right here. Go a little way out.")
                } else if self.field.kept.plants.iter().any(|p| (p.x, p.y) == (x, y)) || main.items.iter().any(|i| (i.x, i.y) == (x, y)) || main.furniture.iter().any(|f| self.def(&f.kind).is_some_and(|d| d.covers((f.x, f.y), x, y))) {
                    Some("There is something here already.")
                } else if self.field.kept.plants.iter().filter(|p| p.key == me.key).count() >= PLANTS_EACH {
                    Some("You have as much growing here as one person can look after: 24 plants.")
                } else if self.field.kept.plants.len() >= PLANTS_MAX {
                    Some("There is no room for more plants in this world.")
                } else {
                    None
                };
                if let Some(why) = why {
                    return self.info(id, why);
                }
                let Some(f) = self.has(&me.key, what) else { return self.info(id, "You have no such seed. Some turn up when you dig.") };
                f.0 -= 1;
                self.field.kept.plants.push(Grown { x, y, what: what - SEEDS + CROPS, by: me.name.clone(), key: me.key, at: t, more: 0, wet: 0 });
                self.field_dirty();
                self.show_plant(self.field.kept.plants.len() - 1);
                let h = THINGS[(what - SEEDS + CROPS) as usize].4 .0;
                self.info(id, &format!("Planted. It takes {h} hours, less if somebody waters it."));
                self.show_book(id);
            }
            Act::Tend => {
                if !wild {
                    return;
                }
                let hit = [(0, 0), (0, 1), (0, -1), (1, 0), (-1, 0)].iter().find_map(|(a, b)| self.field.kept.plants.iter().position(|p| (p.x, p.y) == (me.x + a, me.y + b)));
                let Some(i) = hit else { return };
                let p = self.field.kept.plants[i].clone();
                let name = THINGS[p.what as usize].0;
                let short = p.by.split('#').next().unwrap_or("").to_string();
                if p.stage(t) < RIPE {
                    if !p.dry(t) {
                        let left = (p.need().saturating_sub(p.age(t))).div_ceil(3600);
                        return self.info(id, &format!("{}: it has had water, and needs about {left} more hour{}.", name, if left == 1 { "" } else { "s" }));
                    }
                    let g = &mut self.field.kept.plants[i];
                    (g.wet, g.more) = (t, g.more + DRINK.min(g.need() / 6));
                    self.field_dirty();
                    self.show_plant(i);
                    return self.info(id, &if p.key == me.key { format!("You water your {}.", name.to_lowercase()) } else { format!("You water {short}'s {}. They will be glad.", name.to_lowercase()) });
                }
                if p.key != me.key && p.over(t) < THEIRS {
                    return self.info(id, &format!("That {} is {short}'s to pick.", name.to_lowercase()));
                }
                self.field_cover(MAIN, p.x, p.y);
                self.found(id, p.what, 0);
                // most give seed for another, and some for two
                let seeds = match roll(100) { 0..=14 => 0, 15..=69 => 1, _ => 2 };
                if seeds > 0 {
                    for _ in 0..seeds {
                        self.found(id, p.what - CROPS + SEEDS, 0);
                    }
                }
            }
            Act::Cook { meal } => self.cook(id, meal),
            Act::Take { what } => {
                let Some(kind) = field::item_kind(what) else { return self.info(id, "Seeds stay in the book until you plant them.") };
                let Some(f) = self.has(&me.key, what) else { return self.info(id, "You have none of those left.") };
                f.0 -= 1;
                let (name, best) = (THINGS[what as usize].0, f.2);
                let name = if kind == KIND_FISH { format!("{name}, {best} cm") } else { name.to_string() };
                self.field_dirty();
                self.tell(id, &S2C::Grant { item: self.issue(kind, &name, &me.key) });
                self.show_book(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn growing() {
        let g = Grown { x: 0, y: 0, what: CROPS + 2, by: "a#1".into(), key: "k".into(), at: 1000, more: 0, wet: 0 };
        let h = 3600;
        assert_eq!([g.stage(1000), g.stage(1000 + 4 * h), g.stage(1000 + 12 * h - 1), g.stage(1000 + 12 * h), g.stage(u32::MAX as u64)], [0, 1, 2, 3, 3]);
        assert!(g.dry(1000 + 5 * h) && !g.dry(1000 + 12 * h));
        let w = Grown { more: 2 * h, wet: 1000 + 5 * h, ..g.clone() };
        assert!(w.stage(1000 + 10 * h) == 3 && !w.dry(1000 + 8 * h) && w.over(1000 + 11 * h) == h);
        assert!(g.seen("k", 1000).mine && !g.seen("x", 1000).mine);
    }
    /// A tomato takes twelve hours: six in summer, a day in winter.
    #[test]
    fn seasons_and_rain() {
        use proto::sky::Season::*;
        let h = 3600;
        let ripe_after = |s, rain: bool| {
            let mut g = Grown { x: 0, y: 0, what: CROPS + 2, by: "a#1".into(), key: "k".into(), at: 1000, more: 0, wet: 1000 };
            let mut t = 1000;
            while g.stage(t) < RIPE {
                t += 600;
                g.tend(t, 600, s, rain);
            }
            (t - 1000 + h / 2) / h
        };
        assert_eq!([ripe_after(Summer, false), ripe_after(Spring, false), ripe_after(Winter, false)], [6, 12, 24]);
        // rain is one watering every four hours, each worth two
        assert_eq!(ripe_after(Spring, true), 8);
        // what is ripe stays as it is
        let mut g = Grown { x: 0, y: 0, what: CROPS + 2, by: "a#1".into(), key: "k".into(), at: 0, more: 0, wet: 0 };
        assert!(!g.tend(13 * h, 600, Summer, true) && g.more == 0);
    }
    #[test]
    fn picking_by_weight() {
        let mut n = [0; 3];
        for _ in 0..3000 {
            n[pick(&[(0, 90), (1, 9), (2, 1)]) as usize] += 1;
        }
        assert!(n[0] > 2400 && n[1] > 120 && n[2] < 120, "{n:?}");
        assert_eq!(pick(&[(7, 0)]), 7);
    }
}
