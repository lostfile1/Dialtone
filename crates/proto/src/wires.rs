//! Pieces that react: levers, buttons and plates work lamps, sounders and
//! ways through, once whoever builds there has connected them.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Gadget {
    /// stays as it was put
    Lever,
    /// on for a few seconds
    Button,
    /// on while somebody stands there
    Plate,
    Lamp,
    /// makes a sound when it goes on
    Sounder,
    /// solid, but not while it is on
    Way,
}
use Gadget::*;

pub const GADGETS: [(&str, Gadget); 8] = [("lever", Lever), ("pushbutton", Button), ("plate", Plate), ("signallamp", Lamp), ("sounder", Sounder), ("gate", Way), ("hiddendoor", Way), ("secretwall", Way)];

pub fn gadget(kind: &str) -> Option<Gadget> {
    GADGETS.iter().find(|g| g.0 == kind).map(|g| g.1)
}
impl Gadget {
    /// Does it start things, rather than follow others?
    pub fn starts(self) -> bool {
        matches!(self, Lever | Button | Plate)
    }
}

/// what a sounder can sound like
pub const SOUNDS: [&str; 8] = ["bell", "knock", "creak", "thunder", "wind", "magic", "beep", "door"];
pub const LINKS_MAX: usize = 400;

/// How a piece behaves.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
pub struct How {
    /// only when all that is connected to it is on, not any of it
    #[serde(default)]
    pub all: bool,
    /// the other way round: on while they are off
    #[serde(default)]
    pub not: bool,
    #[serde(default)]
    pub sound: u8,
    /// a lever that falls back once nobody is in the room
    #[serde(default)]
    pub back: bool,
}
