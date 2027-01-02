//! dialtoned - a self-hosted Dialtone world.
//!
//! Each world is its own authority: it has its own key, its own rooms and
//! its own owner. Nothing here talks to any central service.

mod backup;
mod build;
mod changes;
mod storage;
mod wires;
mod casts;
mod phones;
mod channels;
mod areas;
mod ranks;
mod cabinets;
mod club;
mod clubs;
mod console;
mod folk;
mod homes;
mod order;
mod pass;
mod router;
mod sky;
mod demo;
mod pages;
mod pins;
mod shelves;
mod shop;
mod fair;
mod market;
mod daily;
mod field;
mod village;

use proto::doc::{difference, DocHost, INSERT_MAX};
use proto::furniture::{builtin, Furn, FurnDef, Kind, Made, MADE_MAX, MADE_PER_KEY, PIECES_MAX};
use proto::jukebox::{self, Playing, Track};
use proto::{arcade, checkers};
use proto::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::io::BufReader;
use std::net::{IpAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Goes up when an older dialtoned would lose something by saving the file.
const FORMAT: u32 = 2;
const MAIN: &str = "main";
const MAX_ROOMS: usize = 64;
const MAX_CONNS: usize = 256;
const MAX_PER_IP: usize = 12;
const MAX_NEW_PER_MIN: usize = 40;
const MAIL_PER_KEY: usize = 50;
const MAIL_PER_SENDER: usize = 10;
const MAIL_TOTAL: usize = 2000;
const THINGS_MAX: usize = 100;
const PM_HEX_MAX: usize = 8192;
const QUEUE_MAX: usize = 80 << 20;
/// how much a world will keep in dropped files
const GROUND_MAX: u64 = 512 << 20;

/// A doorway as stored: it leads to the door at (tx, ty) in room `to`.
#[derive(Serialize, Deserialize, Clone)]
struct DoorDef {
    x: i32,
    y: i32,
    to: String,
    tx: i32,
    ty: i32,
    /// as in Door
    #[serde(default)]
    stairs: i8,
    /// set into a wall, which closes again when it goes
    #[serde(default)]
    wall: bool,
}

#[derive(Serialize, Deserialize)]
struct Room {
    w: i32,
    h: i32,
    /// hex on disk; the live copy is `map`
    tiles: String,
    #[serde(skip)]
    map: Vec<u8>,
    #[serde(default)]
    portals: Vec<Portal>,
    #[serde(default)]
    items: Vec<WorldItem>,
    /// under the open sky; the main room is, unless it was changed
    #[serde(default)]
    outdoors: Option<bool>,
    /// what lies beyond its edges, if it goes on
    #[serde(default)]
    land: Option<village::Endless>,
    #[serde(skip)]
    wild: village::Wild,
    /// part of someone's home
    #[serde(default)]
    at_home: bool,
    /// how many stairs up from the ground
    #[serde(default)]
    level: i32,
    #[serde(default)]
    doors: Vec<DoorDef>,
    #[serde(default)]
    furniture: Vec<Furn>,
    /// what is on the boards here, by the piece
    #[serde(default)]
    pins: BTreeMap<u32, pins::Board>,
    /// and on the shelves and in the frames
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    shelves: BTreeMap<u32, Vec<shelves::Kept>>,
    #[serde(default, skip_serializing_if = "wires::Wires::is_empty")]
    wires: wires::Wires,
    /// big screens that everybody may show something on
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    screens: BTreeSet<u32>,
    /// keys that may build and furnish in this room
    #[serde(default)]
    keepers: Vec<String>,
    /// tiles that solid furniture stands on, worked out from the above
    #[serde(skip)]
    taken: HashSet<(i32, i32)>,
}

/// A whiteboard or a shared document.
#[derive(Serialize, Deserialize)]
struct Thing {
    name: String,
    kind: u8,
    /// may anyone change it, or only those who build there?
    open: bool,
    #[serde(default)]
    strokes: Vec<Stroke>,
    #[serde(default)]
    next: u32,
    /// a document's text on disk; the live copy is `doc`
    #[serde(default)]
    text: String,
    #[serde(skip)]
    doc: DocHost,
    /// when it was last changed, and who has changed it since the last
    /// saved version
    #[serde(default)]
    changed: u64,
    #[serde(default)]
    editors: Vec<String>,
    /// earlier versions, oldest first; kept in a file of their own
    #[serde(skip)]
    versions: Vec<Version>,
    #[serde(skip)]
    kept_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Version {
    n: u64,
    time: u64,
    by: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    strokes: Vec<Stroke>,
}

impl Version {
    fn weight(&self) -> usize {
        200 + self.text.len() + self.strokes.iter().map(|s| 100 + 12 * s.pts.len()).sum::<usize>()
    }
}

const VERSIONS_MAX: usize = 60;
const HISTORY_BYTES: usize = 4 << 20;

/// Drop versions until they fit, taking the ones closest in time to their
/// neighbours, so what is left still reaches far back. The newest few
/// always stay.
fn thin(v: &mut Vec<Version>) {
    while v.len() > 1 && (v.len() > VERSIONS_MAX || v.iter().map(Version::weight).sum::<usize>() > HISTORY_BYTES) {
        let i = (1..v.len().saturating_sub(4)).min_by_key(|i| v[i + 1].time.saturating_sub(v[i - 1].time)).unwrap_or(0);
        v.remove(i);
    }
}

/// How much reason there is to keep the present version before a change.
#[derive(PartialEq)]
enum Change {
    Small,
    Big,
    Restore,
}

#[derive(Serialize, Deserialize, Clone)]
struct Song {
    track: Track,
    size: u64,
    by_key: String,
}

/// What one room's jukebox is doing.
#[derive(Default)]
struct Juke {
    /// the song, when it began, and the key and name of who chose it
    now: Option<(Track, Instant, String, String)>,
    queue: VecDeque<(Track, String, String)>,
}

/// Who is on one side of a checkers table.
#[derive(Clone, PartialEq)]
enum Seat {
    Person(u32, String),
    Computer,
}

/// A checkers table with a game on it.
struct Table {
    game: checkers::Game,
    seats: [Option<Seat>; 2],
    /// the side that gave up
    gave_up: Option<u8>,
    moved: Instant,
    /// the end has been told to the room
    told: bool,
}

impl Table {
    fn end(&self) -> Option<checkers::End> {
        self.gave_up.map(|s| checkers::End::Won(1 - s)).or_else(|| self.game.end())
    }
    fn side(&self, id: u32) -> Option<u8> {
        self.seats.iter().position(|s| matches!(s, Some(Seat::Person(i, _)) if *i == id)).map(|s| s as u8)
    }
    /// Who gets coins for winning, and how many; not for a game that was
    /// over before it began.
    fn prize(&self, side: u8) -> Option<(u32, u32)> {
        prize(&self.seats, side, self.gave_up.is_some())
    }
    fn name(&self, side: u8) -> Option<String> {
        self.seats[side as usize].as_ref().map(|s| match s {
            Seat::Person(_, n) => n.clone(),
            Seat::Computer => "The computer".into(),
        })
    }
}

/// What winning is worth to a side: less against the computer, and nothing
/// if the other just gave up, or against oneself.
fn prize(seats: &[Option<Seat>; 2], side: u8, gave_up: bool) -> Option<(u32, u32)> {
    match (&seats[side as usize], &seats[1 - side as usize]) {
        (Some(Seat::Person(id, _)), Some(Seat::Person(o, _))) if o != id && !gave_up => Some((*id, proto::shop::WON)),
        (Some(Seat::Person(id, _)), Some(Seat::Computer)) => Some((*id, proto::shop::BEAT_IT)),
        _ => None,
    }
}

/// A song on its way to one listener, sent a little at a time so that
/// chat and movement are not held up behind it.
struct Feed {
    track: String,
    file: std::fs::File,
    size: u64,
    sent: u64,
}

#[derive(Serialize, Deserialize)]
struct StoredMail {
    to: String,
    mail: Mail,
    #[serde(skip)]
    delivered: bool,
}

#[derive(Serialize, Deserialize)]
struct World {
    /// which version of this file it is; see FORMAT
    #[serde(default)]
    format: u32,
    name: String,
    /// whiteboards and documents, by id; their place is in a room's items
    #[serde(default)]
    things: BTreeMap<String, Thing>,
    #[serde(default)]
    /// rooms of homes are files of their own, and only here while used
    #[serde(serialize_with = "but_homes")]
    rooms: BTreeMap<String, Room>,
    /// everyone's homes by name, kept in a file of their own
    #[serde(skip)]
    places: BTreeMap<String, homes::Home>,
    #[serde(default)]
    houses: Vec<village::Built>,
    #[serde(default)]
    village: Option<village::Village>,
    /// where visitors can't put houses: middle and how far
    #[serde(default)]
    closed: Vec<(i32, i32, i32)>,
    /// just made: its land is still to be opened up
    #[serde(default)]
    fresh: bool,
    /// and one to show what there is
    #[serde(default)]
    demo: bool,
    owner: Option<String>,
    #[serde(default)]
    ranks: ranks::Ranks,
    #[serde(default)]
    store: storage::Rules,
    #[serde(default)]
    areas: Vec<areas::Area>,
    #[serde(default = "channels::first")]
    channels: Vec<channels::Channel>,
    /// how many lines were said in channels
    #[serde(default)]
    words: u64,
    #[serde(default)]
    clubs: clubs::Clubs,
    #[serde(default)]
    phones: phones::Phones,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    purses: BTreeMap<String, shop::Purse>,
    /// what the world itself asks for things, and how many are left of what is rare
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    prices: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    stock: BTreeMap<String, u32>,
    /// the first of each thing that was brought to the museum, and by whom: key and name
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    museum: BTreeMap<u8, (String, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lots: Vec<market::Held>,
    #[serde(default)]
    next_lot: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    parcels: BTreeMap<String, Vec<market::Parcel>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    badges: BTreeMap<String, Vec<u8>>,
    #[serde(default)]
    day: daily::Day,
    /// from before there were ranks
    #[serde(default, skip_serializing)]
    builders: Vec<String>,
    /// keys refused at the door
    #[serde(default)]
    bans: Vec<String>,
    #[serde(default)]
    mail: Vec<StoredMail>,
    /// the best at the arcade cabinet
    #[serde(default)]
    scores: Vec<arcade::Score>,
    /// songs people have brought for the jukeboxes
    #[serde(default)]
    tracks: Vec<Song>,
    /// ids of items that were given away, so the old copy is dead here
    #[serde(default)]
    retired: HashSet<String>,
    /// may anyone drop files here, or only where they build?
    #[serde(default)]
    open_drops: bool,
    #[serde(default)]
    order: order::Order,
    #[serde(default)]
    sky: sky::Sky,
    /// the bots that live here
    #[serde(default)]
    folk: Vec<folk::Bot>,
    /// may visitors make a room of their own with /home?
    #[serde(default)]
    homes: bool,
    /// the world's own tile sheet, hex RGB
    #[serde(default)]
    tileset: Option<String>,
    // --- single-room worlds written by the first versions ---
    #[serde(default, skip_serializing)]
    w: i32,
    #[serde(default, skip_serializing)]
    h: i32,
    #[serde(default, skip_serializing)]
    tiles: String,
    #[serde(default, skip_serializing)]
    portals: Vec<Portal>,
    #[serde(default, skip_serializing)]
    items: Vec<WorldItem>,
}

fn but_homes<S: serde::Serializer>(rooms: &BTreeMap<String, Room>, s: S) -> Result<S::Ok, S::Error> {
    s.collect_map(rooms.iter().filter(|r| !r.1.at_home))
}

impl Room {
    fn new(w: i32, h: i32, map: Vec<u8>) -> Room {
        Room { w, h, tiles: String::new(), map, pins: BTreeMap::new(), shelves: BTreeMap::new(), wires: Default::default(), screens: BTreeSet::new(), portals: vec![], items: vec![], outdoors: None, land: None, wild: Default::default(), at_home: false, level: 0, doors: vec![], furniture: vec![], keepers: vec![], taken: HashSet::new() }
    }
    fn tile(&self, x: i32, y: i32) -> Option<u8> {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return self.beyond(x, y);
        }
        Some(self.map[(y * self.w + x) as usize])
    }
    fn special(&self, x: i32, y: i32) -> bool {
        self.portals.iter().any(|p| p.x == x && p.y == y) || self.doors.iter().any(|d| d.x == x && d.y == y)
    }
    /// Can someone stand here?
    fn open(&self, x: i32, y: i32) -> bool {
        self.tile(x, y).is_some_and(walkable) && !self.taken.contains(&(x, y))
    }
    fn free(&self, x: i32, y: i32) -> bool {
        self.open(x, y) && !self.special(x, y)
    }
    /// What stands here, without what came after an older program was made.
    fn furniture_for(&self, ver: u32) -> Vec<Furn> {
        let since = |k: &str| match k {
            "paving" | "dial" | "homeboard" | "mapboard" | "phonebox" => 4,
            "todo" | "poll" | "noticeboard" | "eventboard" | "guestbook" => 5,
            "swapshelf" | "frame" => 6,
            "safe" | "fileshelf" => 10,
            "bigscreen" => 11,
            "shopcounter" => 13,
            "showcase" => 15,
            k if proto::wires::gadget(k).is_some() => 11,
            _ => 1,
        };
        self.furniture.iter().filter(|f| ver >= since(&f.kind)).cloned().collect()
    }
    fn spawn_point(&self) -> (i32, i32) {
        let (cx, cy) = (self.w / 2, self.h / 2);
        for r in 0..self.w.max(self.h) {
            for y in cy - r..=cy + r {
                for x in cx - r..=cx + r {
                    if self.free(x, y) {
                        return (x, y);
                    }
                }
            }
        }
        (cx, cy)
    }
    /// How much ground can be walked from here, counted up to a point.
    fn ground(&self, from: (i32, i32)) -> usize {
        let (mut seen, mut next) = (HashSet::from([from]), vec![from]);
        while let Some((x, y)) = next.pop().filter(|_| seen.len() < 400) {
            next.extend(BESIDE.iter().map(|(dx, dy)| (x + dx, y + dy)).filter(|(a, b)| self.free(*a, *b) && seen.insert((*a, *b))));
        }
        seen.len()
    }
    /// Where you stand after coming through the door at (x, y): beside it,
    /// on the side with the most ground, so not shut in between walls.
    fn landing(&self, x: i32, y: i32) -> (i32, i32) {
        let best = |v: Vec<(i32, i32)>| v.into_iter().rev().max_by_key(|p| self.ground(*p));
        let near = BESIDE.iter().map(|(dx, dy)| (x + dx, y + dy)).filter(|(a, b)| self.free(*a, *b)).collect();
        // or as near as can be, when something is right before the door
        best(near).or_else(|| (1..=12i32).find_map(|r| {
            let ring = (-r..=r).flat_map(|a| [(a, r), (a, -r), (r, a), (-r, a)]).map(|(a, b)| (x + a, y + b));
            best(ring.filter(|(a, b)| self.free(*a, *b)).collect())
        })).unwrap_or_else(|| self.spawn_point())
    }
    /// Would these tiles, once blocked, leave a door with no way to it?
    fn shuts_in(&self, spots: &[(i32, i32)]) -> bool {
        let ways = |d: (i32, i32), but: bool| BESIDE.iter().map(|(dx, dy)| (d.0 + dx, d.1 + dy)).any(|p| self.free(p.0, p.1) && !(but && spots.contains(&p)));
        self.doors.iter().map(|d| (d.x, d.y)).filter(|d| spots.iter().any(|s| (s.0 - d.0).abs() + (s.1 - d.1).abs() == 1)).any(|d| ways(d, false) && !ways(d, true))
    }
    fn door_list(&self) -> Vec<Door> {
        self.doors.iter().map(|d| Door { x: d.x, y: d.y, label: if d.to == MAIN { "outside".into() } else { homes::last(&d.to).into() }, stairs: d.stairs }).collect()
    }
}

/// Where those are who are here for the chat only.
const NOWHERE: (i32, i32) = (-49_900_000, -49_900_000);
const BESIDE: [(i32, i32); 4] = [(0, 1), (0, -1), (1, 0), (-1, 0)];

/// A player's outgoing queue, with a count of what is still waiting so one
/// slow connection can't eat the server's memory.
#[derive(Clone)]
struct Queue {
    tx: Sender<String>,
    waiting: Arc<AtomicUsize>,
}

impl Queue {
    fn send(&self, s: String) {
        if self.waiting.load(Ordering::Relaxed) > QUEUE_MAX {
            return;
        }
        self.waiting.fetch_add(s.len(), Ordering::Relaxed);
        let _ = self.tx.send(s);
    }
}

/// A file on its way onto the ground.
struct Upload {
    file: std::fs::File,
    id: String,
    room: String,
    x: i32,
    y: i32,
    name: String,
    size: u64,
    got: u64,
    /// a song for the jukebox, of this length, and not for the ground
    song: Option<u32>,
}

struct Client {
    tx: Queue,
    player: Player,
    room: String,
    visible_to: Vec<String>,
    /// id of the board or document they have open
    desk: Option<String>,
    feeds: VecDeque<Feed>,
    /// the table they are at: its furniture id, in the room they are in
    table: Option<u32>,
    /// when they last said something out loud, and whether they hear others
    spoke: Option<Instant>,
    listens: bool,
    /// an arcade game under way: how it started, and when
    coin: Option<(u64, Instant)>,
    /// the board they are looking at, and what was on one they took down
    pin: Option<u32>,
    held_pin: Option<(proto::pins::Kind, pins::Board)>,
    /// the same for a shelf (or a frame, if true)
    shelf: Option<u32>,
    /// it understands what is said about storage
    /// what their program speaks, also when it is only the chat
    real: u32,
    phone: Option<phones::Phone>,
    held_shelf: Option<(bool, Vec<shelves::Kept>)>,
    held_wires: Option<wires::Loose>,
    /// a filing cabinet they have picked up and not put down yet
    lifted: Option<String>,
    /// kept so an owner can kick: closing it ends the session
    /// nothing for the console, which only looks in
    sock: Option<TcpStream>,
    /// what their client speaks; see PROTO
    ver: u32,
    /// where they call from, or what stands for it if they came through
    /// another world
    place: IpAddr,
    /// the square of land they were last sent the surroundings of
    land_at: Option<(i32, i32)>,
    /// looking at the list of ranks
    ranks_open: bool,
    /// and at the clubs
    clubs_open: bool,
    /// the kind of the piece they just took up, to put it elsewhere
    took: Option<String>,
    emoted: Option<Instant>,
}

/// A file being relayed between two players. The world only sees sealed
/// chunks; it enforces consent and the size the sender promised.
struct Xfer {
    from: u32,
    to: u32,
    budget: u64,
    accepted: bool,
}

#[derive(Serialize, Deserialize)]
struct MadeHere {
    made: Made,
    by: String,
    by_name: String,
    /// in coins; 0 is free
    #[serde(default)]
    price: u32,
    #[serde(default)]
    sold: u32,
}

struct State {
    world: World,
    backup: order::Backups,
    /// put out a moment ago, and until when
    kicked: HashMap<String, Instant>,
    clients: HashMap<u32, Client>,
    next_id: u32,
    path: PathBuf,
    /// furniture people have made: what it is, and who made it
    made: BTreeMap<String, MadeHere>,
    ident: Arc<Identity>,
    xfers: HashMap<u32, Xfer>,
    next_xfer: u32,
    uploads: HashMap<u32, Upload>,
    jukes: HashMap<String, Juke>,
    tables: HashMap<(String, u32), Table>,
    club: HashMap<(String, u32), club::Club>,
    memory: folk::Memory,
    homes: homes::Loaded,
    doors: pins::Doors,
    field: field::Field,
    homes_max: usize,
    rooms_each: usize,
    /// houses with someone in
    lights: HashSet<String>,
    /// the weather people were last told of
    sky_shown: Option<(proto::sky::Weather, proto::sky::Season)>,
    max_players: usize,
    /// filing cabinets, and how much all of them may hold
    cabs: BTreeMap<String, cabinets::Cabinet>,
    shared_max: u64,
    /// drawing and typing are written out every few seconds, not each time
    dirty: bool,
    codes: phones::Codes,
    casts: casts::Casts,
    fair: fair::Fair,
    /// what people changed, by their key, to undo
    past: HashMap<String, build::Past>,
    changes: changes::Changes,
    storage: storage::Storage,
}

impl State {
    /// A wall beside this spot that has room for a door, and which way it is.
    fn wall_by(&self, room: &str, x: i32, y: i32) -> Option<((i32, i32), (i32, i32))> {
        let r = &self.world.rooms[room];
        [(0, -1), (-1, 0), (1, 0), (0, 1)].into_iter().map(|d| ((x + d.0, y + d.1), d)).find(|((wx, wy), d)| {
            // the wall goes on at both sides, with no door in it there
            let along = [(wx + d.1, wy + d.0), (wx - d.1, wy - d.0)];
            r.tile(*wx, *wy) == Some(T_WALL) && !r.special(*wx, *wy) && !(room == MAIN && self.in_a_house(*wx, *wy)) && along.iter().all(|(a, b)| r.tile(*a, *b) == Some(T_WALL) && !r.special(*a, *b))
        })
    }
    /// Show a door that was just put into a wall.
    fn new_door(&self, room: &str, at: (i32, i32)) {
        self.cast(room, &S2C::Tile { x: at.0, y: at.1, tile: T_FLOOR });
        self.cast(room, &S2C::Doors { doors: self.world.rooms[room].door_list() });
    }
    fn room(&self, id: u32) -> &Room {
        &self.world.rooms[&self.clients[&id].room]
    }
    fn room_mut(&mut self, id: u32) -> &mut Room {
        let name = self.clients[&id].room.clone();
        self.world.rooms.get_mut(&name).expect("room exists")
    }
    fn tell(&self, id: u32, m: &S2C) {
        if let Some(c) = self.clients.get(&id) {
            c.tx.send(serde_json::to_string(m).unwrap());
        }
    }
    fn info(&self, id: u32, t: &str) {
        self.tell(id, &S2C::Info { text: t.into() });
    }
    /// Send to everyone in one room.
    fn cast(&self, room: &str, m: &S2C) {
        let s = serde_json::to_string(m).unwrap();
        for c in self.clients.values().filter(|c| c.room == room) {
            c.tx.send(s.clone());
        }
    }
    fn cast_from(&self, id: u32, m: &S2C) {
        self.cast(&self.clients[&id].room, m);
    }
    fn save(&mut self) {
        self.dirty = false;
        self.save_homes();
        self.save_land();
        self.save_field();
        self.save_changes();
        world_as_text(&mut self.world);
        let tmp = self.path.with_extension("tmp");
        if let Ok(s) = serde_json::to_string(&self.world) {
            if let Err(e) = std::fs::write(&tmp, s).and_then(|_| std::fs::rename(&tmp, &self.path)) {
                eprintln!("could not save the world: {e}");
            }
        }
    }
    fn def(&self, kind: &str) -> Option<FurnDef> {
        builtin(kind).or_else(|| self.made.get(kind).map(|m| m.made.def.clone()))
    }
    fn made_path(&self, kind: &str) -> PathBuf {
        self.path.with_extension("furniture").join(format!("{kind}.json"))
    }
    /// Read back the furniture people made, checking each piece.
    fn load_made(&mut self) {
        let Ok(rd) = std::fs::read_dir(self.path.with_extension("furniture")) else { return };
        for p in rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")) {
            match std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str::<MadeHere>(&s).ok()).filter(|m| m.made.ok()) {
                Some(m) => {
                    self.made.insert(m.made.id(), m);
                }
                None => eprintln!("ignoring damaged furniture {}", p.display()),
            }
        }
    }
    /// Work out again which tiles of a room are blocked.
    fn settle(&mut self, room: &str) {
        let Some(r) = self.world.rooms.get(room) else { return };
        let mut taken = HashSet::new();
        for f in &r.furniture {
            if let Some(d) = self.def(&f.kind).filter(|d| d.is == Kind::Solid && !r.ajar(f.id)) {
                taken.extend((0..d.h).flat_map(|b| (0..d.w).map(move |a| (a, b))).map(|(a, b)| (f.x + a, f.y + b)));
            }
        }
        let r = self.world.rooms.get_mut(room).unwrap();
        r.taken = taken;
        let Room { pins, furniture, .. } = r;
        pins.retain(|p, _| furniture.iter().any(|f| f.id == *p));
        self.tidy_shelves(room);
        self.mind_pieces(room);
    }
    /// Why a piece can't go somewhere, or None if it can.
    fn no_room_for(&self, room: &str, d: &FurnDef, x: i32, y: i32) -> Option<&'static str> {
        let r = &self.world.rooms[room];
        if r.furniture.len() >= PIECES_MAX {
            return Some("This room is full of furniture.");
        }
        for ty in y..y + d.h {
            for tx in x..x + d.w {
                if !r.tile(tx, ty).is_some_and(walkable) {
                    return Some("It needs clear floor.");
                }
                if r.special(tx, ty) {
                    return Some("That would cover a door or portal.");
                }
                if d.is != Kind::Rug && r.furniture.iter().any(|f| self.def(&f.kind).is_some_and(|o| o.is != Kind::Rug && o.covers((f.x, f.y), tx, ty))) {
                    return Some("Something is standing there already.");
                }
                if d.is == Kind::Solid && r.items.iter().any(|i| i.x == tx && i.y == ty) {
                    return Some("Something is lying there. Move it first.");
                }
                if d.is == Kind::Solid && self.clients.values().any(|c| c.room == room && c.player.x == tx && c.player.y == ty) {
                    return Some("Someone is standing there.");
                }
            }
        }
        let under: Vec<(i32, i32)> = (y..y + d.h).flat_map(|b| (x..x + d.w).map(move |a| (a, b))).collect();
        if d.is == Kind::Solid && r.shuts_in(&under) {
            return Some("That is right in front of a door, and would block it.");
        }
        None
    }
    fn is_owner(&self, key: &str) -> bool {
        self.world.owner.as_deref() == Some(key) || key == console::CONSOLE
    }
    /// Find one online player by the start of their name (case-insensitive).
    fn find(&self, pat: &str) -> Result<u32, String> {
        let pat = pat.to_lowercase();
        if pat.is_empty() {
            return Err("Who? Give the start of their name.".into());
        }
        let hits: Vec<u32> = self.clients.values().filter(|c| c.player.name.to_lowercase().starts_with(&pat)).map(|c| c.player.id).collect();
        match hits.len() {
            1 => Ok(hits[0]),
            0 => Err(format!("Nobody here is called {pat}.")),
            _ => Err(format!("More than one person matches {pat}; add the #key part.")),
        }
    }
    fn people_in(&self, room: &str) -> Vec<Player> {
        self.clients.values().filter(|c| c.room == room && c.sock.is_some()).map(|c| c.player.clone()).chain(self.folk_in(room)).collect()
    }
    fn file_path(&self, id: &str) -> PathBuf {
        self.path.with_extension("files").join(id)
    }
    fn song_path(&self, id: &str) -> PathBuf {
        self.path.with_extension("music").join(id)
    }
    /// Where a file is kept while it is still arriving.
    fn upload_path(&self, u: &Upload) -> PathBuf {
        if u.song.is_some() { self.song_path(&u.id) } else { self.file_path(&u.id) }
    }
    /// How much space dropped files and songs take, with those on the way.
    fn stored(&self) -> u64 {
        let ground: u64 = self.world.rooms.values().flat_map(|r| &r.items).filter_map(|i| i.file.as_ref()).map(|f| f.size).sum();
        // and what lies in rooms that are put away
        let ground = ground + self.world.places.values().flat_map(|h| &h.rooms).filter(|r| !self.world.rooms.contains_key(r.0)).map(|r| r.1.ground).sum::<u64>();
        ground + self.world.tracks.iter().map(|t| t.size).sum::<u64>() + self.uploads.values().map(|u| u.size).sum::<u64>()
    }

    // ---- games ----
    fn show_table(&self, at: &(String, u32), only: Option<u32>) {
        let Some(t) = self.tables.get(at) else { return };
        for c in self.clients.values().filter(|c| c.room == at.0 && c.table == Some(at.1) && only.is_none_or(|o| o == c.player.id)) {
            let you = t.side(c.player.id);
            self.tell(c.player.id, &S2C::Table { piece: at.1, game: t.game.clone(), seats: [t.name(0), t.name(1)], you, end: t.end() });
        }
    }
    /// Get up from a table and stop watching it.
    fn leave_table(&mut self, id: u32) {
        let Some(c) = self.clients.get_mut(&id) else { return };
        let Some(piece) = c.table.take() else { return };
        let at = (c.room.clone(), piece);
        self.club_leave(id, &at);
        self.stand_from(id, &at);
        // nobody there: put the pieces away
        if !self.clients.values().any(|c| c.room == at.0 && c.table == Some(piece)) {
            self.tables.remove(&at);
        }
    }
    fn stand_from(&mut self, id: u32, at: &(String, u32)) {
        let Some(t) = self.tables.get_mut(at) else { return };
        for s in &mut t.seats {
            if matches!(s, Some(Seat::Person(i, _)) if *i == id) {
                *s = None;
            }
        }
        // the computer doesn't stay to play by itself
        if !t.seats.iter().any(|s| matches!(s, Some(Seat::Person(..)))) {
            t.seats = [None, None];
        }
        self.show_table(at, None);
    }
    /// Tell the room when a game between two is over.
    fn table_news(&mut self, at: &(String, u32)) {
        let Some(t) = self.tables.get_mut(at) else { return };
        let Some(end) = t.end().filter(|_| !t.told) else { return };
        t.told = true;
        let paid = match end { checkers::End::Won(s) => t.prize(s), _ => None };
        if let Some((id, n)) = paid {
            self.won(id, n);
        }
        let Some(t) = self.tables.get(at) else { return };
        let (Some(a), Some(b)) = (t.name(0), t.name(1)) else { return };
        let text = match end {
            checkers::End::Draw => format!("{a} and {b} drew at checkers."),
            checkers::End::Won(0) => format!("{a} beat {b} at checkers."),
            checkers::End::Won(_) => format!("{b} beat {a} at checkers."),
        };
        self.cast(&at.0, &S2C::Info { text });
    }
    /// Clear away tables that were taken out, and let the computer move
    /// after a moment's thought.
    fn mind_tables(&mut self) {
        for at in self.tables.keys().cloned().collect::<Vec<_>>() {
            let there = self.world.rooms.get(&at.0).is_some_and(|r| r.furniture.iter().any(|f| f.id == at.1 && f.kind == "checkers"));
            if !there {
                self.tables.remove(&at);
                for c in self.clients.values_mut().filter(|c| c.room == at.0 && c.table == Some(at.1)) {
                    c.table = None;
                    c.tx.send(serde_json::to_string(&S2C::TableGone).unwrap());
                }
                continue;
            }
            let t = self.tables.get_mut(&at).unwrap();
            let turn = t.game.turn as usize;
            if t.seats[turn] == Some(Seat::Computer) && t.end().is_none() && t.moved.elapsed() > Duration::from_millis(800) {
                let luck = t.moved.elapsed().subsec_nanos();
                if let Some(m) = t.game.think(luck) {
                    t.game.play(m.from, m.to);
                }
                t.moved = Instant::now();
                self.show_table(&at, None);
                self.table_news(&at);
            }
        }
    }

    // ---- jukeboxes ----
    fn track(&self, id: &str) -> Option<Track> {
        jukebox::builtin(id).or_else(|| self.world.tracks.iter().find(|t| t.track.id == id).map(|t| t.track.clone()))
    }
    fn has_jukebox(&self, room: &str) -> bool {
        self.world.rooms.get(room).is_some_and(|r| r.furniture.iter().any(|f| f.kind == "jukebox"))
    }
    fn music_in(&self, room: &str) -> S2C {
        let j = self.jukes.get(room);
        let now = j.and_then(|j| j.now.as_ref()).map(|(t, since, _, by)| Playing { track: t.clone(), at_ms: since.elapsed().as_millis() as u32, by: by.clone() });
        S2C::Music { now, queue: j.map(|j| j.queue.iter().map(|(t, _, by)| (t.clone(), by.clone())).collect()).unwrap_or_default() }
    }
    fn next_song(&mut self, room: &str) {
        let Some(j) = self.jukes.get_mut(room) else { return };
        j.now = j.queue.pop_front().map(|(t, k, by)| (t, Instant::now(), k, by));
        if j.now.is_none() {
            self.jukes.remove(room);
        }
        let m = self.music_in(room);
        self.cast(room, &m);
    }
    /// Move on from songs that are over, and stop where nobody listens or
    /// the jukebox has gone.
    fn mind_jukeboxes(&mut self) {
        for room in self.jukes.keys().cloned().collect::<Vec<_>>() {
            if !self.clients.values().any(|c| c.room == room) || !self.has_jukebox(&room) {
                self.jukes.remove(&room);
                self.cast(&room, &S2C::Music { now: None, queue: vec![] });
            } else if self.jukes[&room].now.as_ref().is_none_or(|(t, since, _, _)| since.elapsed().as_millis() as u64 >= t.len_ms as u64 + 400) {
                self.next_song(&room);
            }
        }
    }
    /// Send the next pieces of songs to whoever has caught up.
    fn feed(&mut self) {
        use std::io::Read;
        for c in self.clients.values_mut() {
            while c.tx.waiting.load(Ordering::Relaxed) < 256 << 10 {
                let Some(f) = c.feeds.front_mut() else { break };
                let mut buf = vec![0u8; FILE_CHUNK];
                let mut n = 0;
                while n < buf.len() {
                    match f.file.read(&mut buf[n..]) {
                        Ok(0) | Err(_) => break,
                        Ok(k) => n += k,
                    }
                }
                f.sent += n as u64;
                let last = n == 0 || f.sent >= f.size;
                c.tx.send(serde_json::to_string(&S2C::TrackChunk { track: f.track.clone(), size: f.size, data: hex(&buf[..n]), last }).unwrap());
                if last {
                    c.feeds.pop_front();
                }
            }
        }
    }
    /// Remove whatever lies at a spot, and its stored file if it has one.
    fn clear_spot(&mut self, room: &str, x: i32, y: i32) {
        let Some(r) = self.world.rooms.get_mut(room) else { return };
        let gone: Vec<WorldItem> = r.items.iter().filter(|i| i.x == x && i.y == y).cloned().collect();
        r.items.retain(|i| !(i.x == x && i.y == y));
        for i in gone {
            if let Some(f) = i.file {
                let _ = std::fs::remove_file(self.file_path(&f.id));
            }
            if let Some(t) = i.thing {
                self.world.things.remove(&t);
                let _ = std::fs::remove_file(self.history_path(&t));
                self.cast_thing(&t, &S2C::ThingGone { id: t.clone() }, None);
                for c in self.clients.values_mut().filter(|c| c.desk.as_ref() == Some(&t)) {
                    c.desk = None;
                }
            }
        }
    }
    /// Send to everyone who has a board or document open.
    fn cast_thing(&self, thing: &str, m: &S2C, except: Option<u32>) {
        let s = serde_json::to_string(m).unwrap();
        for c in self.clients.values().filter(|c| c.desk.as_deref() == Some(thing) && Some(c.player.id) != except) {
            c.tx.send(s.clone());
        }
    }
    fn history_path(&self, thing: &str) -> PathBuf {
        self.path.with_extension("history").join(format!("{thing}.json"))
    }
    /// Called before every change: put the present state into the history if
    /// it is time to, then note who is changing it.
    fn remember(&mut self, thing: &str, who: &str, change: Change) {
        let path = self.history_path(thing);
        let Some(t) = self.world.things.get_mut(thing) else { return };
        let since = t.kept_at.map(|k| k.elapsed()).unwrap_or(Duration::MAX);
        let newcomer = !t.editors.iter().any(|e| e == who);
        let wait = match change {
            Change::Restore => 0,
            Change::Big => 2,
            Change::Small if newcomer => 5,
            Change::Small => 120,
        };
        let text: String = t.doc.text.iter().collect();
        let empty = text.is_empty() && t.strokes.is_empty();
        if !empty && since >= Duration::from_secs(wait) {
            let same = t.versions.last().is_some_and(|v| v.text == text && v.strokes.len() == t.strokes.len() && v.strokes.last().map(|s| s.id) == t.strokes.last().map(|s| s.id));
            if !same {
                let n = t.versions.last().map_or(1, |v| v.n + 1);
                let time = if t.changed == 0 { now() } else { t.changed };
                t.versions.push(Version { n, time, by: t.editors.join(", "), text, strokes: t.strokes.clone() });
                thin(&mut t.versions);
                let made = path.parent().map(std::fs::create_dir_all).transpose();
                if let (Ok(_), Ok(s)) = (made, serde_json::to_string(&t.versions)) {
                    let tmp = path.with_extension("tmp");
                    if let Err(e) = std::fs::write(&tmp, s).and_then(|_| std::fs::rename(&tmp, &path)) {
                        eprintln!("could not save history: {e}");
                    }
                }
            }
            t.kept_at = Some(Instant::now());
            t.editors.clear();
        }
        if !t.editors.iter().any(|e| e == who) && t.editors.len() < 8 {
            t.editors.push(who.into());
        }
        t.changed = now();
    }
    fn can_edit(&self, thing: &str, key: &str) -> bool {
        self.muted(key).is_none() && (self.world.things.get(thing).is_some_and(|t| t.open) || self.world.rooms.iter().any(|(n, r)| r.items.iter().any(|i| i.thing.as_deref() == Some(thing)) && self.builds_in(key, n)))
    }
    /// Tell everyone at a thing who is there and what they may do.
    fn seats(&self, thing: &str) {
        let mut people: Vec<(u32, String)> = self.clients.values().filter(|c| c.desk.as_deref() == Some(thing)).map(|c| (c.player.id, c.player.name.clone())).collect();
        people.sort();
        for c in self.clients.values().filter(|c| c.desk.as_deref() == Some(thing)) {
            self.tell(c.player.id, &S2C::Seats { id: thing.into(), people: people.clone(), can_edit: self.can_edit(thing, &c.player.key) });
        }
    }
    fn stand_up(&mut self, id: u32) {
        if let Some(t) = self.clients.get_mut(&id).and_then(|c| c.desk.take()) {
            self.seats(&t);
            if self.dirty {
                self.save();
            }
        }
    }
    /// Send a whole board or document to someone who has it open.
    fn show_thing(&self, id: u32, tid: &str) {
        let Some(t) = self.world.things.get(tid) else { return };
        let can_edit = self.can_edit(tid, &self.clients[&id].player.key);
        self.tell(id, &if t.kind == KIND_BOARD {
            S2C::Board { id: tid.into(), name: t.name.clone(), can_edit, strokes: t.strokes.clone() }
        } else {
            S2C::Doc { id: tid.into(), name: t.name.clone(), can_edit, rev: t.doc.rev, text: t.doc.text.iter().collect() }
        });
    }
    /// The board or document at a spot, if any.
    fn thing_at(&self, id: u32, x: i32, y: i32) -> Option<(String, String)> {
        self.room(id).items.iter().find(|i| i.x == x && i.y == y).and_then(|i| i.thing.clone().map(|t| (t, i.by.clone())))
    }
    fn place(&mut self, room: &str, item: WorldItem) {
        self.clear_spot(room, item.x, item.y);
        if let Some(r) = self.world.rooms.get_mut(room) {
            r.items.push(item);
        }
        self.show_items(room);
    }
    fn show_items(&mut self, room: &str) {
        self.save();
        if let Some(r) = self.world.rooms.get(room) {
            self.cast(room, &S2C::Items { items: r.items.clone() });
        }
    }
    fn stop_upload(&mut self, id: u32, why: &str) {
        if let Some(u) = self.uploads.remove(&id) {
            let _ = std::fs::remove_file(self.upload_path(&u));
            self.tell(id, &S2C::DropEnd { why: why.into() });
        }
    }
    fn take_mail(&mut self, key: &str) -> Vec<Mail> {
        self.world.mail.iter_mut().filter(|m| m.to == key).map(|m| { m.delivered = true; m.mail.clone() }).collect()
    }
    fn ack_mail(&mut self, key: &str) {
        let n = self.world.mail.len();
        self.world.mail.retain(|m| !(m.to == key && m.delivered));
        if self.world.mail.len() != n {
            self.save();
        }
    }
    /// Store sealed mail; hand it over at once if its owner is in the world.
    fn put_mail(&mut self, from_key: &str, from_name: &str, to_key: &str, data: String) -> Result<(), &'static str> {
        if data.len() > PM_HEX_MAX || unhex(to_key).is_none_or(|k| k.len() != 32) {
            return Err("That letter is too long.");
        }
        let mine = self.world.mail.iter().filter(|m| m.to == to_key && m.mail.from_key == from_key).count();
        let theirs = self.world.mail.iter().filter(|m| m.to == to_key).count();
        if mine >= MAIL_PER_SENDER || theirs >= MAIL_PER_KEY || self.world.mail.len() >= MAIL_TOTAL {
            return Err("Their mailbox in this world is full.");
        }
        let mail = Mail { from_key: from_key.into(), from_name: from_name.into(), data, time: now() };
        let online: Vec<u32> = self.clients.values().filter(|c| c.player.key == to_key && c.phone.is_none()).map(|c| c.player.id).collect();
        for id in &online {
            self.tell(*id, &S2C::Mail { mails: vec![mail.clone()] });
        }
        self.world.mail.push(StoredMail { to: to_key.into(), mail, delivered: !online.is_empty() });
        self.save();
        Ok(())
    }
    fn issue(&self, kind: u8, name: &str, owner: &str) -> Item {
        let (wk, wn) = (self.ident.public_hex(), self.world.name.clone());
        let id = nonce()[..32].to_string();
        let sig = self.ident.sign(&item_msg(kind, name, &id, &wk, &wn, owner));
        Item { kind, name: name.into(), id, world: wk, world_name: wn, owner: owner.into(), sig }
    }
    /// Move a player into a room and show it to them.
    fn enter(&mut self, id: u32, room: &str, x: i32, y: i32) {
        if !self.have(room) {
            return;
        }
        let (x, y) = if self.clients[&id].player.away { NOWHERE } else { (x, y) };
        self.leave_table(id);
        self.end_trade(id, "They went somewhere else.");
        self.line_in(id);
        let old = self.clients[&id].room.clone();
        let indoors = self.world.rooms[room].at_home;
        let c = self.clients.get_mut(&id).unwrap();
        c.player.ride &= !indoors;
        c.room = room.to_string();
        (c.pin, c.shelf) = (None, None);
        c.player.x = x;
        c.player.y = y;
        c.player.pose = 0;
        let player = c.player.clone();
        self.cast(&old, &S2C::Leave { id });
        let r = &self.world.rooms[room];
        self.tell(id, &S2C::Room { room: room.into(), w: r.w, h: r.h, tiles: hex(&r.map), players: self.people_in(room), portals: r.portals.clone(), items: r.items.clone(), doors: r.door_list(), furniture: r.furniture_for(self.clients[&id].ver), can_build: self.builds_some(id) });
        self.tell(id, &self.music_in(room));
        self.sky_for(id);
        self.land_for(id);
        self.at_home(id);
        self.show_hung(room, Some(id));
        self.folk_see(id);
        self.show_lights(id);
        self.show_areas(id);
        self.show_screens(room, Some(id));
        if old != room {
            self.emptied(&old);
        }
        for c in self.clients.values().filter(|c| c.room == room && c.player.id != id) {
            c.tx.send(serde_json::to_string(&S2C::Join { player: player.clone() }).unwrap());
        }
    }
}

/// The square where people arrive, seen from its middle: a paved place with
/// a road out to each side. None where the ground is left as it is.
fn square_tile(dx: i32, dy: i32) -> Option<u8> {
    let (a, b) = (dx.abs(), dy.abs());
    Some(match () {
        _ if a <= 8 && b <= 5 || b <= 1 || a <= 1 => T_PATH,
        // the roads have flowers and a row of trees on both sides
        _ if b == 2 && a >= 10 => if a % 3 == 0 { T_FLOWERS } else { T_GRASS },
        _ if b == 3 && a >= 10 => if a % 3 == 2 { T_TREE } else { T_GRASS },
        _ if a == 2 && b >= 7 => if b % 3 == 0 { T_FLOWERS } else { T_GRASS },
        _ if a == 3 && b >= 7 => if b % 3 == 2 { T_TREE } else { T_GRASS },
        _ if a <= 10 && b <= 10 => T_GRASS,
        _ => return None,
    })
}
/// What stands on it: the kind, and where from its middle.
fn square_pieces() -> Vec<(&'static str, i32, i32)> {
    let mut v: Vec<_> = (0..15).map(|i| (if i == 7 { "dial" } else { "paving" }, i % 5 * 3 - 7, i / 5 * 3 - 4)).collect();
    v.extend([("homeboard", -4, -3), ("mapboard", 3, -3), ("phonebox", -6, -3), ("phonebox", 6, -3), ("fountain", -6, 2), ("fountain", 5, 2), ("bench", -5, 6), ("bench", 4, 6), ("eventboard", -5, -6), ("noticeboard", 4, -6)]);
    // a game on each side, with a seat at both ends
    v.extend([("stool", -4, 3), ("chess", -3, 3), ("stool", -2, 3), ("stool", 2, 3), ("checkers", 3, 3), ("stool", 4, 3)]);
    v.extend([(-9, -6), (9, -6), (-9, 6), (9, 6)].map(|(x, y)| ("streetlamp", x, y)));
    v
}

fn default_map(w: i32, h: i32) -> Vec<u8> {
    let mut s: u32 = 0x1995;
    let mut dice = || {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        s >> 8
    };
    (0..w * h).map(|i| {
        let (x, y) = (i % w, i / w);
        let r = dice() % 100;
        if let Some(t) = square_tile(x - w / 2, y - h / 2) {
            return t;
        }
        // a pond with a sandy shore in one corner
        if (2..9).contains(&x) && (3..9).contains(&y) {
            return if x == 2 || x == 8 || y == 3 || y == 8 { T_SAND } else { T_WATER };
        }
        match r {
            _ if x == 0 || y == 0 || x == w - 1 || y == h - 1 => T_TREE,
            0..=6 => T_TREE,
            7..=13 => T_FLOWERS,
            _ => T_GRASS,
        }
    }).collect()
}

/// Join a room called `name` to `from`, with a door on both sides. The way
/// back is the first of its doors.
fn join(world: &mut World, from: &str, at: (i32, i32), name: &str, mut r: Room, back: (i32, i32), wall: bool, stairs: i8) {
    r.set_tile(back.0, back.1, T_FLOOR);
    r.doors.push(DoorDef { x: back.0, y: back.1, to: from.into(), tx: at.0, ty: at.1, stairs: -stairs, wall });
    world.rooms.insert(name.into(), r);
    let f = world.rooms.get_mut(from).unwrap();
    if wall {
        f.set_tile(at.0, at.1, T_FLOOR);
    }
    f.doors.push(DoorDef { x: at.0, y: at.1, to: name.into(), tx: back.0, ty: back.1, stairs, wall });
}

/// A room behind a wall: its own door is in the wall opposite.
fn behind(side: (i32, i32)) -> (Room, (i32, i32)) {
    let (w, h) = (16, 11);
    let back = match side {
        (0, -1) => (w / 2, h - 1),
        (0, 1) => (w / 2, 0),
        (-1, 0) => (w - 1, h / 2),
        _ => (0, h / 2),
    };
    (Room::new(w, h, sky::walls(w, h)), back)
}

fn new_world() -> World {
    let (w, h) = (40, 30);
    let mut world = World {
        format: FORMAT, name: "A New World".into(), things: BTreeMap::new(), rooms: BTreeMap::new(), places: BTreeMap::new(), houses: vec![], village: None, closed: vec![], fresh: true, demo: false, owner: None, builders: vec![], ranks: Default::default(), store: Default::default(), areas: vec![], channels: channels::first(), words: 0, phones: Default::default(), purses: BTreeMap::new(), prices: BTreeMap::new(), stock: BTreeMap::new(), museum: BTreeMap::new(), lots: vec![], next_lot: 0, parcels: BTreeMap::new(), badges: BTreeMap::new(), day: Default::default(), clubs: Default::default(), bans: vec![], mail: vec![], scores: vec![], tracks: vec![], retired: HashSet::new(), open_drops: false, homes: false, order: Default::default(), sky: Default::default(), folk: vec![],
        tileset: None, w: 0, h: 0, tiles: String::new(), portals: vec![], items: vec![],
    };
    world.rooms.insert(MAIN.into(), Room::new(w, h, default_map(w, h)));
    furnish_start(&mut world);
    world
}

/// Something to see and do in a world that has only just been made.
fn furnish_start(world: &mut World) {
    let main = world.rooms.get_mut(MAIN).unwrap();
    let (sx, sy) = main.spawn_point();
    // a corner with a fire and music
    let camp = [("campfire", 13, 8), ("bench", 10, 6), ("bench", 14, 6), ("jukebox", 17, 8), ("easel", 11, 9)];
    for (_, dx, dy) in camp {
        for x in 0..2 {
            main.map[((sy + dy) * main.w + sx + dx + x) as usize] = T_GRASS;
        }
    }
    for (i, (kind, dx, dy)) in square_pieces().into_iter().chain(camp).enumerate() {
        main.furniture.push(Furn { id: i as u32 + 1, kind: kind.into(), x: sx + dx, y: sy + dy, flip: false });
    }
    let hello = "Hello! This world is running on somebody's own computer. The board on the left lists the homes here, and the one on the right is a map. The phone boxes call other worlds. Behind them are what's on, and notices anyone can put up. Most things do something when you click them: the game tables, the easel, the jukebox by the fire. /pickup clears this note away.";
    main.items.push(WorldItem { x: sx, y: sy + 3, kind: KIND_NOTE, name: "Dialtone".into(), file: None, note: Some(hello.into()), thing: None, by: String::new() });
    let mut things = vec![];
    for (dx, kind, name, text) in [(-1, KIND_BOARD, "Scribbles", ""), (1, KIND_DOC, "Things to do", "Things to do\n\n[ ] Make a home (/home)\n[ ] Put some furniture in (U)\n[ ] Invite someone over (/invite)\n")] {
        let id = nonce()[..16].to_string();
        things.push((id.clone(), Thing { name: name.into(), kind, open: true, strokes: vec![], next: 0, text: text.into(), doc: DocHost::new(text), changed: 0, editors: vec![], versions: vec![], kept_at: Some(Instant::now()) }));
        main.items.push(WorldItem { x: sx + dx, y: sy + 3, kind, name: name.into(), file: None, note: None, thing: Some(id), by: String::new() });
    }
    world.things.extend(things);
}

/// Bring what is kept as text up to date with the live copy, to be saved.
fn world_as_text(w: &mut World) -> &World {
    for t in w.things.values_mut().filter(|t| t.kind == KIND_DOC) {
        t.text = t.doc.text.iter().collect();
    }
    for r in w.rooms.values_mut().filter(|r| !r.at_home) {
        r.tiles = hex(&r.map);
    }
    w
}

fn load_world(text: &str, path: &std::path::Path) -> Result<World, String> {
    let mut w: World = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if w.format > FORMAT {
        return Err("it was made by a newer version of dialtoned. Update this one, or part of the world would be lost".into());
    }
    w.format = FORMAT;
    if w.rooms.is_empty() {
        let mut r = Room::new(w.w, w.h, vec![]);
        r.tiles = std::mem::take(&mut w.tiles);
        r.portals = std::mem::take(&mut w.portals);
        r.items = std::mem::take(&mut w.items);
        w.rooms.insert(MAIN.into(), r);
    }
    for (n, r) in w.rooms.iter_mut() {
        let ok = r.w > 0 && r.h > 0 && r.w <= 500 && r.h <= 500;
        r.map = unhex(&r.tiles).filter(|t| ok && t.len() == (r.w * r.h) as usize).ok_or(format!("room {n} has a bad tile map"))?;
    }
    for (id, t) in w.things.iter_mut() {
        t.doc = DocHost::new(&t.text);
        let p = path.with_extension("history").join(format!("{id}.json"));
        if let Ok(s) = std::fs::read_to_string(&p) {
            t.versions = serde_json::from_str(&s).unwrap_or_else(|e| {
                eprintln!("ignoring damaged history {}: {e}", p.display());
                vec![]
            });
        }
    }
    if !w.rooms.contains_key(MAIN) {
        return Err("there is no main room".into());
    }
    Ok(w)
}

fn read_tileset(path: &str) -> Result<String, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut d = png::Decoder::new(f);
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut r = d.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; r.output_buffer_size()];
    let i = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    if (i.width, i.height) != (128, 16) {
        return Err(format!("it is {}x{}; it must be 128x16 (8 tiles of 16x16)", i.width, i.height));
    }
    let n = i.color_type.samples();
    let rgb: Vec<u8> = buf[..i.buffer_size()].chunks(n).flat_map(|p| if n >= 3 { [p[0], p[1], p[2]] } else { [p[0]; 3] }).collect();
    Ok(hex(&rgb))
}

fn clean_nick(n: &str) -> String {
    let s: String = n.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').take(16).collect();
    if s.is_empty() { "guest".into() } else { s }
}

/// A home on IPv6 has a whole block of addresses, and moves about in it.
fn whereabouts(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v) if !v.is_loopback() => IpAddr::V6((u128::from(v) >> 64 << 64).into()),
        ip => ip,
    }
}

/// Counts connections so no one address can hog the world.
#[derive(Default)]
struct Gate {
    total: usize,
    open: HashMap<IpAddr, usize>,
    recent: HashMap<IpAddr, Vec<Instant>>,
}

impl Gate {
    fn admit(&mut self, ip: IpAddr) -> bool {
        let minute = Duration::from_secs(60);
        self.recent.retain(|_, v| {
            v.retain(|t| t.elapsed() < minute);
            !v.is_empty()
        });
        let r = self.recent.entry(ip).or_default();
        // from this machine it may be all those behind a web server
        let many = !ip.is_loopback() && (r.len() >= MAX_NEW_PER_MIN || self.open.get(&ip).copied().unwrap_or(0) >= MAX_PER_IP);
        if self.total >= MAX_CONNS || many {
            return false;
        }
        r.push(Instant::now());
        self.total += 1;
        *self.open.entry(ip).or_default() += 1;
        true
    }
    fn release(&mut self, ip: IpAddr) {
        self.total -= 1;
        if let Some(n) = self.open.get_mut(&ip) {
            *n -= 1;
            if *n == 0 {
                self.open.remove(&ip);
            }
        }
    }
}

/// Token bucket: `rate` per second with bursts up to `burst`.
struct Bucket {
    left: f64,
    rate: f64,
    burst: f64,
    at: Instant,
}

impl Bucket {
    fn new(rate: f64, burst: f64) -> Bucket {
        Bucket { left: burst, rate, burst, at: Instant::now() }
    }
    fn take(&mut self) -> bool {
        self.left = (self.left + self.at.elapsed().as_secs_f64() * self.rate).min(self.burst);
        self.at = Instant::now();
        if self.left < 1.0 {
            return false;
        }
        self.left -= 1.0;
        true
    }
}

impl Client {
    /// Someone that nobody sees, and who is told things in words.
    fn unseen(tx: Queue, player: Player) -> Client {
        Client { tx, player, room: MAIN.into(), visible_to: vec![], desk: None, feeds: VecDeque::new(), table: None, spoke: None, listens: false, coin: None, lifted: None, pin: None, held_pin: None, shelf: None, held_shelf: None, held_wires: None, real: 1, phone: None, sock: None, place: IpAddr::from([127, 0, 0, 1]), ver: 1, land_at: None, ranks_open: false, clubs_open: false, took: None, emoted: None }
    }
}

/// Set when we have been asked to stop.
static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Set when a backup was asked for from outside.
static BACKUP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

extern "C" fn asked_for_backup(_: libc::c_int) {
    BACKUP.store(true, Ordering::Relaxed);
}

extern "C" fn asked_to_stop(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

fn main() {
    let mut listen = format!("0.0.0.0:{DEFAULT_PORT}");
    let mut data = PathBuf::from("world.json");
    let (mut name, mut owner, mut tiles) = (None, None, None);
    let mut max_players = 64;
    let mut shared_max = 1u64 << 30;
    let mut demo = false;
    let (mut homes_max, mut rooms_each) = (500, proto::homes::ROOMS_EACH);
    let (mut backups, mut no_backups) = (None, false);
    let mut action: Option<Option<String>> = None;
    let (mut tell, mut web) = (None, None);
    let (mut whom, mut through, mut ask_router, mut only) = (pass::Whom::Nobody, None, false, None);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--listen" => listen = args.next().expect("--listen ADDR"),
            "--data" => data = PathBuf::from(args.next().expect("--data FILE")),
            "--name" => name = args.next(),
            "--owner" => owner = args.next(),
            "--tiles" => tiles = args.next(),
            "--max" => max_players = args.next().and_then(|n| n.parse().ok()).expect("--max NUMBER"),
            "--demo" => demo = true,
            "--homes" => homes_max = args.next().and_then(|n| n.parse().ok()).expect("--homes NUMBER"),
            "--rooms" => rooms_each = args.next().and_then(|n| n.parse().ok()).expect("--rooms NUMBER"),
            "--backups" => backups = args.next().map(PathBuf::from),
            "--no-backups" => no_backups = true,
            "--pass-on" => whom = args.next().and_then(|s| pass::Whom::read(&s)).unwrap_or_else(|| { eprintln!("--pass-on takes `anyone`, or the keys of the worlds it is for with commas between"); std::process::exit(2) }),
            "--through" => through = args.next(),
            "--open-router" => ask_router = true,
            "--tell" => tell = Some(Some(args.next().expect("--tell COMMAND"))),
            "--console" => tell = Some(None),
            "--web" => web = Some(args.next().expect("--web ADDR:PORT")),
            "--web-key" => only = Some("web"),
            "--init" => only = Some("init"),
            "--key" => only = Some("key"),
            "--version" => return println!("dialtoned {}", env!("CARGO_PKG_VERSION")),
            "--list-backups" => action = Some(None),
            "--restore" => action = Some(Some(args.next().expect("--restore NAME or latest"))),
            "--shared" => shared_max = args.next().and_then(|n| n.parse::<u64>().ok()).expect("--shared MEGABYTES") << 20,
            _ => {
                eprintln!("usage: dialtoned [--listen ADDR:PORT] [--data world.json] [--name NAME] [--owner PUBKEY]\n                 [--max PLAYERS] [--shared MEGABYTES] [--tiles SHEET.png | --tiles none]\n                 [--backups FOLDER | --no-backups]\n                 [--open-router | --through ADDR:PORT] [--pass-on anyone | --pass-on KEY,KEY]\n                 [--web ADDR:PORT] [--homes MOST] [--rooms MOST-IN-A-HOME]\n                 [--demo]     a new world, with samples of what there is\n       dialtoned --data world.json --console, or --tell COMMAND     look after one that runs\n       dialtoned --data world.json --init [--name NAME] [--owner PUBKEY]     make it and stop\n       dialtoned --data world.json --key     print its key\n       dialtoned [--data world.json] [--backups FOLDER] --list-backups | --restore NAME | --restore latest");
                std::process::exit(2);
            }
        }
    }
    let die = |m: String| -> ! {
        eprintln!("dialtoned: {m}");
        std::process::exit(1)
    };
    if let Some(line) = tell {
        if let Err(e) = console::talk(&data.with_extension("ctl"), line) {
            die(e);
        }
        return;
    }
    if only == Some("web") {
        match console::web_key(&data.with_extension("webkey")) {
            Ok(k) => println!("{k}"),
            Err(e) => die(format!("the password for the web page: {e}")),
        }
        return;
    }
    let world_key = data.with_extension("key");
    if only == Some("key") {
        // looked up, never made: asking must not change anything
        match world_key.exists().then(|| Identity::load_or_create(&world_key)) {
            Some(Ok(i)) => println!("{}", i.public_hex()),
            _ => die(format!("there is no world at {}", data.display())),
        }
        return;
    }
    if only == Some("init") && data.exists() {
        die(format!("there is a world at {} already", data.display()));
    }

    let root = backups.unwrap_or_else(|| data.with_extension("backups"));
    if action == Some(None) {
        let all = backup::list(&root);
        if all.is_empty() {
            println!("no backups in {}", root.display());
        }
        for (n, m) in all {
            println!("{n}  {} MB  {}", m.size().div_ceil(1 << 20), m.world);
        }
        return;
    }
    // two programs writing one world would spoil it
    let lock = std::fs::File::create(data.with_extension("lock")).unwrap_or_else(|e| die(format!("can't write beside {}: {e}", data.display())));
    {
        use std::os::fd::AsRawFd;
        // SAFETY: the descriptor is open for as long as `lock` lives
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            die(format!("{} is in use by another dialtoned. Stop that one first", data.display()));
        }
    }
    if let Some(Some(which)) = action {
        match backup::restore(&data, &root, &which) {
            Ok((n, aside)) => println!("{} is as it was at {n} (UTC). What was there before is in {}", data.display(), aside.display()),
            Err(e) => die(e),
        }
        return;
    }
    let backup = order::Backups { root, off: no_backups, ..Default::default() };

    let mut world = match std::fs::read_to_string(&data) {
        Ok(s) => load_world(&s, &data).unwrap_or_else(|e| die(format!("{} is not a valid world: {e}", data.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => new_world(),
        Err(e) => die(format!("cannot read {}: {e}", data.display())),
    };
    if let Some(n) = name {
        world.name = clean_text(&n, 40);
    }
    if owner.is_some() {
        world.owner = owner;
    }
    if demo {
        if !world.fresh {
            die(format!("--demo is for a new world, and {} has begun already", data.display()));
        }
        world.demo = true;
    }
    match tiles.as_deref() {
        Some("none") => world.tileset = None,
        Some(p) => world.tileset = Some(read_tileset(p).unwrap_or_else(|e| die(format!("can't use {p}: {e}")))),
        None => {}
    }
    world.ranks.begin(&mut world.order.helpers, &mut world.builders);
    let reach_file = data.with_extension("reach");
    let (ctl_file, web_file) = (data.with_extension("ctl"), data.with_extension("webkey"));
    let ident = Arc::new(Identity::load_or_create(&world_key).unwrap_or_else(|e| die(format!("world key: {e}"))));
    if only == Some("init") {
        let s = serde_json::to_string(&world_as_text(&mut world)).unwrap_or_default();
        std::fs::write(&data, s).unwrap_or_else(|e| die(format!("can't write {}: {e}", data.display())));
        println!("{}", ident.public_hex());
        return;
    }
    let listener = TcpListener::bind(&listen).unwrap_or_else(|e| die(format!("cannot listen on {listen}: {e}")));

    println!("dialtoned: world \"{}\" on {listen}, up to {max_players} players", world.name);
    println!("world key: {}", ident.public_hex());
    println!("invite:    YOUR-HOST:{}/{}", listen.rsplit(':').next().unwrap_or(""), ident.public_hex());
    match &world.owner {
        Some(o) => println!("owner:     {o}"),
        None => println!("owner:     unclaimed - the first key to log in becomes the owner"),
    }

    let state = Arc::new(Mutex::new(State { world, backup, kicked: HashMap::new(), made: BTreeMap::new(), clients: HashMap::new(), next_id: 1, path: data, ident: ident.clone(), xfers: HashMap::new(), next_xfer: 1, uploads: HashMap::new(), jukes: HashMap::new(), tables: HashMap::new(), club: HashMap::new(), memory: Default::default(), homes: Default::default(), doors: Default::default(), field: Default::default(), homes_max, rooms_each, lights: HashSet::new(), sky_shown: None, max_players, cabs: BTreeMap::new(), shared_max, dirty: false, past: HashMap::new(), changes: Default::default(), storage: Default::default(), codes: Default::default(), casts: Default::default(), fair: Default::default() }));
    {
        let mut st = state.held();
        st.load_made();
        st.load_cabinets();
        st.load_changes();
        st.load_storage();
        st.begin_clubs();
        if let Err(e) = st.load_land().and_then(|_| st.load_homes()).and_then(|_| st.load_field()) {
            die(e);
        }
        if std::mem::take(&mut st.world.fresh) {
            st.open_up();
            if std::mem::take(&mut st.world.demo) {
                st.make_demo();
            }
        }
        // songs that were still arriving when we last stopped
        for p in std::fs::read_dir(st.path.with_extension("music")).into_iter().flatten().flatten().map(|e| e.path()) {
            if p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("new-")) {
                let _ = std::fs::remove_file(p);
            }
        }
        for r in st.world.rooms.keys().cloned().collect::<Vec<_>>() {
            st.settle(&r);
        }
        st.save();
    }
    {
        let state = state.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(3));
            let mut st = state.held();
            if st.dirty {
                safely(|| st.save());
            }
        });
    }
    // closing the terminal, Ctrl+C and `kill` all save first
    for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: the handler only sets a flag
        unsafe { libc::signal(s, asked_to_stop as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    }
    // SAFETY: as above
    unsafe { libc::signal(libc::SIGUSR1, asked_for_backup as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    {
        let state = state.clone();
        std::thread::spawn(move || order::keep_backups(&state));
    }
    {
        let state = state.clone();
        std::thread::spawn(move || {
            for n in 0u32.. {
                std::thread::sleep(Duration::from_millis(40));
                let mut st = state.held();
                if STOP.load(Ordering::Relaxed) {
                    st.save();
                    router::close();
                    println!("dialtoned: saved, stopping");
                    std::process::exit(0);
                }
                safely(|| {
                st.feed();
                if n % 6 == 0 {
                    st.mind_jukeboxes();
                    st.mind_tables();
                    st.mind_club();
                    st.mind_buttons();
                    st.mind_casts();
                    st.mind_contest();
                    st.mind_lots();
                    st.mind_field(n % 240 == 0);
                }
                if n % 40 == 0 {
                    st.mind_folk();
                    st.mind_sky();
                    st.mind_lights();
                    st.mind_homes();
                    st.mind_events();
                    st.mind_update();
                    st.sweep_storage();
                    st.mind_day();
                }
                if n % 3000 == 2999 {
                    st.field_again();
                }
                });
            }
        });
    }
    // a day that ended while the world was off is over before anyone comes in
    state.held().mind_day();
    console::listen(state.clone(), ctl_file);
    if let Some(at) = web {
        let l = TcpListener::bind(&at).unwrap_or_else(|e| die(format!("the web page can't be at {at}: {e}")));
        let key = console::web_key(&web_file).unwrap_or_else(|e| die(format!("the password for the web page: {e}")));
        println!("web page:  http://{at}/  (its password is in {})", web_file.display());
        if l.local_addr().is_ok_and(|a| !a.ip().is_loopback()) {
            println!("warning:   anyone who can see the traffic to {at} can read that password; 127.0.0.1 is safer");
        }
        console::web(l, state.clone(), key);
    }
    let gate = Arc::new(Mutex::new(Gate::default()));
    let reach = pass::Reach(reach_file);
    let _ = std::fs::remove_file(&reach.0);
    if let Some(addr) = through {
        let (state, ident, gate) = (state.clone(), ident.clone(), gate.clone());
        std::thread::spawn(move || pass::stay_on_the_line(addr, state, ident, gate, reach));
    } else if ask_router {
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(DEFAULT_PORT);
        std::thread::spawn(move || router::keep_open(port, reach));
    }
    let exchange = Arc::new(pass::Exchange::new(whom));
    for s in listener.incoming().flatten() {
        let Ok(ip) = s.peer_addr().map(|a| a.ip()) else { continue };
        if !gate.held().admit(ip) {
            continue;
        }
        let (state, ident, gate, exchange) = (state.clone(), ident.clone(), gate.clone(), exchange.clone());
        std::thread::spawn(move || {
            safely(|| drop(serve(s, state, ident, exchange, ip)));
            gate.held().release(ip);
        });
    }
}

/// One thing that goes wrong must not stop a world: a thread that failed while
/// it had the state leaves it to the others as it is.
pub trait Turn<T> {
    fn held(&self) -> std::sync::MutexGuard<'_, T>;
}
impl<T> Turn<T> for Mutex<T> {
    fn held(&self) -> std::sync::MutexGuard<'_, T> {
        self.lock().unwrap_or_else(|e| e.into_inner())
    }
}
/// Do it, and go on if it fails; what went wrong is on the screen already.
/// True if it went well.
pub fn safely(f: impl FnOnce()) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_ok()
}

fn serve(stream: TcpStream, state: Arc<Mutex<State>>, ident: Arc<Identity>, exchange: Arc<pass::Exchange>, ip: IpAddr) -> std::io::Result<()> {
    stream.set_nodelay(true).ok();
    stream.set_read_timeout(Some(Duration::from_secs(15)))?;
    stream.set_write_timeout(Some(Duration::from_secs(20)))?;
    if phones::is_web(&stream) {
        return phones::serve(stream, &state, ip);
    }
    let mut out = stream.try_clone()?;
    let mut rd = BufReader::new(stream.try_clone()?);

    // --- handshake: both sides prove they hold their key, and agree on
    // session keys; everything after the two Hello lines is encrypted ---
    let (client_nonce, client_eph) = match read_msg(&mut rd)? {
        C2S::Hello { nonce, eph } => (nonce, eph),
        C2S::Through { key } => {
            // something that stands for where they are, different for each
            // world, so that a ban works and nobody's address is told
            let h = unhex(&sha256_hex(ident.sign(format!("caller|{key}|{}", whereabouts(ip)).as_bytes()).as_bytes())).unwrap_or_default();
            let mut b = [0u8; 16];
            b[..8].copy_from_slice(&h[..8]);
            b[0] = 0xfd;
            return exchange.through(&key, b.into(), rd, out);
        }
        C2S::Pick { ticket } => {
            exchange.pick(&ticket, stream);
            return Ok(());
        }
        _ => return Ok(()),
    };
    if client_nonce.len() > 128 || client_eph.len() != 64 {
        return Ok(());
    }
    let my_nonce = nonce();
    let world_key = ident.public_hex();
    let eph = EphKey::new();
    let world_eph = eph.public_hex();
    write_msg(&mut out, &S2C::Hello { world_key: world_key.clone(), nonce: my_nonce.clone(), eph: world_eph.clone(), sig: ident.sign(&world_msg(&client_nonce, &client_eph, &world_eph)) })?;
    let Some((mut sealer, mut opener)) = eph.session(&client_eph, &world_eph, false) else { return Ok(()) };
    let (key, nick, sig, look, sprite, visible_to, quiet, sync, bot, ver, chat, past, real) = match opener.recv(&mut rd)? {
        C2S::Post { key, sig } => {
            if !verify(&key, &post_msg(&my_nonce, &world_key, &client_eph, &world_eph), &sig) {
                return Ok(());
            }
            return exchange.post(key, sealer, opener, &mut rd, out);
        }
        C2S::Login { key, nick, sig, look, sprite, visible_to, quiet, sync, bot, ver, chat } => (key, nick, sig, look, sprite, visible_to, quiet, sync, bot, if chat { 1 } else { ver }, chat, ver >= 9, ver),
        C2S::Describe => {
            let about = {
                let st = state.held();
                let links = st.world.rooms.values().flat_map(|r| &r.portals).take(100).map(|p| Link { addr: p.addr.clone(), label: p.label.clone(), key: p.key.clone() }).collect();
                S2C::About { name: st.world.name.clone(), here: st.clients.len() as u32, links }
            };
            return sealer.send(&mut out, &about);
        }
        _ => return Ok(()),
    };
    if !verify(&key, &login_msg(&my_nonce, &world_key, &client_eph, &world_eph), &sig) {
        return sealer.send(&mut out, &S2C::Error { text: "key signature did not verify".into() });
    }
    // the same key can be written in upper or lower case; keep one form
    let key = key.to_lowercase();
    // looking in for mail and folders is only refused to the banned
    let refused = { let st = state.held(); if quiet && !st.world.bans.contains(&key) { None } else { st.refused(&key, ip) } };
    if let Some(text) = refused {
        return sealer.send(&mut out, &S2C::Error { text });
    }
    let name = format!("{}#{}{}", clean_nick(&nick), tag(&key), if bot { " (bot)" } else { "" });

    if quiet && sync {
        let world = state.held().world.name.clone();
        sealer.send(&mut out, &S2C::Lobby { name: world, here: 0, friends: vec![], mails: vec![] })?;
        stream.set_read_timeout(Some(Duration::from_secs(60)))?;
        return cabinets::attend(&state, &key, &name, &mut sealer, &mut opener, &mut rd, &mut out);
    }
    if quiet {
        let lobby = {
            let mut st = state.held();
            let friends = st.clients.values().filter(|c| c.visible_to.contains(&key)).map(|c| c.player.key.clone()).collect();
            S2C::Lobby { name: st.world.name.clone(), here: st.clients.len() as u32, friends, mails: st.take_mail(&key) }
        };
        sealer.send(&mut out, &lobby)?;
        for _ in 0..20 {
            let reply = match opener.recv(&mut rd)? {
                C2S::MailAck => {
                    state.held().ack_mail(&key);
                    continue;
                }
                C2S::News { since } => state.held().news_for(&key, &name, since),
                C2S::MailSend { to_key, data } => match state.held().put_mail(&key, &name, &to_key, data) {
                    Ok(()) => S2C::Info { text: "Mail left.".into() },
                    Err(e) => S2C::Error { text: e.into() },
                },
                _ => return Ok(()),
            };
            sealer.send(&mut out, &reply)?;
        }
        return Ok(());
    }

    // --- join ---
    let (raw_tx, rx) = channel::<String>();
    let waiting = Arc::new(AtomicUsize::new(0));
    let tx = Queue { tx: raw_tx, waiting: waiting.clone() };
    let id;
    {
        let mut st = state.held();
        if st.clients.len() >= st.max_players && !st.is_owner(&key) {
            drop(st);
            return sealer.send(&mut out, &S2C::Error { text: "This world is full right now.".into() });
        }
        id = st.next_id;
        st.next_id += 1;
        if st.world.owner.is_none() {
            st.world.owner = Some(key.clone());
            st.save();
            println!("world claimed by {key}");
        }
        // who only talks stands nowhere anyone can go, and is told
        // things as the first version was: in words
        let (x, y) = if chat { NOWHERE } else { st.world.rooms[MAIN].spawn_point() };
        let player = Player { id, name, key: key.clone(), x, y, look: st.fit_look(&key, look.clamped()), held: None, sprite: sprite.filter(|s| sprite_ok(s)), bot: bot as u8, badge: st.badge(&key), away: chat, phone: false, pose: 0, badges: st.world.badges.get(&key).map_or(0, |b| b.len() as u8), ride: false };
        let mut players = st.people_in(MAIN);
        players.push(player.clone());
        let r = &st.world.rooms[MAIN];
        let welcome = S2C::Welcome {
            ver: PROTO,
            you: id,
            owner: st.is_owner(&key),
            can_build: st.builds_for(&key, MAIN),
            items: r.items.clone(),
            name: st.world.name.clone(),
            w: r.w,
            h: r.h,
            tiles: hex(&r.map),
            players,
            portals: r.portals.clone(),
            room: MAIN.into(),
            doors: r.door_list(),
            furniture: r.furniture_for(ver),
            tileset: st.world.tileset.as_ref().and_then(|t| unhex(t)).map(|t| sha256_hex(&t)),
        };
        tx.send(serde_json::to_string(&welcome).unwrap());
        st.cast(MAIN, &S2C::Join { player: player.clone() });
        println!("+ {}", player.name);
        let visible_to = visible_to.into_iter().take(500).collect();
        st.clients.insert(id, Client { visible_to, listens: true, real, sock: Some(stream.try_clone()?), place: ip, ver, ..Client::unseen(tx, player) });
        if !chat {
            st.tell(id, &st.music_in(MAIN));
            st.sky_for(id);
            st.land_for(id);
            st.show_hung(MAIN, Some(id));
            st.show_lights(id);
            st.show_areas(id);
            st.show_screens(MAIN, Some(id));
        }
        if past {
            st.tell_said(id);
        }
        let new = st.came(id);
        st.day_came(id, new);
        st.tell_store_news(id);
        st.show_channels(id);
        if chat {
            for (_, t) in st.world.clubs.take_missed(&key) {
                st.info(id, &format!("While you were out: {t}"));
            }
        }
        if !chat {
            st.tell_news(id);
            st.folk_see(id);
            st.purse_for(id);
        }
        let mails = if chat { vec![] } else { st.take_mail(&key) };
        if !mails.is_empty() {
            st.tell(id, &S2C::Mail { mails });
        }
    }
    stream.set_read_timeout(Some(Duration::from_secs(600)))?;
    std::thread::spawn(move || {
        for line in rx {
            let sent = sealer.send_raw(&mut out, line.as_bytes());
            waiting.fetch_sub(line.len(), Ordering::Relaxed);
            if sent.is_err() {
                break;
            }
        }
        let _ = out.shutdown(std::net::Shutdown::Both);
    });

    // --- main loop ---
    let mut last_move = Instant::now() - Duration::from_secs(1);
    let mut actions = Bucket::new(40.0, 80.0);
    let mut talk = Bucket::new(1.0, 8.0);
    let mut looks = Bucket::new(2.0, 10.0);
    let mut edits = Bucket::new(100.0, 200.0);
    let mut voice = Bucket::new(26.0, 40.0);
    let mut bulk = Bucket::new(5.0, 15.0);
    let mut warned = Instant::now() - Duration::from_secs(60);
    loop {
        let msg = match opener.recv::<C2S>(&mut rd) {
            Ok(m) => m,
            Err(e) if is_news_to_us(&e) => {
                if !actions.take() {
                    break;
                }
                if warned.elapsed() > Duration::from_secs(5) {
                    warned = Instant::now();
                    state.held().info(id, "This world runs an older Dialtone, which can't do that.");
                }
                continue;
            }
            Err(_) => break,
        };
        // file chunks are bounded by the size that was agreed instead
        let ok = match &msg {
            C2S::FileChunk { .. } | C2S::DropChunk { .. } | C2S::Edit { .. } => true,
            C2S::Club { ask: proto::club::Ask::Guess { .. } } | C2S::HomeSet { .. } | C2S::Door { .. } | C2S::Pin { act: proto::pins::Act::Add { .. } | proto::pins::Act::Title { .. }, .. } | C2S::Shelf { act: proto::shelf::Act::Put { .. }, .. } | C2S::Page { act: proto::page::Act::Set { .. }, .. } => talk.take(),
            C2S::Paint { .. } | C2S::Fill { .. } | C2S::Paste { .. } | C2S::DeleteAll { .. } => bulk.take(),
            C2S::Page { act: proto::page::Act::Photo { .. }, .. } => talk.take(),
            C2S::Shop { ask: proto::shop::Ask::Goods { .. } | proto::shop::Ask::Price { .. } } | C2S::Read { .. } | C2S::Channels | C2S::Clubs | C2S::Far { .. } | C2S::Homes | C2S::Visit { .. } | C2S::Page { .. } => looks.take(),
            // 25 packets make a second; more than that is not speech
            C2S::Voice { .. } => {
                if !voice.take() {
                    continue;
                }
                true
            }
            C2S::Chat { .. } | C2S::Say { .. } | C2S::Whisper { .. } | C2S::MailSend { .. } | C2S::FileOffer { .. } | C2S::SetPortal { .. } | C2S::DropFile { .. } | C2S::Upload { .. } | C2S::AddTrack { .. } | C2S::Queue { .. } | C2S::Skip | C2S::Tape { .. } => talk.take(),
            _ => actions.take(),
        };
        // an edit can't just be skipped, or the two copies would differ; no
        // honest editor sends this many
        if matches!(msg, C2S::Edit { .. }) && !edits.take() {
            break;
        }
        let mut st = state.held();
        if !st.clients.contains_key(&id) {
            break;
        }
        if !ok {
            if warned.elapsed() > Duration::from_secs(5) {
                warned = Instant::now();
                st.info(id, "Slow down a little: some of that was ignored.");
            }
            continue;
        }
        if !safely(|| handle(&mut st, id, &key, msg, &mut last_move)) {
            st.day_wrong("Something in the world failed, and whoever it was for was put out. The server's own output says where.".into());
            st.tell(id, &S2C::Error { text: "Something went wrong in this world. Come in again.".into() });
            break;
        }
    }

    let mut st = state.held();
    st.stand_up(id);
    st.end_trade(id, "They have left.");
    st.leave_table(id);
    st.line_in(id);
    if let Some(c) = st.clients.remove(&id) {
        if let Some((_, s)) = &c.held_shelf {
            st.forget_looks(s);
        }
        println!("- {}", c.player.name);
        st.cast(&c.room, &S2C::Leave { id });
        st.emptied(&c.room);
    }
    st.stop_upload(id, "");
    // drop any file transfers this player was part of, and tell the other side
    let dead: Vec<(u32, u32)> = st.xfers.iter().filter(|(_, x)| x.from == id || x.to == id).map(|(k, x)| (*k, if x.from == id { x.to } else { x.from })).collect();
    for (xfer, other) in dead {
        st.xfers.remove(&xfer);
        st.tell(other, &S2C::FileEnd { xfer, why: "the other person left".into() });
    }
    Ok(())
}

fn handle(st: &mut State, id: u32, key: &str, msg: C2S, last_move: &mut Instant) {
    let (px, py) = { let p = &st.clients[&id].player; (p.x, p.y) };
    if st.hushed(id, key, &msg) {
        return;
    }
    if st.clients[&id].player.away && !matches!(msg, C2S::Chat { .. } | C2S::Whisper { .. } | C2S::MailSend { .. } | C2S::Say { .. } | C2S::Unsay { .. } | C2S::Mark { .. } | C2S::Read { .. } | C2S::Channels | C2S::Clubs | C2S::Ping) {
        return;
    }
    match msg {
        C2S::Voice { data } => st.voice(id, data),
        C2S::Listen { on } => st.clients.get_mut(&id).unwrap().listens = on,
        C2S::Move { x, y } => {
            let step = x.abs_diff(px).saturating_add(y.abs_diff(py)) == 1;
            // Steps come over a line that holds some back and lets them go
            // together: what counts is how many there were, not how close.
            // `last_move` is when the last one was due, which may be ahead of now.
            const SLACK: Duration = Duration::from_millis(400);
            let now = Instant::now();
            let due = *last_move + st.step_gap(id);
            let ok = step && due <= now + SLACK && st.may_step(id, x, y);
            if !ok {
                return;
            }
            *last_move = due.max(now.checked_sub(SLACK).unwrap_or(now));
            if let Some(d) = st.room(id).doors.iter().find(|d| d.x == x && d.y == y).cloned() {
                if !st.may_enter(key, &d.to) {
                    return st.shut_out(id, &d.to);
                }
                // out of a home, to its house or where people arrive
                if d.to == MAIN && st.home_of(&st.clients[&id].room).is_some() {
                    let (x, y) = st.doorstep(&st.clients[&id].room.clone());
                    return st.enter(id, MAIN, x, y);
                }
                st.have(&d.to);
                if let Some(r) = st.world.rooms.get(&d.to) {
                    let (lx, ly) = r.landing(d.tx, d.ty);
                    return st.enter(id, &d.to, lx, ly);
                }
            }
            if st.clients[&id].ver < 4 && !(0..st.room(id).w).contains(&x) | !(0..st.room(id).h).contains(&y) {
                return st.info(id, "The land goes on from here, but this version of Dialtone can't show it. A newer one can.");
            }
            let p = &mut st.clients.get_mut(&id).unwrap().player;
            p.x = x;
            p.y = y;
            p.pose = 0;
            st.cast_from(id, &S2C::Move { id, x, y });
            st.line_in(id);
            st.walked(id);
            st.folk_see(id);
            st.contest_step(id);
            let room = st.clients[&id].room.clone();
            st.react(&room);
        }
        C2S::Chat { text } => {
            let text = clean_text(&text, 200);
            if let Some(cmd) = text.strip_prefix('/') {
                command(st, id, st.is_owner(key), cmd);
            } else if !text.is_empty() {
                let from = st.clients[&id].player.name.clone();
                let badge = st.clients[&id].player.badge.clone();
                st.keep_said(id, &text);
                st.cast_from(id, &S2C::Chat { from, text: text.clone(), badge });
                st.folk_hear(id, &text);
            }
        }
        C2S::Whisper { to_key, data } => {
            if data.len() > PM_HEX_MAX {
                return;
            }
            let from_name = st.clients[&id].player.name.clone();
            let to: Vec<u32> = st.clients.values().filter(|c| c.player.key == to_key && c.phone.is_none()).map(|c| c.player.id).collect();
            for t in &to {
                st.tell(*t, &S2C::Whisper { from_key: key.into(), from_name: from_name.clone(), data: data.clone() });
            }
            if to.is_empty() {
                st.info(id, "They are not in this world now. /mail leaves them a letter.");
            }
        }
        C2S::MailSend { to_key, data } => {
            let from_name = st.clients[&id].player.name.clone();
            match st.put_mail(key, &from_name, &to_key, data) {
                Ok(()) => st.info(id, "Your letter is waiting for them in this world."),
                Err(e) => st.info(id, e),
            }
        }
        C2S::MailAck => st.ack_mail(key),
        C2S::GetTiles => {
            if let Some(t) = &st.world.tileset {
                st.tell(id, &S2C::Tiles { data: t.clone() });
            }
        }
        C2S::SetTile { x, y, tile } => st.set_tile(id, x, y, tile),
        C2S::Delete { x, y } => st.delete_at(id, x, y),
        C2S::DeleteAll { spots } => st.delete_all(id, spots),
        C2S::Paint { spots, tile } => st.paint(id, spots, tile),
        C2S::Fill { x, y, tile } => st.fill_in(id, x, y, tile),
        C2S::Paste { x, y, clip } => st.paste(id, x, y, clip),
        C2S::Undo { again } => st.undo(id, again),
        C2S::Ranks { on } => {
            st.clients.get_mut(&id).unwrap().ranks_open = on;
            if on {
                st.show_ranks(id);
            }
        }
        C2S::SetPortal { addr, label, key: far_key } => {
            if !st.may(key, "places") {
                return st.info(id, "Your rank here doesn't allow that.");
            }
            let addr = clean_text(&addr, 100);
            let far_key = far_key.filter(|k| unhex(k).is_some_and(|b| b.len() == 32));
            if addr.is_empty() || st.room(id).doors.iter().any(|d| d.x == px && d.y == py) {
                return st.info(id, "A portal can't go here.");
            }
            let r = st.room_mut(id);
            r.portals.retain(|q| !(q.x == px && q.y == py));
            r.portals.push(Portal { x: px, y: py, addr, label: clean_text(&label, 30), key: far_key });
            let portals = r.portals.clone();
            st.save();
            st.cast_from(id, &S2C::Portals { portals });
            st.info(id, "Portal placed. Step off and back on to travel.");
        }
        C2S::SetLook { look, sprite } => {
            let (look, sprite) = (st.fit_look(key, look.clamped()), sprite.filter(|s| sprite_ok(s)));
            let p = &mut st.clients.get_mut(&id).unwrap().player;
            p.look = look;
            p.sprite = sprite.clone();
            st.cast_from(id, &S2C::Look { id, look, sprite });
        }
        C2S::Take => match st.room(id).items.iter().find(|i| i.x == px && i.y == py).cloned() {
            Some(WorldItem { thing: Some(_), .. }) => st.info(id, "That stays here. Space opens it."),
            Some(WorldItem { note: Some(_), .. }) => st.info(id, "Notes stay where they are. Stand on one to read it."),
            Some(WorldItem { file: Some(f), name, .. }) => {
                if st.clients[&id].tx.waiting.load(Ordering::Relaxed) > 1 << 20 {
                    return st.info(id, "Wait for the last file to arrive first.");
                }
                let Ok(data) = std::fs::read(st.file_path(&f.id)) else {
                    return st.info(id, "That file is missing from this world's disk.");
                };
                st.tell(id, &S2C::GroundFile { name, size: data.len() as u64 });
                let n = data.len().div_ceil(FILE_CHUNK);
                for (i, c) in data.chunks(FILE_CHUNK).enumerate() {
                    st.tell(id, &S2C::GroundChunk { data: hex(c), last: i + 1 == n });
                }
            }
            Some(wi) => st.tell(id, &S2C::Grant { item: st.issue(wi.kind, &wi.name, key) }),
            None => st.info(id, "There is nothing here to take."),
        },
        C2S::Give { to, item } => {
            if st.folk_take(id, to, &item) {
                return;
            }
            let here = st.clients[&id].room.clone();
            let Some(them) = st.clients.get(&to).filter(|c| c.room == here && c.player.key != key).map(|c| c.player.clone()) else {
                return st.info(id, "They are not in this room.");
            };
            if item.world != st.ident.public_hex() {
                return st.info(id, &format!("Only {} can pass that on. Give it to them there.", clean_text(&item.world_name, 40)));
            }
            if !item_valid(&item) || item.owner != key || st.world.retired.contains(&item.id) {
                return st.info(id, "That item is not yours to give.");
            }
            st.world.retired.insert(item.id.clone());
            st.save();
            let fresh = st.issue(item.kind, &item.name, &them.key);
            st.tell(to, &S2C::Grant { item: fresh });
            st.tell(id, &S2C::Gave { id: item.id });
            // stop showing it in the giver's hand
            st.clients.get_mut(&id).unwrap().player.held = None;
            st.cast_from(id, &S2C::Held { id, held: None });
            let me = st.clients[&id].player.name.clone();
            st.info(to, &format!("{me} gave you {}.", item.name));
            st.info(id, &format!("You gave {} to {}.", item.name, them.name));
        }
        C2S::Hold { item } => {
            // an item from any world is fine, as long as that world's
            // signature checks out and it was issued to this player's key
            let held = match item {
                Some(i) if item_valid(&i) && i.owner == key && !(i.world == st.ident.public_hex() && st.world.retired.contains(&i.id)) => {
                    Some(Held { kind: i.kind, name: clean_text(&i.name, 40), from: clean_text(&i.world_name, 40) })
                }
                Some(_) => return st.info(id, "That item is not valid any more."),
                None => None,
            };
            st.clients.get_mut(&id).unwrap().player.held = held.clone();
            st.cast_from(id, &S2C::Held { id, held });
        }
        C2S::Open => {
            let Some((t, _)) = st.thing_at(id, px, py) else { return st.info(id, "There is nothing to open here.") };
            if st.clients[&id].desk.as_ref() != Some(&t) {
                st.stand_up(id);
            }
            st.clients.get_mut(&id).unwrap().desk = Some(t.clone());
            st.show_thing(id, &t);
            st.seats(&t);
        }
        C2S::CloseThing => st.stand_up(id),
        C2S::History | C2S::Version { .. } | C2S::Restore { .. } | C2S::Draw { .. } | C2S::Erase { .. } | C2S::Wipe | C2S::Edit { .. } | C2S::Cursor { .. } => {
            let Some(t) = st.clients[&id].desk.clone() else { return };
            on_desk(st, id, key, &t, msg);
        }
        C2S::Place { kind, x, y, flip } => st.put_furniture(id, kind, x, y, flip),
        C2S::Unplace { id: piece } => st.lift_furniture(id, piece),
        C2S::Table { piece } => {
            let room = st.clients[&id].room.clone();
            if !st.room(id).furniture.iter().any(|f| f.id == piece && f.kind == "checkers") {
                return;
            }
            if st.clients[&id].table != Some(piece) {
                st.leave_table(id);
            }
            st.clients.get_mut(&id).unwrap().table = Some(piece);
            let at = (room, piece);
            st.tables.entry(at.clone()).or_insert_with(|| Table { game: checkers::Game::default(), seats: [None, None], gave_up: None, moved: Instant::now(), told: false });
            st.show_table(&at, Some(id));
        }
        C2S::Cabinet { .. } | C2S::CabinetPut { .. } | C2S::CabinetDo { .. } | C2S::CabinetOld { .. } => st.cab_msg(id, key, msg),
        C2S::Club { ask } => st.club_ask(id, ask),
        C2S::Homes => st.home_list(id),
        C2S::HomeSet { plan, at } => st.home_set(id, plan, at),
        C2S::Visit { place } => st.go_to(id, &clean_text(&place, 80)),
        C2S::Far { step } => st.far(id, step),
        C2S::Pin { piece, act } => st.pin_act(id, piece, act),
        C2S::Field { act } => st.field_act(id, act),
        C2S::Shelf { piece, act } => st.shelf_act(id, piece, act),
        C2S::Files { piece } => st.open_files(id, piece),
        C2S::News { .. } | C2S::Cast { .. } => {}
        C2S::Screen { piece } => st.go_to_screen(id, piece),
        C2S::Channels => st.show_channels(id),
        C2S::Clubs => st.show_clubs(id),
        C2S::Read { channel } => st.read_channel(id, &channel),
        C2S::Say { channel, text } => {
            let (name, badge) = { let p = &st.clients[&id].player; (p.name.clone(), p.badge.clone()) };
            if let Err(e) = st.say_in(key, &name, badge, &channel, &text) {
                st.info(id, &e);
            }
        }
        C2S::Unsay { channel, n } => st.unsay(id, &channel, n),
        C2S::Mark { channel, n, what } => st.mark_line(id, &channel, n, what),
        C2S::Emote { what } => st.emote(id, what),
        C2S::Trade { ask } => st.trade_ask(id, ask),
        C2S::Ride { on } => st.ride(id, on),
        C2S::Shop { ask } => st.shop_ask(id, ask),
        C2S::Area { x, y, w, h } => st.make_area(id, x, y, w, h),
        C2S::Pull { piece } => st.pull(id, piece),
        C2S::Wires => st.show_wires(id),
        C2S::Link { from, to } => st.link(id, from, to),
        C2S::How { piece, how } => st.set_how(id, piece, how),
        C2S::Page { home, act } => st.page_act(id, &home, act),
        C2S::Door { home, ask } => st.door_act(id, &home, ask),
        C2S::LeaveTable => st.leave_table(id),
        C2S::Sit { .. } | C2S::StandUp | C2S::Computer | C2S::Play { .. } | C2S::Again => {
            let c = &st.clients[&id];
            let Some(piece) = c.table else { return };
            let at = (c.room.clone(), piece);
            at_table(st, id, &at, msg);
        }
        C2S::Coin => {
            if !st.room(id).furniture.iter().any(|f| f.kind == "arcade") {
                return st.info(id, "There is no arcade cabinet in this room.");
            }
            let seed = u64::from_str_radix(&nonce()[..12], 16).unwrap_or(1);
            st.clients.get_mut(&id).unwrap().coin = Some((seed, Instant::now()));
            st.tell(id, &S2C::Coin { seed });
        }
        C2S::Tape { tape } => {
            // each coin is good for one game
            let Some((seed, began)) = st.clients.get_mut(&id).unwrap().coin.take() else { return };
            let took = began.elapsed().as_millis() as u64;
            // it can't have been played faster than the game runs
            let honest = took + 1500 >= tape.ticks() as u64 * arcade::TICK_MS;
            let Some(score) = tape.replay(seed).filter(|_| honest) else {
                return st.info(id, "That game could not be checked, so its score doesn't count.");
            };
            // for one that got somewhere
            if score >= 100 {
                st.won(id, proto::shop::ARCADE);
            }
            let name = st.clients[&id].player.name.clone();
            let top = st.world.scores.first().map(|s| s.score);
            let mine = st.world.scores.iter().find(|s| s.key == key).map(|s| s.score);
            // one place each, for your best
            let better = score > 0 && mine.is_none_or(|m| score > m);
            if better {
                st.world.scores.retain(|s| s.key != key);
                st.world.scores.push(arcade::Score { key: key.into(), name: name.clone(), score, time: now() });
                st.world.scores.sort_by_key(|s| (std::cmp::Reverse(s.score), s.time));
                st.world.scores.truncate(arcade::SCORES_MAX);
                st.dirty = true;
                if top.is_none_or(|t| score > t) {
                    st.cast_from(id, &S2C::Info { text: format!("{name} has the best score in this world at Crosstalk: {score}!") });
                }
            }
            let new = better.then_some(score);
            st.tell(id, &S2C::Scores { best: st.world.scores.clone(), new });
        }
        C2S::Scores => st.tell(id, &S2C::Scores { best: st.world.scores.clone(), new: None }),
        C2S::Tracks => {
            let tracks = st.world.tracks.iter().map(|t| t.track.clone()).collect();
            st.tell(id, &S2C::Tracks { tracks });
        }
        C2S::Queue { track } => {
            let (room, name) = { let c = &st.clients[&id]; (c.room.clone(), c.player.name.clone()) };
            if !st.has_jukebox(&room) {
                return st.info(id, "There is no jukebox in this room.");
            }
            let Some(t) = st.track(&track) else { return st.info(id, "This world doesn't have that song any more.") };
            let j = st.jukes.entry(room.clone()).or_default();
            if j.queue.len() >= jukebox::QUEUE_MAX || j.queue.iter().filter(|q| q.1 == key).count() >= jukebox::QUEUE_PER_KEY {
                return st.info(id, "There is enough waiting already. Let some of it play first.");
            }
            j.queue.push_back((t, key.into(), name));
            if j.now.is_none() {
                st.next_song(&room);
            } else {
                let m = st.music_in(&room);
                st.cast(&room, &m);
            }
        }
        C2S::Skip => {
            let room = st.clients[&id].room.clone();
            let Some(by) = st.jukes.get(&room).and_then(|j| j.now.as_ref()).map(|n| n.2.clone()) else { return };
            if by != key && !st.builds_here(id) {
                return st.info(id, "Only whoever chose this song, or someone who builds here, can skip it.");
            }
            st.next_song(&room);
        }
        C2S::AddTrack { name, size, len_ms } => {
            let no = |st: &State, why: &str| st.tell(id, &S2C::DropEnd { why: why.into() });
            if !st.builds_here(id) {
                return no(st, "you can bring in songs only where you may build");
            }
            if st.uploads.contains_key(&id) {
                return no(st, "one at a time, please");
            }
            if size == 0 || size > FILE_MAX || !(1000..=jukebox::LEN_MAX).contains(&len_ms) {
                return no(st, "songs must be up to 16 MB and 20 minutes");
            }
            if st.world.tracks.len() >= jukebox::TRACKS_MAX || st.stored() + size > GROUND_MAX {
                return no(st, "this world has no more space for songs");
            }
            let fid = format!("new-{}", &nonce()[..24]);
            let path = st.song_path(&fid);
            let made = path.parent().map(std::fs::create_dir_all).transpose().and_then(|_| std::fs::File::create(&path));
            let Ok(file) = made else { return no(st, "this world could not store it") };
            let name = clean_text(&name, 60);
            st.uploads.insert(id, Upload { file, id: fid, room: String::new(), x: 0, y: 0, name, size, got: 0, song: Some(len_ms) });
            st.tell(id, &S2C::DropReady);
        }
        C2S::GetTrack { track } => {
            let Some(size) = st.world.tracks.iter().find(|t| t.track.id == track).map(|t| t.size) else { return };
            let Ok(file) = std::fs::File::open(st.song_path(&track)) else { return };
            let c = st.clients.get_mut(&id).unwrap();
            if c.feeds.len() < 4 && !c.feeds.iter().any(|f| f.track == track) {
                c.feeds.push_back(Feed { track, file, size, sent: 0 });
            }
        }
        C2S::RemoveTrack { track } => {
            let Some(by) = st.world.tracks.iter().find(|t| t.track.id == track).map(|t| t.by_key.clone()) else { return st.info(id, "The built-in tunes stay.") };
            if by != key && !st.is_owner(key) {
                return st.info(id, "Only whoever brought that song, or the owner, can remove it.");
            }
            st.world.tracks.retain(|t| t.track.id != track);
            let _ = std::fs::remove_file(st.song_path(&track));
            st.save();
            for room in st.jukes.keys().cloned().collect::<Vec<_>>() {
                let j = st.jukes.get_mut(&room).unwrap();
                j.queue.retain(|q| q.0.id != track);
                if j.now.as_ref().is_some_and(|n| n.0.id == track) {
                    st.next_song(&room);
                } else {
                    let m = st.music_in(&room);
                    st.cast(&room, &m);
                }
            }
            let tracks = st.world.tracks.iter().map(|t| t.track.clone()).collect();
            st.tell(id, &S2C::Tracks { tracks });
        }
        C2S::Catalogue => {
            let made = st.made.iter().map(|(k, m)| (k.clone(), m.made.def.clone(), m.by_name.clone())).collect();
            st.tell(id, &S2C::Catalogue { made });
        }
        C2S::GetMade { kinds } => {
            for k in kinds.iter().take(MADE_MAX) {
                if let Some(m) = st.made.get(k) {
                    st.tell(id, &S2C::Made { kind: k.clone(), made: m.made.clone() });
                }
            }
        }
        C2S::Upload { made } => {
            if !st.builds_here(id) {
                return st.info(id, "You can bring furniture in where you may build. The owner can make you a keeper of a room, or allow /home.");
            }
            if !made.ok() {
                return st.info(id, "That piece is not in a form this world can use.");
            }
            if st.copies(key, &made) {
                return st.info(id, "Somebody sells a piece here that looks just like it.");
            }
            let kind = made.id();
            if !st.made.contains_key(&kind) {
                if st.made.len() >= MADE_MAX || (!st.is_owner(key) && st.made.values().filter(|m| m.by == key).count() >= MADE_PER_KEY) {
                    return st.info(id, "There is no space for more made furniture. Remove some first.");
                }
                let m = MadeHere { made, by: key.into(), by_name: st.clients[&id].player.name.clone(), price: 0, sold: 0 };
                let p = st.made_path(&kind);
                let saved = p.parent().map(std::fs::create_dir_all).transpose().and_then(|_| std::fs::write(&p, serde_json::to_string(&m).unwrap_or_default()));
                if let Err(e) = saved {
                    eprintln!("could not save furniture: {e}");
                    return st.info(id, "This world could not store it.");
                }
                st.day_made(format!("{} by {}", m.made.def.name, m.by_name));
                st.made.insert(kind.clone(), m);
            }
            st.tell(id, &S2C::Uploaded { kind });
        }
        C2S::Discard { kind } => {
            let Some(by) = st.made.get(&kind).map(|m| m.by.clone()) else { return };
            let used = st.world.rooms.values().any(|r| r.furniture.iter().any(|f| f.kind == kind)) || st.world.places.values().flat_map(|h| h.rooms.values()).any(|k| k.made.contains(&kind));
            if !st.is_owner(key) && by != key {
                return st.info(id, "Only whoever made it, or the owner, can remove it from this world.");
            }
            if used && !st.is_owner(key) {
                return st.info(id, "It is still standing in a room. Take it away there first.");
            }
            if st.made.get(&kind).is_some_and(|m| m.sold > 0) && !st.is_owner(key) {
                return st.info(id, "People have paid for it, so it has to stay. You can make it free, and then nobody pays any more.");
            }
            for room in st.world.rooms.keys().cloned().collect::<Vec<_>>() {
                let gone: Vec<u32> = st.world.rooms[&room].furniture.iter().filter(|f| f.kind == kind).map(|f| f.id).collect();
                st.world.rooms.get_mut(&room).unwrap().furniture.retain(|f| f.kind != kind);
                st.settle(&room);
                for g in gone {
                    st.cast(&room, &S2C::Unplaced { id: g });
                }
            }
            let _ = std::fs::remove_file(st.made_path(&kind));
            st.made.remove(&kind);
            st.save();
            for c in st.clients.keys().copied().collect::<Vec<_>>() {
                st.tell(c, &S2C::Discarded { kind: kind.clone() });
            }
        }
        C2S::HoldFile { name } => {
            let held = Some(Held { kind: KIND_FILE, name: clean_text(&name, 40), from: "their own computer".into() });
            st.clients.get_mut(&id).unwrap().player.held = held.clone();
            st.cast_from(id, &S2C::Held { id, held });
        }
        C2S::DropFile { name, size } => {
            let no = |st: &State, why: &str| st.tell(id, &S2C::DropEnd { why: why.into() });
            if !st.may(key, "files") && !st.builds_here(id) {
                return no(st, "in this world you can drop files only where you may build");
            }
            if st.uploads.contains_key(&id) {
                return no(st, "one at a time, please");
            }
            if size == 0 || size > FILE_MAX || st.stored() + size > GROUND_MAX {
                return no(st, "it is empty, too big, or this world has no space left");
            }
            if st.room(id).items.iter().any(|i| i.x == px && i.y == py) {
                return no(st, "there is already something here; step to a clear spot");
            }
            let fid = nonce()[..32].to_string();
            let path = st.file_path(&fid);
            let made = path.parent().map(std::fs::create_dir_all).transpose().and_then(|_| std::fs::File::create(&path));
            let Ok(file) = made else { return no(st, "this world could not store it") };
            let room = st.clients[&id].room.clone();
            st.uploads.insert(id, Upload { file, id: fid, room, x: px, y: py, name: clean_text(&name, 100), size, got: 0, song: None });
            st.tell(id, &S2C::DropReady);
        }
        C2S::DropChunk { data, last } => {
            use std::io::Write;
            let Some(u) = st.uploads.get_mut(&id) else { return };
            let bytes = unhex(&data).unwrap_or_default();
            u.got += bytes.len() as u64;
            if bytes.is_empty() || u.got > u.size || u.file.write_all(&bytes).is_err() || (last && u.got != u.size) {
                return st.stop_upload(id, "it did not arrive whole");
            }
            if last {
                let u = st.uploads.remove(&id).unwrap();
                if let Some(len_ms) = u.song {
                    return song_arrived(st, id, key, u, len_ms);
                }
                let spot_free = st.world.rooms.get(&u.room).is_some_and(|r| !r.items.iter().any(|i| i.x == u.x && i.y == u.y));
                if !spot_free {
                    let _ = std::fs::remove_file(st.file_path(&u.id));
                    return st.tell(id, &S2C::DropEnd { why: "the spot was taken meanwhile".into() });
                }
                st.info(id, &format!("{} is on the ground here. Anyone can take a copy.", u.name));
                st.place(&u.room, WorldItem { x: u.x, y: u.y, kind: KIND_FILE, name: u.name, file: Some(GroundFile { id: u.id, size: u.size }), note: None, thing: None, by: key.into() });
            }
        }
        C2S::FileOffer { to, name, size, eph, sig } => {
            let busy = st.xfers.values().filter(|x| x.from == id).count() >= 4;
            let same_room = st.clients.get(&to).is_some_and(|c| c.room == st.clients[&id].room);
            if size == 0 || size > FILE_MAX || to == id || !same_room || busy || name.len() > 400 || eph.len() != 64 || sig.len() != 128 {
                return st.tell(id, &S2C::FileEnd { xfer: 0, why: "that can't be sent to them now".into() });
            }
            let xfer = st.next_xfer;
            st.next_xfer += 1;
            // allow for the 16-byte tag on every chunk
            let budget = size + 16 * (size / FILE_CHUNK as u64 + 2);
            st.xfers.insert(xfer, Xfer { from: id, to, budget, accepted: false });
            // the sender must learn the number before any answer can come;
            // the name must reach the receiver exactly as signed
            st.tell(id, &S2C::FileSent { xfer });
            st.tell(to, &S2C::FileOffer { xfer, from: id, name, size, eph, sig });
        }
        C2S::FileAnswer { xfer, accept, eph, sig } => {
            let Some(x) = st.xfers.get_mut(&xfer).filter(|x| x.to == id) else { return };
            if accept && x.accepted {
                return;
            }
            let (from, was) = (x.from, x.accepted);
            x.accepted = accept;
            if !accept {
                st.xfers.remove(&xfer);
            }
            if was {
                st.tell(from, &S2C::FileEnd { xfer, why: "they cancelled it".into() });
            } else {
                st.tell(from, &S2C::FileAnswer { xfer, accept, eph, sig });
            }
        }
        C2S::FileChunk { xfer, data, last } => {
            let Some(x) = st.xfers.get_mut(&xfer).filter(|x| x.from == id && x.accepted) else { return };
            let n = data.len() as u64 / 2;
            let to = x.to;
            if n > x.budget || data.len() > 2 * (FILE_CHUNK + 16) {
                st.xfers.remove(&xfer);
                let end = S2C::FileEnd { xfer, why: "it was larger than offered".into() };
                st.tell(to, &end);
                return st.tell(id, &end);
            }
            // every chunk costs something, so empty ones can't flood
            x.budget -= n.max(16).min(x.budget);
            if last {
                st.xfers.remove(&xfer);
            }
            st.tell(to, &S2C::FileChunk { xfer, data, last });
        }
        C2S::Ping | C2S::Cab { .. } | C2S::Store { .. } | C2S::Hello { .. } | C2S::Login { .. } | C2S::Describe | C2S::Through { .. } | C2S::Pick { .. } | C2S::Post { .. } => {}
    }
}

/// Something done by someone at a checkers table.
fn at_table(st: &mut State, id: u32, at: &(String, u32), msg: C2S) {
    let (px, py, name) = { let p = &st.clients[&id].player; (p.x, p.y, p.name.clone()) };
    let near = st.room(id).furniture.iter().find(|f| f.id == at.1).is_some_and(|f| (f.x - px).abs() <= 2 && (f.y - py).abs() <= 2);
    let Some(t) = st.tables.get_mut(at) else { return };
    let mine = t.side(id);
    match msg {
        C2S::Sit { side } if side < 2 => {
            if !near {
                return st.info(id, "Come closer to the table to sit down.");
            }
            // the computer makes way; people don't
            if matches!(t.seats[side as usize], Some(Seat::Person(..))) {
                return;
            }
            if let Some(m) = mine {
                t.seats[m as usize] = None;
            }
            t.seats[side as usize] = Some(Seat::Person(id, name));
        }
        C2S::StandUp => return st.stand_from(id, at),
        C2S::Computer => {
            let Some(m) = mine else { return };
            let other = &mut t.seats[1 - m as usize];
            match other {
                None => *other = Some(Seat::Computer),
                Some(Seat::Computer) => *other = None,
                Some(Seat::Person(..)) => return,
            }
            t.moved = Instant::now();
        }
        C2S::Play { from, to } => {
            // both sides must be there, and it must be our turn
            if mine != Some(t.game.turn) || t.seats.iter().any(|s| s.is_none()) || t.gave_up.is_some() || !t.game.play(from, to) {
                return st.show_table(at, Some(id));
            }
            t.moved = Instant::now();
        }
        C2S::Again => {
            let Some(m) = mine else { return };
            let started = t.game != checkers::Game::default();
            if started && t.end().is_none() && t.seats[1 - m as usize].is_some() {
                t.gave_up = Some(m);
            } else {
                t.game = checkers::Game::default();
                t.gave_up = None;
                t.told = false;
                t.moved = Instant::now();
            }
        }
        _ => return,
    }
    st.show_table(at, None);
    st.table_news(at);
}

/// A song has come in whole: check it, name it by its contents, keep it.
fn song_arrived(st: &mut State, id: u32, key: &str, u: Upload, len_ms: u32) {
    let from = st.song_path(&u.id);
    drop(u.file);
    let data = std::fs::read(&from).unwrap_or_default();
    if !jukebox::sounds_like_music(&data) {
        let _ = std::fs::remove_file(&from);
        return st.tell(id, &S2C::DropEnd { why: "it is not an MP3, Ogg, FLAC or WAV file".into() });
    }
    let hash = sha256_hex(&data);
    if st.world.tracks.iter().any(|t| t.track.id == hash) {
        let _ = std::fs::remove_file(&from);
        st.info(id, "This world already has that song.");
    } else {
        if let Err(e) = std::fs::rename(&from, st.song_path(&hash)) {
            eprintln!("could not keep a song: {e}");
            let _ = std::fs::remove_file(&from);
            return st.tell(id, &S2C::DropEnd { why: "this world could not store it".into() });
        }
        let by = st.clients[&id].player.name.clone();
        st.info(id, &format!("{} is in the jukebox now.", u.name));
        st.world.tracks.push(Song { track: Track { id: hash, name: u.name, len_ms, by }, size: data.len() as u64, by_key: key.into() });
        st.save();
    }
    let tracks = st.world.tracks.iter().map(|t| t.track.clone()).collect();
    st.tell(id, &S2C::Tracks { tracks });
}

/// Bring an earlier version back. What was there goes into the history
/// first, so a restore can itself be taken back.
fn restore(st: &mut State, id: u32, t: &str, who: &str, version: u64) {
    let Some(v) = st.world.things.get(t).and_then(|th| th.versions.iter().find(|v| v.n == version)).cloned() else {
        return st.info(id, "That version is no longer kept.");
    };
    st.remember(t, who, Change::Restore);
    let Some(th) = st.world.things.get_mut(t) else { return };
    if th.kind == KIND_DOC {
        // an ordinary edit, so people typing right now stay in step
        let to: Vec<char> = v.text.chars().collect();
        let s = difference(&th.doc.text, &to);
        if let Some(splice) = th.doc.edit(th.doc.rev, s) {
            st.cast_thing(t, &S2C::Edited { id: t.into(), splice, mine: false }, None);
        }
    } else {
        th.strokes = v.strokes;
        let seated: Vec<u32> = st.clients.values().filter(|c| c.desk.as_deref() == Some(t)).map(|c| c.player.id).collect();
        for s in seated {
            st.show_thing(s, t);
        }
    }
    st.save();
    let name = st.world.things[t].name.clone();
    st.info(id, &format!("Brought back an earlier version of {name}. The one it replaced is in the history too."));
}

/// A change to the board or document someone has open.
fn on_desk(st: &mut State, id: u32, key: &str, t: &str, msg: C2S) {
    if let C2S::Cursor { pos } = msg {
        return st.cast_thing(t, &S2C::Cursor { id: t.into(), who: id, pos }, Some(id));
    }
    let allowed = st.can_edit(t, key);
    let who = st.clients[&id].player.name.split('#').next().unwrap_or("").to_string();
    // history can hold things people meant to remove, so it is for editors
    match &msg {
        C2S::History | C2S::Version { .. } | C2S::Restore { .. } if !allowed => return st.info(id, "Only people who can edit this can see its history."),
        C2S::History => {
            let Some(th) = st.world.things.get(t) else { return };
            let versions = th.versions.iter().rev().map(|v| VersionInfo { version: v.n, time: v.time, by: v.by.clone(), size: if th.kind == KIND_DOC { v.text.chars().count() } else { v.strokes.len() } }).collect();
            return st.tell(id, &S2C::History { id: t.into(), versions });
        }
        C2S::Version { version } => {
            if let Some(v) = st.world.things.get(t).and_then(|th| th.versions.iter().find(|v| v.n == *version)) {
                st.tell(id, &S2C::Version { id: t.into(), version: v.n, text: v.text.clone(), strokes: v.strokes.clone() });
            }
            return;
        }
        C2S::Restore { version } => return restore(st, id, t, &who, *version),
        C2S::Edit { splice, .. } if allowed => st.remember(t, &who, if splice.del >= 30 { Change::Big } else { Change::Small }),
        C2S::Wipe if allowed => st.remember(t, &who, Change::Big),
        C2S::Draw { .. } | C2S::Erase { .. } if allowed => st.remember(t, &who, Change::Small),
        _ => {}
    }
    let Some(thing) = st.world.things.get_mut(t) else { return };
    let tid = t.to_string();
    let out = match msg {
        // refused edits have already been shown to whoever made them, so
        // send the true version back
        _ if !allowed => None,
        C2S::Draw { mut stroke } if thing.kind == KIND_BOARD => {
            if !stroke.ok() || thing.strokes.len() >= STROKES_MAX {
                st.show_thing(id, t);
                return st.info(id, "That could not be drawn: the board is full, or the line is too long.");
            }
            thing.next += 1;
            stroke.id = thing.next;
            stroke.by = key.into();
            stroke.text = stroke.text.map(|s| clean_text(&s, 200));
            thing.strokes.push(stroke.clone());
            Some(S2C::Drawn { id: tid, stroke })
        }
        C2S::Erase { stroke } if thing.kind == KIND_BOARD => {
            thing.strokes.retain(|s| s.id != stroke);
            Some(S2C::Erased { id: tid, stroke })
        }
        C2S::Wipe if thing.kind == KIND_BOARD => {
            thing.strokes.clear();
            Some(S2C::Wiped { id: tid })
        }
        C2S::Edit { rev, splice } if thing.kind == KIND_DOC => {
            let fits = splice.ins.chars().count() <= INSERT_MAX;
            if let Some(splice) = Some(splice).filter(|_| fits).and_then(|s| thing.doc.edit(rev, s)) {
                st.dirty = true;
                st.cast_thing(t, &S2C::Edited { id: tid.clone(), splice: splice.clone(), mine: false }, Some(id));
                return st.tell(id, &S2C::Edited { id: tid, splice, mine: true });
            }
            None
        }
        _ => return,
    };
    match out {
        Some(m) => {
            st.dirty = true;
            st.cast_thing(t, &m, None);
        }
        None => st.show_thing(id, t),
    }
}

fn command(st: &mut State, id: u32, is_owner: bool, cmd: &str) {
    let key = st.clients[&id].player.key.clone();
    let key = key.as_str();
    let mut parts = cmd.splitn(2, ' ');
    let verb = parts.next().unwrap_or("");
    let rest = parts.next().unwrap_or("").trim();
    let (px, py) = { let p = &st.clients[&id].player; (p.x, p.y) };
    const OWNER_ONLY: [&str; 6] = ["endless", "homelist", "unhome", "drops", "homes", "name"];
    if st.rank_command(id, key, verb, rest) {
        return;
    }
    // from the chat alone, what needs no place to stand
    const TALK: [&str; 12] = ["club", "storage", "phone", "phones", "channel", "help", "report", "announce", "guest", "roommate", "letin", "bans"];
    if st.clients[&id].player.away && !TALK.contains(&verb) && !console::WORKS.contains(&verb) {
        return st.info(id, "For that, go into the world with the World Browser.");
    }
    if st.order_command(id, key, verb, rest) {
        return;
    }
    match verb {
        "rollback" => return st.rollback(id, key, rest),
        "coins" => return st.coins_command(id, key, rest),
        "price" if is_owner => return st.price_command(id, rest),
        "price" => return st.info(id, "Only the world's owner can do that."),
        "contest" => return st.contest_command(id, key, is_owner, rest),
        "top" => return st.top_command(id),
        "badges" | "museum" | "auctions" | "gift" => return st.market_command(id, &cmd.to_lowercase(), rest),
        "buy" => return match proto::wear::all().into_iter().find(|w| w.1 == rest.to_lowercase()) {
            Some(w) => st.shop_ask(id, proto::shop::Ask::Buy { kind: w.0 }),
            None => st.info(id, "Usage: /buy bike, /buy boat, /buy crown and so on. Furniture is bought with U, or at a shop counter."),
        },
        "trade" => return match st.find(rest) {
            Ok(to) => st.trade_ask(id, proto::trade::Ask::With { to }),
            Err(e) => st.info(id, &e),
        },
        "daily" if is_owner => return st.daily_command(id, rest),
        "daily" => return st.info(id, "Only the world's owner can do that."),
        "whodid" => return st.who_did(id, key),
        "storage" => return st.storage_command(id, key, rest),
        "channel" | "channels" => return st.channel_command(id, rest),
        "club" | "clubs" => return st.club_command(id, key, rest),
        "phone" => return st.phone_command(id, key, rest),
        "phones" if is_owner => return st.phones_command(id, rest),
        "phones" => return st.info(id, "Only the world's owner can do that. /phone links your own phone to you."),
        "area" => return st.area_command(id, rest),
        _ => {}
    }
    let staff = st.rank(key) > 0;
    if OWNER_ONLY.contains(&verb) && !is_owner {
        return st.info(id, "Only the world's owner can do that.");
    }
    let need = match verb {
        "square" | "nobuild" | "roof" | "grow" | "land" | "unportal" | "door" | "rooms" => "places",
        "time" | "weather" => "sky",
        "warp" => "warp",
        "announce" => "announce",
        "item" => "items",
        _ => "",
    };
    if !need.is_empty() && !st.may(key, need) {
        return st.info(id, "Your rank here doesn't allow that.");
    }
    let (places, at_home) = (st.may(key, "places"), st.home_of(&st.clients[&id].room).is_some());
    if !is_owner && at_home && matches!(verb, "roof" | "item" | "door" | "grow" | "unportal") && !st.builds_here(id) {
        return st.info(id, st.why_not(id));
    }
    // in a home it is up to whoever it belongs to
    let owns = is_owner || st.home_of(&st.clients[&id].room).map_or(places, |(_, h)| h.owner == key || h.club.as_ref().is_some_and(|c| st.world.clubs.rank(c, key) >= proto::clubs::OFFICER));
    // and a guest over the rooms they made there
    let made = verb == "undoor" && { let c = &st.clients[&id]; st.world.rooms[&c.room].doors.iter().filter(|d| (d.x - c.player.x).abs() + (d.y - c.player.y).abs() <= 1).any(|d| st.home_of(&d.to).is_some_and(|(_, h)| h.rooms[&d.to].by.as_ref().is_some_and(|b| b.0 == key))) };
    if matches!(verb, "keeper" | "undoor") && !owns && !made {
        return st.info(id, "Your rank here doesn't allow that. In a home, it is up to whoever it belongs to.");
    }
    match verb {
        "home" | "guest" | "roommate" | "room" | "stairs" | "homelist" | "unhome" => st.home_command(id, key, verb, rest),
        "homes" if rest.is_empty() && st.clients[&id].ver >= 4 && !is_owner => st.home_list(id),
        "endless" | "square" | "nobuild" | "warp" => st.land_command(id, verb, rest),
        "knock" | "letin" => st.door_command(id, verb, rest),
        "start" => st.go_to(id, ""),
        "go" => st.go_to(id, rest),
        "who" => {
            let names: Vec<String> = st.clients.values().filter(|c| c.sock.is_some()).map(|c| match st.home_of(&c.room) {
                _ if c.player.away => format!("{} (chat)", c.player.name),
                _ if c.room == MAIN => c.player.name.clone(),
                // which home, only when everyone may know
                Some((_, h)) if h.who != proto::homes::Who::Public && !staff => format!("{} (in a home)", c.player.name),
                _ => format!("{} ({})", c.player.name, c.room),
            }).collect();
            st.info(id, &format!("Here now: {}", if names.is_empty() { "nobody".into() } else { names.join(", ") }));
        }
        "help" => {
            st.info(id, "Homes: /home (make one, or change yours)  /room NAME (a door in the wall beside you, to a new room)  /stairs up, /stairs down (to a new level)  /guest NAME (who may come in)  /roommate NAME (who may make rooms in it)  /go NAME (straight there)  /knock HOME (rings its bell)  /letin NAME  /start  - H lists all homes");
            st.info(id, "Anyone: /who  /msg NAME TEXT  /mail NAME TEXT  /friend NAME  /send NAME FILE  /accept  /decline  /pickup  /ignore NAME  /coins (how many you have)  /pay NAME COINS  /trade NAME  /gift NAME COINS  /auctions  /museum  /badges  /top (the best here)  /contest  /wave, /dance, /sit and so on  /photo  /channel (what there is to talk in)  /club (groups with a channel, a home and files of their own)  /phone (chat here from your phone)  /report NAME WHAT  /page HOME (read a home's page)  /wear (put on the theme or cursor you just took)");
            st.info(id, "Where you may build: B, then Z to undo and X to delete  /note TEXT  /board NAME  /doc NAME  /share (let everyone edit the one you stand on)  /cabinet NAME  /calendar NAME  /bot NAME (someone to talk to; /bot help)");
            if places {
                st.info(id, "Admins: /builder NAME (lets them make a home)  /keeper NAME (lets them build in the room you are in)  /nobuild TILES  /square  /warp X Y");
                st.info(id, "Admins: /door ROOM  /undoor  /rooms  /portal ADDR LABEL  /unportal  /item KIND NAME");
                st.info(id, "Admins: /land NAME WIDTH HEIGHT (a new place outdoors)  /grow WIDTH HEIGHT  /time  /weather  /season  /roof (open sky or not, for this room)  /announce TEXT");
            }
            if is_owner {
                st.info(id, "Owner: /home new (another home of yours)  /homes (may everyone make homes, or only builders?)  /homelist  /unhome NAME  /endless  /name NAME  /drops  /coins give NAME COINS (hand some out; also take, list)  /price (what things cost)  /contest fish 10 100 (a contest with a prize)  /daily (what happened today; a letter each morning says so too)");
                st.info(id, "Owner: /admin NAME (lets them change the world outside, and keep order)  /helper NAME (lets them only keep order)  /ranks (all ranks)  /rank (make and change them, and their prefixes)  /voices (on or off)  /storage (who may keep files here, and how much)  /channel (make and change chat channels)  /area (where a rank may build)  /phones (the chat as a web page)  /recent (show newcomers what was said lately, or not)  /update  /backup  /backups");
            }
            if staff {
                st.info(id, "Keeping order: /mute NAME MINUTES WHY  /unmute NAME  /mutes  /kick NAME WHY  /ban NAME WHY  /unban NAME  /bans  /newcomers  /log  /rollback NAME 2h (takes back what they changed)  /whodid (who changed what is under or beside you)");
            }
        }
        "time" | "weather" | "roof" | "season" => st.sky_command(id, verb, rest),
        "grow" => st.grow(id, rest),
        "land" => st.new_land(id, rest),
        "bot" => st.bot_command(id, key, rest),
        "announce" => {
            let l = st.console(&format!("say {rest}"));
            st.info(id, &l.join(" "));
        }
        "cabinet" | "calendar" => st.name_cabinet(id, key, rest),
        "door" => {
            let name = clean_text(rest, 24);
            if name.is_empty() || name == "outside" || name.contains('/') || st.world.places.contains_key(&proto::homes::slug(&name)) {
                return st.info(id, "Usage: /door ROOM NAME - stand beside the wall where the doorway should go.");
            }
            if st.world.rooms.contains_key(&name) {
                return st.info(id, "There is already a room with that name.");
            }
            if st.world.rooms.values().filter(|r| !r.at_home).count() >= MAX_ROOMS {
                return st.info(id, "This world has as many rooms as it can hold.");
            }
            if st.home_of(&st.clients[&id].room).is_some() {
                return st.info(id, "In a home, /room NAME adds a room.");
            }
            let here = st.clients[&id].room.clone();
            let Some((at, side)) = st.wall_by(&here, px, py) else {
                return st.info(id, "A door goes in a wall: stand right beside one, not in a corner or next to another door. /land makes a way to somewhere outdoors.");
            };
            let (r, back) = behind(side);
            join(&mut st.world, &here, at, &name, r, back, true, 0);
            st.save();
            st.new_door(&here, at);
            st.info(id, &format!("Built {name}. The door is in the wall beside you; B builds inside it too."));
        }
        "homes" => {
            st.world.homes = !st.world.homes;
            st.save();
            st.info(id, if st.world.homes { "Everyone can make a home with /home now." } else { "Only builders can make homes now. The ones there are stay." });
        }
        "keeper" if st.is_outside(&st.clients[&id].room) => st.info(id, "Outside, only the owner and admins can build. /admin NAME makes someone an admin, and /builder NAME lets them make a home."),
        "keeper" => match st.find(rest) {
            Ok(who) => {
                let (k, n) = { let p = &st.clients[&who].player; (p.key.clone(), p.name.clone()) };
                let here = st.clients[&id].room.clone();
                let r = st.room_mut(id);
                let now = !r.keepers.contains(&k);
                if now {
                    r.keepers.push(k);
                } else {
                    r.keepers.retain(|x| *x != k);
                }
                st.save();
                if st.clients[&who].room == here {
                    st.tell(who, &st.role(who));
                }
                st.info(id, &format!("{n} {} build in this room.", if now { "can now" } else { "can no longer" }));
            }
            Err(e) => st.info(id, &e),
        },
        "undoor" => {
            // you can't stand on a door (it moves you), so use the nearest one
            let here = st.clients[&id].room.clone();
            let Some(d) = st.room(id).doors.iter().filter(|d| (d.x - px).abs() + (d.y - py).abs() <= 1).next().cloned() else {
                return st.info(id, "Stand next to the door you want to remove.");
            };
            if d.to == MAIN || st.clients.values().any(|c| c.room == d.to) {
                return st.info(id, "Remove a room from outside it, when nobody is in it.");
            }
            if st.home_of(&d.to).is_some_and(|(n, _)| n == d.to) {
                return st.info(id, "That is somebody's home. /unhome NAME removes it.");
            }
            st.have(&d.to);
            if st.world.rooms.get(&d.to).is_some_and(|r| r.doors.len() > 1) {
                return st.info(id, "That room has other doors in it. Remove those rooms first.");
            }
            if d.to == here || st.world.rooms.get(&here).is_some_and(|r| here != MAIN && r.doors.first().is_some_and(|f| f.x == d.x && f.y == d.y)) {
                return st.info(id, "That is the way out.");
            }
            if st.world.rooms.get(&d.to).is_some_and(|r| r.items.iter().any(|i| i.thing.is_some())) {
                return st.info(id, "There are boards or documents in there. Clear them away first (/pickup yes).");
            }
            let spots: Vec<(i32, i32)> = st.world.rooms.get(&d.to).map(|r| r.items.iter().map(|i| (i.x, i.y)).collect()).unwrap_or_default();
            for (x, y) in spots {
                st.clear_spot(&d.to, x, y);
            }
            if st.home_of(&d.to).is_some() {
                st.drop_room(&d.to);
            }
            st.pull_down(&d.to);
            st.world.rooms.remove(&d.to);
            st.show_houses();
            st.world.folk.retain(|b| b.room != d.to);
            st.room_mut(id).doors.retain(|q| q.to != d.to);
            if d.wall {
                st.room_mut(id).set_tile(d.x, d.y, T_WALL);
                st.cast(&here, &S2C::Tile { x: d.x, y: d.y, tile: T_WALL });
            }
            st.save();
            st.cast(&here, &S2C::Doors { doors: st.world.rooms[&here].door_list() });
            st.info(id, &format!("Removed {}.", d.to));
        }
        "rooms" => {
            let l: Vec<String> = st.world.rooms.keys().cloned().collect();
            st.info(id, &format!("Rooms: {}", l.join(", ")));
        }
        "unportal" => {
            let r = st.room_mut(id);
            r.portals.retain(|q| !(q.x == px && q.y == py));
            let portals = r.portals.clone();
            st.save();
            st.cast_from(id, &S2C::Portals { portals });
        }
        "name" => {
            if !rest.is_empty() {
                st.world.name = clean_text(rest, 40);
                st.save();
                st.info(id, "World renamed. Visitors see it when they next arrive.");
            }
        }
        "item" => {
            let mut p = rest.splitn(2, ' ');
            let want = p.next().unwrap_or("");
            let kind = ITEM_NAMES.iter().position(|k| *k == want);
            let name = clean_text(p.next().unwrap_or("").trim(), 30);
            let (Some(kind), false) = (kind, name.is_empty()) else {
                return st.info(id, &format!("Usage: /item KIND NAME - kinds: {}", ITEM_NAMES.join(" ")));
            };
            let (room, by) = { let c = &st.clients[&id]; (c.room.clone(), c.player.key.clone()) };
            if st.thing_at(id, px, py).is_some() {
                return st.info(id, "There is a board or document here; pick another spot.");
            }
            let item = WorldItem { x: px, y: py, kind: kind as u8, name, file: None, note: None, thing: None, by };
            st.place(&room, item.clone());
            st.laid(id, item);
        }
        "note" => {
            let (room, by) = { let c = &st.clients[&id]; (c.room.clone(), c.player.key.clone()) };
            if !st.builds_here(id) {
                return st.info(id, st.why_not(id));
            }
            if rest.is_empty() {
                return st.info(id, "Usage: /note TEXT - stand where the note should go.");
            }
            if st.room(id).items.iter().any(|i| i.x == px && i.y == py && (i.thing.is_some() || (i.by != by && !is_owner))) {
                return st.info(id, "There is already something here; pick another spot.");
            }
            let name = format!("Note from {}", st.clients[&id].player.name);
            let note = WorldItem { x: px, y: py, kind: KIND_NOTE, name, file: None, note: Some(rest.into()), thing: None, by };
            st.place(&room, note.clone());
            st.laid(id, note);
        }
        "board" | "doc" => {
            let (room, by) = { let c = &st.clients[&id]; (c.room.clone(), c.player.key.clone()) };
            let name = clean_text(rest, 40);
            if !st.builds_here(id) {
                return st.info(id, st.why_not(id));
            }
            if name.is_empty() {
                return st.info(id, &format!("Usage: /{verb} NAME - stand where it should go."));
            }
            if st.room(id).items.iter().any(|i| i.x == px && i.y == py) {
                return st.info(id, "There is already something here; pick another spot.");
            }
            if st.world.things.len() >= THINGS_MAX {
                return st.info(id, "This world has as many boards and documents as it can hold.");
            }
            let kind = if verb == "board" { KIND_BOARD } else { KIND_DOC };
            let tid = nonce()[..16].to_string();
            st.world.things.insert(tid.clone(), Thing { name: name.clone(), kind, open: false, strokes: vec![], next: 0, text: String::new(), doc: DocHost::default(), changed: 0, editors: vec![], versions: vec![], kept_at: Some(Instant::now()) });
            st.place(&room, WorldItem { x: px, y: py, kind, name, file: None, note: None, thing: Some(tid), by });
            st.info(id, "Space opens it. Those who build here can edit it; /share here lets everyone.");
        }
        "share" => {
            let me = st.clients[&id].player.key.clone();
            match st.thing_at(id, px, py) {
                Some((t, by)) if is_owner || by == me => {
                    let Some(thing) = st.world.things.get_mut(&t) else { return };
                    thing.open = !thing.open;
                    let note = if thing.open { "Everyone here can edit it now." } else { "Only those who build here can edit it now." };
                    st.save();
                    st.seats(&t);
                    st.info(id, note);
                }
                Some(_) => st.info(id, "Only whoever put it here, or the owner, can change that."),
                None => st.info(id, "Stand on a board or document first."),
            }
        }
        "pickup" => {
            // clear away something you put down (the owner can clear anything)
            let (room, by) = { let c = &st.clients[&id]; (c.room.clone(), c.player.key.clone()) };
            match st.room(id).items.iter().find(|i| i.x == px && i.y == py) {
                Some(i) if (staff || i.by == by) && i.thing.is_some() && rest != "yes" => {
                    let n = i.name.clone();
                    st.info(id, &format!("That erases {n} for everyone. Type /pickup yes to do it."));
                }
                Some(i) if staff || i.by == by => {
                    let (what, others) = (clean_text(&i.name, 40), i.by != by && !i.by.is_empty());
                    st.clear_spot(&room, px, py);
                    if others {
                        st.note_by(id, format!("cleared away \"{what}\" in {room}"));
                    }
                    st.show_items(&room);
                    st.info(id, "Cleared away.");
                }
                Some(_) => st.info(id, "You didn't put that there."),
                None => st.info(id, "There is nothing here."),
            }
        }
        "drops" => {
            st.world.open_drops = !st.world.open_drops;
            st.save();
            st.info(id, if st.world.open_drops { "Anyone can drop files here now." } else { "Files can be dropped only where one may build now." });
        }
        _ => st.info(id, "Unknown command. Try /help"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_failure_is_not_the_end() {
        let m = Arc::new(Mutex::new(1));
        let n = m.clone();
        let _ = std::thread::spawn(move || {
            let mut g = n.held();
            *g = 2;
            panic!("on purpose, for the test");
        }).join();
        assert!(m.is_poisoned() && *m.held() == 2);
        assert!(!safely(|| panic!("on purpose, for the test")) && safely(|| *m.held() = 3));
        assert_eq!(*m.held(), 3);
    }
    #[test]
    fn thinning_keeps_old_and_new() {
        let mut v = vec![];
        for i in 0..500u64 {
            // two hours of steady work after an old draft
            v.push(Version { n: i, time: if i == 0 { 0 } else { 1_000_000 + i * 15 }, by: String::new(), text: "x".into(), strokes: vec![] });
            thin(&mut v);
        }
        assert_eq!(v.len(), VERSIONS_MAX);
        assert_eq!(v[0].n, 0);
        assert_eq!(v.last().unwrap().n, 499);
        assert!(v.windows(2).all(|w| w[0].n < w[1].n));
        // what is left still covers the whole stretch, without big holes
        assert!(v.windows(2).skip(1).all(|w| w[1].n - w[0].n < 60), "{:?}", v.iter().map(|x| x.n).collect::<Vec<_>>());
        for x in &mut v {
            x.text = "y".repeat(200_000);
        }
        thin(&mut v);
        assert!(v.iter().map(Version::weight).sum::<usize>() <= HISTORY_BYTES);
        assert_eq!(v.last().unwrap().n, 499);
    }
}
