//! Boards that do something (see proto::pins), the guestbook of each home,
//! and the bell at its door.

use super::*;
use proto::pins::{Act, Ask, Kind as Pin, Line, Porch, View, AHEAD_MAX, ANSWERS_MAX, LINES_MAX, OVER_AFTER, TEXT_MAX};

/// how long someone who was let in may come and go
const PASS: Duration = Duration::from_secs(1800);
/// a ring can be answered this long
const RINGS: Duration = Duration::from_secs(300);
const AGAIN: Duration = Duration::from_secs(20);
const MARKS_MAX: usize = 500;
const NEWS_MAX: usize = 30;

/// One line, as it is kept.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Note {
    id: u32,
    text: String,
    by: String,
    key: String,
    at: u64,
    #[serde(default)]
    when: u64,
    #[serde(default)]
    done: bool,
    /// key and name of who voted for it, comes to it or did it
    #[serde(default)]
    marks: Vec<(String, String)>,
    /// how often people were told that it begins
    #[serde(default)]
    told: u8,
}

/// What is on a board.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Board {
    #[serde(default)]
    title: String,
    /// may everyone write on it? None is as such boards start
    #[serde(default)]
    open: Option<bool>,
    #[serde(default)]
    lines: Vec<Note>,
}

impl Board {
    /// One that says something from the start.
    pub fn with(title: &str, lines: &[&str]) -> Board {
        Board { title: title.into(), open: None, lines: lines.iter().enumerate().map(|(i, t)| Note { id: i as u32 + 1, text: t.to_string(), by: "Dialtone".into(), at: now(), ..Note::default() }).collect() }
    }
}

#[derive(Default)]
pub struct Doors {
    /// home and key: when they rang
    rang: HashMap<(String, String), Instant>,
    /// home and key: until when they may come in
    pass: HashMap<(String, String), Instant>,
}

impl Note {
    fn new(lines: &[Note], text: String, by: &Player) -> Note {
        Note { id: lines.iter().map(|l| l.id).max().unwrap_or(0) + 1, text, by: by.name.clone(), key: by.key.clone(), at: now(), ..Note::default() }
    }
    fn seen(&self, key: &str, over: bool) -> Line {
        Line { id: self.id, text: self.text.clone(), by: self.by.clone(), at: self.at, when: self.when, done: self.done, n: self.marks.len() as u32, who: self.marks.iter().take(12).map(|m| m.1.clone()).collect(), me: self.marks.iter().any(|m| m.0 == key), mine: over || self.key == key }
    }
}

impl State {
    fn pin_kind(&self, room: &str, piece: u32) -> Option<Pin> {
        self.world.rooms.get(room)?.furniture.iter().find(|f| f.id == piece).and_then(|f| Pin::of(&f.kind))
    }
    fn pin_view(&self, id: u32, room: &str, piece: u32) -> Option<View> {
        let kind = self.pin_kind(room, piece)?;
        let key = &self.clients[&id].player.key;
        let none = Board::default();
        let b = self.world.rooms[room].pins.get(&piece).unwrap_or(&none);
        let (runs, open) = (self.builds_here(id) || self.rank(key) > 0, b.open.unwrap_or(kind.starts_open()));
        let mut lines: Vec<Line> = b.lines.iter().map(|l| l.seen(key, runs)).collect();
        match kind {
            Pin::Events => lines.sort_by_key(|l| (l.when, l.id)),
            Pin::Todo => lines.sort_by_key(|l| (l.done, l.id)),
            // the newest on top
            Pin::Notices => lines.reverse(),
            Pin::Poll => {}
        }
        Some(View { piece, kind, title: b.title.clone(), open, can: runs || open, runs, lines })
    }
    /// Show a board to all who are looking at it.
    fn show_pin(&self, room: &str, piece: u32) {
        for c in self.clients.values().filter(|c| c.room == room && c.pin == Some(piece)) {
            if let Some(view) = self.pin_view(c.player.id, room, piece) {
                self.tell(c.player.id, &S2C::Pin { view });
            }
        }
    }

    pub fn pin_act(&mut self, id: u32, piece: u32, act: Act) {
        let (room, me) = { let c = &self.clients[&id]; (c.room.clone(), c.player.clone()) };
        let Some(kind) = self.pin_kind(&room, piece) else { return };
        let Some(v) = self.pin_view(id, &room, piece) else { return };
        match act {
            Act::Look => {
                self.clients.get_mut(&id).unwrap().pin = Some(piece);
                return self.tell(id, &S2C::Pin { view: v });
            }
            Act::Leave => {
                self.clients.get_mut(&id).unwrap().pin = None;
                return;
            }
            _ => {}
        }
        if self.muted(&me.key).is_some() {
            return self.info(id, "You can't write on boards while you are muted.");
        }
        let no = match &act {
            Act::Title { .. } | Act::Open { .. } | Act::Clear if !v.runs => Some("Only those who build here can do that."),
            Act::Add { .. } if !v.can => Some("Only those who build here can write on this one."),
            Act::Add { .. } if v.lines.len() >= if kind == Pin::Poll { ANSWERS_MAX } else { LINES_MAX } => Some("There is no room left on it."),
            Act::Add { when, .. } if kind == Pin::Events && !(now().saturating_sub(300)..now() + AHEAD_MAX).contains(when) => Some("Choose a time that is still to come."),
            Act::Mark { .. } if kind == Pin::Todo && !v.can => Some("Only those who build here can tick things off."),
            Act::Remove { id } if !v.lines.iter().any(|l| l.id == *id && l.mine) => Some("Only who wrote it, or those who build here, can take it away."),
            _ => None,
        };
        if let Some(no) = no {
            return self.info(id, no);
        }
        let b = self.world.rooms.get_mut(&room).unwrap().pins.entry(piece).or_default();
        match act {
            Act::Title { text } => b.title = clean_text(text.trim(), TEXT_MAX),
            Act::Open { on } => b.open = Some(on),
            Act::Clear => match kind {
                Pin::Poll => b.lines.iter_mut().for_each(|l| l.marks.clear()),
                Pin::Todo => b.lines.retain(|l| !l.done),
                _ => return,
            },
            Act::Remove { id: l } => b.lines.retain(|x| x.id != l),
            Act::Add { text, when } => {
                let text = clean_text(text.trim(), TEXT_MAX);
                if text.is_empty() {
                    return;
                }
                let mut l = Note::new(&b.lines, text, &me);
                if kind == Pin::Events {
                    l.when = when;
                    // no "in ten minutes" for what is put on nearer than that
                    l.told = (when < now() + 660) as u8;
                    l.marks.push((me.key.clone(), me.name.clone()));
                }
                b.lines.push(l);
            }
            Act::Mark { id: l } => {
                let Some(i) = b.lines.iter().position(|x| x.id == l) else { return };
                let had = b.lines[i].marks.iter().any(|m| m.0 == me.key);
                match kind {
                    Pin::Notices => return,
                    Pin::Todo => {
                        let x = &mut b.lines[i];
                        x.done = !x.done;
                        x.marks = if x.done { vec![(me.key.clone(), me.name.clone())] } else { vec![] };
                    }
                    Pin::Poll | Pin::Events => {
                        // one vote each; to more than one thing on, though
                        for (n, x) in b.lines.iter_mut().enumerate() {
                            if kind == Pin::Poll || n == i {
                                x.marks.retain(|m| m.0 != me.key);
                            }
                        }
                        if !had && b.lines[i].marks.len() < MARKS_MAX {
                            b.lines[i].marks.push((me.key.clone(), me.name.clone()));
                        }
                    }
                }
            }
            Act::Look | Act::Leave => {}
        }
        self.dirty = true;
        self.show_pin(&room, piece);
    }

    /// A board is taken down: what is on it goes with whoever carries it.
    pub fn pin_lifted(&mut self, id: u32, room: &str, piece: u32) {
        let Some(kind) = self.pin_kind(room, piece) else { return };
        if let Some(b) = self.world.rooms.get_mut(room).and_then(|r| r.pins.remove(&piece)) {
            self.clients.get_mut(&id).unwrap().held_pin = Some((kind, b));
        }
    }
    /// And put up again, here or elsewhere.
    pub fn pin_placed(&mut self, id: u32, room: &str, piece: u32) {
        let Some(kind) = self.pin_kind(room, piece) else { return };
        if let Some((_, b)) = self.clients.get_mut(&id).unwrap().held_pin.take_if(|h| h.0 == kind) {
            self.world.rooms.get_mut(room).unwrap().pins.insert(piece, b);
        }
    }

    /// Tell people what is about to begin, and take away what is over.
    pub fn mind_events(&mut self) {
        let t = now();
        let mut soon: Vec<(String, Note)> = vec![];
        let mut shown: Vec<(String, u32)> = vec![];
        for (name, r) in &mut self.world.rooms {
            let Room { pins, furniture, .. } = r;
            for (piece, b) in pins.iter_mut().filter(|(p, _)| furniture.iter().any(|f| f.id == **p && f.kind == "eventboard")) {
                let had = b.lines.len();
                b.lines.retain(|l| l.when + OVER_AFTER > t);
                if b.lines.len() != had {
                    shown.push((name.clone(), *piece));
                }
                for l in &mut b.lines {
                    let due = if t >= l.when { 2 } else if t + 600 >= l.when { 1 } else { 0 };
                    if due > l.told {
                        l.told = due;
                        self.dirty = true;
                        // not hours late, after the world was off
                        if t < l.when + 900 {
                            soon.push((name.clone(), l.clone()));
                        }
                    }
                }
            }
        }
        for (room, piece) in shown {
            self.dirty = true;
            self.show_pin(&room, piece);
        }
        for (room, l) in soon {
            // what is on in the middle of the world is for everyone; at
            // somebody's, for those who said they would come
            for c in self.clients.values().filter(|c| c.sock.is_some() && (room == MAIN || c.room == room || l.marks.iter().any(|m| m.0 == c.player.key))) {
                if c.ver >= 5 {
                    self.tell(c.player.id, &S2C::Soon { text: l.text.clone(), when: l.when, room: if room == MAIN { String::new() } else { room.clone() } });
                } else {
                    self.info(c.player.id, &format!("{}: {}", if t >= l.when { "It begins" } else { "In a few minutes" }, l.text));
                }
            }
        }
    }

    // ---- the door of a home ----

    /// Was this one let in a moment ago?
    pub fn let_in(&self, key: &str, home: &str) -> bool {
        self.doors.pass.get(&(home.to_string(), key.to_string())).is_some_and(|t| *t > Instant::now())
    }
    /// Those who can open: whose home it is, and who lives there too.
    fn at_the_door(&self, home: &str) -> Vec<u32> {
        let h = &self.world.places[home];
        self.clients.values().filter(|c| c.sock.is_some() && (c.player.key == h.owner || self.lives_with(h, &c.player.key) || h.mates.iter().any(|m| m.0 == c.player.key))).map(|c| c.player.id).collect()
    }
    pub fn show_porch(&self, id: u32, home: &str) {
        let Some(h) = self.world.places.get(home) else { return };
        let key = &self.clients[&id].player.key;
        let (mine, open) = (h.owner == *key, self.may_enter(key, home));
        let over = mine || self.rank(key) > 0;
        let porch = Porch {
            name: home.into(), by: h.by.clone(), key: h.owner.clone(), about: h.about.clone(), who: h.who, mine, open, answers: self.at_the_door(home).iter().any(|i| *i != id), reads: open,
            // what we wrote ourselves can be seen again
            book: h.book.iter().rev().filter(|l| open || l.key == *key).map(|l| l.seen(key, over)).collect(),
        };
        self.tell(id, &S2C::Porch { porch });
    }
    /// Something to tell the owner of a home when they are back. The same
    /// thing twice is told once, as it was last.
    fn home_news(&mut self, home: &str, text: String) {
        let Some(h) = self.world.places.get_mut(home) else { return };
        h.news.retain(|n| n.1 != text);
        h.news.push((now(), text));
        if h.news.len() > NEWS_MAX {
            h.news.remove(0);
        }
        self.homes.changed = true;
        self.dirty = true;
    }
    /// Someone arrived: what happened at their home?
    /// What begins now or in a few minutes, that someone would want to know.
    pub fn events_for(&self, key: &str) -> Vec<(u64, String)> {
        let t = now();
        let mut v: Vec<(u64, String)> = vec![];
        for (name, r) in &self.world.rooms {
            for (_, b) in r.pins.iter().filter(|(p, _)| r.furniture.iter().any(|f| f.id == **p && f.kind == "eventboard")) {
                v.extend(b.lines.iter().filter(|l| l.when + 900 > t && l.when < t + 600 && (name == MAIN || l.marks.iter().any(|m| m.0 == key))).map(|l| (l.when, l.text.clone())));
            }
        }
        v.sort();
        v.truncate(5);
        v
    }

    pub fn tell_news(&mut self, id: u32) {
        let c = &self.clients[&id];
        let (key, ver) = (c.player.key.clone(), c.ver);
        let mut news: Vec<(u64, String)> = self.world.places.values_mut().filter(|h| h.owner == key).flat_map(|h| std::mem::take(&mut h.news)).collect();
        news.extend(self.world.clubs.take_missed(&key));
        news.sort_by_key(|n| n.0);
        if news.is_empty() {
            return;
        }
        self.homes.changed = true;
        self.dirty = true;
        if ver >= 5 {
            return self.tell(id, &S2C::Missed { news });
        }
        for (_, t) in news {
            self.info(id, &format!("While you were out: {t}"));
        }
    }

    pub fn door_act(&mut self, id: u32, home: &str, ask: Ask) {
        let me = self.clients[&id].player.clone();
        if !self.world.places.contains_key(home) {
            return self.info(id, "There is no such home here.");
        }
        let short = me.name.split('#').next().unwrap_or("").to_string();
        match ask {
            Ask::Look => self.show_porch(id, home),
            Ask::Sign { text } => {
                let text = clean_text(text.trim(), TEXT_MAX);
                if text.is_empty() {
                    return;
                }
                if self.muted(&me.key).is_some() {
                    return self.info(id, "You can't write in guestbooks while you are muted.");
                }
                let h = self.world.places.get_mut(home).unwrap();
                // one person doesn't fill the book, and old pages go first
                if h.book.iter().filter(|l| l.key == me.key).count() >= 10 {
                    let i = h.book.iter().position(|l| l.key == me.key).unwrap();
                    h.book.remove(i);
                } else if h.book.len() >= LINES_MAX {
                    h.book.remove(0);
                }
                let l = Note::new(&h.book, text, &me);
                h.book.push(l);
                let owner = h.owner.clone();
                self.homes.changed = true;
                self.dirty = true;
                if owner != me.key {
                    let there: Vec<u32> = self.clients.values().filter(|c| c.sock.is_some() && c.player.key == owner).map(|c| c.player.id).collect();
                    if there.is_empty() {
                        self.home_news(home, format!("{} wrote in your guestbook.", me.name));
                    }
                    for c in there {
                        self.info(c, &format!("{} wrote in your guestbook.", me.name));
                    }
                }
                self.show_porch(id, home);
            }
            Ask::Remove { id: l } => {
                let over = self.rank(&me.key) > 0;
                let h = self.world.places.get_mut(home).unwrap();
                let all = over || h.owner == me.key;
                h.book.retain(|x| x.id != l || !(all || x.key == me.key));
                self.homes.changed = true;
                self.dirty = true;
                self.show_porch(id, home);
            }
            Ask::Ring => {
                if self.may_enter(&me.key, home) {
                    return self.info(id, "The door is open: just go in.");
                }
                if self.muted(&me.key).is_some() {
                    return self.info(id, "You can't ring while you are muted.");
                }
                let k = (home.to_string(), me.key.clone());
                self.doors.rang.retain(|_, t| t.elapsed() < RINGS);
                self.doors.pass.retain(|_, t| *t > Instant::now());
                if self.doors.rang.get(&k).is_some_and(|t| t.elapsed() < AGAIN) {
                    return self.info(id, "You rang a moment ago. Give them time to get to the door.");
                }
                self.doors.rang.insert(k, Instant::now());
                let there = self.at_the_door(home);
                for c in &there {
                    if self.clients[c].ver >= 5 {
                        self.tell(*c, &S2C::Ring { home: home.into(), key: me.key.clone(), name: me.name.clone() });
                    } else {
                        self.info(*c, &format!("{} rings at the door of {home}. /letin {short} opens it.", me.name));
                    }
                }
                if there.is_empty() {
                    self.home_news(home, format!("{} rang the bell.", me.name));
                    return self.info(id, "Nobody is in. They will hear that you rang. You can write in the guestbook, or leave a letter.");
                }
                self.info(id, "You ring the bell. If they open, you go in.");
            }
            Ask::Answer { key, yes } => {
                if !self.at_the_door(home).contains(&id) {
                    return;
                }
                let k = (home.to_string(), key.clone());
                if self.doors.rang.remove(&k).is_none_or(|t| t.elapsed() > RINGS) {
                    return self.info(id, "Nobody is at the door any more.");
                }
                let at: Vec<u32> = self.clients.values().filter(|c| c.sock.is_some() && c.player.key == key).map(|c| c.player.id).collect();
                if at.is_empty() {
                    return self.info(id, "They have left.");
                }
                if yes {
                    self.doors.pass.insert(k, Instant::now() + PASS);
                }
                for c in at {
                    if yes {
                        self.info(c, &format!("{short} opens the door."));
                        self.go_to(c, home);
                    } else {
                        self.info(c, "Not just now, they say.");
                    }
                }
            }
        }
    }

    /// `/knock HOME`, `/letin NAME`: the same in words.
    pub fn door_command(&mut self, id: u32, verb: &str, rest: &str) {
        if verb == "knock" {
            let n = proto::homes::slug(rest);
            return if rest.is_empty() { self.info(id, "Usage: /knock HOME") } else { self.door_act(id, &n, Ask::Ring) };
        }
        let pat = rest.to_lowercase();
        let hit = self.doors.rang.iter().filter(|(k, t)| t.elapsed() < RINGS && self.world.places.contains_key(&k.0) && self.at_the_door(&k.0).contains(&id)).filter(|(k, _)| rest.is_empty() || self.clients.values().any(|c| c.player.key == k.1 && c.player.name.to_lowercase().starts_with(&pat))).min_by_key(|(_, t)| t.elapsed()).map(|(k, _)| k.clone());
        match hit {
            Some((home, key)) => self.door_act(id, &home, Ask::Answer { key, yes: true }),
            None => self.info(id, "Nobody is at your door."),
        }
    }
}

/// What a new home can start as: its furniture. The door is at (8, 10), and
/// the way in from it is kept clear.
pub fn furnished(like: u8) -> Vec<(&'static str, i32, i32)> {
    let mut v = match like {
        1 => vec![],
        // a shop
        2 => vec![("bookshelf", 1, 1), ("crate", 3, 1), ("bookshelf", 4, 1), ("barrel", 6, 1), ("noticeboard", 10, 1), ("bookshelf", 12, 1), ("plant", 14, 1), ("counter", 5, 4), ("counter", 6, 4), ("counter", 7, 4), ("counter", 8, 4), ("stool", 6, 3), ("swapshelf", 11, 7), ("longtable", 1, 5), ("longtable", 13, 5), ("chest", 1, 8), ("crate", 14, 8), ("lamp", 11, 4)],
        // a library
        3 => vec![("bookshelf", 1, 1), ("bookshelf", 3, 1), ("bookshelf", 5, 1), ("bookshelf", 7, 1), ("bookshelf", 9, 1), ("bookshelf", 11, 1), ("bookshelf", 13, 1), ("rug", 7, 4), ("roundtable", 3, 4), ("chair", 2, 4), ("chair", 5, 5), ("roundtable", 11, 4), ("chair", 10, 5), ("chair", 13, 4), ("armchair", 7, 4), ("armchair", 9, 4), ("lamp", 6, 4), ("clock", 1, 8), ("plant", 14, 8), ("noticeboard", 2, 8)],
        // an arcade
        4 => vec![("arcade", 1, 1), ("arcade", 3, 1), ("arcade", 5, 1), ("arcade", 7, 1), ("jukebox", 10, 1), ("poll", 12, 1), ("tv", 14, 1), ("roundrug", 7, 4), ("stool", 2, 5), ("chess", 3, 5), ("stool", 4, 5), ("stool", 11, 5), ("checkers", 12, 5), ("stool", 13, 5), ("stool", 2, 8), ("cards", 3, 8), ("stool", 4, 8), ("sofa", 12, 8), ("fridge", 14, 4)],
        // an office
        5 => vec![("todo", 1, 1), ("calendar", 4, 1), ("noticeboard", 6, 1), ("poll", 9, 1), ("cabinet", 11, 1), ("rack", 13, 1), ("plant", 14, 1), ("longtable", 6, 5), ("longtable", 8, 5), ("chair", 6, 4), ("chair", 8, 4), ("chair", 6, 6), ("chair", 9, 6), ("computer", 1, 5), ("stool", 1, 6), ("computer", 13, 5), ("stool", 13, 6), ("plant", 1, 9), ("eventboard", 12, 8)],
        // a studio
        6 => vec![("easel", 1, 1), ("easel", 3, 1), ("workbench", 5, 1), ("noticeboard", 8, 1), ("jukebox", 10, 1), ("frame", 11, 1), ("bookshelf", 13, 1), ("computer", 1, 5), ("stool", 1, 6), ("rug", 6, 4), ("sofa", 11, 6), ("lamp", 13, 6), ("roundtable", 11, 3), ("drawers", 1, 8), ("crate", 14, 8)],
        _ => vec![("rug", 6, 4), ("armchair", 6, 4), ("lamp", 9, 3), ("bookshelf", 2, 1), ("plant", 14, 1)],
    };
    v.push(("guestbook", 10, 8));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_start_fits() {
        assert_eq!(proto::homes::STARTS.len(), 7);
        for like in 0..7 {
            let mut taken = HashSet::new();
            for (k, x, y) in furnished(like) {
                let d = builtin(k).unwrap_or_else(|| panic!("{k}"));
                assert!(x >= 1 && y >= 1 && x + d.w <= 15 && y + d.h <= 10, "{like}: {k} is in the wall");
                if d.is == Kind::Rug {
                    continue;
                }
                for s in (0..d.h).flat_map(|b| (0..d.w).map(move |a| (x + a, y + b))) {
                    assert!(taken.insert(s), "{like}: {k} at {s:?} stands in something");
                    // the way in, and its note
                    assert!(!(s.0 == 8 && s.1 >= 6 || s.1 == 9 && (7..=9).contains(&s.0)) && s != (10, 7), "{like}: {k} is in the way");
                }
            }
        }
    }
}
