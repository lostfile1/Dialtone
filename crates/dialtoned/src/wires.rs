//! What is connected to what in a room, and what follows from it.

use super::*;
use proto::wires::{gadget, Gadget, How, LINKS_MAX, SOUNDS};

/// how long a button stays in
const PRESSED: Duration = Duration::from_secs(4);
/// from how far a lever can be reached
const REACH: i32 = 2;

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Wires {
    #[serde(default)]
    links: BTreeSet<(u32, u32)>,
    #[serde(default)]
    hows: BTreeMap<u32, How>,
    /// levers that are pulled
    #[serde(default)]
    pulled: BTreeSet<u32>,
    #[serde(skip)]
    pressed: HashMap<u32, Instant>,
    /// what is on now
    #[serde(skip)]
    lit: BTreeSet<u32>,
    /// there is something here that reacts at all
    #[serde(skip)]
    any: bool,
}
impl Wires {
    pub fn is_empty(&self) -> bool {
        self.links.is_empty() && self.hows.is_empty() && self.pulled.is_empty()
    }
}

/// How a piece was connected, for when it is put down again.
pub struct Loose {
    room: String,
    kind: String,
    /// the other end, and whether it leads there
    ends: Vec<(u32, bool)>,
    how: Option<How>,
    pulled: bool,
}

impl Room {
    /// A way through that is open now.
    pub fn ajar(&self, piece: u32) -> bool {
        self.wires.lit.contains(&piece)
    }
}

impl State {
    /// Work out what is on in a room, and tell those in it what changed.
    pub fn react(&mut self, room: &str) {
        let Some(r) = self.world.rooms.get(room).filter(|r| r.wires.any) else { return };
        let stands = |f: &Furn| self.clients.values().any(|c| c.room == room && !c.player.away && c.player.x == f.x && c.player.y == f.y) || self.folk_at(room, f.x, f.y);
        let w = &r.wires;
        let all: Vec<(&Furn, Gadget)> = r.furniture.iter().filter_map(|f| Some((f, gadget(&f.kind)?))).collect();
        let first = |f: &Furn, g: Gadget| match g { Gadget::Lever => w.pulled.contains(&f.id), Gadget::Button => w.pressed.get(&f.id).is_some_and(|t| t.elapsed() < PRESSED), Gadget::Plate => stands(f), _ => false };
        let started: BTreeSet<u32> = all.iter().filter(|(f, g)| g.starts() && first(f, *g)).map(|x| x.0.id).collect();
        let mut lit: BTreeSet<u32> = started.iter().chain(w.lit.iter().filter(|i| all.iter().any(|(f, g)| f.id == **i && !g.starts()))).copied().collect();
        // lamps and doors can work others in turn. In a ring that never
        // comes to rest it stops where it is
        for _ in 0..12 {
            let mut next = started.clone();
            for (f, _) in all.iter().filter(|x| !x.1.starts()) {
                let mut from = w.links.iter().filter(|l| l.1 == f.id).map(|l| lit.contains(&l.0)).peekable();
                let how = w.hows.get(&f.id);
                let on = from.peek().is_some() && if how.is_some_and(|h| h.all) { from.all(|x| x) } else { from.any(|x| x) };
                if on != how.is_some_and(|h| h.not) {
                    next.insert(f.id);
                }
            }
            if next == lit {
                break;
            }
            lit = next;
        }
        // nobody gets a wall in the face, or a gate on the head
        let under = |f: &Furn| { let d = self.def(&f.kind); let (dw, dh) = d.map_or((1, 1), |d| (d.w, d.h)); self.clients.values().any(|c| c.room == room && (f.x..f.x + dw).contains(&c.player.x) && (f.y..f.y + dh).contains(&c.player.y)) };
        lit.extend(all.iter().filter(|(f, g)| *g == Gadget::Way && w.lit.contains(&f.id) && !lit.contains(&f.id) && under(f)).map(|x| x.0.id).collect::<Vec<_>>());
        if lit == w.lit {
            return;
        }
        let rings: Vec<(u32, u8)> = all.iter().filter(|(f, g)| *g == Gadget::Sounder && lit.contains(&f.id) && !w.lit.contains(&f.id)).map(|(f, _)| (f.id, w.hows.get(&f.id).map_or(0, |h| h.sound))).collect();
        let ways = all.iter().any(|(f, g)| *g == Gadget::Way && lit.contains(&f.id) != w.lit.contains(&f.id));
        self.world.rooms.get_mut(room).unwrap().wires.lit = lit;
        if ways {
            self.settle(room);
        }
        self.show_lit(room, None);
        for (piece, sound) in rings {
            for c in self.clients.values().filter(|c| c.room == room && c.ver >= 11) {
                self.tell(c.player.id, &S2C::Rang { piece, sound });
            }
        }
    }
    fn show_lit(&self, room: &str, only: Option<u32>) {
        let on = S2C::Lit { on: self.world.rooms[room].wires.lit.iter().copied().collect() };
        for c in self.clients.values().filter(|c| c.room == room && c.ver >= 11 && only.is_none_or(|o| o == c.player.id)) {
            self.tell(c.player.id, &on);
        }
    }
    /// Someone has come in, and has to know how things are.
    pub fn show_lights(&mut self, id: u32) {
        let room = self.clients[&id].room.clone();
        self.react(&room);
        if self.world.rooms[&room].wires.any {
            self.show_lit(&room, Some(id));
        }
    }
    /// The furniture of a room changed.
    pub fn mind_pieces(&mut self, room: &str) {
        let r = self.world.rooms.get_mut(room).unwrap();
        let Room { screens, furniture, .. } = r;
        screens.retain(|s| furniture.iter().any(|f| f.id == *s));
        r.wires.any = r.furniture.iter().any(|f| gadget(&f.kind).is_some());
    }
    /// Somebody left a room: levers may fall back.
    pub fn emptied(&mut self, room: &str) {
        if !self.world.rooms.get(room).is_some_and(|r| r.wires.any) {
            return;
        }
        if !self.clients.values().any(|c| c.room == room && !c.player.away) {
            let w = &mut self.world.rooms.get_mut(room).unwrap().wires;
            let n = w.pulled.len();
            let Wires { pulled, hows, .. } = w;
            pulled.retain(|p| !hows.get(p).is_some_and(|h| h.back));
            if w.pulled.len() != n {
                self.dirty = true;
            }
        }
        self.react(room);
    }
    /// Buttons come out again.
    pub fn mind_buttons(&mut self) {
        let due: Vec<String> = self.world.rooms.iter().filter(|(_, r)| r.wires.pressed.values().any(|t| t.elapsed() >= PRESSED)).map(|r| r.0.clone()).collect();
        for room in due {
            self.world.rooms.get_mut(&room).unwrap().wires.pressed.retain(|_, t| t.elapsed() < PRESSED);
            self.react(&room);
        }
    }

    pub fn pull(&mut self, id: u32, piece: u32) {
        let (room, x, y) = { let c = &self.clients[&id]; (c.room.clone(), c.player.x, c.player.y) };
        let Some(f) = self.world.rooms[&room].furniture.iter().find(|f| f.id == piece).cloned() else { return };
        if (f.x - x).abs().max((f.y - y).abs()) > REACH {
            return self.info(id, "You are too far away from that.");
        }
        let w = &mut self.world.rooms.get_mut(&room).unwrap().wires;
        match gadget(&f.kind) {
            Some(Gadget::Lever) => {
                if !w.pulled.remove(&piece) {
                    w.pulled.insert(piece);
                }
                self.dirty = true;
            }
            Some(Gadget::Button) => {
                w.pressed.insert(piece, Instant::now());
            }
            _ => return,
        }
        self.react(&room);
    }

    // ---- connecting ----

    pub fn show_wires(&self, id: u32) {
        let c = &self.clients[&id];
        if self.world.rooms[&c.room].furniture.iter().any(|f| gadget(&f.kind).is_some() && self.builds_at(&c.player.key, &c.room, f.x, f.y)) {
            let w = &self.world.rooms[&c.room].wires;
            self.tell(id, &S2C::Wires { links: w.links.iter().copied().collect(), hows: w.hows.iter().map(|h| (*h.0, h.1.clone())).collect() });
        }
    }
    /// Both ends, if they are such pieces and this person builds there.
    fn ends(&self, id: u32, pieces: &[u32]) -> Option<Vec<Gadget>> {
        let c = &self.clients[&id];
        let r = &self.world.rooms[&c.room];
        pieces.iter().map(|p| {
            let f = r.furniture.iter().find(|f| f.id == *p)?;
            if !self.builds_at(&c.player.key, &c.room, f.x, f.y) {
                self.info(id, self.why_not(id));
                return None;
            }
            gadget(&f.kind)
        }).collect()
    }
    pub fn link(&mut self, id: u32, from: u32, to: u32) {
        let Some(g) = self.ends(id, &[from, to]).filter(|_| from != to) else { return };
        if g[1].starts() {
            return self.info(id, "Levers, buttons and plates start things. Connect them to a lamp, a sounder or a way through.");
        }
        let room = self.clients[&id].room.clone();
        let here: HashSet<u32> = self.world.rooms[&room].furniture.iter().map(|f| f.id).collect();
        let w = &mut self.world.rooms.get_mut(&room).unwrap().wires;
        w.links.retain(|l| here.contains(&l.0) && here.contains(&l.1));
        if !w.links.remove(&(from, to)) {
            if w.links.len() >= LINKS_MAX {
                return self.info(id, "There is as much connected in this room as can be.");
            }
            w.links.insert((from, to));
        }
        self.dirty = true;
        self.react(&room);
        self.show_wires(id);
    }
    pub fn set_how(&mut self, id: u32, piece: u32, how: How) {
        if self.ends(id, &[piece]).is_none() || how.sound as usize >= SOUNDS.len() {
            return;
        }
        let room = self.clients[&id].room.clone();
        let w = &mut self.world.rooms.get_mut(&room).unwrap().wires;
        if how == How::default() {
            w.hows.remove(&piece);
        } else {
            w.hows.insert(piece, how);
        }
        self.dirty = true;
        self.react(&room);
        self.show_wires(id);
    }

    /// A piece is taken away: its wires go with it.
    pub fn wires_lifted(&mut self, id: u32, room: &str, f: &Furn) {
        if gadget(&f.kind).is_none() {
            return;
        }
        let w = &mut self.world.rooms.get_mut(room).unwrap().wires;
        let ends = w.links.iter().filter_map(|l| if l.0 == f.id { Some((l.1, true)) } else if l.1 == f.id { Some((l.0, false)) } else { None }).collect();
        w.links.retain(|l| l.0 != f.id && l.1 != f.id);
        w.pressed.remove(&f.id);
        w.lit.remove(&f.id);
        let l = Loose { room: room.into(), kind: f.kind.clone(), ends, how: w.hows.remove(&f.id), pulled: w.pulled.remove(&f.id) };
        if let Some(c) = self.clients.get_mut(&id) {
            c.held_wires = Some(l);
        }
    }
    /// And come back when it is put down in the same room.
    pub fn wires_placed(&mut self, id: u32, room: &str, f: &Furn) {
        let Some(c) = self.clients.get_mut(&id).filter(|c| c.held_wires.as_ref().is_some_and(|l| l.room == room && l.kind == f.kind)) else { return };
        let l = c.held_wires.take().unwrap();
        let r = self.world.rooms.get_mut(room).unwrap();
        for (o, out) in l.ends {
            if r.furniture.iter().any(|x| x.id == o && x.id != f.id && gadget(&x.kind).is_some()) {
                r.wires.links.insert(if out { (f.id, o) } else { (o, f.id) });
            }
        }
        if let Some(h) = l.how {
            r.wires.hows.insert(f.id, h);
        }
        if l.pulled {
            r.wires.pulled.insert(f.id);
        }
    }
}
