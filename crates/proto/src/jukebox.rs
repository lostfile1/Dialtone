//! The jukebox: what a room is listening to. The world keeps the time and
//! the queue; each visitor's own computer makes the sound.

use serde::{Deserialize, Serialize};

/// The tunes every client has: id, name, length in milliseconds.
pub const TUNES: [(&str, &str, u32); 5] = [
    ("dialup", "Dial Up", 64_000),
    ("teal", "Teal Evening", 73_846),
    ("market", "Night Market", 73_846),
    ("waltz", "Packet Waltz", 76_800),
    ("boiler", "Boiler Room", 60_952),
];

pub const QUEUE_MAX: usize = 20;
/// how many one person may have waiting
pub const QUEUE_PER_KEY: usize = 4;
pub const TRACKS_MAX: usize = 100;
/// longest song, in milliseconds
pub const LEN_MAX: u32 = 20 * 60 * 1000;

/// A song somebody has put into a world.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Track {
    /// SHA-256 of the file, or the id of a built-in tune
    pub id: String,
    pub name: String,
    pub len_ms: u32,
    /// who brought it
    #[serde(default)]
    pub by: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Playing {
    pub track: Track,
    /// how far in it is as this is sent
    pub at_ms: u32,
    /// who chose it
    pub by: String,
}

pub fn builtin(id: &str) -> Option<Track> {
    TUNES.iter().find(|t| t.0 == id).map(|t| Track { id: t.0.into(), name: t.1.into(), len_ms: t.2, by: String::new() })
}

/// Does this look like the start of a sound file we can play?
pub fn sounds_like_music(b: &[u8]) -> bool {
    b.starts_with(b"OggS") || b.starts_with(b"ID3") || b.starts_with(b"fLaC") || (b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WAVE")) || (b.len() > 2 && b[0] == 0xff && b[1] & 0xe0 == 0xe0)
}
