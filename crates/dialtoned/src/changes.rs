//! What was changed in the world, when and by whom, so that everything one
//! person did can be taken back. Homes are left out: what people do in their
//! own is theirs.

use super::*;
use crate::build::{On, What};
use std::io::Write;

/// How much is remembered: single changes, and for how long.
const MOST: usize = 300_000;
const LONGEST: u64 = 30 * 86_400;

#[derive(Serialize, Deserialize, Clone)]
enum Did {
    #[serde(rename = "t")]
    Tiles(Vec<(i32, i32, u8, u8)>),
    #[serde(rename = "p")]
    Put(Furn),
    /// with what was on its board, and which cabinet it held
    #[serde(rename = "k")]
    Took(Furn, Option<(proto::pins::Kind, pins::Board)>, Option<String>),
    #[serde(rename = "l")]
    Laid(WorldItem),
    #[serde(rename = "c")]
    Cleared(WorldItem),
    #[serde(rename = "m")]
    Many(Vec<Did>),
}

#[derive(Serialize, Deserialize, Clone)]
struct Entry {
    t: u64,
    key: String,
    room: String,
    did: Did,
}

#[derive(Default)]
pub struct Changes {
    list: VecDeque<Entry>,
    weight: usize,
    /// not on the disk yet
    new: String,
    /// the file has more in it than we remember
    stale: bool,
    /// how much was added since it was last written as a whole
    added: usize,
}

impl Did {
    fn of(w: &What) -> Did {
        match w {
            What::Tiles(v) => Did::Tiles(v.clone()),
            What::Put(f) => Did::Put(f.clone()),
            What::Took(f, on) => Did::Took(f.clone(), on.pin.clone(), on.cab.clone()),
            What::Laid(i) => Did::Laid(i.clone()),
            What::Cleared(i) => Did::Cleared(i.clone()),
            What::Many(v) => Did::Many(v.iter().map(Did::of).collect()),
        }
    }
    fn what(self) -> What {
        match self {
            Did::Tiles(v) => What::Tiles(v),
            Did::Put(f) => What::Put(f),
            Did::Took(f, pin, cab) => What::Took(f, On { pin, cab, ..On::default() }),
            Did::Laid(i) => What::Laid(i),
            Did::Cleared(i) => What::Cleared(i),
            Did::Many(v) => What::Many(v.into_iter().map(Did::what).collect()),
        }
    }
    fn weight(&self) -> usize {
        match self {
            Did::Tiles(v) => 1 + v.len() / 2,
            Did::Many(v) => v.iter().map(Did::weight).sum(),
            _ => 4,
        }
    }
    /// Tiles and other things it changed.
    fn count(&self) -> (usize, usize) {
        match self {
            Did::Tiles(v) => (v.len(), 0),
            Did::Many(v) => v.iter().map(Did::count).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1)),
            _ => (0, 1),
        }
    }
    /// In words, what it did to one tile.
    fn at(&self, st: &State, x: i32, y: i32) -> Option<String> {
        let covers = |f: &Furn| st.def(&f.kind).is_some_and(|d| d.covers((f.x, f.y), x, y));
        let name = |f: &Furn| st.def(&f.kind).map_or_else(|| f.kind.clone(), |d| d.name.to_lowercase());
        match self {
            Did::Tiles(v) => v.iter().find(|t| (t.0, t.1) == (x, y)).map(|t| format!("changed {} to {}", TILE_NAMES[t.2 as usize % TILE_COUNT as usize], TILE_NAMES[t.3 as usize % TILE_COUNT as usize])),
            Did::Put(f) => covers(f).then(|| format!("put down a {}", name(f))),
            Did::Took(f, ..) => covers(f).then(|| format!("took away a {}", name(f))),
            Did::Laid(i) => ((i.x, i.y) == (x, y)).then(|| format!("left \"{}\"", clean_text(&i.name, 40))),
            Did::Cleared(i) => ((i.x, i.y) == (x, y)).then(|| format!("cleared away \"{}\"", clean_text(&i.name, 40))),
            Did::Many(v) => v.iter().find_map(|d| d.at(st, x, y)),
        }
    }
}

impl Changes {
    fn add(&mut self, e: Entry) {
        self.weight += e.did.weight();
        self.list.push_back(e);
        self.trim();
    }
    fn trim(&mut self) {
        let t = now();
        while self.list.front().is_some_and(|e| self.weight > MOST || e.t + LONGEST < t) {
            self.weight -= self.list.pop_front().unwrap().did.weight();
            self.stale = true;
        }
    }
    fn whole(&self) -> String {
        self.list.iter().filter_map(|e| serde_json::to_string(e).ok()).map(|l| l + "\n").collect()
    }
}

/// `30m`, `2h`, `3d` or `all`, in seconds.
fn span(s: &str) -> Option<u64> {
    if s == "all" {
        return Some(u64::MAX);
    }
    let (n, unit) = s.split_at_checked(s.len().checked_sub(1)?)?;
    let k = match unit { "m" => 60, "h" => 3600, "d" => 86_400, _ => return None };
    n.parse::<u64>().ok().filter(|n| (1..=10_000).contains(n)).map(|n| n * k)
}

impl State {
    /// Remember a change.
    pub fn changed(&mut self, key: &str, room: &str, what: &What) {
        if self.home_of(room).is_some() {
            return;
        }
        let (tiles, pieces) = Did::of(what).count();
        self.day_built(key, tiles, pieces);
        let e = Entry { t: now(), key: key.into(), room: room.into(), did: Did::of(what) };
        if let Ok(l) = serde_json::to_string(&e) {
            self.changes.new.push_str(&l);
            self.changes.new.push('\n');
        }
        self.changes.add(e);
        self.dirty = true;
    }

    pub fn load_changes(&mut self) {
        let text = std::fs::read_to_string(self.path.with_extension("changes")).unwrap_or_default();
        self.changes.added = text.len();
        // a line that can't be read was cut short, and is no reason to stop
        for e in text.lines().filter_map(|l| serde_json::from_str(l).ok()) {
            self.changes.add(e);
        }
    }
    pub fn save_changes(&mut self) {
        let path = self.path.with_extension("changes");
        let c = &mut self.changes;
        if (c.stale && c.added > 4 << 20) || c.added > 32 << 20 || (c.stale && c.list.is_empty()) {
            if homes::put(&path, &c.whole()).is_ok() {
                (c.stale, c.added) = (false, 0);
                c.new.clear();
            }
            return;
        }
        if c.new.is_empty() {
            return;
        }
        let done = std::fs::OpenOptions::new().create(true).append(true).open(&path).and_then(|mut f| f.write_all(c.new.as_bytes()));
        if let Err(e) = done {
            eprintln!("could not save what was changed: {e}");
        }
        c.added = c.added.saturating_add(c.new.len());
        c.new.clear();
    }

    /// `/rollback NAME 2h`, and then with yes.
    pub fn rollback(&mut self, id: u32, key: &str, rest: &str) {
        if !(self.may(key, "outside") && self.may(key, "order")) {
            return self.info(id, "Your rank here doesn't allow that. It takes changing the outside and keeping order.");
        }
        let mut w = rest.split_whitespace();
        let (who, back, yes) = (w.next().unwrap_or(""), w.next().unwrap_or(""), w.next() == Some("yes"));
        let Some(secs) = span(back).filter(|_| !who.is_empty()) else {
            return self.info(id, "Usage: /rollback NAME 2h - takes back what someone changed in that time: 30m, 2h, 3d, or all for up to 30 days.");
        };
        let (k, n) = match self.whom(who) {
            Ok(w) => w,
            Err(e) => return self.info(id, &e),
        };
        if k != key && self.level(&k) <= self.level(key) {
            return self.info(id, "They stand as high as you here. Only someone above them can do that.");
        }
        let since = now().saturating_sub(secs);
        let hit = |e: &Entry| e.key == k && e.t >= since;
        let (tiles, things) = self.changes.list.iter().filter(|e| hit(e)).map(|e| e.did.count()).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        if tiles + things == 0 {
            return self.info(id, &format!("{n} changed nothing outside or in the world's rooms in that time. What people do in homes isn't kept."));
        }
        let much = format!("{tiles} tile{} and {things} other thing{}", if tiles == 1 { "" } else { "s" }, if things == 1 { "" } else { "s" });
        if !yes {
            return self.info(id, &format!("{n} changed {much} in that time. Type /rollback {who} {back} yes to take it all back. What others have changed since stays."));
        }
        let (gone, stay): (Vec<Entry>, Vec<Entry>) = std::mem::take(&mut self.changes.list).into_iter().partition(hit);
        self.changes.list = stay.into();
        self.changes.weight = self.changes.list.iter().map(|e| e.did.weight()).sum();
        // written whole at once, or they would be back after a restart
        (self.changes.stale, self.changes.added) = (true, usize::MAX / 2);
        let mut undone: BTreeMap<String, Vec<What>> = BTreeMap::new();
        // the newest first
        for e in gone.into_iter().rev() {
            if !self.world.rooms.contains_key(&e.room) {
                continue;
            }
            if let Ok(w) = self.reverse(id, &e.room, &mut e.did.what()) {
                undone.entry(e.room).or_default().push(w);
            }
        }
        for (room, v) in undone {
            // one step for whoever did this, to undo in that place
            self.keep_step_in(key.into(), room, What::Many(v));
        }
        self.note_by(id, format!("took back what {n} changed: {much}"));
        self.save();
        self.info(id, &format!("Taken back: what {n} changed, except where others have changed it since. While building, Z undoes this."));
    }

    /// `/whodid`: who changed the tile one stands on.
    pub fn who_did(&self, id: u32, key: &str) {
        if !self.may(key, "outside") && !self.may(key, "order") {
            return self.info(id, "Your rank here doesn't allow that.");
        }
        let c = &self.clients[&id];
        if self.home_of(&c.room).is_some() {
            return self.info(id, "What people do in homes isn't kept.");
        }
        let (x, y) = (c.player.x, c.player.y);
        let v: Vec<String> = self.changes.list.iter().rev().filter(|e| e.room == c.room).filter_map(|e| {
            let what = [(0, 0), (0, -1), (0, 1), (-1, 0), (1, 0)].iter().find_map(|(a, b)| e.did.at(self, x + a, y + b))?;
            Some(format!("{} ago: {} {what}", order::length(now().saturating_sub(e.t)), self.world.order.name_of(&e.key)))
        }).take(6).collect();
        if v.is_empty() {
            return self.info(id, "Nobody changed anything here or right beside it in the last 30 days.");
        }
        for l in v {
            self.info(id, &l);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spans() {
        assert_eq!([span("30m"), span("2h"), span("3d"), span("0h"), span("h"), span(""), span("2w"), span("é")], [Some(1800), Some(7200), Some(259_200), None, None, None, None, None]);
        assert_eq!(span("all"), Some(u64::MAX));
    }
}
