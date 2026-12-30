//! Areas: parts of a place where some ranks may build, and nowhere else.

use super::*;

const AREAS_MAX: usize = 60;

#[derive(Serialize, Deserialize, Clone)]
pub struct Area {
    name: String,
    room: String,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    ranks: Vec<String>,
}
impl Area {
    fn has(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

impl State {
    /// Is there an area here for someone with one of their ranks?
    pub fn area_lets(&self, key: &str, room: &str, x: i32, y: i32) -> bool {
        !self.world.areas.is_empty() && {
            let ranks = self.ranks_of(key);
            self.world.areas.iter().any(|a| a.room == room && a.has(x, y) && a.ranks.iter().any(|r| ranks.contains(r)))
        }
    }
    /// May they build anywhere in this room at all?
    pub fn builds_some(&self, id: u32) -> bool {
        let c = &self.clients[&id];
        self.builds_for(&c.player.key, &c.room)
    }
    pub fn builds_for(&self, key: &str, room: &str) -> bool {
        self.builds_in(key, room) || {
            let ranks = self.ranks_of(key);
            self.world.areas.iter().any(|a| a.room == room && a.ranks.iter().any(|r| ranks.contains(r)))
        }
    }
    /// All the floor a piece takes up.
    pub fn builds_under(&self, id: u32, kind: &str, x: i32, y: i32) -> bool {
        let c = &self.clients[&id];
        let (w, h) = self.def(kind).map_or((1, 1), |d| (d.w, d.h));
        self.builds_in(&c.player.key, &c.room) || (0..w).all(|a| (0..h).all(|b| self.builds_at(&c.player.key, &c.room, x + a, y + b)))
    }

    fn runs_areas(&self, id: u32) -> bool {
        let c = &self.clients[&id];
        self.may(&c.player.key, "ranks") && self.builds_in(&c.player.key, &c.room)
    }
    /// Those who can use them see where they are; those who make them, all.
    pub fn show_areas(&self, id: u32) {
        let c = &self.clients[&id];
        if c.ver < 11 {
            return;
        }
        let (all, ranks) = (self.runs_areas(id), self.ranks_of(&c.player.key));
        let areas = self.world.areas.iter().filter(|a| a.room == c.room && (all || a.ranks.iter().any(|r| ranks.contains(r)))).map(|a| Zone { name: a.name.clone(), x: a.x, y: a.y, w: a.w, h: a.h }).collect();
        self.tell(id, &S2C::Areas { areas, runs: all && self.home_of(&c.room).is_none() });
    }
    fn areas_changed(&mut self) {
        self.save();
        for id in self.clients.keys().copied().collect::<Vec<_>>() {
            self.tell(id, &self.role(id));
            self.show_areas(id);
        }
    }
    pub fn make_area(&mut self, id: u32, x: i32, y: i32, w: i32, h: i32) {
        if !self.runs_areas(id) {
            return self.info(id, "Only those who give ranks and build here can make areas.");
        }
        let room = self.clients[&id].room.clone();
        if self.home_of(&room).is_some() {
            return self.info(id, "Homes have no areas. /keeper NAME lets someone build in this room.");
        }
        let edge = land::EDGE as i64;
        if !(1..=500).contains(&w) || !(1..=500).contains(&h) || (x as i64).abs() > edge || (y as i64).abs() > edge {
            return self.info(id, "An area can be up to 500 tiles wide and high.");
        }
        if self.world.areas.len() >= AREAS_MAX {
            return self.info(id, "There are as many areas as there can be. /area NAME remove takes one away.");
        }
        let n = (1..).find(|n| !self.world.areas.iter().any(|a| a.name == format!("area{n}"))).unwrap();
        let name = format!("area{n}");
        // the lowest rank is the likeliest one
        let rank = self.world.ranks.names().into_iter().filter(|r| r != "owner").next_back();
        let ranks: Vec<String> = rank.into_iter().collect();
        self.info(id, &format!("{name} is made: {w} by {h} tiles, for {}. /area {name} for RANK changes that, /area {name} name Market calls it something, /area {name} remove takes it away.", if ranks.is_empty() { "no rank yet".into() } else { ranks.join(", ") }));
        self.world.areas.push(Area { name, room, x, y, w, h, ranks });
        self.areas_changed();
    }
    pub fn area_command(&mut self, id: u32, rest: &str) {
        if !self.runs_areas(id) {
            return self.info(id, "Only those who give ranks and build here can change areas.");
        }
        let mut p = rest.trim().splitn(3, ' ');
        let (name, verb, more) = (p.next().unwrap_or("").to_string(), p.next().unwrap_or("").to_lowercase(), clean_text(p.next().unwrap_or("").trim(), 200));
        if name.is_empty() {
            if self.world.areas.is_empty() {
                return self.info(id, "There are no areas. Press B, choose Area and drag over the land: a rank can then build there and nowhere else outside.");
            }
            for a in self.world.areas.clone() {
                self.info(id, &format!("{}: {} by {} tiles at {}, {}{}, for {}.", a.name, a.w, a.h, a.x, a.y, if a.room == MAIN { String::new() } else { format!(" in {}", a.room) }, if a.ranks.is_empty() { "no rank".into() } else { a.ranks.join(", ") }));
            }
            return self.info(id, "/area NAME for RANK, RANK   /area NAME name MARKET   /area NAME remove");
        }
        let Some(i) = self.world.areas.iter().position(|a| a.name.eq_ignore_ascii_case(&name)) else { return self.info(id, &format!("There is no area called {name}. /area lists them.")) };
        let said = match verb.as_str() {
            "remove" => {
                self.world.areas.remove(i);
                format!("{name} is no longer an area. What was built there stays.")
            }
            "name" => {
                let new: String = more.chars().filter(|c| c.is_alphanumeric() || "-_".contains(*c)).take(20).collect();
                if new.is_empty() || self.world.areas.iter().any(|a| a.name.eq_ignore_ascii_case(&new)) {
                    return self.info(id, "Give it a name of one word that no other area has.");
                }
                self.world.areas[i].name = new.clone();
                format!("{name} is called {new} now.")
            }
            "for" => {
                let all = self.world.ranks.names();
                let mut ranks = vec![];
                for r in more.split(',').map(str::trim).filter(|r| !r.is_empty()) {
                    match all.iter().find(|a| a.eq_ignore_ascii_case(r)) {
                        Some(a) => ranks.push(a.clone()),
                        None => return self.info(id, &format!("There is no rank called {r}. /ranks lists them.")),
                    }
                }
                self.world.areas[i].ranks = ranks.clone();
                if ranks.is_empty() { format!("{name} is for no rank now.") } else { format!("{} can build in {name} now.", ranks.join(", ")) }
            }
            _ => return self.info(id, "Usage: /area NAME for RANK, RANK   /area NAME name MARKET   /area NAME remove"),
        };
        self.info(id, &said);
        self.areas_changed();
    }
}
