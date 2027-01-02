//! Dialtone wire protocol and key identity.
//!
//! Transport: TCP, one message per line. The two Hello lines are plain JSON;
//! everything after them is JSON sealed with ChaCha20-Poly1305 under keys
//! from an X25519 exchange that both Hello signatures cover.
//! Identity: an ed25519 keypair. There are no accounts and no central
//! directory; a player *is* their public key, and so is a world.

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::io::{BufRead, Write};
use std::path::Path;

pub mod arcade;
pub mod cabinet;
pub mod land;
pub mod lock;
pub mod voice;
pub mod cards;
pub mod checkers;
pub mod chess;
pub mod club;
pub mod clubs;
pub mod doc;
pub mod field;
pub mod furniture;
pub mod homes;
pub mod jukebox;
pub mod page;
pub mod pins;
pub mod ranks;
pub mod shelf;
pub mod shop;
pub mod trade;
pub mod wear;
pub mod contest;
pub mod cook;
pub mod store;
pub mod wires;
pub mod cast;
pub mod sky;
use furniture::{Furn, FurnDef, Made};

pub const DEFAULT_PORT: u16 = 4040;
pub const MAX_LINE: usize = 1 << 20;

// ---- tiles ----
pub const T_GRASS: u8 = 0;
pub const T_WATER: u8 = 1;
pub const T_WALL: u8 = 2;
pub const T_FLOOR: u8 = 3;
pub const T_PATH: u8 = 4;
pub const T_TREE: u8 = 5;
pub const T_SAND: u8 = 6;
pub const T_FLOWERS: u8 = 7;
pub const TILE_COUNT: u8 = 8;
pub const TILE_NAMES: [&str; 8] = ["grass", "water", "wall", "floor", "path", "tree", "sand", "flowers"];

pub fn walkable(t: u8) -> bool {
    !matches!(t, T_WATER | T_WALL | T_TREE)
}

// ---- avatars ----
pub const SKINS: u8 = 6;
pub const HAIRS: u8 = 5;
pub const COLORS: u8 = 8;
pub const HATS: u8 = 11;

/// How an avatar looks. Every field is an index into a small fixed palette,
/// so a look is tiny on the wire and every client can draw every avatar.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    pub skin: u8,
    pub hair: u8,
    pub hair_col: u8,
    /// 0 = a colour taken from your key
    pub shirt: u8,
    pub pants: u8,
    pub hat: u8,
    /// an animal that comes along, from 1; 0 is none. And its coat
    #[serde(default)]
    pub pet: u8,
    #[serde(default)]
    pub coat: u8,
    /// what costs coins where one is (wear): a hat in place of the plain
    /// one, clothes over one's own, and a coat for the pet
    #[serde(default)]
    pub fancy: u8,
    #[serde(default)]
    pub outfit: u8,
    #[serde(default)]
    pub shine: u8,
}
pub const PET_KINDS: u8 = 8;
pub const COAT_COLORS: u8 = 8;

impl Look {
    pub fn clamped(self) -> Look {
        Look { skin: self.skin % SKINS, hair: self.hair % HAIRS, hair_col: self.hair_col % COLORS, shirt: self.shirt % (COLORS + 1), pants: self.pants % COLORS, hat: self.hat % HATS, pet: self.pet % (PET_KINDS + 1), coat: self.coat % COAT_COLORS, fancy: self.fancy % wear::FANCY.len() as u8, outfit: self.outfit % wear::OUTFITS.len() as u8, shine: self.shine % wear::SHINES.len() as u8 }
    }
}

// ---- items ----
pub const ITEM_NAMES: [&str; 8] = ["key", "flower", "gem", "star", "cup", "book", "disk", "coin"];

/// An item you own. It is a certificate: the world that gave it to you
/// signed (kind, name, itself, your key). Any other world can check that
/// signature without asking anyone, so your things travel with you and
/// can't be forged or copied onto another key.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: u8,
    pub name: String,
    /// unique per issued item, so the issuing world can retire it when it
    /// is given away
    pub id: String,
    pub world: String,
    pub world_name: String,
    pub owner: String,
    pub sig: String,
}

pub fn item_msg(kind: u8, name: &str, id: &str, world: &str, world_name: &str, owner: &str) -> Vec<u8> {
    format!("dialtone-item-v2|{kind}|{}|{name}|{id}|{world}|{}|{world_name}|{owner}", name.len(), world_name.len()).into_bytes()
}

pub fn item_valid(i: &Item) -> bool {
    ((i.kind as usize) < ITEM_NAMES.len() || (KIND_FISH..=KIND_MEAL).contains(&i.kind)) && i.name.len() <= 40 && i.world_name.len() <= 60 && i.id.len() <= 64 && i.id.chars().all(|c| c.is_ascii_hexdigit()) && verify(&i.world, &item_msg(i.kind, &i.name, &i.id, &i.world, &i.world_name, &i.owner), &i.sig)
}

/// What everyone else sees of the item a player is holding.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Held {
    pub kind: u8,
    pub name: String,
    pub from: String,
}

/// An item lying in a world; everyone who visits can take their own copy.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct WorldItem {
    pub x: i32,
    pub y: i32,
    /// index into ITEM_NAMES, or KIND_FILE / KIND_NOTE
    pub kind: u8,
    pub name: String,
    #[serde(default)]
    pub file: Option<GroundFile>,
    /// the text of a note
    #[serde(default)]
    pub note: Option<String>,
    /// id of the whiteboard or document this is
    #[serde(default)]
    pub thing: Option<String>,
    /// key of whoever put it there
    #[serde(default)]
    pub by: String,
}

/// A real file somebody dropped in a world for others to pick up. The world
/// stores it, so unlike a file handed to one person its host can read it.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GroundFile {
    pub id: String,
    pub size: u64,
}

pub const KIND_FILE: u8 = 8;
pub const KIND_NOTE: u8 = 9;
pub const KIND_BOARD: u8 = 10;
pub const KIND_DOC: u8 = 11;
/// Items of the land, from 6 on.
pub const KIND_FISH: u8 = 12;
pub const KIND_FIND: u8 = 13;
pub const KIND_CROP: u8 = 14;
pub const KIND_MEAL: u8 = 15;

/// One entry in a board's or document's history.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct VersionInfo {
    pub version: u64,
    /// when it was last changed, and by whom since the version before
    pub time: u64,
    pub by: String,
    /// characters, or marks on a board
    pub size: usize,
}

// ---- whiteboards ----
/// Boards have their own fixed size; every window scales it to fit.
pub const BOARD_W: i32 = 960;
pub const BOARD_H: i32 = 600;
pub const STROKES_MAX: usize = 4000;
pub const POINTS_MAX: usize = 600;

/// One line drawn in one go, or a piece of text at its first point.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Stroke {
    #[serde(default)]
    pub id: u32,
    #[serde(default)]
    pub by: String,
    pub color: u8,
    pub width: u8,
    pub pts: Vec<(i16, i16)>,
    #[serde(default)]
    pub text: Option<String>,
}

impl Stroke {
    pub fn ok(&self) -> bool {
        let inside = |p: &(i16, i16)| (0..=BOARD_W as i16).contains(&p.0) && (0..=BOARD_H as i16).contains(&p.1);
        self.color < COLORS && (1..=24).contains(&self.width) && (1..=POINTS_MAX).contains(&self.pts.len()) && self.pts.iter().all(inside) && self.text.as_ref().is_none_or(|t| t.len() <= 300 && !t.is_empty())
    }
}

/// Most tiles that can be changed at once.
pub const BULK_MAX: usize = 4096;
/// A piece of a room, to put down elsewhere.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Clip {
    pub w: i32,
    pub h: i32,
    /// hex, a byte for each tile, row by row; ff leaves what is there
    pub tiles: String,
    /// kind, place from the corner, and whether it is turned
    pub furniture: Vec<(String, i32, i32, bool)>,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Said {
    pub time: u64,
    pub key: String,
    pub from: String,
    pub text: String,
    #[serde(default)]
    pub badge: Option<ranks::Badge>,
}

/// Something said in a channel. Each has a number, which only grows.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Word {
    pub n: u64,
    pub time: u64,
    pub key: String,
    pub from: String,
    pub text: String,
    #[serde(default)]
    pub badge: Option<ranks::Badge>,
    /// what people thought of it: which of MARKS, and the names of who did
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<(u8, Vec<String>)>,
}
/// What one can put under what somebody said.
pub const MARKS: [&str; 6] = ["yes", "no", "love", "laugh", "wow", "sad"];
/// names under one line for one mark
pub const MARKED_MAX: usize = 40;

/// What one can do with one's body. Those that last go on until one walks.
pub const EMOTES: [&str; 8] = ["wave", "dance", "sit", "cheer", "laugh", "love", "wonder", "sleep"];
pub fn lasts(emote: u8) -> bool {
    matches!(emote, 2 | 3 | 8)
}

/// A channel as someone sees it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Chan {
    pub name: String,
    pub topic: String,
    /// may we write there?
    pub write: bool,
    /// the number of the newest line
    pub last: u64,
}

// ---- messages ----
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Player {
    pub id: u32,
    /// Display name, always `nick#keytag`; the tag comes from the public key
    /// so a nickname cannot be impersonated.
    pub name: String,
    pub key: String,
    pub x: i32,
    pub y: i32,
    #[serde(default)]
    pub look: Look,
    #[serde(default)]
    pub held: Option<Held>,
    /// optional custom avatar: hex of 16x16 RGB pixels, ff00ff = see-through
    #[serde(default)]
    pub sprite: Option<String>,
    /// 0 for a person, 1 for a program somebody runs, 2 for one that lives
    /// in the world. Everyone is told which.
    #[serde(default)]
    pub bot: u8,
    /// what stands before the name, by their rank here
    #[serde(default)]
    pub badge: Option<ranks::Badge>,
    /// here for the chat only, and not standing anywhere
    #[serde(default)]
    pub away: bool,
    /// they chat from a phone, and nothing proves who they are
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub phone: bool,
    /// dancing, sitting or asleep: 1 more than its place in EMOTES
    #[serde(default, skip_serializing_if = "nothing")]
    pub pose: u8,
    /// how many badges they have (cook)
    #[serde(default, skip_serializing_if = "nothing")]
    pub badges: u8,
    /// on a bike
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ride: bool,
}
fn nothing(n: &u8) -> bool {
    *n == 0
}

pub const SPRITE_HEX: usize = 16 * 16 * 3 * 2;
/// A world's own tile sheet: 8 tiles of 16x16 RGB, side by side.
pub const TILESET_BYTES: usize = 8 * 16 * 16 * 3;

/// A doorway to another room of the same world.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Door {
    pub x: i32,
    pub y: i32,
    pub label: String,
    /// 1 for stairs up, -1 for stairs down, 0 for a door
    #[serde(default)]
    pub stairs: i8,
}

/// One of a world's outgoing portals, as told to anyone who asks.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Link {
    pub addr: String,
    pub label: String,
    pub key: Option<String>,
}

/// A message left at a world for a key that was away. `data` is sealed
/// between the two players' keys; the world stores it but cannot read it.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Mail {
    pub from_key: String,
    pub from_name: String,
    pub data: String,
    pub time: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Portal {
    pub x: i32,
    pub y: i32,
    pub addr: String,
    pub label: String,
    /// the key the portal's maker saw at the far end; travellers refuse to
    /// arrive anywhere that can't prove it holds this key
    #[serde(default)]
    pub key: Option<String>,
}

/// What this version speaks. New fields need a `serde(default)`, and new
/// messages are skipped by whoever doesn't know them, so this only matters
/// where one side has to act differently for the other's sake.
/// 1: Dialtone 0.1. 2: passes calls on, and skips what it doesn't know.
/// 3: the sky, bots, chess, cards and sketching.
/// 4: land without end, homes and houses.
/// 5: boards, guestbooks and doorbells.
/// 6: pets, fishing, digging and growing, shelves, frames and home pages.
/// 7: deleting and undoing, ranks.
/// 8: being there for the chat only.
/// 9: building many tiles at once, and what was said before we came.
/// 10: storage.
/// 11: pieces that react, channels, screens and building areas.
/// 12: clubs. 13: emotes, marks, coins and shops, pictures on pages.
/// 14: trading, things to wear and ride for coins, contests, the best of a world.
/// 15: cooking, a museum, tools, auctions, presents and badges.
pub const PROTO: u32 = 16;
fn first() -> u32 {
    1
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "t")]
pub enum C2S {
    /// Before anything else, to a world that passes calls on: put me through
    /// to the world with this key. What follows is between the two of us.
    Through { key: String },
    /// The far end of such a call, picked up by the world it is for.
    Pick { ticket: String },
    /// Instead of Login: I am a world that can't be reached from outside.
    /// Pass calls for me on, down this line.
    Post { key: String, sig: String },
    Hello { nonce: String, eph: String },
    Login {
        /// what the client speaks; see PROTO
        #[serde(default = "first")]
        ver: u32,
        key: String,
        nick: String,
        sig: String,
        look: Look,
        #[serde(default)]
        sprite: Option<String>,
        /// keys this world may tell that you are here (empty = nobody)
        #[serde(default)]
        visible_to: Vec<String>,
        /// don't enter: just collect mail, leave mail, and see which
        /// friends are here. Answered with Lobby instead of Welcome.
        #[serde(default)]
        quiet: bool,
        /// with `quiet`: leave the mail, stay, and keep cabinets in step
        #[serde(default)]
        sync: bool,
        /// a program, not a person
        #[serde(default)]
        bot: bool,
        /// only to talk and listen, without going in
        #[serde(default)]
        chat: bool,
    },
    /// While in step: something about the cabinet `id`.
    Cab { id: String, ask: cabinet::Ask },
    Store { ask: store::Ask },
    /// Which channels are there, what was said in one, and say something.
    Channels,
    Read { channel: String },
    Say { channel: String, text: String },
    Unsay { channel: String, n: u64 },
    /// Put one of MARKS under a line, or take ours away again.
    Mark { channel: String, n: u64, what: u8 },
    /// 1 more than the place in EMOTES, or 0 to stop.
    Emote { what: u8 },
    Shop { ask: shop::Ask },
    Trade { ask: trade::Ask },
    /// Get on the bike, or off it.
    Ride { on: bool },
    /// Which clubs there are. After it, changes come by themselves.
    Clubs,
    /// After a quiet login: what there is for us, since a time.
    News { since: u64 },
    /// Go up to a big screen; and, after a login for folders, show or watch.
    Screen { piece: u32 },
    Cast { ask: cast::Ask },
    /// Make this a part where a rank can build.
    Area { x: i32, y: i32, w: i32, h: i32 },
    /// Work a lever or a button.
    Pull { piece: u32 },
    /// What is connected to what here? Then connect two pieces, or part
    /// them, and say how one behaves.
    Wires,
    Link { from: u32, to: u32 },
    How { piece: u32, how: wires::How },
    /// Open a shelf with files.
    Files { piece: u32 },
    /// Look into a cabinet here; `mark` is from the last look.
    Cabinet { piece: u32, mark: String },
    /// Put one that stands nowhere into this piece.
    CabinetPut { piece: u32, id: String },
    CabinetDo { id: String, act: cabinet::Act },
    /// The earlier versions of a file.
    CabinetOld { id: String, path: String },
    /// Instead of Login: ask what this world is, without entering it.
    Describe,
    /// A private message, sealed for `to_key`; the world only routes it.
    Whisper { to_key: String, data: String },
    MailSend { to_key: String, data: String },
    MailAck,
    /// Give one of this world's items to someone here.
    Give { to: u32, item: Item },
    GetTiles,
    /// Put a piece of furniture down, or take one away.
    Place { kind: String, x: i32, y: i32, flip: bool },
    Unplace { id: u32 },
    /// What has been made for this world?
    Catalogue,
    /// Add a piece of our own to it.
    Upload { made: Made },
    /// Take one out of it, and out of every room.
    Discard { kind: String },
    GetMade { kinds: Vec<String> },
    /// Look at a checkers table, and stop looking.
    Table { piece: u32 },
    LeaveTable,
    /// Take a side (0 dark, 1 light), or get up again.
    Sit { side: u8 },
    StandUp,
    /// Let the computer have the other side.
    Computer,
    Play { from: u8, to: u8 },
    /// Set the pieces out again; in a game under way, this gives it up.
    Again,
    /// The directory of this world.
    Homes,
    /// Make a home of our own, or change it. `at` is where its house should
    /// stand, if we chose that ourselves.
    HomeSet { plan: homes::Plan, at: Option<(i32, i32)> },
    /// Go straight to a home or room: `mira/cellar`. Empty for the start.
    Visit { place: String },
    /// Something with a board that stands in this room.
    Pin { piece: u32, act: pins::Act },
    /// Something at the door of a home.
    Door { home: String, ask: pins::Ask },
    /// Look at the land from above, every so many tiles.
    Far { step: i32 },
    /// Out on the land.
    Field { act: field::Act },
    /// At a shelf or a frame in this room.
    Shelf { piece: u32, act: shelf::Act },
    /// The page of a home.
    Page { home: String, act: page::Act },
    /// At a chess table, card table or easel.
    Club { ask: club::Ask },
    /// Start a game on the arcade cabinet, or hand in a finished one.
    Coin,
    Tape { tape: arcade::Tape },
    Scores,
    /// What can this world's jukeboxes play?
    Tracks,
    /// Choose a song for the room we are in, or move on to the next.
    Queue { track: String },
    Skip,
    /// Bring in a song; answered with DropReady, then sent in DropChunks.
    AddTrack { name: String, size: u64, len_ms: u32 },
    GetTrack { track: String },
    RemoveTrack { track: String },
    /// Open the board or document you are standing on.
    Open,
    CloseThing,
    // these act on whatever you have open
    Draw { stroke: Stroke },
    Erase { stroke: u32 },
    Wipe,
    Edit { rev: u64, splice: doc::Splice },
    Cursor { pos: usize },
    /// List the saved versions of what you have open.
    History,
    Version { version: u64 },
    Restore { version: u64 },
    /// A moment of our own voice, for those near us.
    Voice { data: String },
    /// Do we want to hear others?
    Listen { on: bool },
    /// Sent now and then so an idle visitor is not taken for a dead one.
    Ping,
    /// Hold up one of your own files; only its name is sent.
    HoldFile { name: String },
    /// Put a file on the ground where you stand; answered with DropReady.
    DropFile { name: String, size: u64 },
    DropChunk { data: String, last: bool },
    SetPortal { addr: String, label: String, key: Option<String> },
    Move { x: i32, y: i32 },
    Chat { text: String },
    SetTile { x: i32, y: i32, tile: u8 },
    /// Take away the topmost thing there.
    Delete { x: i32, y: i32 },
    /// The same for many places, up to BULK_MAX, and one step to undo.
    DeleteAll { spots: Vec<(i32, i32)> },
    /// Paint many tiles, or all that hang together with this one.
    Paint { spots: Vec<(i32, i32)>, tile: u8 },
    Fill { x: i32, y: i32, tile: u8 },
    /// Put down what was copied, its corner here.
    Paste { x: i32, y: i32, clip: Clip },
    /// Take back the last thing we changed in this room, or do it again.
    Undo { again: bool },
    /// Look at the ranks here, and stop looking.
    Ranks { on: bool },
    SetLook { look: Look, sprite: Option<String> },
    /// Take a copy of the item you are standing on.
    Take,
    /// Hold one of your items (or nothing) for others to see.
    Hold { item: Option<Item> },
    /// Offer a file to another player (by their id in this world).
    FileOffer { to: u32, name: String, size: u64, eph: String, sig: String },
    FileAnswer { xfer: u32, accept: bool, eph: String, sig: String },
    /// `data` is hex of a chunk sealed with the two players' own key; the
    /// world relays it but cannot read it.
    FileChunk { xfer: u32, data: String, last: bool },
}

/// A part of a room for some to build in.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Zone {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "t")]
pub enum S2C {
    Hello { world_key: String, nonce: String, eph: String, sig: String },
    /// Calls will be passed on; also the answer to a Ping on that line.
    Posted,
    /// How it is out there, on coming into a room and when it changes.
    /// `pace` is how many real milliseconds a minute takes, 0 for stopped.
    Sky {
        outdoors: bool,
        minute: u16,
        pace: u32,
        weather: sky::Weather,
        /// worlds older than 0.21 don't say
        #[serde(default, skip_serializing_if = "Option::is_none")]
        season: Option<sky::Season>,
    },
    /// Where we are has no end; its tiles come in squares as we walk.
    Land,
    /// `cx`, `cy` count squares of land::CHUNK tiles.
    Chunk { cx: i32, cy: i32, tiles: String },
    /// FAR_W by FAR_H tiles, the first at (x, y) and `step` apart.
    Far { step: i32, x: i32, y: i32, tiles: String },
    Houses { houses: Vec<homes::House> },
    Field { news: field::News },
    Shelf { view: shelf::View },
    ShelfThing { id: String, name: String, kind: shelf::Kind, data: String },
    /// What hangs in the frames of this room.
    Hung { hung: Vec<shelf::Hung> },
    Page { view: page::View },
    HouseLit { room: String, lit: bool },
    /// `more`: may we have another besides the one we have?
    Homes { homes: Vec<homes::Card>, can_make: bool, #[serde(default)] more: bool },
    /// Our own home as it is, or how a new one could be.
    HomePlan { plan: homes::Plan, new: bool, guests: Vec<String>, rooms: Vec<String> },
    Pin { view: pins::View },
    Porch { porch: pins::Porch },
    /// Someone rings at our door.
    Ring { home: String, key: String, name: String },
    /// What happened at our home while we were out: when, and what.
    Missed { news: Vec<(u64, String)> },
    /// Something is about to begin, or beginning.
    Soon { text: String, when: u64, room: String },
    /// Someone is calling. `from` is a made-up address, the same each time
    /// for the same place, so the real one stays between them and us.
    Call { ticket: String, from: std::net::Ipv6Addr },
    Welcome {
        /// what the world speaks; see PROTO
        #[serde(default = "first")]
        ver: u32,
        you: u32,
        owner: bool,
        can_build: bool,
        name: String,
        w: i32,
        h: i32,
        /// hex, one byte per tile, row-major
        tiles: String,
        players: Vec<Player>,
        portals: Vec<Portal>,
        items: Vec<WorldItem>,
        room: String,
        doors: Vec<Door>,
        #[serde(default)]
        furniture: Vec<Furn>,
        /// SHA-256 of the world's own tile sheet, if it has one
        tileset: Option<String>,
    },
    /// You walked through a door: here is the room you are in now.
    Room { room: String, w: i32, h: i32, tiles: String, players: Vec<Player>, portals: Vec<Portal>, items: Vec<WorldItem>, doors: Vec<Door>, furniture: Vec<Furn>, can_build: bool },
    About { name: String, here: u32, links: Vec<Link> },
    Lobby { name: String, here: u32, friends: Vec<String>, mails: Vec<Mail> },
    Whisper { from_key: String, from_name: String, data: String },
    Mail { mails: Vec<Mail> },
    Gave { id: String },
    DropReady,
    Placed { piece: Furn },
    Unplaced { id: u32 },
    /// kind, what it is, and the name of who made it
    Catalogue { made: Vec<(String, FurnDef, String)> },
    Uploaded { kind: String },
    Tracks { tracks: Vec<jukebox::Track> },
    Table { piece: u32, game: checkers::Game, seats: [Option<String>; 2], you: Option<u8>, end: Option<checkers::End> },
    TableGone,
    Club { piece: u32, view: club::View },
    Coin { seed: u64 },
    /// The world's best, and which of them was just made by you.
    Scores { best: Vec<arcade::Score>, new: Option<u32> },
    /// What this room is listening to, and what comes next: name, chooser.
    Music { now: Option<jukebox::Playing>, queue: Vec<(jukebox::Track, String)> },
    TrackChunk { track: String, size: u64, data: String, last: bool },
    Discarded { kind: String },
    Made { kind: String, made: Made },
    Board { id: String, name: String, can_edit: bool, strokes: Vec<Stroke> },
    Drawn { id: String, stroke: Stroke },
    Erased { id: String, stroke: u32 },
    Wiped { id: String },
    Doc { id: String, name: String, can_edit: bool, rev: u64, text: String },
    Edited { id: String, splice: doc::Splice, mine: bool },
    /// where someone else's cursor is
    Cursor { id: String, who: u32, pos: usize },
    /// who has it open, and whether you may change it
    Seats { id: String, people: Vec<(u32, String)>, can_edit: bool },
    ThingGone { id: String },
    History { id: String, versions: Vec<VersionInfo> },
    Version { id: String, version: u64, text: String, strokes: Vec<Stroke> },
    DropEnd { why: String },
    /// A file you picked up off the ground, then its chunks.
    GroundFile { name: String, size: u64 },
    GroundChunk { data: String, last: bool },
    Tiles { data: String },
    Doors { doors: Vec<Door> },
    Join { player: Player },
    Leave { id: u32 },
    Move { id: u32, x: i32, y: i32 },
    Chat {
        from: String,
        text: String,
        #[serde(default)]
        badge: Option<ranks::Badge>,
    },
    Badge { id: u32, badge: Option<ranks::Badge> },
    /// `edit`: may we change them?
    Ranks { ranks: Vec<ranks::View>, edit: bool },
    Tile { x: i32, y: i32, tile: u8 },
    Painted { tiles: Vec<(i32, i32, u8)> },
    /// What people said here lately, for someone who comes in.
    Past { lines: Vec<Said> },
    Portals { portals: Vec<Portal> },
    Items { items: Vec<WorldItem> },
    Look { id: u32, look: Look, sprite: Option<String> },
    Held { id: u32, held: Option<Held> },
    Grant { item: Item },
    /// `staff`: may keep order here
    Role {
        can_build: bool,
        #[serde(default)]
        staff: bool,
        /// may ban, and give ranks
        #[serde(default)]
        bans: bool,
        #[serde(default)]
        ranks: bool,
        /// may keep files on the server
        #[serde(default)]
        storage: bool,
    },
    Voice { id: u32, data: String },
    FileOffer { xfer: u32, from: u32, name: String, size: u64, eph: String, sig: String },
    /// Tells the sender their offer was delivered, and its transfer number.
    FileSent { xfer: u32 },
    FileAnswer { xfer: u32, accept: bool, eph: String, sig: String },
    FileChunk { xfer: u32, data: String, last: bool },
    /// The transfer was dropped (someone left, or it broke the rules).
    FileEnd { xfer: u32, why: String },
    Info { text: String },
    Error { text: String },
    Cab { id: String, reply: cabinet::Reply },
    Store { reply: store::Reply },
    Screen { piece: u32, pass: String, place: String },
    /// Screens here that show something, and whose it is.
    Showing { list: Vec<(u32, String)> },
    Cast { reply: cast::Reply },
    /// For the address of the page that links a phone to us.
    PhoneCode { code: String },
    /// `tidy`: we may take back what others said.
    Channels { list: Vec<Chan>, tidy: bool },
    Heard { channel: String, lines: Vec<Word> },
    Word { channel: String, line: Word },
    Unsaid { channel: String, ns: Vec<u64> },
    /// All the marks under a line, as they are now.
    Marked { channel: String, n: u64, marks: Vec<(u8, Vec<String>)> },
    Emote { id: u32, what: u8 },
    Shop { news: shop::News },
    Trade { news: trade::News },
    Ride { id: u32, on: bool },
    /// Someone has so many badges now.
    Badges { id: u32, n: u8 },
    /// The contest that is on, or that there is none any more.
    Contest { now: Option<contest::Now> },
    /// `start`: we may start one
    Clubs { list: Vec<clubs::Card>, start: bool },
    News { inside: bool, given: Vec<String>, missed: Vec<(u64, String)>, soon: Vec<(u64, String)>, named: Vec<(String, Word)> },
    /// Parts of this room where we may build, or that we look after.
    Areas { areas: Vec<Zone>, runs: bool },
    /// All pieces here that are on.
    Lit { on: Vec<u32> },
    Rang { piece: u32, sound: u8 },
    Wires { links: Vec<(u32, u32)>, hows: Vec<(u32, wires::How)> },
    /// A shelf with files: what it is called, and where it is.
    Files { shelf: String, place: String },
    /// Somebody shares something of their storage with us. Without `by` it
    /// was while we were out, and `name` may be several.
    Given {
        by: String,
        name: String,
        #[serde(default)]
        id: String,
        /// locked for us
        #[serde(default)]
        meta: String,
    },
    /// `spare`: cabinets of yours that stand nowhere, if this piece has none
    Cabinet { piece: u32, view: Option<cabinet::View>, spare: Vec<(String, String)> },
    /// more of the files in the view just sent
    CabinetMore { id: String, files: Vec<cabinet::Entry> },
    CabinetOld { id: String, path: String, old: Vec<cabinet::Old> },
}

pub fn write_msg<T: Serialize>(w: &mut impl Write, m: &T) -> std::io::Result<()> {
    let mut s = serde_json::to_string(m).map_err(std::io::Error::other)?;
    s.push('\n');
    w.write_all(s.as_bytes())?;
    w.flush()
}

pub fn read_msg<T: DeserializeOwned>(r: &mut impl BufRead) -> std::io::Result<T> {
    let mut line = String::new();
    let n = std::io::Read::take(&mut *r, MAX_LINE as u64).read_line(&mut line)?;
    if n == 0 {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    serde_json::from_str(&line).map_err(std::io::Error::other)
}

// ---- hex / random ----
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

pub fn nonce() -> String {
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).expect("system randomness");
    hex(&b)
}

// ---- identity ----
pub struct Identity {
    key: SigningKey,
}

impl Identity {
    /// Load the key at `path`, creating a fresh one (mode 0600) if missing.
    pub fn load_or_create(path: &Path) -> std::io::Result<Identity> {
        if let Ok(s) = std::fs::read_to_string(path) {
            let b = unhex(s.trim()).filter(|b| b.len() == 32).ok_or_else(|| std::io::Error::other("corrupt key file"))?;
            let mut a = [0u8; 32];
            a.copy_from_slice(&b);
            return Ok(Identity { key: SigningKey::from_bytes(&a) });
        }
        let mut a = [0u8; 32];
        getrandom::getrandom(&mut a).map_err(|e| std::io::Error::other(e.to_string()))?;
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        {
            use std::os::unix::fs::OpenOptionsExt;
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
            f.write_all(hex(&a).as_bytes())?;
        }
        Ok(Identity { key: SigningKey::from_bytes(&a) })
    }

    pub fn public_hex(&self) -> String {
        hex(self.key.verifying_key().as_bytes())
    }

    pub fn sign(&self, msg: &[u8]) -> String {
        hex(&self.key.sign(msg).to_bytes())
    }
}

pub fn verify(pub_hex: &str, msg: &[u8], sig_hex: &str) -> bool {
    let (Some(p), Some(s)) = (unhex(pub_hex), unhex(sig_hex)) else { return false };
    let (Ok(p), Ok(s)) = (<[u8; 32]>::try_from(p), <[u8; 64]>::try_from(s)) else { return false };
    let Ok(vk) = VerifyingKey::from_bytes(&p) else { return false };
    vk.verify(msg, &Signature::from_bytes(&s)).is_ok()
}

/// Short key preview shown after every nickname.
pub fn tag(pub_hex: &str) -> String {
    pub_hex.chars().take(8).collect()
}

/// What a player signs to log in: bound to this world's key, its nonce and
/// both sides' session keys, so a signature cannot be replayed to another
/// world or another session, or relayed by someone in the middle.
pub fn login_msg(server_nonce: &str, world_key: &str, client_eph: &str, world_eph: &str) -> Vec<u8> {
    format!("dialtone-login-v2|{server_nonce}|{world_key}|{client_eph}|{world_eph}").into_bytes()
}

/// What a world signs to prove it holds its key and owns this session.
pub fn post_msg(server_nonce: &str, world_key: &str, client_eph: &str, world_eph: &str) -> Vec<u8> {
    format!("dialtone-post-v1|{server_nonce}|{world_key}|{client_eph}|{world_eph}").into_bytes()
}
pub fn world_msg(client_nonce: &str, client_eph: &str, world_eph: &str) -> Vec<u8> {
    format!("dialtone-world-v2|{client_nonce}|{client_eph}|{world_eph}").into_bytes()
}

// ---- sealed private messages and mail ----
// Any two players share a secret without ever talking first: each turns
// their identity key into an X25519 key and combines it with the other's
// public key. Only those two can read what is sealed with it, and a message
// that opens under it can only have come from one of them.

fn pm_cipher(me: &Identity, their_pub_hex: &str) -> Option<ChaCha20Poly1305> {
    use sha2::Sha512;
    let theirs: [u8; 32] = unhex(their_pub_hex)?.try_into().ok()?;
    let their_x = VerifyingKey::from_bytes(&theirs).ok()?.to_montgomery().to_bytes();
    let mut scalar = [0u8; 32];
    scalar.copy_from_slice(&Sha512::digest(me.key.to_bytes())[..32]);
    let shared = x25519_dalek::x25519(scalar, their_x);
    if shared == [0u8; 32] {
        return None;
    }
    let mine = me.public_hex();
    let (a, b) = if mine.as_str() < their_pub_hex { (mine.as_str(), their_pub_hex) } else { (their_pub_hex, mine.as_str()) };
    let mut h = Sha256::new();
    h.update(b"dialtone-pm-v1");
    h.update(shared);
    h.update(a.as_bytes());
    h.update(b.as_bytes());
    Some(ChaCha20Poly1305::new(Key::from_slice(&h.finalize())))
}

/// The sender's key and the time are part of what is sealed, so a world
/// can't bounce your own message back at you as if the other person wrote
/// it, or pass an old message off as new.
pub fn pm_seal(me: &Identity, their_pub_hex: &str, text: &str) -> Option<String> {
    seal_for(me, their_pub_hex, "", text)
}

/// Returns (unix time it was written, text).
pub fn pm_open(me: &Identity, their_pub_hex: &str, data: &str) -> Option<(u64, String)> {
    open_from(me, their_pub_hex, "", data)
}

/// Seal something of a certain `sort`, which can't be passed off as another.
pub(crate) fn seal_for(me: &Identity, their_pub_hex: &str, sort: &str, text: &str) -> Option<String> {
    let c = pm_cipher(me, their_pub_hex)?;
    let mut n = [0u8; 12];
    getrandom::getrandom(&mut n).ok()?;
    let plain = format!("{}|{text}", now());
    let aad = me.public_hex() + sort;
    let ct = c.encrypt(Nonce::from_slice(&n), Payload { msg: plain.as_bytes(), aad: aad.as_bytes() }).ok()?;
    Some(hex(&n) + &hex(&ct))
}

pub(crate) fn open_from(me: &Identity, their_pub_hex: &str, sort: &str, data: &str) -> Option<(u64, String)> {
    let raw = unhex(data)?;
    if raw.len() < 28 {
        return None;
    }
    let aad = their_pub_hex.to_string() + sort;
    let plain = pm_cipher(me, their_pub_hex)?.decrypt(Nonce::from_slice(&raw[..12]), Payload { msg: &raw[12..], aad: aad.as_bytes() }).ok()?;
    let s = String::from_utf8(plain).ok()?;
    let (t, text) = s.split_once('|')?;
    Some((t.parse().ok()?, text.to_string()))
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn sprite_ok(s: &str) -> bool {
    s.len() == SPRITE_HEX && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// SHA-256 of something that comes in pieces.
#[derive(Default)]
pub struct Sum(sha2::Sha256);

impl Sum {
    pub fn add(&mut self, b: &[u8]) {
        sha2::Digest::update(&mut self.0, b);
    }
    pub fn hex(self) -> String {
        hex(&sha2::Digest::finalize(self.0))
    }
}

pub fn sha256_hex(b: &[u8]) -> String {
    hex(&Sha256::digest(b))
}

// ---- key backup ----
impl Identity {
    /// Your key plus `extra` (items, friends...), locked with a passphrase,
    /// as text you can keep anywhere.
    pub fn export(&self, passphrase: &str, extra: &[u8]) -> String {
        let (mut salt, mut n) = ([0u8; 16], [0u8; 12]);
        getrandom::getrandom(&mut salt).expect("system randomness");
        getrandom::getrandom(&mut n).expect("system randomness");
        let c = ChaCha20Poly1305::new(Key::from_slice(&backup_key(passphrase, &salt)));
        let mut plain = self.key.to_bytes().to_vec();
        plain.extend_from_slice(extra);
        let ct = c.encrypt(Nonce::from_slice(&n), plain.as_ref()).expect("seal");
        format!("dialtone-key-v1\n{}\n{}\n{}\n", hex(&salt), hex(&n), hex(&ct))
    }

    pub fn import(text: &str, passphrase: &str) -> Option<(Identity, Vec<u8>)> {
        let mut l = text.lines();
        if l.next()?.trim() != "dialtone-key-v1" {
            return None;
        }
        let (salt, n, ct) = (unhex(l.next()?.trim())?, unhex(l.next()?.trim())?, unhex(l.next()?.trim())?);
        if n.len() != 12 {
            return None;
        }
        let c = ChaCha20Poly1305::new(Key::from_slice(&backup_key(passphrase, &salt)));
        let plain = c.decrypt(Nonce::from_slice(&n), ct.as_ref()).ok()?;
        let seed: [u8; 32] = plain.get(..32)?.try_into().ok()?;
        Some((Identity { key: SigningKey::from_bytes(&seed) }, plain[32..].to_vec()))
    }

    /// Write this key to `path`, replacing what is there (mode 0600).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        dtkeep::write_private(path, &hex(&self.key.to_bytes()))
    }
}

fn backup_key(passphrase: &str, salt: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    let params = scrypt::Params::new(15, 8, 1, 32).expect("scrypt params");
    scrypt::scrypt(passphrase.as_bytes(), salt, &params, &mut out).expect("scrypt");
    out
}

// ---- player-to-player files ----
pub const FILE_MAX: u64 = 16 << 20;
pub const FILE_CHUNK: usize = 32 * 1024;

/// What the sender signs: their one-off key, the file, and exactly who it
/// is from and for. The receiver checks it against the sender's identity.
pub fn file_offer_msg(eph: &str, name: &str, size: u64, from_key: &str, to_key: &str) -> Vec<u8> {
    format!("dialtone-file-v1|offer|{eph}|{size}|{}|{name}|{from_key}|{to_key}", name.len()).into_bytes()
}

/// What the receiver signs when accepting.
pub fn file_accept_msg(eph: &str, offer_eph: &str, from_key: &str, to_key: &str) -> Vec<u8> {
    format!("dialtone-file-v1|accept|{eph}|{offer_eph}|{from_key}|{to_key}").into_bytes()
}

// ---- encrypted session ----
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use sha2::{Digest, Sha256};

/// A one-session X25519 key.
pub struct EphKey(x25519_dalek::StaticSecret);

impl EphKey {
    pub fn new() -> EphKey {
        let mut b = [0u8; 32];
        getrandom::getrandom(&mut b).expect("system randomness");
        EphKey(x25519_dalek::StaticSecret::from(b))
    }
    pub fn public_hex(&self) -> String {
        hex(x25519_dalek::PublicKey::from(&self.0).as_bytes())
    }
    /// Derive the two directional keys. `client_eph`/`world_eph` are the
    /// public halves as sent in the Hello lines.
    pub fn session(self, client_eph: &str, world_eph: &str, i_am_client: bool) -> Option<(Sealer, Opener)> {
        let theirs = unhex(if i_am_client { world_eph } else { client_eph })?;
        let theirs: [u8; 32] = theirs.try_into().ok()?;
        let shared = self.0.diffie_hellman(&x25519_dalek::PublicKey::from(theirs));
        if !shared.was_contributory() {
            return None;
        }
        let key = |label: &str| {
            let mut h = Sha256::new();
            h.update(b"dialtone-session-v1");
            h.update(shared.as_bytes());
            h.update(client_eph.as_bytes());
            h.update(world_eph.as_bytes());
            h.update(label.as_bytes());
            ChaCha20Poly1305::new(Key::from_slice(&h.finalize()))
        };
        let (c2s, s2c) = (key("c2s"), key("s2c"));
        Some(if i_am_client { (Sealer { c: c2s, n: 0 }, Opener { c: s2c, n: 0 }) } else { (Sealer { c: s2c, n: 0 }, Opener { c: c2s, n: 0 }) })
    }
}

impl Default for EphKey {
    fn default() -> Self {
        Self::new()
    }
}

fn counter_nonce(n: u64) -> Nonce {
    let mut b = [0u8; 12];
    b[4..].copy_from_slice(&n.to_le_bytes());
    *Nonce::from_slice(&b)
}

pub struct Sealer {
    c: ChaCha20Poly1305,
    n: u64,
}
pub struct Opener {
    c: ChaCha20Poly1305,
    n: u64,
}

impl Sealer {
    pub fn seal(&mut self, plain: &[u8]) -> Option<Vec<u8>> {
        let ct = self.c.encrypt(&counter_nonce(self.n), plain).ok()?;
        self.n += 1;
        Some(ct)
    }
    /// Encrypt one message and write it as a line.
    pub fn send_raw(&mut self, w: &mut impl Write, plain: &[u8]) -> std::io::Result<()> {
        let ct = self.seal(plain).ok_or_else(|| std::io::Error::other("seal failed"))?;
        let mut line = hex(&ct);
        line.push('\n');
        w.write_all(line.as_bytes())?;
        w.flush()
    }
    pub fn send<T: Serialize>(&mut self, w: &mut impl Write, m: &T) -> std::io::Result<()> {
        let s = serde_json::to_vec(m).map_err(std::io::Error::other)?;
        self.send_raw(w, &s)
    }
}

impl Opener {
    /// Decrypt the next chunk; fails on tampering, reordering or replay.
    pub fn open(&mut self, ct: &[u8]) -> Option<Vec<u8>> {
        let plain = self.c.decrypt(&counter_nonce(self.n), ct).ok()?;
        self.n += 1;
        Some(plain)
    }

    /// Read and decrypt one message. Any tampering, reordering or replay
    /// fails the tag check and ends the session.
    pub fn recv<T: DeserializeOwned>(&mut self, r: &mut impl BufRead) -> std::io::Result<T> {
        let mut line = String::new();
        let n = std::io::Read::take(&mut *r, 2 * MAX_LINE as u64).read_line(&mut line)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        let ct = unhex(line.trim_end()).ok_or_else(|| std::io::Error::other("bad frame"))?;
        let plain = self.open(&ct).ok_or_else(|| std::io::Error::other("message failed authentication"))?;
        // it came through whole, so it is only something newer than we know
        serde_json::from_slice(&plain).map_err(|e| std::io::Error::new(std::io::ErrorKind::Unsupported, e))
    }
}

/// Was this only a message we have never heard of? Then the line is still
/// good, and one can carry on without it.
pub fn is_news_to_us(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::Unsupported
}

pub use dtkeep::config_dir;

pub fn clean_text(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sign_verify() {
        let p = std::env::temp_dir().join(format!("dt-test-{}.key", nonce()));
        let id = Identity::load_or_create(&p).unwrap();
        let again = Identity::load_or_create(&p).unwrap();
        assert_eq!(id.public_hex(), again.public_hex());
        let m = login_msg("abc", "def", "e1", "e2");
        let sig = id.sign(&m);
        assert!(verify(&id.public_hex(), &m, &sig));
        assert!(!verify(&id.public_hex(), &login_msg("abc", "other", "e1", "e2"), &sig));
        // items: valid only for the key they were issued to
        let w = id.public_hex();
        let mut it = Item { kind: 2, name: "Pearl".into(), id: "01".into(), world: w.clone(), world_name: "W".into(), owner: "aa".into(), sig: String::new() };
        it.sig = id.sign(&item_msg(2, "Pearl", "01", &w, "W", "aa"));
        assert!(item_valid(&it));
        it.owner = "bb".into();
        assert!(!item_valid(&it));
        std::fs::remove_file(p).ok();
    }

    #[test]
    fn private_messages_and_backup() {
        let d = std::env::temp_dir();
        let (pa, pb, pc) = (d.join(format!("dt-a-{}", nonce())), d.join(format!("dt-b-{}", nonce())), d.join(format!("dt-c-{}", nonce())));
        let (a, b, c) = (Identity::load_or_create(&pa).unwrap(), Identity::load_or_create(&pb).unwrap(), Identity::load_or_create(&pc).unwrap());
        let sealed = pm_seal(&a, &b.public_hex(), "meet at the pond").unwrap();
        assert!(!sealed.contains("pond"));
        assert_eq!(pm_open(&b, &a.public_hex(), &sealed).unwrap().1, "meet at the pond");
        // bounced back at its sender, it must not open
        assert!(pm_open(&a, &b.public_hex(), &sealed).is_none());
        // a third key can't read it, and b can't be told it came from c
        assert!(pm_open(&c, &a.public_hex(), &sealed).is_none());
        assert!(pm_open(&b, &c.public_hex(), &sealed).is_none());
        let backup = a.export("correct horse", b"extra");
        assert!(Identity::import(&backup, "wrong").is_none());
        let (back, extra) = Identity::import(&backup, "correct horse").unwrap();
        assert_eq!(back.public_hex(), a.public_hex());
        assert_eq!(extra, b"extra");
        for p in [pa, pb, pc] {
            std::fs::remove_file(p).ok();
        }
    }

    #[test]
    fn sealed_session() {
        let (c, w) = (EphKey::new(), EphKey::new());
        let (cp, wp) = (c.public_hex(), w.public_hex());
        let (mut cs, mut co) = c.session(&cp, &wp, true).unwrap();
        let (mut ws, mut wo) = w.session(&cp, &wp, false).unwrap();
        let mut wire = Vec::new();
        cs.send(&mut wire, &C2S::Chat { text: "secret".into() }).unwrap();
        cs.send(&mut wire, &C2S::Take).unwrap();
        assert!(!String::from_utf8_lossy(&wire).contains("secret"));
        let mut r = &wire[..];
        assert!(matches!(wo.recv::<C2S>(&mut r).unwrap(), C2S::Chat { text } if text == "secret"));
        assert!(matches!(wo.recv::<C2S>(&mut r).unwrap(), C2S::Take));
        // a replayed line must be rejected
        let mut r = &wire[..];
        assert!(wo.recv::<C2S>(&mut r).is_err());
        let mut back = Vec::new();
        ws.send(&mut back, &S2C::Info { text: "hi".into() }).unwrap();
        assert!(matches!(co.recv::<S2C>(&mut &back[..]).unwrap(), S2C::Info { .. }));
    }
}
