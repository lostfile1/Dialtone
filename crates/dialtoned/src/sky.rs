//! What is over the world and beyond its edges: the time of day, the
//! weather, and land to walk about on.

use super::*;
use proto::sky::{Season, Weather, DAY_MINUTES};

/// the longest side of a room
pub const SIDE_MAX: i32 = 200;
/// how long a minute of a quick day takes; a whole day is two hours
const QUICK: u64 = 5000;

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub enum Clock {
    /// a day goes by in two hours
    #[default]
    Quick,
    /// as on the server's own clock
    Real,
    Still(u16),
}

#[derive(Serialize, Deserialize, Default)]
pub struct Sky {
    #[serde(default)]
    clock: Clock,
    /// always this, or what the day brings
    #[serde(default)]
    weather: Option<Weather>,
    #[serde(default)]
    year: Year,
}

/// How the seasons go by.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub enum Year {
    /// one a day, so a year takes four days
    #[default]
    Quick,
    /// as on the calendar
    Real,
    Still(Season),
}

fn millis() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Minute, day of the year, and the days since 1970, by the clock on the
/// wall here.
fn local() -> (u16, i32, i64) {
    let t = now() as libc::time_t;
    // SAFETY: both point at live values of the right kind
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    };
    ((tm.tm_hour * 60 + tm.tm_min) as u16, tm.tm_yday, (t as i64 + tm.tm_gmtoff as i64).div_euclid(86_400))
}

fn mix(a: u64, b: u64) -> u64 {
    let mut h = a.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ b.wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
    h ^= h >> 29;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^ h >> 32
}

/// The weather that comes by itself: a new one every twelve minutes or so,
/// the same however often it is asked.
fn by_itself(seed: u64, ms: u64, cold: bool) -> Weather {
    match mix(seed, ms / 720_000) % 100 {
        0..=63 => Weather::Clear,
        64..=84 if cold => Weather::Snow,
        64..=84 => Weather::Rain,
        _ => Weather::Fog,
    }
}

impl State {
    pub fn seed(&self) -> u64 {
        u64::from_str_radix(&self.ident.public_hex()[..15], 16).unwrap_or(7)
    }
    pub fn weather(&self) -> Weather {
        self.world.sky.weather.unwrap_or_else(|| by_itself(self.seed(), millis(), self.season() == Season::Winter))
    }
    pub fn season(&self) -> Season {
        match self.world.sky.year {
            Year::Quick => Season::ALL[local().2.rem_euclid(4) as usize],
            Year::Real => Season::on(local().1),
            Year::Still(s) => s,
        }
    }
    pub fn time(&self) -> (u16, u32) {
        match self.world.sky.clock {
            Clock::Quick => ((millis() / QUICK % DAY_MINUTES as u64) as u16, QUICK as u32),
            Clock::Real => (local().0, 60_000),
            Clock::Still(m) => (m % DAY_MINUTES, 0),
        }
    }
    pub fn time_words(&self) -> String {
        let (m, _) = self.time();
        format!("{}:{:02}", m / 60, m % 60)
    }
    pub fn outdoors(&self, room: &str) -> bool {
        self.world.rooms.get(room).is_some_and(|r| r.outdoors.unwrap_or(room == MAIN))
    }
    pub fn sky_for(&self, id: u32) {
        let c = &self.clients[&id];
        // the first version would hang up on a message it doesn't know
        if c.ver < 3 {
            return;
        }
        let (minute, pace) = self.time();
        self.tell(id, &S2C::Sky { outdoors: self.outdoors(&c.room), minute, pace, weather: self.weather(), season: Some(self.season()) });
    }
    fn sky_changed(&mut self) {
        self.sky_shown = Some((self.weather(), self.season()));
        for id in self.clients.keys().copied().collect::<Vec<_>>() {
            self.sky_for(id);
        }
    }
    /// Tell everyone when the weather turns.
    pub fn mind_sky(&mut self) {
        if self.sky_shown != Some((self.weather(), self.season())) {
            self.sky_changed();
        }
    }

    pub fn sky_command(&mut self, id: u32, verb: &str, rest: &str) {
        let word = rest.trim().to_lowercase();
        match verb {
            "time" => {
                let clock = match word.as_str() {
                    "real" => Clock::Real,
                    "quick" | "fast" => Clock::Quick,
                    "day" | "noon" => Clock::Still(720),
                    "night" | "midnight" => Clock::Still(0),
                    "morning" | "dawn" => Clock::Still(385),
                    "evening" | "dusk" => Clock::Still(1220),
                    w => match w.split_once(':').and_then(|(h, m)| Some((h.parse::<u16>().ok()?, m.parse::<u16>().ok()?))) {
                        Some((h, m)) if h < 24 && m < 60 => Clock::Still(h * 60 + m),
                        _ => return self.info(id, &format!("It is {} here. /time quick (a day takes two hours), real (as on the server's clock), or one to stay at: day, night, morning, evening, 17:30", self.time_words())),
                    },
                };
                self.world.sky.clock = clock;
                self.info(id, &format!("It is {} here now.", self.time_words()));
            }
            "weather" => {
                self.world.sky.weather = match word.as_str() {
                    "auto" => None,
                    w => match Weather::ALL.iter().find(|x| x.name() == w) {
                        Some(x) => Some(*x),
                        None => return self.info(id, &format!("The weather here: {}. /weather clear, rain, snow or fog keeps it so; /weather auto lets it change by itself.", self.weather().name())),
                    },
                };
                self.info(id, &format!("The weather: {}.", self.weather().name()));
            }
            "season" => {
                let key = self.clients[&id].player.key.clone();
                let may = self.may(&key, "sky");
                self.world.sky.year = match word.as_str() {
                    "quick" | "auto" if may => Year::Quick,
                    "real" if may => Year::Real,
                    w => match Season::ALL.iter().find(|x| x.name() == w).filter(|_| may) {
                        Some(x) => Year::Still(*x),
                        None => {
                            let how = match self.world.sky.year {
                                Year::Quick => "A season takes a day here.",
                                Year::Real => "The seasons are those of the calendar here.",
                                Year::Still(_) => "It stays so here.",
                            };
                            let more = if may { " /season spring, summer, autumn or winter keeps it so; /season quick gives each a day, /season real follows the calendar." } else { "" };
                            return self.info(id, &format!("{} {how}{more}", proto::field::almanac(self.season(), self.weather())));
                        }
                    },
                };
                self.info(id, &proto::field::almanac(self.season(), self.weather()));
            }
            _ => {
                let room = self.clients[&id].room.clone();
                let on = !self.outdoors(&room);
                self.world.rooms.get_mut(&room).unwrap().outdoors = Some(on);
                // out there, only some may build
                for c in self.clients.values().filter(|c| c.room == room && c.sock.is_some()) {
                    self.tell(c.player.id, &self.role(c.player.id));
                }
                self.info(id, if on { "This room is under the open sky now." } else { "This room has a roof now." });
            }
        }
        self.save();
        self.sky_changed();
    }

    /// Show a room afresh to everyone in it.
    fn show_room(&mut self, room: &str) {
        for (id, x, y) in self.clients.values().filter(|c| c.room == room && c.sock.is_some()).map(|c| (c.player.id, c.player.x, c.player.y)).collect::<Vec<_>>() {
            self.enter(id, room, x, y);
        }
    }

    pub fn grow(&mut self, id: u32, rest: &str) {
        let n: Vec<i32> = rest.split(|c: char| !c.is_ascii_digit()).filter_map(|s| s.parse().ok()).collect();
        let room = self.clients[&id].room.clone();
        let (w, h) = { let r = self.room(id); (r.w, r.h) };
        if room == MAIN && self.world.rooms[MAIN].land.is_some() {
            return self.info(id, "The land out here has no end already, so there is nothing to grow.");
        }
        let [nw, nh] = n[..] else {
            return self.info(id, &format!("This room is {w} by {h}. Usage: /grow WIDTH HEIGHT, up to {SIDE_MAX} each way."));
        };
        if nw < w || nh < h || (nw, nh) == (w, h) || nw > SIDE_MAX || nh > SIDE_MAX {
            return self.info(id, &format!("A room can only get bigger: it is {w} by {h}, and {SIDE_MAX} is the most."));
        }
        let (seed, out) = (self.seed(), self.outdoors(&room));
        let r = self.room_mut(id);
        let mut map = if out { land(nw, nh, seed) } else { walls(nw, nh) };
        for y in 0..h {
            for x in 0..w {
                let t = r.map[(y * w + x) as usize];
                // the old edge on the sides that grew is opened up
                let edge = (x == w - 1 && nw > w && y > 0 && (y < h - 1 || nh > h)) || (y == h - 1 && nh > h && x > 0 && (x < w - 1 || nw > w));
                let shut = if out { T_TREE } else { T_WALL };
                map[(y * nw + x) as usize] = if edge && t == shut && !r.special(x, y) { if out { T_GRASS } else { T_FLOOR } } else { t };
            }
        }
        (r.w, r.h, r.map) = (nw, nh, map);
        self.settle(&room);
        self.save();
        self.show_room(&room);
        self.info(id, &format!("There is more room here now: {nw} by {nh}. N shows a map."));
    }

    pub fn new_land(&mut self, id: u32, rest: &str) {
        let (px, py) = { let p = &self.clients[&id].player; (p.x, p.y) };
        // the size may follow the name
        let mut words: Vec<&str> = rest.split_whitespace().collect();
        let mut size = (80, 60);
        if words.len() >= 3 {
            if let (Ok(w), Ok(h)) = (words[words.len() - 2].parse::<i32>(), words[words.len() - 1].parse::<i32>()) {
                size = (w, h);
                words.truncate(words.len() - 2);
            }
        }
        let name = clean_text(&words.join(" "), 24);
        if name.is_empty() || name == "outside" {
            return self.info(id, "Usage: /land NAME, or /land NAME WIDTH HEIGHT - stand where the way in should go.");
        }
        if self.world.rooms.contains_key(&name) {
            return self.info(id, "There is already a room with that name.");
        }
        if self.world.rooms.len() >= MAX_ROOMS {
            return self.info(id, "This world has as many rooms as it can hold.");
        }
        if !(20..=SIDE_MAX).contains(&size.0) || !(20..=SIDE_MAX).contains(&size.1) {
            return self.info(id, &format!("Each side can be 20 to {SIDE_MAX}."));
        }
        if self.room(id).special(px, py) {
            return self.info(id, "There is already a door or portal here.");
        }
        let here = self.clients[&id].room.clone();
        let (w, h) = size;
        let mut r = Room::new(w, h, land(w, h, mix(self.seed(), name.bytes().fold(7, |a, b| mix(a, b as u64)))));
        r.outdoors = Some(true);
        let (dx, dy) = (w / 2, h - 2);
        for (x, y) in (dx - 1..=dx + 1).flat_map(|x| (dy - 2..=dy).map(move |y| (x, y))) {
            r.map[(y * w + x) as usize] = T_PATH;
        }
        r.doors.push(DoorDef { x: dx, y: dy, to: here.clone(), tx: px, ty: py, stairs: 0, wall: false });
        self.world.rooms.insert(name.clone(), r);
        self.room_mut(id).doors.push(DoorDef { x: px, y: py, to: name.clone(), tx: dx, ty: dy, stairs: 0, wall: false });
        self.save();
        self.cast(&here, &S2C::Doors { doors: self.world.rooms[&here].door_list() });
        self.info(id, &format!("{name} is there, {w} by {h}. Step off and back on to go. B shapes it, N shows a map, and /grow makes it bigger."));
    }
}

pub fn walls(w: i32, h: i32) -> Vec<u8> {
    (0..w * h).map(|i| if i % w == 0 || i % w == w - 1 || i / w == 0 || i / w == h - 1 { T_WALL } else { T_FLOOR }).collect()
}

/// Smooth hills and hollows between 0 and 1.
fn swell(x: i32, y: i32, size: i32, seed: u64) -> f32 {
    let at = |cx: i32, cy: i32| (mix(seed, (cx as u64) << 32 ^ cy as u32 as u64) % 1000) as f32 / 1000.0;
    let (cx, cy) = (x.div_euclid(size), y.div_euclid(size));
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (fx, fy) = (ease(x.rem_euclid(size) as f32 / size as f32), ease(y.rem_euclid(size) as f32 / size as f32));
    let top = at(cx, cy) * (1.0 - fx) + at(cx + 1, cy) * fx;
    let low = at(cx, cy + 1) * (1.0 - fx) + at(cx + 1, cy + 1) * fx;
    top * (1.0 - fy) + low * fy
}

/// Meadows, woods and lakes with paths through them, and trees all round.
fn land(w: i32, h: i32, seed: u64) -> Vec<u8> {
    let mut m = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                m.push(T_TREE);
                continue;
            }
            let wet = swell(x, y, 17, seed) * 0.7 + swell(x, y, 7, seed ^ 5) * 0.3;
            let wood = swell(x, y, 13, seed ^ 9) * 0.7 + swell(x, y, 5, seed ^ 21) * 0.3;
            let r = mix(seed ^ 77, (y * w + x) as u64) % 100;
            m.push(match () {
                _ if wet < 0.25 => T_WATER,
                _ if wet < 0.30 => T_SAND,
                _ if wood > 0.62 && r < 42 => T_TREE,
                _ if r < 4 => T_TREE,
                _ if wood < 0.36 && r < 24 => T_FLOWERS,
                _ if r < 7 => T_FLOWERS,
                _ => T_GRASS,
            });
        }
    }
    // paths that wander from side to side and top to bottom; over water
    // they are a bridge
    let mut put = |x: i32, y: i32| {
        if x > 0 && y > 0 && x < w - 1 && y < h - 1 {
            m[(y * w + x) as usize] = T_PATH;
        }
    };
    let sway = |t: i32, k: u64, reach: i32| ((swell(t, k as i32 * 31, 14, seed ^ k) - 0.5) * reach as f32) as i32;
    let mut before = None;
    for x in 1..w - 1 {
        let y = (h / 2 + sway(x, 3, h / 3)).clamp(2, h - 3);
        for t in y.min(before.unwrap_or(y))..=y.max(before.unwrap_or(y)) {
            put(x, t);
        }
        before = Some(y);
    }
    before = None;
    for y in 1..h - 1 {
        // it ends up at the way in, at the bottom
        let end = ((h - 2 - y) as f32 / 12.0).min(1.0);
        let x = (w / 2 + (sway(y, 4, w / 3) as f32 * end) as i32).clamp(2, w - 3);
        for t in x.min(before.unwrap_or(x))..=x.max(before.unwrap_or(x)) {
            put(t, y);
        }
        before = Some(x);
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn land_can_be_walked() {
        for seed in 0..40u64 {
            let (w, h) = (80, 60);
            let m = land(w, h, mix(seed, 3));
            let n = |t: u8| m.iter().filter(|x| **x == t).count();
            // from the way in, both ends of the path and most of the ground
            let mut seen = vec![false; m.len()];
            let mut q = vec![((h - 2) * w + w / 2) as usize];
            while let Some(i) = q.pop() {
                if walkable(m[i]) && !std::mem::replace(&mut seen[i], true) {
                    q.extend([i - 1, i + 1, i - w as usize, i + w as usize]);
                }
            }
            let (can, open) = (seen.iter().filter(|s| **s).count(), m.iter().filter(|t| walkable(**t)).count());
            assert!(can * 100 > open * 80, "seed {seed}: {can} of {open}");
            assert!(open * 2 > m.len() && n(T_TREE) > 200, "seed {seed}");
        }
    }
    #[test]
    fn weather_keeps_for_a_while_and_changes() {
        let day: Vec<Weather> = (0..120).map(|i| by_itself(5, i * 720_000, false)).collect();
        assert_eq!(by_itself(5, 0, false), by_itself(5, 719_999, false));
        assert!((0..120).all(|i| by_itself(5, i * 720_000, true) != Weather::Rain));
        assert!(day.contains(&Weather::Rain) && day.contains(&Weather::Fog) && !day.contains(&Weather::Snow));
        assert!(day.iter().filter(|w| **w == Weather::Clear).count() > 50);
    }
}
