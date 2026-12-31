//! The people who have a home here: whose it is, who may come in, and the
//! rooms in it. A room is a file of its own, read when someone goes in and
//! put away again when it has been empty for a while.

use super::*;
use std::cmp::Reverse;
use proto::homes::{bad_name, slug, Card, Plan, Who, ABOUT_MAX, NAME_MAX, ROOFS, WALLS};

/// how long an empty room stays in memory
const LINGER: Duration = Duration::from_secs(60);
const GUESTS_MAX: usize = 200;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Home {
    /// its folder
    id: String,
    pub owner: String,
    pub by: String,
    /// it belongs to a club, and `owner` is who leads it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub club: Option<String>,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub who: Who,
    /// key and name of those who may come in when only friends may
    #[serde(default)]
    pub guests: Vec<(String, String)>,
    /// guests who may make rooms here
    #[serde(default)]
    pub mates: Vec<(String, String)>,
    pub made: u64,
    pub seen: u64,
    /// its guestbook, and what its owner hasn't heard yet
    #[serde(default)]
    pub book: Vec<pins::Note>,
    #[serde(default)]
    pub news: Vec<(u64, String)>,
    /// its page, for everyone to read
    #[serde(default)]
    pub page: pages::Page,
    /// all its rooms, the first one under the name of the home itself
    pub rooms: BTreeMap<String, Kept>,
}

/// What has to be known about a room while it is put away.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Kept {
    file: String,
    /// in files lying on its floor
    #[serde(default)]
    pub ground: u64,
    /// furniture in it that somebody made
    #[serde(default)]
    pub made: Vec<String>,
    /// key and name of the guest who made it, if one did
    #[serde(default)]
    pub by: Option<(String, String)>,
}

#[derive(Default)]
pub struct Loaded {
    /// how each room in memory was last written down
    written: HashMap<String, String>,
    empty_since: HashMap<String, Instant>,
    /// the list of homes changed since it was written
    pub changed: bool,
}

/// The home a room belongs to, going by its name.
fn first(room: &str) -> &str {
    room.split('/').next().unwrap_or(room)
}
/// How a room is called within its home.
pub fn last(room: &str) -> &str {
    room.rsplit('/').next().unwrap_or(room)
}
fn fresh_id() -> String {
    nonce()[..16].into()
}

impl State {
    pub fn home_of(&self, room: &str) -> Option<(&str, &Home)> {
        self.world.places.get_key_value(first(room)).filter(|(_, h)| h.rooms.contains_key(room)).map(|(k, h)| (k.as_str(), h))
    }
    pub fn homes_by(&self, key: &str) -> Vec<String> {
        self.world.places.iter().filter(|(_, h)| h.owner == key).map(|h| h.0.clone()).collect()
    }
    /// Their own one, not that of a club they lead.
    pub fn home_by(&self, key: &str) -> Option<String> {
        self.world.places.iter().find(|(_, h)| h.owner == key && h.club.is_none()).map(|h| h.0.clone())
    }
    /// The home of theirs that someone means: the one they are in, or the
    /// first they have.
    fn home_meant(&self, id: u32) -> Option<String> {
        let c = &self.clients[&id];
        self.home_of(&c.room).filter(|(_, h)| h.owner == c.player.key).map(|(n, _)| n.to_string()).or_else(|| self.home_by(&c.player.key))
    }
    /// Where it matters: only if there is no doubt.
    fn home_surely(&self, id: u32) -> Result<String, String> {
        let c = &self.clients[&id];
        let inside = self.home_of(&c.room).is_some_and(|(_, h)| h.owner == c.player.key);
        match &self.homes_by(&c.player.key)[..] {
            [] => Err("You have no home here yet. /home makes one.".into()),
            [one] => Ok(one.clone()),
            v if !inside => Err(format!("You have {} homes here: {}. Go into the one you mean first.", v.len(), v.join(", "))),
            _ => Ok(self.home_meant(id).unwrap()),
        }
    }
    /// Everyone has one home; whoever owns the world can have more.
    fn may_have_more(&self, key: &str) -> bool {
        self.is_owner(key) && self.world.places.len() < self.homes_max
    }
    fn homes_dir(&self) -> PathBuf {
        self.path.with_extension("homes")
    }
    fn room_file(&self, room: &str) -> Option<PathBuf> {
        let (_, h) = self.home_of(room)?;
        Some(self.homes_dir().join(&h.id).join(format!("{}.json", h.rooms[room].file)))
    }

    /// May someone go into this room?
    pub fn may_enter(&self, key: &str, room: &str) -> bool {
        self.home_of(room).is_none_or(|(_, h)| h.who != Who::Friends || h.owner == key || self.lives_with(h, key) || self.rank(key) > 0 || h.guests.iter().chain(&h.mates).any(|g| g.0 == key) || self.let_in(key, first(room)))
    }
    /// Is it the home of a club they are in?
    pub fn lives_with(&self, h: &Home, key: &str) -> bool {
        h.club.as_ref().is_some_and(|c| self.world.clubs.rank(c, key) > 0)
    }
    /// Say that a door stays shut, and show the bell.
    pub fn shut_out(&self, id: u32, room: &str) {
        let n = first(room);
        self.info(id, &format!("That home is only open to people its owner chose. /knock {n} rings the bell."));
        if self.clients[&id].ver >= 5 {
            self.show_porch(id, n);
        }
    }
    /// How a room of a home is listed: with who made it, if a guest did.
    fn titles(h: &Home) -> Vec<String> {
        h.rooms.iter().filter(|r| r.0.contains('/')).map(|(r, k)| match &k.by { Some((_, n)) => format!("{} ({})", last(r), n.split('#').next().unwrap_or("")), None => last(r).to_string() }).collect()
    }

    /// Have a room in memory. False if there is no such room, or it can't
    /// be read.
    pub fn have(&mut self, room: &str) -> bool {
        if self.world.rooms.contains_key(room) {
            return true;
        }
        let Some(p) = self.room_file(room) else { return false };
        let r = std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|s| Ok((serde_json::from_str::<Room>(&s).map_err(|e| e.to_string())?, s)));
        let (mut r, text) = match r {
            Ok(r) => r,
            Err(e) => {
                eprintln!("{room} can't be opened: {}: {e}", p.display());
                return false;
            }
        };
        let ok = (1..=500).contains(&r.w) && (1..=500).contains(&r.h);
        match unhex(&r.tiles).filter(|t| ok && t.len() == (r.w * r.h) as usize) {
            Some(t) => r.map = t,
            None => {
                eprintln!("{room} can't be opened: {} has a bad map", p.display());
                return false;
            }
        }
        // what was thrown out of the world while the room was put away
        r.furniture.retain(|f| self.def(&f.kind).is_some());
        self.homes.written.insert(room.into(), text);
        self.world.rooms.insert(room.into(), r);
        self.settle(room);
        true
    }

    /// Write down rooms of homes that changed, and the list of homes.
    pub fn save_homes(&mut self) {
        for room in self.homes.written.keys().cloned().collect::<Vec<_>>() {
            let Some(r) = self.world.rooms.get_mut(&room) else { continue };
            r.tiles = hex(&r.map);
            let Ok(text) = serde_json::to_string(r) else { continue };
            if self.homes.written[&room] == text {
                continue;
            }
            let ground = r.items.iter().filter_map(|i| i.file.as_ref()).map(|f| f.size).sum();
            let mut made: Vec<String> = r.furniture.iter().filter(|f| builtin(&f.kind).is_none()).map(|f| f.kind.clone()).collect();
            made.sort();
            made.dedup();
            let Some(p) = self.room_file(&room) else { continue };
            if let Err(e) = put(&p, &text) {
                eprintln!("could not save {room}: {e}");
                continue;
            }
            self.homes.written.insert(room.clone(), text);
            if let Some(k) = self.world.places.get_mut(first(&room)).and_then(|h| h.rooms.get_mut(&room)) {
                if k.ground != ground || k.made != made {
                    (k.ground, k.made) = (ground, made);
                    self.homes.changed = true;
                }
            }
        }
        if self.homes.changed {
            match serde_json::to_string(&self.world.places).map_err(std::io::Error::other).and_then(|s| put(&self.homes_dir().join("list.json"), &s)) {
                Ok(()) => self.homes.changed = false,
                Err(e) => eprintln!("could not save the list of homes: {e}"),
            }
        }
    }
    pub fn load_homes(&mut self) -> Result<(), String> {
        let p = self.homes_dir().join("list.json");
        match std::fs::read_to_string(&p) {
            Ok(s) => {
                self.world.places = serde_json::from_str(&s).map_err(|e| format!("{}: {e}", p.display()))?;
                // these name files and folders, which get removed too
                let good = |s: &str| s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit());
                if self.world.places.values().any(|h| !good(&h.id) || h.rooms.values().any(|r| !good(&r.file))) {
                    return Err(format!("{} is damaged", p.display()));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", p.display())),
        }
        self.adopt_old_homes();
        Ok(())
    }
    /// Rooms that /home made before there were homes: a door in the open,
    /// and a keeper.
    fn adopt_old_homes(&mut self) {
        let old: Vec<String> = self.world.rooms.iter().filter(|(n, r)| n.ends_with("'s place") && !r.keepers.is_empty() && r.doors.len() == 1).map(|r| r.0.clone()).collect();
        for n in old {
            let r = &self.world.rooms[&n];
            let owner = r.keepers[0].clone();
            let nick = n.trim_end_matches("'s place").to_string();
            if self.home_by(&owner).is_some() {
                continue;
            }
            let name = self.free_name(&slug(nick.split('#').next().unwrap_or("home")));
            let mut r = self.world.rooms.remove(&n).unwrap();
            r.at_home = true;
            for room in self.world.rooms.values_mut() {
                for d in room.doors.iter_mut().filter(|d| d.to == n) {
                    d.to = name.clone();
                }
            }
            for b in self.world.folk.iter_mut().filter(|b| b.room == n) {
                b.room = name.clone();
            }
            self.cab_moved(&n, &name);
            self.new_home(&name, &owner, &nick, r);
            println!("{n} is now the home \"{name}\"");
        }
    }

    fn taken_name(&self, name: &str) -> bool {
        self.world.places.contains_key(name) || self.world.rooms.keys().any(|r| slug(r) == name)
    }
    fn free_name(&self, want: &str) -> String {
        let base = if bad_name(want).is_some() { format!("home-{want}").chars().take(NAME_MAX - 4).collect::<String>().trim_end_matches('-').to_string() } else { want.to_string() };
        if !self.taken_name(&base) && bad_name(&base).is_none() {
            return base;
        }
        let short: String = base.chars().take(NAME_MAX - 5).collect();
        (2..).map(|n| format!("{short}-{n}")).find(|n| !self.taken_name(n)).unwrap()
    }

    /// A home for a club, named like it if that is free.
    pub fn make_shared(&mut self, club: &str, owner: &str, plan: &Plan) -> String {
        let name = self.free_name(&slug(club));
        self.new_home(&name, owner, &format!("the club {club}"), first_room(&name, owner, plan.like));
        name
    }
    fn new_home(&mut self, name: &str, owner: &str, by: &str, mut r: Room) {
        r.at_home = true;
        let kept = Kept { file: fresh_id(), ..Kept::default() };
        self.day_home(format!("{name} by {by}"));
        self.world.places.insert(name.into(), Home { id: fresh_id(), owner: owner.into(), by: by.into(), club: None, about: String::new(), who: Who::Public, guests: vec![], mates: vec![], made: now(), seen: now(), book: vec![], news: vec![], page: Default::default(), rooms: BTreeMap::from([(name.to_string(), kept)]) });
        self.world.rooms.insert(name.into(), r);
        self.homes.written.insert(name.into(), String::new());
        self.homes.changed = true;
        self.settle(name);
    }

    /// A home that belongs to nobody who can come, to show what one can be.
    pub fn sample_home(&mut self, name: &str, about: &str, like: u8, walls: u8, roof: u8) {
        let key = sha256_hex(format!("dialtone-sample|{name}").as_bytes());
        self.new_home(name, &key, "Dialtone", first_room(name, &key, like));
        self.world.places.get_mut(name).unwrap().about = about.into();
        if let Some(r) = self.world.rooms.get_mut(name) {
            r.items.retain(|i| i.kind != KIND_NOTE);
        }
        if let Err(e) = self.build_house(name, None, walls, roof) {
            println!("{name}: {e}");
        }
    }

    /// Put away rooms that nobody is in.
    pub fn mind_homes(&mut self) {
        let busy: HashSet<&str> = self.clients.values().map(|c| c.room.as_str()).collect();
        self.homes.empty_since.retain(|r, _| !busy.contains(r.as_str()));
        let mut go = vec![];
        for r in self.homes.written.keys().filter(|r| !busy.contains(r.as_str())) {
            match self.homes.empty_since.get(r) {
                Some(t) if t.elapsed() > LINGER => go.push(r.clone()),
                Some(_) => {}
                None => {
                    self.homes.empty_since.insert(r.clone(), Instant::now());
                }
            }
        }
        if go.is_empty() {
            return;
        }
        self.save_homes();
        for r in go {
            // one that could not be written stays
            let same = self.world.rooms.get_mut(&r).is_some_and(|m| { m.tiles = hex(&m.map); serde_json::to_string(m).is_ok_and(|t| self.homes.written.get(&r) == Some(&t)) });
            if same {
                self.world.rooms.remove(&r);
                self.homes.written.remove(&r);
                self.homes.empty_since.remove(&r);
                self.jukes.remove(&r);
            }
        }
    }
    pub fn away(&self, room: &str) -> bool {
        !self.world.rooms.contains_key(room) && self.home_of(room).is_some()
    }

    // ---- going there ----

    /// Where the way out of a home leads.
    pub fn doorstep(&self, room: &str) -> (i32, i32) {
        let main = &self.world.rooms[MAIN];
        match main.doors.iter().find(|d| d.to == first(room)) {
            Some(d) => main.landing(d.x, d.y),
            None => main.spawn_point(),
        }
    }
    /// `mira/cellar`, or a room of the world itself, however it is written.
    fn look_up(&self, place: &str) -> Option<String> {
        let mut p = place.trim_matches('/').splitn(2, '/');
        let (a, b) = (slug(p.next()?), p.next().map(slug).unwrap_or_default());
        if let Some(h) = self.world.places.get(&a) {
            return h.rooms.keys().find(|r| if b.is_empty() { **r == a } else { r.contains('/') && slug(last(r)) == b }).cloned();
        }
        self.world.rooms.iter().find(|(n, r)| !r.at_home && slug(n) == a).map(|r| r.0.clone())
    }
    pub fn go_to(&mut self, id: u32, place: &str) {
        let key = self.clients[&id].player.key.clone();
        if place.trim_matches('/').is_empty() || matches!(place, "start" | "main" | "outside") {
            let (x, y) = self.world.rooms[MAIN].spawn_point();
            return self.enter(id, MAIN, x, y);
        }
        let Some(room) = self.look_up(place) else {
            return self.info(id, &format!("There is no {} here. H lists the homes and places there are.", clean_text(place, 60)));
        };
        if !self.may_enter(&key, &room) {
            return self.shut_out(id, &room);
        }
        if !self.have(&room) {
            return self.info(id, "That room can't be opened just now. Its owner should tell whoever runs this world.");
        }
        let r = &self.world.rooms[&room];
        let (x, y) = r.doors.first().map_or_else(|| r.spawn_point(), |d| r.landing(d.x, d.y));
        self.enter(id, &room, x, y);
    }

    pub fn home_list(&self, id: u32) {
        let key = &self.clients[&id].player.key;
        let staff = self.rank(key) > 0;
        let mut here: HashMap<&str, u32> = HashMap::new();
        for c in self.clients.values().filter(|c| c.sock.is_some()) {
            *here.entry(first(&c.room)).or_default() += 1;
        }
        let mut homes: Vec<Card> = self.world.places.iter().filter(|(_, h)| h.owner == *key || staff || h.who == Who::Public || self.lives_with(h, key) || h.guests.iter().chain(&h.mates).any(|g| g.0 == *key)).map(|(n, h)| Card {
            name: n.clone(), by: h.by.clone(), key: h.owner.clone(), about: h.about.clone(), who: h.who, here: here.get(n.as_str()).copied().unwrap_or(0),
            rooms: Self::titles(h), seen: h.seen, made: h.made, mine: h.owner == *key, page: h.page.there(),
        }).collect();
        homes.extend(self.world.rooms.iter().filter(|(n, r)| !r.at_home && *n != MAIN).map(|(n, _)| Card { name: n.clone(), by: String::new(), key: String::new(), about: String::new(), who: Who::Public, here: here.get(n.as_str()).copied().unwrap_or(0), rooms: vec![], seen: 0, made: 0, mine: false, page: false }));
        // a message may be a million bytes: in a very big world the rooms of
        // the homes nobody goes to are left out first, then those homes
        homes.sort_by_key(|h| (!h.mine, h.here == 0, Reverse(h.seen)));
        let mut size = 0;
        homes.retain_mut(|h| {
            if size > 400_000 {
                h.rooms.clear();
            }
            size += 260 + h.about.len() * 2 + h.rooms.iter().map(|r| r.len() * 2 + 3).sum::<usize>();
            size < 900_000
        });
        self.tell(id, &S2C::Homes { homes, can_make: self.may(key, "home"), more: self.may_have_more(key) });
    }

    // ---- making one ----

    fn plan_of(&self, name: &str) -> Plan {
        let h = &self.world.places[name];
        let b = self.world.houses.iter().find(|b| b.house.room == name);
        Plan { name: name.into(), about: h.about.clone(), who: h.who, house: b.is_some(), walls: b.map_or(0, |b| b.house.walls), roof: b.map_or(0, |b| b.house.roof), like: 0 }
    }
    /// The window for a home there is, or for another.
    pub fn show_plan(&self, id: u32, home: Option<String>) {
        let c = &self.clients[&id];
        let m = match home {
            Some(n) => {
                let h = &self.world.places[&n];
                S2C::HomePlan { plan: self.plan_of(&n), new: false, guests: h.guests.iter().map(|g| g.1.clone()).chain(h.mates.iter().map(|g| format!("{}, may make rooms", g.1))).collect(), rooms: Self::titles(h) }
            }
            None => {
                let nick = c.player.name.split('#').next().unwrap_or("home").to_string();
                let pick = |n: usize, salt: usize| (c.player.key.bytes().map(|b| b as usize).sum::<usize>() + salt * 7) % n;
                S2C::HomePlan { plan: Plan { name: self.free_name(&slug(&nick)), house: self.world.rooms[MAIN].land.is_some(), walls: pick(WALLS.len(), 1) as u8, roof: pick(ROOFS.len(), 3) as u8, ..Plan::default() }, new: true, guests: vec![], rooms: vec![] }
            }
        };
        self.tell(id, &m);
    }

    pub fn home_set(&mut self, id: u32, mut plan: Plan, at: Option<(i32, i32)>) {
        let (key, by) = { let p = &self.clients[&id].player; (p.key.clone(), p.name.split(" (bot)").next().unwrap_or("").to_string()) };
        plan.about = clean_text(plan.about.trim(), ABOUT_MAX);
        (plan.walls, plan.roof) = (plan.walls % WALLS.len() as u8, plan.roof % ROOFS.len() as u8);
        // someone with several says which by its name; a name that is none of
        // theirs is for another one
        let had = if self.world.places.get(&plan.name).is_some_and(|h| h.owner == key) { Some(plan.name.clone()) } else if self.is_owner(&key) { None } else { self.home_by(&key) };
        let (name, new) = match had {
            Some(n) => (n, false),
            None => {
                if !self.may(&key, "home") {
                    return self.info(id, "Builders can make a home here, and the owner of this world chooses them. Someone who has a home can let you make a room in it.");
                }
                if self.world.places.len() >= self.homes_max {
                    return self.info(id, "This world has as many homes as it can hold.");
                }
                let name = plan.name.clone();
                if let Some(why) = bad_name(&name) {
                    return self.info(id, why);
                }
                if self.taken_name(&name) {
                    return self.info(id, &format!("There is already a {name} here. Choose another name."));
                }
                (name, true)
            }
        };
        // where its house goes is settled before anything is made
        let main = self.world.rooms[MAIN].land.is_some();
        let mut note = String::new();
        let standing = self.world.houses.iter().any(|b| b.house.room == name);
        if let (true, Some(at), true) = (plan.house, at, main) {
            if let Some(why) = self.no_house_at(at.0, at.1, &name, self.may(&key, "places")) {
                return self.info(id, why);
            }
        }
        if new {
            let r = first_room(&name, &key, plan.like);
            self.new_home(&name, &key, &by, r);
        }
        let h = self.world.places.get_mut(&name).unwrap();
        let shut = plan.who == Who::Friends && h.who != Who::Friends;
        (h.about, h.who) = (plan.about, plan.who);
        if h.club.is_none() {
            h.by = by;
        }
        self.homes.changed = true;
        if plan.house && main {
            if !standing || at.is_some() {
                self.pull_down(&name);
                let far = self.build_house(&name, at, plan.walls, plan.roof);
                note = match far {
                    Ok(true) => " Its house is on the map, on a path from the start.".into(),
                    Ok(false) => " Its house is on the map, but too far out for a path.".into(),
                    Err(e) => format!(" {e}"),
                };
            } else if let Some(b) = self.world.houses.iter_mut().find(|b| b.house.room == name) {
                (b.house.walls, b.house.roof) = (plan.walls, plan.roof);
            }
            self.show_houses();
        } else if standing {
            self.pull_down(&name);
            self.show_houses();
        } else if plan.house {
            note = " This world's map has no room for houses, so it is only in the list.".into();
        }
        self.save();
        if shut {
            self.turn_out(&name);
        }
        if new {
            self.go_to(id, &name);
            self.info(id, &format!("This is your home, {name}.{note} H lists all homes here; /home changes yours.{}", if self.may_have_more(&key) { " /home new makes another." } else { "" }));
        } else {
            self.info(id, &format!("Your home {name} is changed.{note}"));
        }
    }
    /// Send out whoever may no longer be in a home.
    pub fn turn_out(&mut self, name: &str) {
        for (id, key) in self.clients.values().filter(|c| first(&c.room) == name && c.sock.is_some()).map(|c| (c.player.id, c.player.key.clone())).collect::<Vec<_>>() {
            if self.world.places.contains_key(name) && self.may_enter(&key, name) {
                continue;
            }
            let (x, y) = self.doorstep(name);
            self.enter(id, MAIN, x, y);
            self.info(id, &format!("{name} isn't open to you now."));
        }
    }

    pub fn home_command(&mut self, id: u32, key: &str, verb: &str, rest: &str) {
        let mine = self.home_meant(id);
        match verb {
            "home" if rest.is_empty() => {
                if self.clients[&id].ver >= 4 {
                    let all = self.homes_by(key);
                    if all.len() > 1 {
                        self.info(id, &format!("Your homes here: {}. /home NAME changes one, /home new makes another.", all.join(", ")));
                    }
                    return self.show_plan(id, mine);
                }
                // clients from before there were homes have no window for it
                match mine {
                    Some(n) => self.go_to(id, &n),
                    None => {
                        let nick = self.clients[&id].player.name.split('#').next().unwrap_or("home").to_string();
                        let name = self.free_name(&slug(&nick));
                        self.home_set(id, Plan { name, ..Plan::default() }, None);
                    }
                }
            }
            "home" if rest == "new" => {
                if self.home_by(key).is_some() && !self.is_owner(key) {
                    return self.info(id, "Everyone can have one home here. /home changes yours, and /room NAME adds rooms to it.");
                }
                if self.clients[&id].ver < 4 {
                    return self.info(id, "Your Dialtone is too old for that.");
                }
                self.show_plan(id, None);
            }
            "home" if self.world.places.get(rest).is_some_and(|h| h.owner == key) && self.clients[&id].ver >= 4 => self.show_plan(id, Some(rest.into())),
            "home" if rest.starts_with("remove") => match self.home_surely(id) {
                Err(e) => self.info(id, &e),
                Ok(n) if rest == "remove" => self.info(id, &format!("That erases {n}, all its rooms and what is in them, for good. Type /home remove yes to do it.")),
                Ok(n) if rest == "remove yes" => {
                    self.remove_home(&n);
                    self.info(id, &format!("{n} is gone, and the ground where it stood is as it was."));
                }
                _ => self.info(id, "/home remove takes your home away."),
            },
            "home" => {
                self.info(id, "/home opens your home's settings, or makes you one. /home remove takes it away.");
            }
            "guest" | "roommate" => {
                let make = verb == "roommate";
                let n = match self.home_surely(id) {
                    Ok(n) => n,
                    Err(e) => return self.info(id, &e),
                };
                if rest.is_empty() {
                    let h = &self.world.places[&n];
                    let g: Vec<&str> = if make { &h.mates } else { &h.guests }.iter().map(|g| g.1.as_str()).collect();
                    let g = if g.is_empty() { "nobody".into() } else { g.join(", ") };
                    return self.info(id, &if make { format!("May make rooms in your home: {g}. /roommate NAME allows someone, or no longer.") } else { format!("On the list of {n}: {g}. /guest NAME puts someone on it or takes them off.") });
                }
                // someone on the list can be taken off when they are not here
                let pat = rest.to_lowercase();
                let on: Vec<(String, String)> = if make { &self.world.places[&n].mates } else { &self.world.places[&n].guests }.iter().filter(|g| g.1.to_lowercase().starts_with(&pat)).cloned().collect();
                let who = match &on[..] {
                    [one] => Ok(one.clone()),
                    _ => self.whom(rest),
                };
                match who {
                    Ok((k, _)) if k == key => self.info(id, "You can always come in."),
                    Ok((k, name)) => {
                        let h = self.world.places.get_mut(&n).unwrap();
                        let list = if make { &mut h.mates } else { &mut h.guests };
                        let was = list.len();
                        list.retain(|g| g.0 != k);
                        let off = list.len() < was;
                        if !off && list.len() >= GUESTS_MAX {
                            return self.info(id, "Your list is full.");
                        }
                        if !off {
                            list.push((k.clone(), name.clone()));
                        }
                        let who = h.who;
                        self.homes.changed = true;
                        self.save();
                        if off {
                            self.turn_out(&n);
                        }
                        if make {
                            for c in self.clients.values().filter(|c| c.player.key == k).map(|c| c.player.id).collect::<Vec<_>>() {
                                self.info(c, &if off { format!("You can't make more rooms in {n} now. Those you made stay.") } else { format!("You can make rooms in {n} now: go there and type /room NAME where the door should go.") });
                            }
                            return self.info(id, &format!("{name} {} make rooms in your home.{}", if off { "can no longer" } else { "can" }, if off { " Those they made stay; /undoor beside a door removes one." } else { "" }));
                        }
                        self.info(id, &format!("{name} is {} your list.{}", if off { "off" } else { "on" }, if who == Who::Friends { "" } else { " It counts when your home is for friends only; /home changes that." }));
                    }
                    Err(e) => self.info(id, &e),
                }
            }
            "room" | "stairs" => {
                let stairs = verb == "stairs";
                let c = &self.clients[&id];
                let (here, x, y) = (c.room.clone(), c.player.x, c.player.y);
                let Some((n, h)) = self.home_of(&here).map(|(n, h)| (n.to_string(), h)).filter(|(_, h)| h.owner == key || self.is_owner(key) || self.lives_with(h, key) || h.mates.iter().any(|m| m.0 == key)) else {
                    return self.info(id, "Go into your own home first, and stand where the door should go. In somebody else's, they have to allow it with /roommate.");
                };
                let mut name = clean_text(rest, 24).replace('/', "-");
                let mut way = 0i8;
                if stairs {
                    let (up, called) = name.split_once(' ').map_or((name.as_str(), ""), |(a, b)| (a, b.trim()));
                    way = match up { "up" => 1, "down" => -1, _ => return self.info(id, "Usage: /stairs up, or /stairs down, and a name for the new level if you like. Stand where they should go.") };
                    if self.world.rooms[&here].doors.iter().any(|d| d.stairs == way) {
                        return self.info(id, if way > 0 { "There are stairs up in this room already. Go up, and on from there." } else { "There are stairs down in this room already. Go down, and on from there." });
                    }
                    let level = self.world.rooms[&here].level + way as i32;
                    let base = match level { 0 => "Ground floor".into(), l if l > 0 => format!("Level {}", l + 1), -1 => "Cellar".into(), l => format!("Cellar {}", -l) };
                    // the same level can be reached from more than one room
                    let free = |n: &str| !h.rooms.keys().any(|r| r.contains('/') && slug(last(r)) == slug(n));
                    name = if !called.is_empty() { called.into() } else { std::iter::once(base.clone()).chain((2..).map(|n| format!("{base} ({n})"))).find(|n| free(n)).unwrap() };
                }
                if slug(&name).is_empty() {
                    return self.info(id, "Usage: /room NAME - stand beside the wall where the door to it should go.");
                }
                if h.rooms.len() > self.rooms_each {
                    return self.info(id, &format!("A home can have {} rooms.", self.rooms_each));
                }
                if h.rooms.keys().any(|r| r.contains('/') && slug(last(r)) == slug(&name)) {
                    return self.info(id, "There is already a room with that name in this home.");
                }
                let spot = if stairs {
                    if self.room(id).special(x, y) || self.room(id).items.iter().any(|i| (i.x, i.y) == (x, y)) || !self.room(id).free(x, y) {
                        return self.info(id, "Stairs need a clear bit of floor. Stand somewhere else.");
                    }
                    ((x, y), (0, 0))
                } else {
                    match self.wall_by(&here, x, y) {
                        Some(s) => s,
                        None => return self.info(id, "A door goes in a wall: stand right beside one, not in a corner or next to another door. If the walls are full, /stairs up adds another level."),
                    }
                };
                let owner = h.owner.clone();
                let by = (h.owner != key && !self.is_owner(key)).then(|| (key.to_string(), self.clients[&id].player.name.clone()));
                // a guest only has a share of the rooms
                let share = (self.rooms_each / 4).max(1);
                if by.is_some() && !h.club.as_ref().is_some_and(|c| self.world.clubs.rank(c, key) >= proto::clubs::OFFICER) && h.rooms.values().filter(|k| k.by.as_ref().is_some_and(|b| b.0 == key)).count() >= share {
                    return self.info(id, &format!("A guest can make {share} rooms in one home."));
                }
                let full = format!("{n}/{name}");
                let level = self.world.rooms[&here].level + way as i32;
                let (room, back) = if stairs {
                    // another level is as big as the one it starts from
                    let (w, h) = { let r = &self.world.rooms[&here]; (r.w, r.h) };
                    (Room::new(w, h, sky::walls(w, h)), (x, y))
                } else {
                    behind(spot.1)
                };
                join(&mut self.world, &here, spot.0, &full, room, back, !stairs, way);
                let r = self.world.rooms.get_mut(&full).unwrap();
                r.at_home = true;
                r.level = level;
                r.keepers.push(owner);
                // whoever makes a room furnishes it
                r.keepers.extend(by.iter().map(|b| b.0.clone()));
                self.world.places.get_mut(&n).unwrap().rooms.insert(full.clone(), Kept { file: fresh_id(), by, ..Kept::default() });
                self.homes.written.insert(full, String::new());
                self.homes.changed = true;
                self.save();
                if stairs {
                    self.cast(&here, &S2C::Doors { doors: self.world.rooms[&here].door_list() });
                    self.info(id, &format!("The stairs lead to {name}. Step off and back on to take them."));
                } else {
                    self.new_door(&here, spot.0);
                    self.info(id, &format!("{name} is there, behind the door in the wall beside you."));
                }
            }
            "homelist" => {
                let t = now();
                let mut v: Vec<(&String, &Home)> = self.world.places.iter().collect();
                v.sort_by_key(|h| h.1.seen);
                let l: Vec<String> = v.iter().map(|(n, h)| format!("{n}: {}, {} rooms, last there {}", h.by, h.rooms.len(), days(t.saturating_sub(h.seen)))).collect();
                if l.is_empty() {
                    self.info(id, "Nobody has a home here yet.");
                }
                for l in l.iter().take(60) {
                    self.info(id, l);
                }
                if l.len() > 60 {
                    self.info(id, &format!("And {} who were there more recently.", l.len() - 60));
                }
            }
            _ => {
                let (n, yes) = rest.split_once(' ').unwrap_or((rest, ""));
                let Some(h) = self.world.places.get(n) else { return self.info(id, "No home is called that. /homelist lists them.") };
                if yes != "yes" {
                    let t = format!("That erases {n}, the home of {}, with {} rooms. Type /unhome {n} yes to do it.", h.by, h.rooms.len());
                    return self.info(id, &t);
                }
                let by = h.by.clone();
                self.remove_home(n);
                self.note_by(id, format!("removed {n}, the home of {by}"));
                self.info(id, &format!("{n} is gone."));
            }
        }
    }

    pub fn remove_home(&mut self, name: &str) {
        let Some(h) = self.world.places.get(name).cloned() else { return };
        self.pull_down(name);
        self.show_houses();
        // everyone out first
        for id in self.clients.values().filter(|c| first(&c.room) == name).map(|c| c.player.id).collect::<Vec<_>>() {
            let (x, y) = self.world.rooms[MAIN].spawn_point();
            self.enter(id, MAIN, x, y);
        }
        for r in h.rooms.keys() {
            self.drop_room(r);
        }
        if let Some(gone) = self.world.places.remove(name) {
            self.forget_looks(&gone.page.photos.into_values().collect::<Vec<_>>());
        }
        self.homes.changed = true;
        let _ = std::fs::remove_dir_all(self.homes_dir().join(&h.id));
        self.save();
    }
    /// Forget one room of a home, with everything in it.
    pub fn drop_room(&mut self, room: &str) {
        if self.have(room) {
            let spots: Vec<(i32, i32)> = self.world.rooms[room].items.iter().map(|i| (i.x, i.y)).collect();
            for (x, y) in spots {
                self.clear_spot(room, x, y);
            }
            if let Some(r) = self.world.rooms.get_mut(room) {
                let all: Vec<_> = std::mem::take(&mut r.shelves).into_values().flatten().collect();
                self.forget_looks(&all);
            }
        }
        if let Some(p) = self.room_file(room) {
            let _ = std::fs::remove_file(p);
        }
        self.world.rooms.remove(room);
        self.world.folk.retain(|b| b.room != room);
        self.homes.written.remove(room);
        self.homes.empty_since.remove(room);
        self.jukes.remove(room);
        if let Some(h) = self.world.places.get_mut(first(room)) {
            h.rooms.remove(room);
        }
        self.homes.changed = true;
    }

    /// The owner of a home is in it: worth remembering, once a day is enough.
    pub fn at_home(&mut self, id: u32) {
        let c = &self.clients[&id];
        let (room, key) = (first(&c.room).to_string(), c.player.key.clone());
        if let Some(h) = self.world.places.get_mut(&room).filter(|h| h.owner == key && now().saturating_sub(h.seen) > 3600) {
            h.seen = now();
            self.homes.changed = true;
            self.dirty = true;
        }
    }
    pub fn homes_status(&self) -> serde_json::Value {
        let mut v: Vec<_> = self.world.places.iter().map(|(n, h)| serde_json::json!({"name": n, "by": h.by, "rooms": h.rooms.len(), "seen": h.seen, "who": match h.who { Who::Public => "everyone", Who::Friends => "friends only", Who::Hidden => "not listed" }})).collect();
        v.sort_by_key(|h| h["seen"].as_u64());
        v.truncate(300);
        serde_json::json!(v)
    }
}

/// The first room of a new home.
fn first_room(name: &str, key: &str, like: u8) -> Room {
    let (mut r, (dx, dy)) = behind((0, -1));
    r.set_tile(dx, dy, T_FLOOR);
    r.doors.push(DoorDef { x: dx, y: dy, to: MAIN.into(), tx: 0, ty: 0, stairs: 0, wall: true });
    r.keepers.push(key.into());
    for (i, (kind, x, y)) in pins::furnished(like).into_iter().enumerate() {
        r.furniture.push(Furn { id: i as u32 + 1, kind: kind.into(), x, y, flip: false });
    }
    r.items.push(WorldItem { x: 10, y: 7, kind: KIND_NOTE, name: "Dialtone".into(), file: None, note: Some(format!("This is your home. U furnishes it and B changes the walls and floor. Beside a wall, /room NAME puts a door in it to a new room. /stairs up adds another level. /home changes who may come in. Visitors can write in the guestbook. People find it in the list (H), or at this world's address with /{name} after it. /pickup clears this note away.")), thing: None, by: key.into() });
    r
}

fn days(secs: u64) -> String {
    match secs / 86_400 {
        0 => "today".into(),
        1 => "yesterday".into(),
        d => format!("{d} days ago"),
    }
}

/// Replace a file in one step, making its folder if need be.
pub fn put(p: &std::path::Path, text: &str) -> std::io::Result<()> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = p.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp)?;
    std::io::Write::write_all(&mut f, text.as_bytes())?;
    if !p.exists() {
        // where there was nothing before, a power cut could leave an empty file
        f.sync_data()?;
    }
    drop(f);
    std::fs::rename(&tmp, p)
}
