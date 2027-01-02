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
use crate::sky::{Season, Weather};
use Season::*;

/// The seasons in which a fish bites; those that aren't here bite all year.
/// Every one of them bites in two seasons or more, but for the swordfish.
const BITES: [(&str, &[Season]); 7] = [
    ("Carp", &[Spring, Summer, Autumn]),
    ("Trout", &[Spring, Autumn, Winter]),
    ("Catfish", &[Summer, Autumn]),
    ("Eel", &[Spring, Summer, Autumn]),
    ("Mackerel", &[Spring, Summer]),
    ("Cod", &[Autumn, Winter]),
    ("Swordfish", &[Summer]),
];
/// The season in which something grows twice as fast; in winter all else
/// takes twice as long.
const GROWS: [(&str, Season); 5] = [("Tulip", Spring), ("Bluebell", Spring), ("Tomato", Summer), ("Sunflower", Summer), ("Pumpkin", Autumn)];

pub fn bites_in(what: u8, s: Season) -> bool {
    let name = THINGS.get(what as usize).map_or("", |t| t.0);
    BITES.iter().find(|b| b.0 == name).is_none_or(|b| b.1.contains(&s))
}
/// How often a fish comes up in this weather, from how often it does:
/// fog brings the rare ones twice as often, snow the trout and the cod.
pub fn bites_with(what: u8, often: u32, w: Weather) -> u32 {
    let name = THINGS.get(what as usize).map_or("", |t| t.0);
    match w {
        Weather::Fog if often <= 5 => often * 2,
        Weather::Snow if name == "Trout" || name == "Cod" => often * 2,
        _ => often,
    }
}
/// Its best season, if it has one.
pub fn grows_in(what: u8) -> Option<Season> {
    let name = THINGS.get(what as usize).map_or("", |t| t.0);
    GROWS.iter().find(|g| g.0 == name).map(|g| g.1)
}
/// Twice as fast, as always, or half as fast: 4, 2 or 1.
pub fn grows_at(what: u8, s: Season) -> u32 {
    match grows_in(what) {
        Some(best) if best == s => 4,
        Some(_) if s == Winter => 1,
        _ => 2,
    }
}
/// What a season and its weather do, in a few words.
pub fn almanac(s: Season, w: Weather) -> String {
    let fish: Vec<&str> = BITES.iter().filter(|b| b.1.contains(&s)).map(|b| b.0).collect();
    let away: Vec<&str> = BITES.iter().filter(|b| !b.1.contains(&s)).map(|b| b.0).collect();
    let best: Vec<&str> = GROWS.iter().filter(|g| g.1 == s).map(|g| g.0).collect();
    let mut t = format!("It is {}. In season: {}.", s.name(), fish.join(", ").to_lowercase());
    if !away.is_empty() {
        t += &format!(" Not biting: {}.", away.join(", ").to_lowercase());
    }
    t += &match (best.is_empty(), s) {
        (false, _) => format!(" Growing twice as fast: {}.", best.join(", ").to_lowercase()),
        (true, Winter) => " Everything but the telephone tree grows half as fast.".to_string(),
        _ => String::new(),
    };
    t + match w {
        Weather::Rain => " The rain waters what is planted, and the eel bites.",
        Weather::Fog => " In the fog the rare fish bite twice as often.",
        Weather::Snow => " In the snow trout and cod bite twice as often.",
        Weather::Clear => "",
    }
}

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
    fn seasons_and_weather() {
        let id = |n: &str| THINGS.iter().position(|t| t.0 == n).unwrap() as u8;
        // every name in the tables is a thing, and every fish bites in some season
        assert!(BITES.iter().all(|b| THINGS[id(b.0) as usize].1 == Fish) && GROWS.iter().all(|g| THINGS[id(g.0) as usize].1 == Crop));
        assert!(BITES.iter().all(|b| !b.1.is_empty()));
        assert_eq!([bites_in(id("Cod"), Winter), bites_in(id("Cod"), Summer), bites_in(id("Minnow"), Winter), bites_in(id("Swordfish"), Summer)], [true, false, true, true]);
        assert_eq!([grows_at(id("Tulip"), Spring), grows_at(id("Tulip"), Summer), grows_at(id("Tulip"), Winter), grows_at(id("Telephone tree"), Winter)], [4, 2, 1, 2]);
        assert_eq!([bites_with(id("Moonfish"), 2, Weather::Fog), bites_with(id("Perch"), 24, Weather::Fog), bites_with(id("Cod"), 14, Weather::Snow), bites_with(id("Cod"), 14, Weather::Rain)], [4, 24, 28, 14]);
        assert!(almanac(Autumn, Weather::Clear).contains("Growing twice as fast: pumpkin."));
        assert_eq!(Season::on(0), Winter);
        assert_eq!([Season::on(100), Season::on(200), Season::on(300), Season::on(350)], [Spring, Summer, Autumn, Winter]);
    }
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
