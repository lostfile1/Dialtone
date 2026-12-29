//! A shelf to swap how one's desktop looks: themes, pointers and icons that
//! people leave for others to take. And frames for pictures.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Theme,
    Cursor,
    Icon,
    Picture,
}
impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Theme => "theme",
            Kind::Cursor => "cursor",
            Kind::Icon => "icon",
            Kind::Picture => "picture",
        }
    }
    /// bytes in one, at most; a message has to hold twice as many letters
    pub fn most(self) -> usize {
        match self {
            Kind::Theme => 4_000,
            Kind::Cursor => 250_000,
            Kind::Icon => 100_000,
            Kind::Picture => 400_000,
        }
    }
}
/// on one shelf
pub const EACH: usize = 30;
pub const NAME_MAX: usize = 60;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Thing {
    /// SHA-256 of what is in it
    pub id: String,
    /// the name of its file
    pub name: String,
    pub kind: Kind,
    pub by: String,
    pub size: u32,
    /// how many have taken it
    pub taken: u32,
    /// a few of its colours, to show what it is like
    pub tint: Vec<u32>,
    /// may we take it away?
    pub mine: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct View {
    pub piece: u32,
    /// a frame, for one picture
    pub frame: bool,
    /// may we put something there?
    pub can: bool,
    pub things: Vec<Thing>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Act {
    Look,
    Leave,
    /// `data` is hex
    Put { name: String, kind: Kind, data: String, tint: Vec<u32> },
    Take { id: String },
    Remove { id: String },
}

/// A picture that hangs in a room.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Hung {
    pub piece: u32,
    pub id: String,
    pub name: String,
    pub by: String,
}

/// Does this begin the way such a file does? What is in it is for whoever
/// opens it to check.
pub fn looks_right(kind: Kind, b: &[u8]) -> bool {
    let png = b.starts_with(b"\x89PNG\r\n\x1a\n");
    let jpeg = b.starts_with(&[0xff, 0xd8, 0xff]);
    let ico = b.starts_with(&[0, 0, 1, 0]) || b.starts_with(&[0, 0, 2, 0]);
    b.len() <= kind.most() && !b.is_empty() && match kind {
        Kind::Theme => std::str::from_utf8(b).is_ok_and(|t| t.lines().filter(|l| l.contains("=#")).count() >= 4 && !t.contains('\0')),
        Kind::Cursor => png || ico || b.starts_with(b"Xcur") || b.starts_with(b"RIFF") && b.get(8..12) == Some(b"ACON"),
        Kind::Icon => png || jpeg || ico || std::str::from_utf8(b).is_ok_and(|t| t.contains("<svg") || t.contains("XPM")),
        Kind::Picture => png || jpeg,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_goes_on_a_shelf() {
        let t = b"# x\ndesk=#111111\ntitle=#222222\npaper=#ffffff\nink=#000000\n";
        assert!(looks_right(Kind::Theme, t) && !looks_right(Kind::Theme, b"hello") && !looks_right(Kind::Cursor, t));
        assert!(looks_right(Kind::Picture, b"\x89PNG\r\n\x1a\nx") && !looks_right(Kind::Picture, b"<svg>") && looks_right(Kind::Icon, b"<svg>") && looks_right(Kind::Cursor, b"RIFF\0\0\0\0ACON"));
        assert!(!looks_right(Kind::Theme, &t.repeat(100)));
        // the biggest still fits in a message, twice over in hex and in its envelope
        assert!([Kind::Theme, Kind::Cursor, Kind::Icon, Kind::Picture].iter().all(|k| k.most() * 2 + 4000 < crate::MAX_LINE));
    }
}
