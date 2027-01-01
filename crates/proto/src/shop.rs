//! Coins: every world has its own, and counts them itself. One earns them
//! by selling what one found and grew, and by playing; and furniture that
//! someone made can be for sale.

use crate::field::{Group, THINGS};
use serde::{Deserialize, Serialize};

pub const PRICE_MAX: u32 = 9_999;
/// for a game that was won against somebody, against the computer, and for
/// a good one at the arcade; and what games bring in a day at most
pub const WON: u32 = 8;
pub const BEAT_IT: u32 = 3;
pub const ARCADE: u32 = 5;
pub const DAILY: u32 = 50;

/// What a find sells for. Seeds are for planting.
pub fn worth(what: u8) -> Option<u32> {
    let (_, g, often, _, (a, _)) = THINGS.get(what as usize)?;
    match g {
        // an old boot is an old boot
        Group::Fish if what == 11 => Some(1),
        Group::Fish | Group::Dug => Some((60 / (*often).max(1)).max(2)),
        Group::Crop => Some(2 + *a * 3 / 5),
        Group::Seed => None,
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Good {
    pub kind: String,
    pub name: String,
    pub by: String,
    pub price: u32,
    pub sold: u32,
    pub mine: bool,
    /// we have bought it
    pub have: bool,
    /// how many are still to be had, where the owner said so
    #[serde(default)]
    pub left: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Ask {
    /// How much have we?
    Purse,
    /// What is for sale at this counter, or in all of the world?
    Goods { piece: Option<u32> },
    /// Ask this much for something we made; nothing gives it away again.
    Price { kind: String, coins: u32 },
    Buy { kind: String },
    /// Give coins to someone here.
    Pay { to: u32, coins: u32 },
    /// Sell so many of a find.
    Sell { what: u8, n: u32 },
    /// Who has the most here.
    Top,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum News {
    Purse { coins: u64 },
    /// `whose`: the counter's, or empty for all there is
    Goods { piece: Option<u32>, whose: String, goods: Vec<Good> },
    /// What things to wear and ride cost here (wear), and which we have.
    Wear { prices: Vec<(String, u32, Option<u32>)>, have: Vec<String> },
    /// The most coins, the biggest fish (who, which, cm) and the most games won.
    Top { coins: Vec<(String, u64)>, fish: Vec<(String, String, u32)>, wins: Vec<(String, u32)> },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::{CROPS, SEEDS};
    #[test]
    fn rare_things_are_worth_more() {
        let w = |n: &str| worth(THINGS.iter().position(|t| t.0 == n).unwrap() as u8);
        assert_eq!([w("Minnow"), w("Swordfish"), w("Moonfish"), w("Old boot"), w("Golden handset"), w("Tulip"), w("Telephone tree"), w("Odd seed")], [Some(2), Some(20), Some(30), Some(1), Some(60), Some(4), Some(59), None]);
        assert!((0..SEEDS).all(|i| worth(i).is_some()) && worth(200).is_none() && CROPS < SEEDS);
    }
}
