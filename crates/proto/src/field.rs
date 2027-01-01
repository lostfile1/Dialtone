//! What there is to do out on the land: fish, dig and grow things. The
//! world decides what comes of it, so nobody can make things up.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Fish,
    Dug,
    Crop,
    Seed,
    /// cooked on a stove (cook)
    Meal,
}
use Group::*;

/// Where and when a fish bites.
pub const FRESH: u8 = 1;
pub const SEA: u8 = 2;
pub const DAY: u8 = 4;
pub const NIGHT: u8 = 8;
pub const RAIN: u8 = 16;
const ANY: u8 = FRESH | SEA | DAY | NIGHT;

/// (its name, what it is, how often it comes up, when; for a fish the
/// shortest and longest in centimetres, for a crop the hours it takes)
pub const THINGS: [(&str, Group, u32, u8, (u32, u32)); 43] = [
    ("Minnow", Fish, 30, FRESH | DAY | NIGHT, (4, 11)),
    ("Perch", Fish, 24, FRESH | DAY | NIGHT, (14, 42)),
    ("Carp", Fish, 16, FRESH | DAY | NIGHT, (28, 95)),
    ("Trout", Fish, 12, FRESH | DAY, (22, 78)),
    ("Catfish", Fish, 10, FRESH | NIGHT, (40, 180)),
    ("Eel", Fish, 14, ANY | RAIN, (35, 130)),
    ("Herring", Fish, 30, SEA | DAY | NIGHT, (15, 38)),
    ("Mackerel", Fish, 22, SEA | DAY | NIGHT, (22, 60)),
    ("Cod", Fish, 14, SEA | DAY | NIGHT, (40, 150)),
    ("Swordfish", Fish, 3, SEA | DAY, (120, 420)),
    ("Moonfish", Fish, 2, FRESH | SEA | NIGHT, (30, 90)),
    ("Old boot", Fish, 5, ANY, (26, 31)),
    ("Arrowhead", Dug, 18, 0, (0, 0)),
    ("Clay pot", Dug, 16, 0, (0, 0)),
    ("Old coin", Dug, 16, 0, (0, 0)),
    ("Glass bottle", Dug, 14, 0, (0, 0)),
    ("Rusty key", Dug, 12, 0, (0, 0)),
    ("Fossil", Dug, 9, 0, (0, 0)),
    ("Cassette", Dug, 9, 0, (0, 0)),
    ("Floppy disk", Dug, 9, 0, (0, 0)),
    ("Rotary dial", Dug, 5, 0, (0, 0)),
    ("Modem", Dug, 4, 0, (0, 0)),
    ("Silver ring", Dug, 3, 0, (0, 0)),
    ("Golden handset", Dug, 1, 0, (0, 0)),
    ("Tulip", Crop, 0, 0, (4, 0)),
    ("Bluebell", Crop, 0, 0, (8, 0)),
    ("Tomato", Crop, 0, 0, (12, 0)),
    ("Sunflower", Crop, 0, 0, (24, 0)),
    ("Pumpkin", Crop, 0, 0, (48, 0)),
    ("Telephone tree", Crop, 0, 0, (96, 0)),
    ("Tulip bulb", Seed, 20, 0, (0, 0)),
    ("Bluebell bulb", Seed, 16, 0, (0, 0)),
    ("Tomato seed", Seed, 16, 0, (0, 0)),
    ("Sunflower seed", Seed, 12, 0, (0, 0)),
    ("Pumpkin seed", Seed, 8, 0, (0, 0)),
    ("Odd seed", Seed, 2, 0, (0, 0)),
    ("Fried perch", Meal, 0, 0, (0, 0)),
    ("Fish soup", Meal, 0, 0, (0, 0)),
    ("Smoked eel", Meal, 0, 0, (0, 0)),
    ("Fish pie", Meal, 0, 0, (0, 0)),
    ("Tomato salad", Meal, 0, 0, (0, 0)),
    ("Pumpkin pie", Meal, 0, 0, (0, 0)),
    ("Swordfish supper", Meal, 0, 0, (0, 0)),
];
pub const CROPS: u8 = 24;
pub const SEEDS: u8 = 30;
/// a stage of growth more than this and it is ripe
pub const RIPE: u8 = 3;

pub fn group(what: u8) -> Option<Group> {
    THINGS.get(what as usize).map(|t| t.1)
}
/// What kind of item it is when it is one.
pub fn item_kind(what: u8) -> Option<u8> {
    match group(what)? {
        Fish => Some(crate::KIND_FISH),
        Dug => Some(crate::KIND_FIND),
        Crop => Some(crate::KIND_CROP),
        Seed => None,
        Meal => Some(crate::KIND_MEAL),
    }
}

/// Something growing, as others see it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Plant {
    pub x: i32,
    pub y: i32,
    /// which crop, as an index of THINGS
    pub what: u8,
    /// 0 to RIPE
    pub stage: u8,
    pub by: String,
    pub mine: bool,
    /// it could do with some water
    pub dry: bool,
}

/// A line of somebody's book of finds.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Find {
    pub what: u8,
    /// how many they have now, and ever had
    pub n: u32,
    pub ever: u32,
    /// the longest, for a fish
    pub best: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Act {
    /// Throw a line into the water beside us, and pull it in.
    Cast,
    Reel,
    Dig,
    /// Put a seed in the ground where we stand.
    Plant { what: u8 },
    /// Water a plant beside us, or pick it if it is ripe.
    Tend,
    Book,
    /// Make one of our finds an item, to hold or to give.
    Take { what: u8 },
    /// Cook a meal at the stove beside us.
    Cook { meal: u8 },
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum News {
    /// All that grows and all that is to be dug up near us.
    Near { plants: Vec<Plant>, marks: Vec<(i32, i32)> },
    Plant { plant: Plant },
    Gone { x: i32, y: i32 },
    /// Someone fishes, there; or no longer.
    Line { id: u32, at: Option<(i32, i32)> },
    /// There is something on our line: now!
    Bite,
    Got { what: u8, size: u32, first: bool, best: bool },
    Book { finds: Vec<Find> },
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn things_are_in_order() {
        for (i, t) in THINGS.iter().enumerate() {
            let g = match i { 0..=11 => Fish, 12..=23 => Dug, 24..=29 => Crop, 30..=35 => Seed, _ => Meal };
            assert_eq!(t.1, g, "{}", t.0);
            assert!(t.0.len() <= 40);
            assert!(g != Fish || t.3 & (FRESH | SEA) > 0 && t.3 & (DAY | NIGHT) > 0 && t.4 .0 < t.4 .1);
            assert!(g != Crop || t.4 .0 > 0);
        }
        assert_eq!((item_kind(0), item_kind(30), item_kind(99)), (Some(crate::KIND_FISH), None, None));
        // something can always be caught
        for at in [FRESH, SEA] {
            for t in [DAY, NIGHT] {
                assert!(THINGS.iter().filter(|x| x.1 == Fish && x.3 & at > 0 && x.3 & t > 0 && x.3 & RAIN == 0).count() > 3);
            }
        }
    }
}
