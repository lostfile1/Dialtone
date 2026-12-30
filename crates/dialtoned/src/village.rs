//! Land without end round the main room, and the village on it: houses that
//! stand for people's homes, and paths that join them to where people
//! arrive.

use super::*;
use proto::homes::{House, HOUSE_DOOR, HOUSE_H, HOUSE_W};
use proto::land::{self, CHUNK, FAR_H, FAR_STEPS, FAR_W, REACH};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// tiles that may differ from the land as it was made
const CHANGES_MAX: usize = 1_000_000;
/// a house further than this from any road gets no path
const FAR_OUT: i32 = 160;
const CLOSED_MAX: usize = 100;

type Spot = (i32, i32);
/// Where it was, and what was there before.
type Was = Vec<(i32, i32, u8)>;

/// How the land beyond a room was made.
#[derive(Serialize, Deserialize, Clone)]
pub struct Endless {
    seed: u64,
    kind: u32,
    /// what counts as its middle
    x: i32,
    y: i32,
}

/// A house, and what to put back when it goes.
#[derive(Serialize, Deserialize, Clone)]
pub struct Built {
    pub house: House,
    #[serde(default)]
    was: Was,
    #[serde(default)]
    path: Was,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Village {
    x: i32,
    y: i32,
    /// the roads that were there before any house
    road: Vec<Spot>,
}

/// What people changed: for each square of land, tile by tile.
#[derive(Default, Clone)]
pub struct Wild {
    squares: HashMap<Spot, BTreeMap<u16, u8>>,
    count: usize,
    pub changed: bool,
}

fn square(x: i32, y: i32) -> (Spot, u16) {
    ((x.div_euclid(CHUNK), y.div_euclid(CHUNK)), (y.rem_euclid(CHUNK) * CHUNK + x.rem_euclid(CHUNK)) as u16)
}

impl Wild {
    fn get(&self, x: i32, y: i32) -> Option<u8> {
        let (s, i) = square(x, y);
        self.squares.get(&s)?.get(&i).copied()
    }
    fn set(&mut self, x: i32, y: i32, t: Option<u8>) {
        let (s, i) = square(x, y);
        self.changed = true;
        match t {
            Some(t) => self.count += self.squares.entry(s).or_default().insert(i, t).is_none() as usize,
            None => {
                if let Some(q) = self.squares.get_mut(&s) {
                    self.count -= q.remove(&i).is_some() as usize;
                    if q.is_empty() {
                        self.squares.remove(&s);
                    }
                }
            }
        }
    }
    fn write(&self) -> String {
        let m: BTreeMap<String, String> = self.squares.iter().map(|((x, y), q)| (format!("{x},{y}"), q.iter().map(|(i, t)| format!("{i:03x}{t:x}")).collect())).collect();
        serde_json::to_string(&m).unwrap_or_default()
    }
    fn read(s: &str) -> Option<Wild> {
        let m: BTreeMap<String, String> = serde_json::from_str(s).ok()?;
        let mut w = Wild::default();
        for (k, v) in m {
            let (x, y) = k.split_once(',')?;
            let at = (x.parse().ok()?, y.parse().ok()?);
            if v.len() % 4 != 0 || !v.is_ascii() {
                return None;
            }
            let mut q = BTreeMap::new();
            for i in (0..v.len()).step_by(4) {
                let (i, t) = (u16::from_str_radix(&v[i..i + 3], 16).ok()?, u8::from_str_radix(&v[i + 3..i + 4], 16).ok()?);
                if i as i32 >= CHUNK * CHUNK || t >= TILE_COUNT {
                    return None;
                }
                q.insert(i, t);
            }
            w.count += q.len();
            w.squares.insert(at, q);
        }
        Some(w)
    }
}

impl Room {
    fn inside(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h
    }
    /// What lies outside the walls of the first map.
    pub fn beyond(&self, x: i32, y: i32) -> Option<u8> {
        let l = self.land.as_ref()?;
        if let Some(t) = self.wild.get(x, y) {
            return Some(t);
        }
        let (rx, ry) = (x.checked_sub(l.x)?, y.checked_sub(l.y)?);
        (rx.unsigned_abs() < land::EDGE as u32 && ry.unsigned_abs() < land::EDGE as u32).then(|| land::land(l.seed, rx, ry))
    }
    /// Change a tile. False if there is none, or no room to remember it.
    pub fn set_tile(&mut self, x: i32, y: i32, t: u8) -> bool {
        if self.inside(x, y) {
            let i = (y * self.w + x) as usize;
            self.map[i] = t;
            return true;
        }
        let Some(l) = &self.land else { return false };
        let (Some(rx), Some(ry)) = (x.checked_sub(l.x), y.checked_sub(l.y)) else { return false };
        if rx.unsigned_abs() >= land::EDGE as u32 || ry.unsigned_abs() >= land::EDGE as u32 {
            return false;
        }
        // back to how it was: nothing to remember
        if land::land(l.seed, rx, ry) == t {
            self.wild.set(x, y, None);
        } else if self.wild.count >= CHANGES_MAX && self.wild.get(x, y).is_none() {
            return false;
        } else {
            self.wild.set(x, y, Some(t));
        }
        true
    }
    /// What is here when nobody painted anything.
    pub fn plain(&self, x: i32, y: i32, outdoors: bool) -> u8 {
        if !outdoors {
            return if x == 0 || y == 0 || x == self.w - 1 || y == self.h - 1 { T_WALL } else { T_FLOOR };
        }
        match &self.land {
            Some(l) if !self.inside(x, y) => match (x.checked_sub(l.x), y.checked_sub(l.y)) {
                (Some(a), Some(b)) => land::land(l.seed, a, b),
                _ => T_WATER,
            },
            _ => T_GRASS,
        }
    }
    fn chunk(&self, cx: i32, cy: i32) -> String {
        let (x0, y0) = (cx * CHUNK, cy * CHUNK);
        hex(&(0..CHUNK * CHUNK).map(|i| self.tile(x0 + i % CHUNK, y0 + i / CHUNK).unwrap_or(T_WATER)).collect::<Vec<u8>>())
    }
}

/// How hard it is to lead a road over a tile, if it can be done.
fn toll(t: u8) -> Option<u32> {
    match t {
        T_PATH => Some(2),
        T_GRASS | T_FLOWERS | T_SAND => Some(5),
        T_TREE => Some(11),
        T_WATER => Some(26),
        _ => None,
    }
}

impl State {
    fn land_file(&self) -> PathBuf {
        self.path.with_extension("land")
    }
    pub fn load_land(&mut self) -> Result<(), String> {
        let p = self.land_file();
        let main = self.world.rooms.get_mut(MAIN).unwrap();
        if main.land.is_none() {
            return Ok(());
        }
        if main.land.as_ref().is_some_and(|l| l.kind != land::KIND) {
            return Err("its land was made by a newer version of dialtoned. Update this one".into());
        }
        match std::fs::read_to_string(&p) {
            Ok(s) => main.wild = Wild::read(&s).ok_or_else(|| format!("{} is damaged", p.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", p.display())),
        }
        Ok(())
    }
    pub fn save_land(&mut self) {
        let p = self.land_file();
        let main = self.world.rooms.get_mut(MAIN).unwrap();
        if main.wild.changed {
            match homes::put(&p, &main.wild.write()) {
                Ok(()) => main.wild.changed = false,
                Err(e) => eprintln!("could not save the land: {e}"),
            }
        }
    }

    /// Take away the edge of the main room, so that one can walk on.
    pub fn open_up(&mut self) {
        let seed = loop {
            let s = u64::from_str_radix(&nonce()[..13], 16).unwrap_or(1995);
            if land::good_start(s) {
                break s;
            }
        };
        let main = self.world.rooms.get_mut(MAIN).unwrap();
        let (sx, sy) = main.spawn_point();
        let (w, h) = (main.w, main.h);
        for i in 0..w * h {
            let (x, y) = (i % w, i / w);
            let edge = x == 0 || y == 0 || x == w - 1 || y == h - 1;
            // some trees stay, or the line would still be seen
            if edge && main.map[i as usize] == T_TREE && (x * 7 + y * 13 + (seed % 97) as i32) % 5 != 0 {
                main.map[i as usize] = T_GRASS;
            }
        }
        main.land = Some(Endless { seed, kind: land::KIND, x: sx, y: sy });
        main.wild = Wild { changed: true, ..Wild::default() };
        self.found_village();
        self.save();
    }

    // ---- what people see ----

    fn middle(&self, id: u32) -> Spot {
        let p = &self.clients[&id].player;
        (p.x.div_euclid(CHUNK), p.y.div_euclid(CHUNK))
    }
    /// Someone came into the main room: tell them there is no end to it.
    pub fn land_for(&mut self, id: u32) {
        let c = &self.clients[&id];
        if c.room != MAIN || c.ver < 4 || self.world.rooms[MAIN].land.is_none() {
            return;
        }
        self.clients.get_mut(&id).unwrap().land_at = None;
        self.tell(id, &S2C::Land);
        self.tell(id, &S2C::Houses { houses: self.houses() });
        self.walked(id);
    }
    /// Send the squares of land that came into reach.
    pub fn walked(&mut self, id: u32) {
        let c = &self.clients[&id];
        if c.room != MAIN || c.ver < 4 || self.world.rooms[MAIN].land.is_none() {
            return;
        }
        let (now, old) = (self.middle(id), c.land_at);
        if old == Some(now) {
            return;
        }
        for cy in now.1 - REACH..=now.1 + REACH {
            for cx in now.0 - REACH..=now.0 + REACH {
                if old.is_some_and(|o| (o.0 - cx).abs() <= REACH && (o.1 - cy).abs() <= REACH) {
                    continue;
                }
                self.tell(id, &S2C::Chunk { cx, cy, tiles: self.world.rooms[MAIN].chunk(cx, cy) });
            }
        }
        self.clients.get_mut(&id).unwrap().land_at = Some(now);
        self.field_near(id);
    }
    /// Many tiles changed at once: show whoever has those squares.
    fn show_spots(&self, spots: impl Iterator<Item = Spot>) {
        let all: Vec<Spot> = spots.collect();
        let main = &self.world.rooms[MAIN];
        let squares: HashSet<Spot> = all.iter().map(|(x, y)| square(*x, *y).0).collect();
        for (cx, cy) in squares {
            let m = S2C::Chunk { cx, cy, tiles: main.chunk(cx, cy) };
            for c in self.clients.values().filter(|c| c.room == MAIN && c.land_at.is_some_and(|l| (l.0 - cx).abs() <= REACH && (l.1 - cy).abs() <= REACH)) {
                self.tell(c.player.id, &m);
            }
        }
        // those who only know the first map
        for (x, y) in all.into_iter().filter(|(x, y)| main.inside(*x, *y)) {
            let m = S2C::Tile { x, y, tile: main.tile(x, y).unwrap_or(0) };
            for c in self.clients.values().filter(|c| c.room == MAIN && c.land_at.is_none()) {
                self.tell(c.player.id, &m);
            }
        }
    }
    pub fn far(&self, id: u32, step: i32) {
        let c = &self.clients[&id];
        if c.room != MAIN || !FAR_STEPS.contains(&step) {
            return;
        }
        let r = &self.world.rooms[MAIN];
        let (x, y) = (c.player.x.saturating_sub(FAR_W / 2 * step), c.player.y.saturating_sub(FAR_H / 2 * step));
        let tiles: Vec<u8> = (0..FAR_W * FAR_H).map(|i| r.tile(x.saturating_add(i % FAR_W * step), y.saturating_add(i / FAR_W * step)).unwrap_or(T_WATER)).collect();
        self.tell(id, &S2C::Far { step, x, y, tiles: hex(&tiles) });
    }
    fn lit(&self, room: &str) -> bool {
        self.clients.values().any(|c| c.sock.is_some() && c.room.split('/').next() == Some(room))
    }
    fn houses(&self) -> Vec<House> {
        self.world.houses.iter().map(|b| House { lit: self.lit(&b.house.room), ..b.house.clone() }).collect()
    }
    pub fn show_houses(&self) {
        let m = S2C::Houses { houses: self.houses() };
        for c in self.clients.values().filter(|c| c.room == MAIN && c.ver >= 4) {
            self.tell(c.player.id, &m);
        }
        self.cast(MAIN, &S2C::Doors { doors: self.world.rooms[MAIN].door_list() });
    }
    /// Light and put out windows as people come and go.
    pub fn mind_lights(&mut self) {
        let lit: HashSet<String> = self.world.houses.iter().map(|b| &b.house.room).filter(|r| self.lit(r)).cloned().collect();
        for room in lit.symmetric_difference(&self.lights) {
            let m = S2C::HouseLit { room: room.clone(), lit: lit.contains(room) };
            for c in self.clients.values().filter(|c| c.room == MAIN && c.ver >= 4) {
                self.tell(c.player.id, &m);
            }
        }
        self.lights = lit;
    }

    // ---- roads ----

    /// Everything in the main room that a road or house can't go over.
    fn in_the_way(&self) -> HashSet<Spot> {
        let r = &self.world.rooms[MAIN];
        let mut s: HashSet<Spot> = r.items.iter().map(|i| (i.x, i.y)).chain(r.doors.iter().map(|d| (d.x, d.y))).chain(r.portals.iter().map(|p| (p.x, p.y))).collect();
        for f in &r.furniture {
            let (w, h) = self.def(&f.kind).map_or((1, 1), |d| (d.w, d.h));
            s.extend((0..h).flat_map(|b| (0..w).map(move |a| (f.x + a, f.y + b))));
        }
        for b in &self.world.houses {
            let h = &b.house;
            s.extend((0..h.h).flat_map(|b| (0..h.w).map(move |a| (h.x + a, h.y + b))));
        }
        s
    }
    /// All paths that lead to where people arrive.
    fn roads(&self) -> HashSet<Spot> {
        let r = &self.world.rooms[MAIN];
        let start = r.spawn_point();
        let known: HashSet<Spot> = self.world.village.iter().flat_map(|v| v.road.iter().copied()).chain(self.world.houses.iter().flat_map(|b| b.path.iter().map(|p| (p.0, p.1)))).filter(|(x, y)| r.tile(*x, *y) == Some(T_PATH)).collect();
        let on = |s: &Spot| known.contains(s) || (r.inside(s.0, s.1) && r.tile(s.0, s.1) == Some(T_PATH));
        let mut seen = HashSet::from([start]);
        let mut q = vec![start];
        while let Some((x, y)) = q.pop() {
            for n in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if on(&n) && seen.insert(n) {
                    q.push(n);
                }
            }
        }
        seen
    }
    /// The easiest way from a place to any of `to`, round what is in the way.
    fn way(&self, from: Spot, to: &HashSet<Spot>, not: &HashSet<Spot>) -> Option<Vec<Spot>> {
        let near = to.iter().copied().min_by_key(|t| (t.0 - from.0).abs() + (t.1 - from.1).abs())?;
        if (near.0 - from.0).abs().max((near.1 - from.1).abs()) > FAR_OUT {
            return None;
        }
        let r = &self.world.rooms[MAIN];
        const ROOM: i32 = 36;
        let (x0, y0) = (near.0.min(from.0) - ROOM, near.1.min(from.1) - ROOM);
        let (w, h) = ((near.0 - from.0).abs() + 2 * ROOM + 1, (near.1 - from.1).abs() + 2 * ROOM + 1);
        let i = |s: Spot| ((s.1 - y0) * w + s.0 - x0) as usize;
        let mut best = vec![u32::MAX; (w * h) as usize];
        let mut back = vec![from; (w * h) as usize];
        let mut q = BinaryHeap::from([Reverse((0u32, from))]);
        best[i(from)] = 0;
        while let Some(Reverse((cost, at))) = q.pop() {
            if cost > best[i(at)] {
                continue;
            }
            if to.contains(&at) {
                let (mut v, mut p) = (vec![at], at);
                while p != from {
                    p = back[i(p)];
                    v.push(p);
                }
                v.reverse();
                return Some(v);
            }
            for n in [(at.0 + 1, at.1), (at.0 - 1, at.1), (at.0, at.1 + 1), (at.0, at.1 - 1)] {
                if n.0 < x0 || n.1 < y0 || n.0 >= x0 + w || n.1 >= y0 + h || not.contains(&n) {
                    continue;
                }
                let Some(t) = r.tile(n.0, n.1).and_then(toll) else { continue };
                // what somebody painted is left alone, water and all
                if t > 2 && r.wild.get(n.0, n.1).is_some() {
                    continue;
                }
                if cost + t < best[i(n)] {
                    best[i(n)] = cost + t;
                    back[i(n)] = at;
                    q.push(Reverse((cost + t, n)));
                }
            }
        }
        None
    }
    /// Make tiles into road. Gives back what was there.
    fn lay(&mut self, spots: impl IntoIterator<Item = Spot>, not: &HashSet<Spot>) -> Was {
        let main = self.world.rooms.get_mut(MAIN).unwrap();
        let mut was = vec![];
        for (x, y) in spots {
            let Some(t) = main.tile(x, y) else { continue };
            if t != T_PATH && toll(t).is_some() && !not.contains(&(x, y)) && main.set_tile(x, y, T_PATH) {
                was.push((x, y, t));
            }
        }
        was
    }

    /// Choose a place for the village not far from the start, make its green
    /// and the road there.
    fn found_village(&mut self) {
        let r = &self.world.rooms[MAIN];
        let start = r.spawn_point();
        // with the square, the village is round the start, and the four
        // roads go on a little into the open
        if r.furniture.iter().any(|f| f.kind == "dial") {
            let (w, h, not) = (r.w, r.h, self.in_the_way());
            let out: Vec<Spot> = (0..12).flat_map(|k| (-1..=1).flat_map(move |s| [(-1 - k, start.1 + s), (w + k, start.1 + s), (start.0 + s, h + k), (start.0 + s, -1 - k)])).collect();
            self.lay(out.iter().copied(), &not);
            let main = &self.world.rooms[MAIN];
            let road = out.into_iter().filter(|s| main.tile(s.0, s.1) == Some(T_PATH)).collect();
            self.world.village = Some(Village { x: start.0, y: start.1, road });
            return;
        }
        let good = |cx: i32, cy: i32| {
            let mut n = 0;
            for y in (-33..=33).step_by(3) {
                for x in (-45..=45).step_by(3) {
                    n += match r.tile(cx + x, cy + y) { Some(T_GRASS | T_FLOWERS | T_SAND) => 3, Some(T_TREE) => 2, Some(T_PATH) => 1, _ => -4 };
                }
            }
            n
        };
        let (cx, cy) = (0..16).flat_map(|a| [62.0f32, 84.0].map(|d| (start.0 + ((a as f32 * 0.3927).cos() * d * 1.15) as i32, start.1 + ((a as f32 * 0.3927).sin() * d) as i32))).max_by_key(|c| good(c.0, c.1)).unwrap();
        let not = self.in_the_way();
        let main = self.world.rooms.get_mut(MAIN).unwrap();
        // a green with a path round it
        for y in cy - 5..=cy + 6 {
            for x in cx - 7..=cx + 8 {
                let ring = (x == cx - 6 || x == cx + 7) && (cy - 4..=cy + 5).contains(&y) || (y == cy - 4 || y == cy + 5) && (cx - 6..=cx + 7).contains(&x);
                let flower = (x * 5 + y * 3).rem_euclid(17) == 0;
                main.set_tile(x, y, if ring { T_PATH } else if flower { T_FLOWERS } else { T_GRASS });
            }
        }
        let mut n = main.furniture.iter().map(|f| f.id).max().unwrap_or(0);
        for (kind, x, y) in [("fountain", cx, cy), ("bench", cx - 4, cy), ("bench", cx + 4, cy), ("streetlamp", cx - 5, cy - 3), ("streetlamp", cx + 6, cy - 3), ("streetlamp", cx - 5, cy + 4), ("streetlamp", cx + 6, cy + 4)] {
            n += 1;
            main.furniture.push(Furn { id: n, kind: kind.into(), x, y, flip: false });
        }
        let mut road: Vec<Spot> = (cx - 6..=cx + 7).flat_map(|x| [(x, cy - 4), (x, cy + 5)]).chain((cy - 4..=cy + 5).flat_map(|y| [(cx - 6, y), (cx + 7, y)])).collect();
        // the main road, two tiles wide, from the nearest corner of the ring
        let from = road.iter().copied().min_by_key(|s| (s.0 - start.0).abs() + (s.1 - start.1).abs()).unwrap();
        let to = self.roads();
        if let Some(way) = self.way(from, &to, &not) {
            let wide: Vec<Spot> = way.iter().flat_map(|(x, y)| [(*x, *y), (x + 1, *y), (*x, y + 1)]).collect();
            self.lay(wide.iter().copied(), &not);
            let main = self.world.rooms.get_mut(MAIN).unwrap();
            road.extend(wide.into_iter().filter(|(x, y)| main.tile(*x, *y) == Some(T_PATH)));
            // lamps to find it by at night, beside it and never on it
            for s in way.iter().skip(8).step_by(14).take(12) {
                if let Some((x, y)) = [(0, -1), (-1, 0), (0, 2), (2, 0)].iter().map(|(a, b)| (s.0 + a, s.1 + b)).find(|(x, y)| matches!(main.tile(*x, *y), Some(T_GRASS | T_FLOWERS)) && !not.contains(&(*x, *y))) {
                    n += 1;
                    main.furniture.push(Furn { id: n, kind: "streetlamp".into(), x, y, flip: false });
                }
            }
        }
        road.sort();
        road.dedup();
        self.world.village = Some(Village { x: cx, y: cy, road });
        self.settle(MAIN);
    }

    // ---- houses ----

    /// Why a house can't stand somewhere, if it can't. `mine` is the home
    /// whose house may move over its own old place.
    pub fn no_house_at(&self, x: i32, y: i32, mine: &str, builds: bool) -> Option<&'static str> {
        self.no_plot(x, y, mine, builds, &self.in_the_way())
    }
    fn no_plot(&self, x: i32, y: i32, mine: &str, builds: bool, not: &HashSet<Spot>) -> Option<&'static str> {
        let r = &self.world.rooms[MAIN];
        let old = self.world.houses.iter().find(|b| b.house.room == mine);
        let own = |s: &Spot| old.is_some_and(|b| b.house.covers(s.0, s.1));
        if x.unsigned_abs() > land::EDGE as u32 - 1000 || y.unsigned_abs() > land::EDGE as u32 - 1000 {
            return Some("That is too close to the end of the land.");
        }
        // a tile free all round, and two in front
        for ty in y - 1..y + HOUSE_H + 2 {
            for tx in x - 1..x + HOUSE_W + 1 {
                let s = (tx, ty);
                let under = tx >= x && tx < x + HOUSE_W && ty >= y && ty < y + HOUSE_H;
                if own(&s) {
                    continue;
                }
                if not.contains(&s) {
                    return Some("Something is standing too close.");
                }
                if !builds && self.world.closed.iter().any(|c| (c.0 - tx).pow(2) + (c.1 - ty).pow(2) <= c.2 * c.2) {
                    return Some("The owner of this world keeps that place free.");
                }
                if !builds && r.inside(tx, ty) {
                    return Some("That is too close to where people arrive. Go a little further out.");
                }
                let t = r.tile(tx, ty);
                if under {
                    if !matches!(t, Some(T_GRASS | T_FLOWERS | T_SAND | T_TREE)) {
                        return Some("A house needs open ground, off the paths and out of the water.");
                    }
                    if !builds && r.wild.get(tx, ty).is_some() {
                        return Some("Somebody has built there.");
                    }
                } else if matches!(t, None | Some(T_WALL)) {
                    return Some("Something is standing too close.");
                }
            }
        }
        let front = (x + HOUSE_DOOR, y + HOUSE_H);
        if r.tile(front.0, front.1) == Some(T_WATER) {
            return Some("Its door would open into the water.");
        }
        // nobody should find themselves inside a wall
        self.clients.values().any(|c| c.room == MAIN && c.player.x >= x && c.player.x < x + HOUSE_W && c.player.y >= y && c.player.y < y + HOUSE_H).then_some("Somebody is standing there.")
    }
    /// A free plot in the village, the nearest to its green.
    fn plot(&self) -> Option<Spot> {
        let v = self.world.village.as_ref()?;
        let not = self.in_the_way();
        for ring in 1..40i32 {
            let mut round: Vec<Spot> = (-ring..=ring).flat_map(|b| (-ring..=ring).map(move |a| (a, b))).filter(|(a, b)| a.abs().max(b.abs()) == ring).collect();
            round.sort_by_key(|(a, b)| (a * a * 12 + b * b * 9, *b, *a));
            for (a, b) in round {
                // every other row a little to the side, as if it had grown
                let (x, y) = (v.x - 3 + a * 11 + (b.rem_euclid(2)) * 4, v.y - 2 + b * 10 + if b > 0 { 1 } else { -1 });
                let green = x < v.x + 9 && x + HOUSE_W > v.x - 7 && y < v.y + 8 && y + HOUSE_H + 1 > v.y - 5;
                if !green && self.no_plot(x, y, "", false, &not).is_none() {
                    return Some((x, y));
                }
            }
        }
        None
    }

    /// Put up a house and lead a path to it. True if there is a path.
    pub fn build_house(&mut self, name: &str, at: Option<Spot>, walls: u8, roof: u8) -> Result<bool, &'static str> {
        let (x, y) = at.or_else(|| self.plot()).ok_or("There was no free plot in the village, so it has no house. You can choose a place yourself.")?;
        let main = self.world.rooms.get_mut(MAIN).unwrap();
        let mut was = vec![];
        for ty in y..y + HOUSE_H {
            for tx in x..x + HOUSE_W {
                was.push((tx, ty, main.tile(tx, ty).unwrap_or(T_GRASS)));
                let door = (tx, ty) == (x + HOUSE_DOOR, y + HOUSE_H - 1);
                if !main.set_tile(tx, ty, if door { T_FLOOR } else { T_WALL }) {
                    for (a, b, t) in was {
                        main.set_tile(a, b, t);
                    }
                    return Err("This world's land has as many changes as it can hold, so it has no house.");
                }
            }
        }
        main.doors.push(DoorDef { x: x + HOUSE_DOOR, y: y + HOUSE_H - 1, to: name.into(), tx: 0, ty: 0, stairs: 0, wall: false });
        let front = (x + HOUSE_DOOR, y + HOUSE_H);
        self.world.houses.push(Built { house: House { room: name.into(), x, y, w: HOUSE_W, h: HOUSE_H, door: HOUSE_DOOR, walls, roof, lit: false }, was, path: vec![] });
        let not = self.in_the_way();
        let roads = self.roads();
        let way = self.way(front, &roads, &not);
        let path = way.map(|w| self.lay(w, &not));
        let joined = path.is_some();
        let b = self.world.houses.last_mut().unwrap();
        b.path = path.unwrap_or_default();
        let spots: Vec<Spot> = b.was.iter().chain(&b.path).map(|w| (w.0, w.1)).collect();
        self.show_spots(spots.into_iter());
        Ok(joined)
    }

    /// Take a house away: the ground comes back, and so do those parts of
    /// its path that lead to nobody else.
    pub fn pull_down(&mut self, name: &str) {
        let Some(i) = self.world.houses.iter().position(|b| b.house.room == name) else { return };
        let gone = self.world.houses.remove(i);
        let main = self.world.rooms.get_mut(MAIN).unwrap();
        main.doors.retain(|d| d.to != name);
        let mut shown: Vec<Spot> = vec![];
        for (x, y, t) in gone.was {
            main.set_tile(x, y, t);
            shown.push((x, y));
        }
        // from the start along all paths, noting how each was reached; then
        // back from every other door
        let start = main.spawn_point();
        let laid: HashSet<Spot> = gone.path.iter().map(|p| (p.0, p.1)).chain(self.world.houses.iter().flat_map(|b| b.path.iter().map(|p| (p.0, p.1)))).chain(self.world.village.iter().flat_map(|v| v.road.iter().copied())).collect();
        let main = &self.world.rooms[MAIN];
        let mut back: HashMap<Spot, Spot> = HashMap::from([(start, start)]);
        let mut q = VecDeque::from([start]);
        while let Some((x, y)) = q.pop_front() {
            for n in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if !back.contains_key(&n) && main.tile(n.0, n.1) == Some(T_PATH) && (laid.contains(&n) || main.inside(n.0, n.1)) {
                    back.insert(n, (x, y));
                    q.push_back(n);
                }
            }
        }
        let mut used: HashSet<Spot> = self.world.village.iter().flat_map(|v| v.road.iter().copied()).collect();
        for b in &self.world.houses {
            let mut s = (b.house.x + b.house.door, b.house.y + b.house.h);
            while let Some(p) = back.get(&s) {
                if !used.insert(s) && !laid.contains(&s) || *p == s {
                    break;
                }
                s = *p;
            }
        }
        // a path that stays belongs to someone who still uses it
        let mut keep = vec![];
        let main = self.world.rooms.get_mut(MAIN).unwrap();
        for (x, y, t) in gone.path {
            if used.contains(&(x, y)) {
                keep.push((x, y, t));
            } else if main.tile(x, y) == Some(T_PATH) {
                main.set_tile(x, y, t);
                shown.push((x, y));
            }
        }
        if let (Some(b), false) = (self.world.houses.iter_mut().find(|b| !b.path.is_empty()), keep.is_empty()) {
            b.path.extend(keep);
        }
        self.show_spots(shown.into_iter());
    }
    pub fn in_a_house(&self, x: i32, y: i32) -> bool {
        self.world.houses.iter().any(|b| b.house.covers(x, y))
    }

    /// Give a world from before the square one, where people arrive.
    fn make_square(&mut self, id: u32, sure: bool) {
        let r = &self.world.rooms[MAIN];
        let (cx, cy) = (r.w / 2, r.h / 2);
        if r.furniture.iter().any(|f| f.kind == "dial") {
            return self.info(id, "This world has its square already.");
        }
        if r.w < 40 || r.h < 30 {
            return self.info(id, "The first map of this world is too small for a square.");
        }
        let spots: Vec<(Spot, u8)> = (0..r.h).flat_map(|y| (0..r.w).map(move |x| (x, y))).filter_map(|(x, y)| square_tile(x - cx, y - cy).map(|t| ((x, y), t))).collect();
        // roads and lawns may pass under things; the middle may not
        let solid: HashSet<Spot> = spots.iter().map(|s| s.0).filter(|(x, y)| (x - cx).abs() <= 9 && (y - cy).abs() <= 6).collect();
        let taken = r.doors.iter().filter(|d| d.to != "house").map(|d| (d.x, d.y, d.to.clone())).chain(r.portals.iter().map(|p| (p.x, p.y, p.label.clone()))).find(|d| solid.contains(&(d.0, d.1)) || spots.iter().any(|(s, t)| *s == (d.0, d.1) && *t == T_PATH));
        if let Some((x, y, name)) = taken {
            return self.info(id, &format!("The way to {name}, at {x} {y}, is where the square would be. Move it first."));
        }
        if let Some(b) = self.world.houses.iter().find(|b| spots.iter().any(|(s, _)| b.house.covers(s.0, s.1))) {
            return self.info(id, &format!("The house of {} stands where the square would be. Move it first.", b.house.room));
        }
        // worlds used to begin with a house, right where the square goes
        let house = self.world.rooms.get("house").filter(|_| r.doors.iter().any(|d| d.to == "house"));
        if house.is_some_and(|h| h.doors.iter().any(|d| d.to != MAIN)) {
            return self.info(id, "Other rooms lead off the first house, and the square goes where it stands. Take those doors away first (/undoor).");
        }
        if !sure {
            return self.info(id, "This lays a paved square where people arrive, with a board of homes, a map, phone boxes and four roads out. What was built or put down in the middle goes, and so does the first house with all that is in it. Other rooms, homes and paths stay. Make a backup first (dialtone-world backup, or the web page), then: /square yes");
        }
        // it stood round its door, wherever the map has grown since
        let had = house.and_then(|_| r.doors.iter().find(|d| d.to == "house")).map(|d| (d.x, d.y));
        if had.is_some() {
            for id in self.clients.values().filter(|c| c.room == "house").map(|c| c.player.id).collect::<Vec<_>>() {
                self.enter(id, MAIN, cx, cy);
            }
            self.drop_room("house");
        }
        let main = self.world.rooms.get_mut(MAIN).unwrap();
        if let Some((dx, dy)) = had {
            main.doors.retain(|d| d.to != "house");
            for (x, y) in (dy - 5..=dy).flat_map(|y| (dx - 3..dx + 5).map(move |x| (x, y))) {
                if matches!(main.tile(x, y), Some(T_WALL | T_FLOOR)) {
                    main.set_tile(x, y, T_GRASS);
                }
            }
        }
        for ((x, y), t) in &spots {
            // no path that somebody uses is grown over
            let soft = matches!(*t, T_GRASS | T_FLOWERS | T_TREE);
            if !(soft && main.tile(*x, *y) == Some(T_PATH)) {
                main.set_tile(*x, *y, *t);
            }
        }
        main.furniture.retain(|f| !solid.contains(&(f.x, f.y)) && !solid.contains(&(f.x + 1, f.y)) && !spots.iter().any(|(s, t)| *s == (f.x, f.y) && *t == T_PATH));
        for (n, i) in main.items.iter_mut().filter(|i| solid.contains(&(i.x, i.y))).enumerate() {
            // along the edges, one beside the other
            (i.x, i.y) = (cx - 7 + n as i32 % 15, if n / 15 % 2 == 0 { cy + 5 } else { cy - 5 });
        }
        let mut n = main.furniture.iter().map(|f| f.id).max().unwrap_or(0);
        for (kind, dx, dy) in square_pieces() {
            n += 1;
            main.furniture.push(Furn { id: n, kind: kind.into(), x: cx + dx, y: cy + dy, flip: false });
        }
        self.settle(MAIN);
        let start = self.world.rooms[MAIN].spawn_point();
        for id in self.clients.values().filter(|c| c.room == MAIN && c.sock.is_some()).map(|c| c.player.id).collect::<Vec<_>>() {
            self.enter(id, MAIN, start.0, start.1);
        }
        self.info(id, "The square is laid.");
        self.save();
    }

    pub fn land_command(&mut self, id: u32, verb: &str, rest: &str) {
        let (x, y) = { let p = &self.clients[&id].player; (p.x, p.y) };
        match verb {
            "endless" => {
                if self.world.rooms[MAIN].land.is_some() {
                    return self.info(id, "The land outside has no end already.");
                }
                self.open_up();
                for (id, x, y) in self.clients.values().filter(|c| c.room == MAIN && c.sock.is_some()).map(|c| (c.player.id, c.player.x, c.player.y)).collect::<Vec<_>>() {
                    self.enter(id, MAIN, x, y);
                }
                self.info(id, "There is no fence any more: one can walk on for 50 million tiles each way. A road leads to a village green, where people's houses will go.");
            }
            "warp" => {
                let n: Vec<i32> = rest.split_whitespace().filter_map(|s| s.trim_matches(',').parse().ok()).collect();
                let r = &self.world.rooms[MAIN];
                // the nearest place there to stand
                let to = match n[..] {
                    [x, y] if r.tile(x, y).is_some() => (0..80i32).flat_map(|d| (-d..=d).flat_map(move |a| [(a, -d), (a, d), (-d, a), (d, a)])).map(|(a, b)| (x + a, y + b)).find(|(x, y)| r.free(*x, *y)),
                    _ => return self.info(id, "Usage: /warp X Y - the start is near 20 15, and the land ends 50000000 away."),
                };
                match to {
                    Some((x, y)) => self.enter(id, MAIN, x, y),
                    None => self.info(id, "There is only water there."),
                }
            }
            "square" => self.make_square(id, rest == "yes"),
            _ => {
                if self.clients[&id].room != MAIN {
                    return self.info(id, "Stand outside, in the middle of the place to keep free.");
                }
                match rest.parse::<i32>() {
                    Ok(0) => {
                        let n = self.world.closed.len();
                        self.world.closed.retain(|c| (c.0 - x).pow(2) + (c.1 - y).pow(2) > c.2 * c.2);
                        let gone = n - self.world.closed.len();
                        self.info(id, if gone > 0 { "Visitors can put houses here again." } else { "This place isn't kept free." });
                    }
                    Ok(r) if (1..=200).contains(&r) && self.world.closed.len() < CLOSED_MAX => {
                        self.world.closed.push((x, y, r));
                        self.info(id, &format!("Visitors can't put houses within {r} tiles of here. Paths may still pass. /nobuild 0 here undoes it."));
                    }
                    _ => return self.info(id, "Usage: /nobuild TILES keeps the ground round you free of visitors' houses, up to 200 tiles. /nobuild 0 undoes it."),
                }
                self.save();
            }
        }
    }
}
