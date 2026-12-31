//! Who may change what, and taking back what was changed.
//!
//! Outside is for the owner and whoever has a rank that allows it. In homes,
//! only those they belong to build. What someone changes is remembered for a while, so that
//! they can undo it.

use super::*;

/// How many steps back one can go.
const STEPS: usize = 200;
const BEYOND: &str = "That is outside the area where you can build.";

/// What was on a piece when it was taken away.
#[derive(Default)]
pub struct On {
    pub pin: Option<(proto::pins::Kind, pins::Board)>,
    pub shelf: Option<(bool, Vec<shelves::Kept>)>,
    pub cab: Option<String>,
    pub wires: Option<wires::Loose>,
}
impl On {
    fn is_empty(&self) -> bool {
        self.pin.is_none() && self.shelf.is_none() && self.cab.is_none() && self.wires.is_none()
    }
}

pub enum What {
    /// where, what was there and what is now
    Tiles(Vec<(i32, i32, u8, u8)>),
    Put(Furn),
    Took(Furn, On),
    /// a note, or something to take
    Laid(WorldItem),
    Cleared(WorldItem),
    /// all of these, one after another
    Many(Vec<What>),
}
impl What {
    fn each(&mut self, f: &mut impl FnMut(&mut What)) {
        match self {
            What::Many(v) => v.iter_mut().for_each(|w| w.each(f)),
            w => f(w),
        }
    }
}

struct Step {
    room: String,
    what: What,
    /// one action with the step before it: a piece that was moved
    joined: bool,
}

/// What one person has changed, and what of that they took back.
#[derive(Default)]
pub struct Past {
    done: Vec<Step>,
    undone: Vec<Step>,
    /// the last thing was picking a piece up, to put it elsewhere
    lifted: bool,
}

const UNPAID: &str = "That piece is for sale here. Buy it first: press U, then \"This world\".";

/// Why something could not be taken back.
pub enum No {
    /// not now, but maybe later
    Wait(&'static str),
    /// it can never be
    Gone(&'static str),
}

const CHANGED: &str = "That has been changed since, so it stays as it is.";

fn same(a: &WorldItem, b: &WorldItem) -> bool {
    (a.x, a.y, a.kind, &a.name, &a.note, &a.by) == (b.x, b.y, b.kind, &b.name, &b.note, &b.by) && a.thing.is_none() && a.file.is_none()
}

impl State {
    // ---- who may ----

    /// The open country, and other places outdoors that are nobody's home.
    pub fn is_outside(&self, room: &str) -> bool {
        room == MAIN || (self.home_of(room).is_none() && self.outdoors(room))
    }
    pub fn builds_in(&self, key: &str, room: &str) -> bool {
        if self.is_owner(key) {
            return true;
        }
        let keeps = self.world.rooms.get(room).is_some_and(|r| r.keepers.iter().any(|k| k == key));
        if let Some((_, h)) = self.home_of(room) {
            // of a club: those who are in it now, whoever made the room
            return if h.club.is_some() { self.lives_with(h, key) } else { keeps };
        }
        if self.is_outside(room) { self.may(key, "outside") } else { keeps || self.may(key, "rooms") }
    }
    /// The same for one place: there may be an area for some there.
    pub fn builds_at(&self, key: &str, room: &str, x: i32, y: i32) -> bool {
        self.builds_in(key, room) || self.area_lets(key, room, x, y)
    }
    /// May this player build where they stand?
    pub fn builds_here(&self, id: u32) -> bool {
        let c = &self.clients[&id];
        self.builds_at(&c.player.key, &c.room, c.player.x, c.player.y)
    }
    /// Why not, for someone who tried.
    pub fn why_not(&self, id: u32) -> &'static str {
        let room = &self.clients[&id].room;
        if self.is_outside(room) {
            "Only the owner and admins can change the outside. In a home of your own you can build: press H, or type /home."
        } else if self.home_of(room).is_some() {
            "This is somebody's home. Only they can change it."
        } else {
            "You can't build in this room. The world's owner can let you, with /keeper."
        }
    }

    // ---- changing things ----

    fn keep_step(&mut self, id: u32, what: What) {
        let c = &self.clients[&id];
        self.keep_step_in(c.player.key.clone(), c.room.clone(), what);
    }
    pub fn keep_step_in(&mut self, key: String, room: String, what: What) {
        self.changed(&key, &room, &what);
        if self.past.len() > 60 {
            let here: HashSet<&String> = self.clients.values().map(|c| &c.player.key).collect();
            let gone: Vec<String> = self.past.keys().filter(|k| !here.contains(k)).cloned().collect();
            let old = gone.iter().filter_map(|k| self.past.remove(k)).flat_map(|p| p.done.into_iter().chain(p.undone)).collect();
            self.let_go(old);
        }
        let p = self.past.entry(key).or_default();
        // putting down what was just lifted is one move
        let joined = match (&what, p.done.last()) {
            (What::Put(f), Some(Step { room: r, what: What::Took(l, on), .. })) => *r == room && l.kind == f.kind && on.is_empty() && p.lifted,
            _ => false,
        };
        p.lifted = false;
        p.done.push(Step { room, what, joined });
        let mut old: Vec<Step> = p.undone.drain(..).collect();
        if p.done.len() > STEPS {
            old.push(p.done.remove(0));
        }
        self.let_go(old);
    }
    /// Pictures that were kept only to be put back.
    fn let_go(&self, old: Vec<Step>) {
        for mut s in old {
            s.what.each(&mut |w| {
                if let What::Took(_, On { shelf: Some((_, v)), .. }) = w {
                    self.forget_looks(v);
                }
            });
        }
    }

    /// Lay a tile and show it. Nothing if it was like that already.
    fn lay_tile(&mut self, room: &str, x: i32, y: i32, tile: u8) -> Result<Option<u8>, &'static str> {
        let was = self.change_tile(room, x, y, tile)?;
        if was.is_some() {
            self.cast(room, &S2C::Tile { x, y, tile });
        }
        Ok(was)
    }
    /// Lay many. What was changed, how many could not be, and why not.
    fn lay_all(&mut self, room: &str, tiles: impl Iterator<Item = (i32, i32, u8)>) -> (Vec<(i32, i32, u8, u8)>, usize, &'static str) {
        let (mut did, mut not, mut why) = (vec![], 0, "");
        for (x, y, t) in tiles {
            match self.change_tile(room, x, y, t) {
                Ok(Some(was)) => did.push((x, y, was, t)),
                Ok(None) => {}
                Err(e) => (not, why) = (not + 1, e),
            }
        }
        if let [(x, y, _, tile)] = did[..] {
            self.cast(room, &S2C::Tile { x, y, tile });
        } else if !did.is_empty() {
            let all = S2C::Painted { tiles: did.iter().map(|d| (d.0, d.1, d.3)).collect() };
            for c in self.clients.values().filter(|c| c.room == room && !c.player.away) {
                if c.ver >= 9 {
                    self.tell(c.player.id, &all);
                } else {
                    did.iter().for_each(|d| self.tell(c.player.id, &S2C::Tile { x: d.0, y: d.1, tile: d.3 }));
                }
            }
        }
        (did, not, why)
    }
    fn change_tile(&mut self, room: &str, x: i32, y: i32, tile: u8) -> Result<Option<u8>, &'static str> {
        let occupied = self.clients.values().any(|c| c.room == room && c.player.x == x && c.player.y == y);
        let r = &self.world.rooms[room];
        let Some(was) = r.tile(x, y).filter(|t| *t != tile && tile < TILE_COUNT) else { return Ok(None) };
        if !walkable(tile) && r.furniture.iter().any(|f| self.def(&f.kind).is_some_and(|d| d.covers((f.x, f.y), x, y))) {
            return Err("There is furniture there. Take it away first.");
        }
        if room == MAIN && self.in_a_house(x, y) {
            return Err("That belongs to a house.");
        }
        if !walkable(tile) && r.special(x, y) {
            return Err("There is a way through there.");
        }
        if !walkable(tile) && r.shuts_in(&[(x, y)]) {
            return Err("That is right in front of a door, and would block it.");
        }
        if !walkable(tile) && occupied {
            return Err("Someone is standing there.");
        }
        if !self.world.rooms.get_mut(room).unwrap().set_tile(x, y, tile) {
            return Err("This world's land has as many changes as it can hold.");
        }
        if !matches!(tile, T_GRASS | T_FLOWERS) {
            self.field_cover(room, x, y);
        }
        self.dirty = true;
        Ok(Some(was))
    }

    /// Put a piece down. It takes what its maker has in hand for it.
    fn put(&mut self, id: u32, room: &str, kind: String, (x, y): (i32, i32), flip: bool) -> Result<Furn, &'static str> {
        let d = self.def(&kind).ok_or("This world doesn't have that piece.")?;
        if !self.builds_under(id, &kind, x, y) {
            return Err(BEYOND);
        }
        // far-out numbers are simply not floor
        if x.unsigned_abs() > land::EDGE as u32 || y.unsigned_abs() > land::EDGE as u32 {
            return Err("It needs clear floor.");
        }
        if let Some(why) = self.no_room_for(room, &d, x, y) {
            return Err(why);
        }
        let r = self.world.rooms.get_mut(room).unwrap();
        let piece = Furn { id: r.furniture.iter().map(|f| f.id).max().unwrap_or(0) + 1, kind, x, y, flip };
        r.furniture.push(piece.clone());
        if cabinets::holds(&piece.kind) {
            self.cab_placed(id, room, piece.id);
        }
        self.pin_placed(id, room, piece.id);
        self.shelf_placed(id, room, piece.id);
        self.wires_placed(id, room, &piece);
        if piece.kind == "frame" {
            self.show_hung(room, None);
        }
        self.settle(room);
        self.dirty = true;
        self.cast(room, &S2C::Placed { piece: piece.clone() });
        self.react(room);
        Ok(piece)
    }

    /// Take a piece away. What was on it goes into its owner's hands.
    fn take_away(&mut self, id: u32, room: &str, piece: u32) -> Option<Furn> {
        let f = self.world.rooms[room].furniture.iter().find(|f| f.id == piece)?.clone();
        self.cab_lifted(id, room, piece);
        self.pin_lifted(id, room, piece);
        self.shelf_lifted(id, room, piece);
        self.wires_lifted(id, room, &f);
        self.world.rooms.get_mut(room).unwrap().furniture.retain(|f| f.id != piece);
        self.settle(room);
        self.dirty = true;
        self.cast(room, &S2C::Unplaced { id: piece });
        self.react(room);
        Some(f)
    }
    /// Swap what someone has in hand for something else.
    fn in_hand(&mut self, id: u32, on: On) -> On {
        let c = self.clients.get_mut(&id).unwrap();
        On { pin: std::mem::replace(&mut c.held_pin, on.pin), shelf: std::mem::replace(&mut c.held_shelf, on.shelf), cab: std::mem::replace(&mut c.lifted, on.cab), wires: std::mem::replace(&mut c.held_wires, on.wires) }
    }
    /// The same, with what was on it kept apart.
    fn take_whole(&mut self, id: u32, room: &str, piece: u32) -> Option<(Furn, On)> {
        let had = self.in_hand(id, On::default());
        let f = self.take_away(id, room, piece);
        let on = self.in_hand(id, had);
        Some((f?, on))
    }

    // ---- what people ask for ----

    /// Leave out what is not in an area of theirs. False if nothing is left.
    fn within<T>(&self, id: u32, spots: &mut Vec<T>, at: impl Fn(&T) -> (i32, i32)) -> bool {
        let c = &self.clients[&id];
        if !self.builds_in(&c.player.key, &c.room) {
            spots.retain(|s| { let (x, y) = at(s); self.builds_at(&c.player.key, &c.room, x, y) });
            if spots.is_empty() {
                self.info(id, BEYOND);
                return false;
            }
        }
        true
    }

    pub fn set_tile(&mut self, id: u32, x: i32, y: i32, tile: u8) {
        if !self.builds_some(id) {
            return self.info(id, self.why_not(id));
        }
        if !self.within(id, &mut vec![(x, y)], |p| *p) {
            return;
        }
        let room = self.clients[&id].room.clone();
        match self.lay_tile(&room, x, y, tile) {
            Ok(Some(was)) => self.keep_step(id, What::Tiles(vec![(x, y, was, tile)])),
            Ok(None) => {}
            Err(e) => self.info(id, e),
        }
    }
    /// What someone does with their body, for those around to see.
    pub fn emote(&mut self, id: u32, what: u8) {
        if what as usize > EMOTES.len() {
            return;
        }
        let c = self.clients.get_mut(&id).unwrap();
        if c.emoted.replace(Instant::now()).is_some_and(|t| t.elapsed() < Duration::from_millis(250)) {
            return;
        }
        c.player.pose = if lasts(what) { what } else { 0 };
        let room = c.room.clone();
        for c in self.clients.values().filter(|c| c.room == room && c.ver >= 13) {
            self.tell(c.player.id, &S2C::Emote { id, what });
        }
    }
    pub fn put_furniture(&mut self, id: u32, kind: String, x: i32, y: i32, flip: bool) {
        if !self.builds_some(id) {
            return self.info(id, self.why_not(id));
        }
        let room = self.clients[&id].room.clone();
        // one may move what somebody else bought
        let key = self.clients[&id].player.key.clone();
        let moved = self.clients.get_mut(&id).unwrap().took.take().is_some_and(|k| k == kind);
        if !moved && !self.has_piece(&key, &kind) {
            return self.info(id, UNPAID);
        }
        match self.put(id, &room, kind, (x, y), flip) {
            Ok(f) => self.keep_step(id, What::Put(f)),
            Err(e) => self.info(id, e),
        }
    }
    pub fn lift_furniture(&mut self, id: u32, piece: u32) {
        if !self.builds_some(id) {
            return self.info(id, self.why_not(id));
        }
        let room = self.clients[&id].room.clone();
        if self.world.rooms[&room].furniture.iter().any(|f| f.id == piece && !self.builds_under(id, &f.kind, f.x, f.y)) {
            return self.info(id, BEYOND);
        }
        match self.take_away(id, &room, piece) {
            Some(f) => {
                self.clients.get_mut(&id).unwrap().took = Some(f.kind.clone());
                self.keep_step(id, What::Took(f, On::default()));
                let key = self.clients[&id].player.key.clone();
                self.past.entry(key).or_default().lifted = true;
            }
            // someone else was quicker
            None => self.tell(id, &S2C::Unplaced { id: piece }),
        }
    }
    /// A note or the like was put here, and can be taken back.
    pub fn laid(&mut self, id: u32, item: WorldItem) {
        self.keep_step(id, What::Laid(item));
    }

    /// Say how much of it could not be done.
    fn left_out(&self, id: u32, not: usize, why: &str) {
        match not {
            0 => {}
            1 => self.info(id, why),
            n => self.info(id, &format!("{n} places were left as they are. {why}")),
        }
    }
    pub fn paint(&mut self, id: u32, mut spots: Vec<(i32, i32)>, tile: u8) {
        if !self.builds_some(id) {
            return self.info(id, self.why_not(id));
        }
        if !self.within(id, &mut spots, |p| *p) {
            return;
        }
        let room = self.clients[&id].room.clone();
        let (did, not, why) = self.lay_all(&room, spots.into_iter().take(BULK_MAX).map(|(x, y)| (x, y, tile)));
        if !did.is_empty() {
            self.keep_step(id, What::Tiles(did));
        }
        self.left_out(id, not, why);
    }
    /// Everything that hangs together with a tile and is of its kind.
    pub fn fill_in(&mut self, id: u32, x: i32, y: i32, tile: u8) {
        if !self.builds_some(id) {
            return self.info(id, self.why_not(id));
        }
        let room = self.clients[&id].room.clone();
        let r = &self.world.rooms[&room];
        // flowers grow in grass
        let kind = |t: u8| if t == T_FLOWERS { T_GRASS } else { t };
        let Some(t) = r.tile(x, y).map(kind) else { return };
        let (mut seen, mut next) = (HashSet::from([(x, y)]), vec![(x, y)]);
        while let Some((x, y)) = next.pop() {
            for (dx, dy) in BESIDE {
                let p = (x + dx, y + dy);
                if r.tile(p.0, p.1).map(kind) == Some(t) && seen.insert(p) {
                    next.push(p);
                }
            }
            if seen.len() > BULK_MAX {
                return self.info(id, "That place isn't closed off, or it is very big. Draw round it first, or use Box.");
            }
        }
        let mut seen: Vec<(i32, i32)> = seen.into_iter().collect();
        if !self.within(id, &mut seen, |p| *p) {
            return;
        }
        let (did, not, why) = self.lay_all(&room, seen.into_iter().map(|(x, y)| (x, y, tile)));
        if !did.is_empty() {
            self.keep_step(id, What::Tiles(did));
        }
        self.left_out(id, not, why);
    }
    pub fn paste(&mut self, id: u32, x: i32, y: i32, c: Clip) {
        if !self.builds_some(id) {
            return self.info(id, self.why_not(id));
        }
        let Some(t) = unhex(&c.tiles).filter(|t| (1..=500).contains(&c.w) && (1..=500).contains(&c.h) && t.len() == (c.w * c.h) as usize && t.len() <= BULK_MAX) else { return };
        if x.unsigned_abs() > land::EDGE as u32 || y.unsigned_abs() > land::EDGE as u32 {
            return;
        }
        let room = self.clients[&id].room.clone();
        let mut tiles: Vec<(i32, i32, u8)> = t.iter().enumerate().filter(|t| *t.1 < TILE_COUNT).map(|(i, t)| (x + i as i32 % c.w, y + i as i32 / c.w, *t)).collect();
        if !tiles.is_empty() && !self.within(id, &mut tiles, |t| (t.0, t.1)) {
            return;
        }
        let (did, mut not, mut why) = self.lay_all(&room, tiles.into_iter());
        let mut all = if did.is_empty() { vec![] } else { vec![What::Tiles(did)] };
        let key = self.clients[&id].player.key.clone();
        // nothing in our hands goes into the copies
        let had = self.in_hand(id, On::default());
        for (kind, dx, dy, flip) in c.furniture.into_iter().take(200).filter(|f| (0..c.w).contains(&f.1) && (0..c.h).contains(&f.2)) {
            if !self.has_piece(&key, &kind) {
                (not, why) = (not + 1, UNPAID);
                continue;
            }
            match self.put(id, &room, kind, (x + dx, y + dy), flip) {
                Ok(f) => all.push(What::Put(f)),
                Err(e) => (not, why) = (not + 1, e),
            }
        }
        self.in_hand(id, had);
        if !all.is_empty() {
            self.keep_step(id, What::Many(all));
        }
        self.left_out(id, not, why);
    }
    pub fn delete_all(&mut self, id: u32, mut spots: Vec<(i32, i32)>) {
        if !self.builds_some(id) {
            return self.info(id, self.why_not(id));
        }
        if spots.len() == 1 {
            return self.delete_at(id, spots[0].0, spots[0].1);
        }
        spots.truncate(BULK_MAX);
        if !self.within(id, &mut spots, |p| *p) {
            return;
        }
        let room = self.clients[&id].room.clone();
        let mut all = vec![];
        // pieces and what lies there; a big one that was hit twice goes once
        let r = &self.world.rooms[&room];
        let mut pieces: Vec<u32> = vec![];
        let mut ground = vec![];
        for (x, y) in &spots {
            match self.piece_on(r, *x, *y) {
                Some(p) => if !pieces.contains(&p) { pieces.push(p) },
                None => ground.push((*x, *y)),
            }
        }
        let items: Vec<WorldItem> = r.items.iter().filter(|i| ground.contains(&(i.x, i.y))).cloned().collect();
        let out = self.outdoors(&room);
        let tiles: Vec<(i32, i32, u8)> = ground.iter().filter(|p| !r.items.iter().any(|i| (i.x, i.y) == **p) && !r.special(p.0, p.1)).map(|p| (p.0, p.1, r.plain(p.0, p.1, out))).collect();
        for p in pieces {
            if self.world.rooms[&room].furniture.iter().any(|f| f.id == p && !self.builds_under(id, &f.kind, f.x, f.y)) {
                continue;
            }
            if let Some((f, on)) = self.take_whole(id, &room, p) {
                all.push(What::Took(f, on));
            }
        }
        let mut kept = 0;
        for i in items {
            if i.thing.is_some() || i.file.is_some() {
                kept += 1;
                continue;
            }
            self.clear_spot(&room, i.x, i.y);
            all.push(What::Cleared(i));
        }
        if all.iter().any(|w| matches!(w, What::Cleared(_))) {
            self.show_items(&room);
        }
        let (did, not, why) = self.lay_all(&room, tiles.into_iter());
        if !did.is_empty() {
            all.push(What::Tiles(did));
        }
        if !all.is_empty() {
            self.keep_step(id, What::Many(all));
        }
        if kept > 0 {
            self.info(id, "Whiteboards, documents and files were left. Stand on one and type /pickup.");
        }
        self.left_out(id, not, why);
    }
    fn piece_on(&self, r: &Room, x: i32, y: i32) -> Option<u32> {
        r.furniture.iter().rev().filter_map(|f| Some((f, self.def(&f.kind)?))).filter(|(f, d)| d.covers((f.x, f.y), x, y)).min_by_key(|(_, d)| d.is == Kind::Rug).map(|(f, _)| f.id)
    }

    /// Take away the topmost thing on a tile: furniture, what lies there,
    /// or what was painted on the ground.
    pub fn delete_at(&mut self, id: u32, x: i32, y: i32) {
        if !self.builds_some(id) {
            return self.info(id, self.why_not(id));
        }
        let room = self.clients[&id].room.clone();
        let r = &self.world.rooms[&room];
        if !self.within(id, &mut vec![(x, y)], |p| *p) {
            return;
        }
        if room == MAIN && self.in_a_house(x, y) {
            return self.info(id, "That is somebody's house. /unhome NAME removes a home.");
        }
        if let Some(piece) = self.piece_on(r, x, y) {
            if r.furniture.iter().any(|f| f.id == piece && !self.builds_under(id, &f.kind, f.x, f.y)) {
                return self.info(id, BEYOND);
            }
            if let Some((f, on)) = self.take_whole(id, &room, piece) {
                self.keep_step(id, What::Took(f, on));
            }
            return;
        }
        if let Some(i) = r.items.iter().find(|i| i.x == x && i.y == y).cloned() {
            if i.thing.is_some() || i.file.is_some() {
                return self.info(id, &format!("{} can't be brought back once it is gone. Stand on it and type /pickup.", clean_text(&i.name, 40)));
            }
            self.clear_spot(&room, x, y);
            self.show_items(&room);
            return self.keep_step(id, What::Cleared(i));
        }
        if r.portals.iter().any(|p| p.x == x && p.y == y) {
            return self.info(id, "Stand on that portal and type /unportal to remove it.");
        }
        if r.doors.iter().any(|d| d.x == x && d.y == y) {
            return self.info(id, "Stand beside that door and type /undoor to remove it and the room behind it.");
        }
        let plain = r.plain(x, y, self.outdoors(&room));
        match self.lay_tile(&room, x, y, plain) {
            Ok(Some(was)) => {
                let now = self.world.rooms[&room].tile(x, y).unwrap_or(was);
                self.keep_step(id, What::Tiles(vec![(x, y, was, now)]));
            }
            Ok(None) => self.info(id, "There is nothing to delete there."),
            Err(e) => self.info(id, e),
        }
    }

    // ---- taking it back ----

    /// Do the opposite of a step, and give back how to do it again.
    pub fn reverse(&mut self, id: u32, room: &str, what: &mut What) -> Result<What, No> {
        Ok(match what {
            What::Tiles(v) => {
                let r = &self.world.rooms[room];
                let back: Vec<(i32, i32, u8)> = v.iter().rev().filter(|(x, y, _, now)| r.tile(*x, *y) == Some(*now)).map(|t| (t.0, t.1, t.2)).collect();
                if back.is_empty() {
                    return Err(No::Gone(CHANGED));
                }
                let (did, _, why) = self.lay_all(room, back.into_iter());
                if did.is_empty() {
                    return Err(No::Wait(why));
                }
                What::Tiles(did)
            }
            What::Many(v) => {
                // what can't be taken back stays, the rest goes
                let (mut did, mut wait) = (vec![], None);
                for w in v.iter_mut().rev() {
                    match self.reverse(id, room, w) {
                        Ok(w) => did.push(w),
                        Err(No::Wait(e)) => wait = Some(e),
                        Err(No::Gone(_)) => {}
                    }
                }
                if did.is_empty() {
                    return Err(wait.map_or(No::Gone(CHANGED), No::Wait));
                }
                What::Many(did)
            }
            What::Put(f) => {
                if !self.world.rooms[room].furniture.contains(f) {
                    return Err(No::Gone(CHANGED));
                }
                let (f, on) = self.take_whole(id, room, f.id).ok_or(No::Gone(CHANGED))?;
                What::Took(f, on)
            }
            What::Took(f, on) => {
                if self.def(&f.kind).is_none() {
                    return Err(No::Gone("That piece is no longer in this world, so it can't come back."));
                }
                let had = self.in_hand(id, std::mem::take(on));
                // a piece that was lifted left its things in our hands
                let bare = { let c = &self.clients[&id]; c.held_pin.is_none() && c.held_shelf.is_none() && c.lifted.is_none() && c.held_wires.is_none() };
                let had = if bare { self.in_hand(id, had); None } else { Some(had) };
                let r = self.put(id, room, f.kind.clone(), (f.x, f.y), f.flip);
                if let Some(had) = had {
                    let left = self.in_hand(id, had);
                    if r.is_err() {
                        *on = left;
                    }
                }
                let new = r.map_err(No::Wait)?;
                // it may go by another number now
                let old = f.id;
                if let Some(p) = self.past.get_mut(&self.clients[&id].player.key) {
                    for s in p.done.iter_mut().chain(&mut p.undone).filter(|s| s.room == room) {
                        s.what.each(&mut |w| {
                            if let What::Put(o) = w {
                                if o.id == old && o.kind == new.kind && (o.x, o.y) == (new.x, new.y) {
                                    o.id = new.id;
                                }
                            }
                        });
                    }
                }
                What::Put(new)
            }
            What::Laid(i) => {
                if !self.world.rooms[room].items.iter().any(|o| same(o, i)) {
                    return Err(No::Gone(CHANGED));
                }
                self.clear_spot(room, i.x, i.y);
                self.show_items(room);
                What::Cleared(i.clone())
            }
            What::Cleared(i) => {
                let r = &self.world.rooms[room];
                if !r.open(i.x, i.y) || r.items.iter().any(|o| (o.x, o.y) == (i.x, i.y)) {
                    return Err(No::Wait("Something is in the way there."));
                }
                self.place(room, i.clone());
                What::Laid(i.clone())
            }
        })
    }

    /// Take back the last thing we did in this room, or do it again.
    pub fn undo(&mut self, id: u32, again: bool) {
        if !self.builds_some(id) {
            return self.info(id, self.why_not(id));
        }
        let (key, room) = { let c = &self.clients[&id]; (c.player.key.clone(), c.room.clone()) };
        let word = if again { "do again" } else { "undo" };
        let mut first = true;
        loop {
            let p = self.past.entry(key.clone()).or_default();
            p.lifted = false;
            let from = if again { &mut p.undone } else { &mut p.done };
            let Some(at) = from.iter().rposition(|s| s.room == room) else {
                let more = !from.is_empty();
                return self.info(id, &if more { format!("There is nothing more to {word} here. You changed things in another room too.") } else { format!("There is nothing to {word}.") });
            };
            let mut step = from.remove(at);
            match self.reverse(id, &room, &mut step.what) {
                Ok(what) => {
                    self.changed(&key, &room, &what);
                    let p = self.past.get_mut(&key).unwrap();
                    let (from, to) = if again { (&mut p.undone, &mut p.done) } else { (&mut p.done, &mut p.undone) };
                    let mut what = what;
                    if step.joined {
                        // what was on a piece that moved goes back with it
                        if let (What::Took(f, on), Some(Step { what: What::Took(l, theirs), .. })) = (&mut what, from.iter_mut().rev().find(|s| s.room == room)) {
                            if f.kind == l.kind && theirs.is_empty() {
                                *theirs = std::mem::take(on);
                            }
                        }
                    }
                    to.push(Step { room: room.clone(), what, joined: !first });
                    if !step.joined {
                        return;
                    }
                    first = false;
                }
                Err(No::Wait(e)) => {
                    let p = self.past.get_mut(&key).unwrap();
                    if again { &mut p.undone } else { &mut p.done }.push(step);
                    return self.info(id, e);
                }
                Err(No::Gone(e)) => {
                    self.let_go(vec![step]);
                    return self.info(id, e);
                }
            }
        }
    }
}
