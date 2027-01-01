//! Furniture: the pieces every client has, and the ones people make.
//!
//! A made piece is named by the hash of its description and picture, so
//! nobody can swap one for another, and one download serves every world.

use serde::{Deserialize, Serialize};

/// What a piece is like. Sizes are in tiles.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FurnDef {
    pub name: String,
    /// the floor it takes up
    pub w: i32,
    pub h: i32,
    /// how far the picture rises above that floor
    pub up: i32,
    pub is: Kind,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// can't be walked through
    Solid,
    /// can be sat (or lain) on
    Seat,
    /// lies flat, under everything
    Rug,
}

pub const W_MAX: i32 = 3;
pub const H_MAX: i32 = 3;
pub const UP_MAX: i32 = 1;
/// pictures have 16 pixels to a tile
pub const PX: i32 = 16;

impl FurnDef {
    pub fn ok(&self) -> bool {
        (1..=W_MAX).contains(&self.w) && (1..=H_MAX).contains(&self.h) && (0..=UP_MAX).contains(&self.up) && !self.name.trim().is_empty() && self.name.len() <= 40 && !self.name.chars().any(char::is_control)
    }
    /// Size of the picture in pixels.
    pub fn picture(&self) -> (i32, i32) {
        (self.w * PX, (self.h + self.up) * PX)
    }
    pub fn covers(&self, at: (i32, i32), x: i32, y: i32) -> bool {
        x >= at.0 && y >= at.1 && x < at.0 + self.w && y < at.1 + self.h
    }
}

/// A piece standing in a room; (x, y) is the top left tile of its floor.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Furn {
    pub id: u32,
    pub kind: String,
    pub x: i32,
    pub y: i32,
    /// mirrored left to right
    #[serde(default)]
    pub flip: bool,
}

/// A piece somebody made: RGB pixels as hex, with ff00ff see-through.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Made {
    pub def: FurnDef,
    pub pixels: String,
}

impl Made {
    pub fn ok(&self) -> bool {
        let (w, h) = self.def.picture();
        self.def.ok() && self.pixels.len() == (w * h * 6) as usize && self.pixels.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }
    pub fn id(&self) -> String {
        let d = &self.def;
        crate::sha256_hex(format!("dialtone-furniture-v1|{}|{}|{}|{}|{:?}|{}|{}", d.name.len(), d.w, d.h, d.up, d.is, d.name, self.pixels).as_bytes())
    }
}

pub const PIECES_MAX: usize = 400;
pub const MADE_MAX: usize = 400;
pub const MADE_PER_KEY: usize = 60;

use Kind::*;
/// (kind, name, w, h, up, what it is), in the order of the picture sheet.
pub const BUILTIN: [(&str, &str, i32, i32, i32, Kind); 102] = [
    ("chair", "Chair", 1, 1, 0, Seat),
    ("armchair", "Armchair", 1, 1, 0, Seat),
    ("sofa", "Sofa", 2, 1, 0, Seat),
    ("stool", "Stool", 1, 1, 0, Seat),
    ("bench", "Bench", 2, 1, 0, Seat),
    ("table", "Small table", 1, 1, 0, Solid),
    ("longtable", "Long table", 2, 1, 0, Solid),
    ("roundtable", "Round table", 2, 2, 0, Solid),
    ("computer", "Computer desk", 2, 1, 1, Solid),
    ("bookshelf", "Bookshelf", 2, 1, 1, Solid),
    ("bed", "Bed", 1, 2, 0, Seat),
    ("doublebed", "Double bed", 2, 2, 0, Seat),
    ("wardrobe", "Wardrobe", 1, 1, 1, Solid),
    ("drawers", "Drawers", 1, 1, 0, Solid),
    ("lamp", "Floor lamp", 1, 1, 1, Solid),
    ("plant", "Tall plant", 1, 1, 1, Solid),
    ("cactus", "Cactus", 1, 1, 0, Solid),
    ("rug", "Rug", 3, 2, 0, Rug),
    ("roundrug", "Round rug", 2, 2, 0, Rug),
    ("tv", "Television", 1, 1, 0, Solid),
    ("jukebox", "Jukebox", 1, 1, 1, Solid),
    ("fridge", "Fridge", 1, 1, 1, Solid),
    ("stove", "Stove", 1, 1, 0, Solid),
    ("sink", "Sink", 1, 1, 0, Solid),
    ("counter", "Counter", 1, 1, 0, Solid),
    ("fireplace", "Fireplace", 2, 1, 1, Solid),
    ("crate", "Crate", 1, 1, 0, Solid),
    ("barrel", "Barrel", 1, 1, 0, Solid),
    ("arcade", "Arcade cabinet", 1, 1, 1, Solid),
    ("rack", "Server rack", 1, 1, 1, Solid),
    ("workbench", "Workbench", 2, 1, 1, Solid),
    ("fountain", "Fountain", 2, 2, 0, Solid),
    ("fishtank", "Fish tank", 2, 1, 1, Solid),
    ("clock", "Grandfather clock", 1, 1, 1, Solid),
    ("chest", "Chest", 1, 1, 0, Solid),
    ("checkers", "Checkers table", 1, 1, 0, Solid),
    ("cabinet", "Filing cabinet", 1, 1, 1, Solid),
    ("calendar", "Calendar", 1, 1, 1, Solid),
    ("chess", "Chess table", 1, 1, 0, Solid),
    ("cards", "Card table", 1, 1, 0, Solid),
    ("easel", "Sketching easel", 1, 1, 1, Solid),
    ("streetlamp", "Street lamp", 1, 1, 1, Solid),
    ("campfire", "Campfire", 1, 1, 0, Solid),
    ("paving", "Paving", 3, 3, 0, Rug),
    ("dial", "Dial in the paving", 3, 3, 0, Rug),
    ("homeboard", "Board of homes", 2, 1, 1, Solid),
    ("mapboard", "Board with a map", 2, 1, 1, Solid),
    ("phonebox", "Phone box", 1, 1, 1, Solid),
    ("todo", "To-do board", 2, 1, 1, Solid),
    ("poll", "Poll", 1, 1, 1, Solid),
    ("noticeboard", "Noticeboard", 2, 1, 1, Solid),
    ("eventboard", "What's on", 2, 1, 1, Solid),
    ("guestbook", "Guestbook", 1, 1, 0, Solid),
    ("swapshelf", "Swap shelf", 2, 1, 1, Solid),
    ("frame", "Picture frame", 2, 1, 1, Rug),
    ("safe", "Safe", 1, 1, 1, Solid),
    ("fileshelf", "Shelf with files", 2, 1, 1, Solid),
    ("lever", "Lever", 1, 1, 0, Solid),
    ("pushbutton", "Button", 1, 1, 0, Solid),
    ("plate", "Floor plate", 1, 1, 0, Rug),
    ("signallamp", "Signal lamp", 1, 1, 1, Solid),
    ("sounder", "Sounder", 1, 1, 0, Solid),
    ("gate", "Gate", 1, 1, 1, Solid),
    ("hiddendoor", "Hidden door", 2, 1, 1, Solid),
    ("secretwall", "Secret wall", 1, 1, 0, Solid),
    ("bigscreen", "Big screen", 3, 1, 1, Solid),
    ("shopcounter", "Shop counter", 2, 1, 1, Solid),
    ("showcase", "Museum case", 2, 1, 1, Solid),
    // the seasons: spring, summer, autumn, winter
    ("cherrytree", "Cherry tree", 2, 1, 1, Solid),
    ("tulips", "Box of tulips", 2, 1, 0, Solid),
    ("eggs", "Painted eggs", 1, 1, 0, Solid),
    ("birdhouse", "Birdhouse", 1, 1, 1, Solid),
    ("picnic", "Picnic blanket", 3, 2, 0, Rug),
    ("wateringcan", "Watering can", 1, 1, 0, Solid),
    ("bunny", "Chocolate rabbit", 1, 1, 0, Solid),
    ("swing", "Garden swing", 2, 1, 1, Seat),
    ("deckchair", "Deck chair", 1, 1, 1, Seat),
    ("parasol", "Beach umbrella", 2, 1, 1, Solid),
    ("pool", "Paddling pool", 2, 2, 0, Seat),
    ("barbecue", "Barbecue", 1, 1, 1, Solid),
    ("icecream", "Ice cream cart", 2, 1, 1, Solid),
    ("surfboard", "Surfboard", 1, 1, 1, Solid),
    ("towel", "Beach towel", 1, 2, 0, Seat),
    ("sandcastle", "Sand castle", 1, 1, 0, Solid),
    ("mapletree", "Maple tree", 2, 1, 1, Solid),
    ("pumpkin", "Carved pumpkin", 1, 1, 0, Solid),
    ("scarecrow", "Scarecrow", 1, 1, 1, Solid),
    ("hay", "Bale of hay", 1, 1, 0, Seat),
    ("leaves", "Heap of leaves", 2, 2, 0, Rug),
    ("cauldron", "Cauldron", 1, 1, 0, Solid),
    ("gravestone", "Cardboard grave", 1, 1, 0, Solid),
    ("feast", "Harvest table", 3, 1, 0, Solid),
    ("fir", "Tree with lights", 2, 1, 1, Solid),
    ("presents", "Presents", 1, 1, 0, Solid),
    ("snowman", "Snowman", 1, 1, 1, Solid),
    ("sleigh", "Sleigh", 2, 1, 1, Seat),
    ("lights", "String of lights", 3, 1, 1, Rug),
    ("stockings", "Stockings", 2, 1, 1, Rug),
    ("ninecandles", "Nine candles", 1, 1, 0, Solid),
    ("lanterns", "Paper lanterns", 2, 1, 1, Rug),
    ("ice", "Ice to skate on", 3, 3, 0, Rug),
    ("rockets", "Box of rockets", 1, 1, 0, Solid),
];
/// where the pieces for the seasons begin, and how many each has
pub const SEASONAL: usize = 68;
pub const SEASONS: [(&str, usize); 4] = [("spring", 8), ("summer", 8), ("autumn", 8), ("winter", 10)];
/// The season a piece is for, if it is for one.
pub fn season(kind: &str) -> Option<&'static str> {
    let mut i = BUILTIN.iter().position(|b| b.0 == kind)?.checked_sub(SEASONAL)?;
    SEASONS.iter().find(|s| if i < s.1 { true } else { i -= s.1; false }).map(|s| s.0)
}

/// Pieces that look different while they are on; their pictures come after
/// all others.
pub const LIT: [&str; 9] = ["lever", "pushbutton", "plate", "signallamp", "sounder", "gate", "hiddendoor", "secretwall", "bigscreen"];

pub fn builtin(kind: &str) -> Option<FurnDef> {
    BUILTIN.iter().find(|b| b.0 == kind).map(|b| FurnDef { name: b.1.into(), w: b.2, h: b.3, up: b.4, is: b.5 })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pieces() {
        for b in BUILTIN {
            assert!(builtin(b.0).unwrap().ok(), "{}", b.0);
        }
        assert_eq!(SEASONAL + SEASONS.iter().map(|s| s.1).sum::<usize>(), BUILTIN.len());
        assert_eq!(["frame", "cherrytree", "swing", "deckchair", "feast", "fir", "rockets", "nothing"].map(season), [None, Some("spring"), Some("spring"), Some("summer"), Some("autumn"), Some("winter"), Some("winter"), None]);
        let names: std::collections::HashSet<_> = BUILTIN.iter().map(|b| b.0).collect();
        assert_eq!(names.len(), BUILTIN.len());
        let mut m = Made { def: FurnDef { name: "Box".into(), w: 1, h: 1, up: 0, is: Solid }, pixels: "ff00ff".repeat(256) };
        assert!(m.ok());
        let id = m.id();
        m.def.is = Seat;
        assert_ne!(m.id(), id);
        m.def.up = 1;
        assert!(!m.ok());
        m.def = FurnDef { w: 1000, ..m.def };
        assert!(!m.ok());
    }
}
