//! A world as a directory of people's homes, and the houses that stand for
//! them on its map.

use serde::{Deserialize, Serialize};

pub const HOUSE_W: i32 = 7;
pub const HOUSE_H: i32 = 5;
/// which tile of the bottom row the door is
pub const HOUSE_DOOR: i32 = 3;
/// rooms inside a home, besides its first
pub const ROOMS_EACH: usize = 32;
pub const NAME_MAX: usize = 20;
pub const ABOUT_MAX: usize = 80;

/// (what it is called, its colour, its shade)
pub const WALLS: [(&str, u32, u32); 6] = [("brick", 0xb0604c, 0x7c3c30), ("white", 0xe8e2d0, 0xb8b09a), ("yellow", 0xe0b860, 0xac8638), ("blue", 0x6c94c0, 0x476a94), ("green", 0x7ea874, 0x557c50), ("rose", 0xd49098, 0xa4626c)];
pub const ROOFS: [(&str, u32, u32); 6] = [("red", 0xa83c34, 0x742420), ("slate", 0x56607a, 0x363e54), ("teal", 0x2c8484, 0x1a5858), ("brown", 0x7c5434, 0x523420), ("violet", 0x6c4aa4, 0x482e74), ("moss", 0x5c7c3c, 0x3c5426)];

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub enum Who {
    /// in the list, and open to everyone
    #[default]
    Public,
    /// only for those its owner chose
    Friends,
    /// not in the list; whoever has its address can come
    Hidden,
}

/// A house as it stands on the map; (x, y) is its top left tile.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct House {
    /// the room its door leads to
    pub room: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub door: i32,
    pub walls: u8,
    pub roof: u8,
    /// someone is in
    #[serde(default)]
    pub lit: bool,
}

impl House {
    pub fn ok(&self) -> bool {
        (3..=16).contains(&self.w) && (3..=12).contains(&self.h) && (0..self.w).contains(&self.door)
    }
    pub fn covers(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

/// What can be chosen about a home.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Plan {
    pub name: String,
    pub about: String,
    pub who: Who,
    pub house: bool,
    pub walls: u8,
    pub roof: u8,
    /// what a new one starts as, of STARTS
    #[serde(default)]
    pub like: u8,
}

/// What a new home can start as.
pub const STARTS: [&str; 7] = ["a living room", "an empty room", "a shop", "a library", "an arcade", "an office", "a studio"];

/// A line of the directory.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Card {
    pub name: String,
    /// whose it is; empty for a room of the world itself
    pub by: String,
    pub key: String,
    pub about: String,
    pub who: Who,
    pub here: u32,
    pub rooms: Vec<String>,
    /// when its owner was last there, and when it was made
    pub seen: u64,
    pub made: u64,
    pub mine: bool,
    /// it has a page to read
    #[serde(default)]
    pub page: bool,
}

/// A name as it is written in an address: small letters, digits and dashes.
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if c != '\'' && !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(NAME_MAX).collect::<String>().trim_end_matches('-').into()
}

/// Why this can't be the name of a home, if it can't.
pub fn bad_name(s: &str) -> Option<&'static str> {
    if s != slug(s) || s.chars().count() < 2 {
        return Some("A name is 2 to 20 small letters, digits and dashes.");
    }
    // in an address it would look like a world's key
    if s.len() >= 16 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Some("That looks too much like a key. Choose another name.");
    }
    matches!(s, "main" | "outside" | "start" | "home" | "homes" | "new" | "remove").then_some("That name is taken by the world itself.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        assert_eq!([slug("Mira's  Place!"), slug("--A--b"), slug("Žofie 2"), slug("...")], ["miras-place", "a-b", "žofie-2", ""]);
        assert!(bad_name("mira").is_none() && bad_name("m").is_some() && bad_name("Mira").is_some() && bad_name("a b").is_some() && bad_name("main").is_some());
        assert!(bad_name("deadbeefdeadbeef").is_some() && bad_name("deadbeef").is_none());
        assert_eq!(slug(&"long name ".repeat(9)).chars().count(), 19);
    }
}
