//! What big screens show. Nothing of it is kept on disk.

use super::*;
use proto::cast::{tiles, Ask, Reply, H_MAX, PART_MAX, TILE_MAX, W_MAX};

const CASTS_MAX: usize = 20;
/// shows nothing any more if nothing was heard of it
const QUIET: Duration = Duration::from_secs(12);
/// how long a question for something new waits for it
const PATIENCE: Duration = Duration::from_secs(3);

struct Pass {
    key: String,
    /// their connection in the world: it only counts while they are there
    id: u32,
    room: String,
    piece: u32,
    looked: Option<Instant>,
}
pub struct Cast {
    pass: String,
    by: String,
    key: String,
    no: u64,
    w: usize,
    h: usize,
    tiles: BTreeMap<u16, (u64, String)>,
    heard: Instant,
}
#[derive(Default)]
pub struct Casts {
    on: HashMap<(String, u32), Cast>,
    passes: HashMap<String, Pass>,
    count: u64,
}

fn no(why: &str) -> Reply {
    Reply::No { why: why.into() }
}

impl State {
    fn is_screen(&self, room: &str, piece: u32) -> Option<&Furn> {
        self.world.rooms.get(room)?.furniture.iter().find(|f| f.id == piece && f.kind == "bigscreen")
    }
    /// Someone went up to a screen: a pass for the program that shows it.
    pub fn go_to_screen(&mut self, id: u32, piece: u32) {
        let (key, room) = { let c = &self.clients[&id]; (c.player.key.clone(), c.room.clone()) };
        if self.is_screen(&room, piece).is_none() {
            return;
        }
        let here: HashMap<u32, String> = self.clients.values().map(|c| (c.player.id, c.room.clone())).collect();
        self.casts.passes.retain(|_, p| here.get(&p.id) == Some(&p.room) && !(p.id == id && p.piece == piece && p.looked.is_none()));
        let pass = nonce();
        let place = if room == MAIN { self.world.name.clone() } else { room.clone() };
        self.casts.passes.insert(pass.clone(), Pass { key, id, room, piece, looked: None });
        self.tell(id, &S2C::Screen { piece, pass, place });
    }
    /// May they show something there, and may they say who may?
    fn may_show(&self, p: &Pass) -> (bool, bool) {
        let Some(f) = self.is_screen(&p.room, p.piece) else { return (false, false) };
        let runs = self.builds_at(&p.key, &p.room, f.x, f.y) || self.rank(&p.key) > 0;
        ((runs || self.world.rooms[&p.room].screens.contains(&p.piece)) && self.muted(&p.key).is_none(), runs)
    }
    /// `None`: ask again in a moment, there is nothing new.
    fn cast_ask(&mut self, key: &str, name: &str, ask: &Ask, late: bool) -> Option<Reply> {
        let pass = match ask { Ask::Watch { pass, .. } | Ask::Show { pass, .. } | Ask::Stop { pass } | Ask::Open { pass, .. } => pass };
        let Some(p) = self.casts.passes.get(pass).filter(|p| p.key == key && self.clients.get(&p.id).is_some_and(|c| c.room == p.room)) else { return Some(no("You are no longer where that screen is.")) };
        if self.is_screen(&p.room, p.piece).is_none() {
            return Some(no("That screen is gone."));
        }
        let at = (p.room.clone(), p.piece);
        let (show, runs) = self.may_show(p);
        Some(match ask {
            Ask::Watch { id, after, .. } => {
                self.casts.passes.get_mut(pass).unwrap().looked = Some(Instant::now());
                let open = self.world.rooms[&at.0].screens.contains(&at.1);
                let Some(c) = self.casts.on.get(&at) else {
                    if *id == 0 && !late {
                        return None;
                    }
                    return Some(Reply::Now { by: None, mine: false, show, runs, open, id: 0, w: 0, h: 0, upto: 0, tiles: vec![] });
                };
                let after = if *id == c.no { *after } else { 0 };
                let mut new: Vec<(&u16, &(u64, String))> = c.tiles.iter().filter(|t| t.1.0 > after).collect();
                if new.is_empty() && !late && *id == c.no {
                    return None;
                }
                new.sort_by_key(|t| t.1.0);
                let (mut upto, mut size, mut out) = (after, 0, vec![]);
                for (i, (n, t)) in new {
                    size += t.len();
                    if size > PART_MAX && !out.is_empty() {
                        break;
                    }
                    upto = *n;
                    out.push((*i, t.clone()));
                }
                Reply::Now { by: Some(c.by.clone()), mine: c.key == key, show, runs, open, id: c.no, w: c.w, h: c.h, upto, tiles: out }
            }
            Ask::Show { w, h, fresh, tiles: new, .. } => {
                if !show {
                    return Some(no(if self.muted(key).is_some() { "You can't show anything while you are muted." } else { "Only those who build here can show something on this screen, unless they let others." }));
                }
                if *w == 0 || *h == 0 || *w > W_MAX || *h > H_MAX || new.iter().any(|t| t.0 as usize >= tiles(*w, *h) || t.1.len() > TILE_MAX || !t.1.bytes().all(|b| b.is_ascii_hexdigit())) {
                    return Some(no("That picture doesn't fit."));
                }
                let other = self.casts.on.get(&at).filter(|c| c.pass != *pass).map(|c| (c.key.clone(), c.by.clone()));
                if let Some((k, by)) = other {
                    if !fresh {
                        return Some(no("Somebody else shows something there now."));
                    }
                    if k != key && !runs {
                        return Some(no(&format!("{by} is showing something. Wait until that ends.")));
                    }
                }
                if *fresh || !self.casts.on.contains_key(&at) {
                    if !fresh {
                        return Some(no("It was stopped."));
                    }
                    if self.casts.on.len() >= CASTS_MAX && !self.casts.on.contains_key(&at) {
                        return Some(no("Too many screens are in use in this world right now."));
                    }
                    self.casts.count += 1;
                    let first = self.casts.on.get(&at).is_none_or(|c| c.pass != *pass);
                    let no = self.casts.count << 32;
                    self.casts.on.insert(at.clone(), Cast { pass: pass.clone(), by: name.into(), key: key.into(), no, w: *w, h: *h, tiles: BTreeMap::new(), heard: Instant::now() });
                    if first {
                        self.show_screens(&at.0, None);
                    }
                }
                let c = self.casts.on.get_mut(&at).unwrap();
                if (c.w, c.h) != (*w, *h) {
                    return Some(no("That picture doesn't fit."));
                }
                c.heard = Instant::now();
                for (i, t) in new {
                    let n = c.tiles.values().map(|t| t.0).max().unwrap_or(c.no) + 1;
                    c.tiles.insert(*i, (n, t.clone()));
                }
                let watch = self.casts.passes.iter().filter(|(k, p)| *k != pass && p.key != key && (&p.room, p.piece) == (&at.0, at.1) && p.looked.is_some_and(|l| l.elapsed() < Duration::from_secs(6))).count() as u32;
                Reply::Shown { watch }
            }
            Ask::Stop { .. } => {
                if self.casts.on.get(&at).is_some_and(|c| c.key == key || runs) {
                    self.casts.on.remove(&at);
                    self.show_screens(&at.0, None);
                }
                Reply::Done
            }
            Ask::Open { on, .. } => {
                if !runs {
                    return Some(no("Only those who build here can change that."));
                }
                let s = &mut self.world.rooms.get_mut(&at.0).unwrap().screens;
                if *on { s.insert(at.1) } else { s.remove(&at.1) };
                self.dirty = true;
                Reply::Done
            }
        })
    }
    /// Which screens here show something, and whose it is.
    pub fn show_screens(&self, room: &str, only: Option<u32>) {
        let list: Vec<(u32, String)> = self.casts.on.iter().filter(|(k, _)| k.0 == room).map(|(k, c)| (k.1, c.by.clone())).collect();
        if only.is_some() && list.is_empty() {
            return;
        }
        for c in self.clients.values().filter(|c| c.room == room && c.ver >= 11 && only.is_none_or(|o| o == c.player.id)) {
            self.tell(c.player.id, &S2C::Showing { list: list.clone() });
        }
    }
    /// End what nobody shows any more.
    pub fn mind_casts(&mut self) {
        if self.casts.on.is_empty() {
            return;
        }
        let gone: Vec<(String, u32)> = self.casts.on.iter().filter(|((room, piece), c)| c.heard.elapsed() > QUIET || self.is_screen(room, *piece).is_none() || !self.casts.passes.get(&c.pass).is_some_and(|p| self.clients.get(&p.id).is_some_and(|c| c.room == p.room))).map(|c| c.0.clone()).collect();
        for g in gone {
            self.casts.on.remove(&g);
            self.show_screens(&g.0, None);
        }
    }
}

/// Answer the program that shows a screen.
pub fn answer(state: &Mutex<State>, key: &str, name: &str, ask: Ask, sealer: &mut Sealer, out: &mut TcpStream) -> std::io::Result<()> {
    let began = Instant::now();
    loop {
        let late = began.elapsed() > PATIENCE;
        let r = state.lock().unwrap().cast_ask(key, name, &ask, late);
        if let Some(reply) = r {
            return sealer.send(out, &S2C::Cast { reply });
        }
        std::thread::sleep(Duration::from_millis(60));
    }
}
