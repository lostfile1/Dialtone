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
        // twice what went in, and a little for the work
        Group::Meal => Some(crate::cook::recipe(what)?.iter().map(|(w, n)| worth(*w).unwrap_or(0) * n).sum::<u32>() * 2 + 3),
    }
}

/// An item up for auction.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Lot {
    pub id: u32,
    pub kind: u8,
    pub name: String,
    pub by: String,
    /// the highest bid, or where bidding starts
    pub bid: u32,
    pub bidder: String,
    /// seconds until it ends
    pub left: u32,
    pub mine: bool,
    /// the highest bid is ours
    pub ours: bool,
}
pub const LOTS_MAX: usize = 60;
pub const LOTS_EACH: usize = 3;
/// What the next bid has to be at least.
pub fn next_bid(l: &Lot) -> u32 {
    if l.bidder.is_empty() { l.bid.max(1) } else { l.bid + (l.bid / 10).max(1) }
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
    /// What the museum has, and give it one of ours that it lacks.
    Museum,
    Donate { what: u8 },
    /// What is up for auction; put an item up; and bid.
    Auctions,
    Auction { item: crate::Item, least: u32, hours: u8 },
    Bid { lot: u32, coins: u32 },
    /// Wrap an item, coins or both for someone, by their key; and open the next of ours.
    Gift { to: String, item: Option<crate::Item>, coins: u32, note: String },
    Open,
    /// The badges of someone here.
    Badges { of: u32 },
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum News {
    Purse { coins: u64 },
    /// `whose`: the counter's, or empty for all there is
    Goods { piece: Option<u32>, whose: String, goods: Vec<Good> },
    /// What things to wear and ride cost here (wear), and which we have.
    Wear { prices: Vec<(String, u32, Option<u32>)>, have: Vec<String> },
    /// What the museum has: which thing, and who brought it.
    Museum { has: Vec<(u8, String)> },
    Lots { lots: Vec<Lot> },
    /// So many presents wait to be opened; the first is from them.
    Presents { n: u32, from: String },
    Opened { from: String, what: String, note: String },
    Badges { who: String, has: Vec<u8> },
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
