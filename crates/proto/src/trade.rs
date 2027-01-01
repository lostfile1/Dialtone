//! Two people swap things: each puts up coins, finds and items of this
//! world, and nothing changes hands until both have agreed to the same.

use crate::Item;
use serde::{Deserialize, Serialize};

pub const FINDS_MAX: usize = 12;
pub const ITEMS_MAX: usize = 8;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Ask {
    /// Ask someone here to trade, or say yes to them if they asked us.
    With { to: u32 },
    /// What we put up from now on. It takes back what both agreed to.
    Put { coins: u32, finds: Vec<(u8, u32)>, items: Vec<Item> },
    /// Yes to what is on the table at this count.
    Agree { rev: u32 },
    Leave,
}

/// What one puts up, as the other sees it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Side {
    pub coins: u32,
    pub finds: Vec<(u8, u32)>,
    /// kind, name and id
    pub items: Vec<(u8, String, String)>,
    pub agreed: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum News {
    /// Someone would like to trade with us.
    Asked { from: u32 },
    /// The table as it is. `rev` counts every change.
    Table { with: u32, rev: u32, mine: Side, theirs: Side },
    /// It is over: done, or why not.
    Over { done: bool, why: String },
}
