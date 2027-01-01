//! A contest that the owner of a world starts: who catches the biggest
//! fish in so many minutes, or who is first at the flag.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Fish,
    Race,
}

/// How one stands, for everyone to see.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Now {
    pub kind: Kind,
    /// for the first; the second gets half, the third a quarter
    pub prize: u32,
    /// seconds still to go, or until it is called off
    pub left: u32,
    /// a race waits for its start
    pub going: bool,
    /// where the flag stands: room, x and y
    pub flag: Option<(String, i32, i32)>,
    /// the best so far: who, and centimetres or their place
    pub top: Vec<(String, u32)>,
}

/// What the first three get.
pub fn share(prize: u32, place: usize) -> u32 {
    match place {
        0 => prize,
        1 => prize / 2,
        2 => prize / 4,
        _ => 0,
    }
}
