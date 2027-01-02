//! Ranks: what people in a world may do, and what stands before their names.

use serde::{Deserialize, Serialize};

/// What stands before somebody's name.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Badge {
    pub text: String,
    /// into COLORS
    pub color: u8,
}
pub const COLORS: [(&str, u32); 9] = [("red", 0xb82c2c), ("orange", 0xb85a10), ("gold", 0x8a6a00), ("green", 0x2a7a30), ("teal", 0x10757a), ("blue", 0x2a54b8), ("violet", 0x6a3cb0), ("pink", 0xb82c80), ("grey", 0x606060)];
pub const PREFIX_MAX: usize = 12;
pub const NAME_MAX: usize = 16;

impl Badge {
    pub fn rgb(&self) -> u32 {
        COLORS[self.color as usize % COLORS.len()].1
    }
    /// Fit to show, whoever sent it.
    pub fn plain(&self) -> String {
        prefix(&self.text)
    }
}
/// A prefix without what would make it look like something else.
pub fn prefix(s: &str) -> String {
    crate::clean_text(s, 200).chars().filter(|c| !matches!(c, '[' | ']' | '<' | '>' | '#')).collect::<String>().trim().chars().take(PREFIX_MAX).collect()
}

/// A word for each thing one can be allowed, and what it means.
pub const MAY: [(&str, &str); 14] = [
    ("outside", "change the world outside"),
    ("rooms", "build in the world's own rooms"),
    ("places", "make rooms, places and portals"),
    ("home", "make a home"),
    ("files", "drop files anywhere"),
    ("storage", "keep files on the server"),
    ("clubs", "start clubs"),
    ("items", "make items to take"),
    ("sky", "set the time, the weather and the season"),
    ("warp", "go anywhere at once"),
    ("announce", "tell everyone something"),
    ("order", "mute and put people out"),
    ("ban", "ban people"),
    ("ranks", "give the ranks below theirs"),
];

/// A rank, as shown to someone.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct View {
    pub name: String,
    pub badge: Badge,
    pub may: Vec<String>,
    /// who has it: their key and what they were last called
    pub people: Vec<(String, String)>,
    /// may the one who asks give it?
    pub give: bool,
}
