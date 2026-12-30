//! Big screens in rooms: somebody shows their desktop, a window or a picture,
//! and those in the room can watch.
//!
//! A picture is cut into tiles. Each time one changes it gets the next
//! number, and those who watch ask for all that is newer than what they have.
//! So a slow line only means fewer pictures, never a longer wait.

use serde::{Deserialize, Serialize};

pub const TILE_W: usize = 160;
pub const TILE_H: usize = 90;
pub const W_MAX: usize = 1280;
pub const H_MAX: usize = 720;
/// a tile as it is sent, in hex
pub const TILE_MAX: usize = 100_000;
/// all that goes in one message
pub const PART_MAX: usize = 700_000;

pub fn tiles(w: usize, h: usize) -> usize {
    w.div_ceil(TILE_W) * h.div_ceil(TILE_H)
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Ask {
    /// All that is newer than this of the picture we have, or all of another
    /// one. Answered when there is some, or after a moment.
    Watch { pass: String, id: u64, after: u64 },
    /// Tiles that have changed: which, and a JPEG or PNG. With `fresh` it is
    /// a new picture. Without any it only says that we still show it.
    Show { pass: String, w: usize, h: usize, fresh: bool, tiles: Vec<(u16, String)> },
    Stop { pass: String },
    /// May others here show something too?
    Open { pass: String, on: bool },
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Reply {
    No { why: String },
    Done,
    /// It is shown, and so many watch.
    Shown { watch: u32 },
    /// `show`: may we? `runs`: may we say who may?
    Now { by: Option<String>, mine: bool, show: bool, runs: bool, open: bool, id: u64, w: usize, h: usize, upto: u64, tiles: Vec<(u16, String)> },
}
