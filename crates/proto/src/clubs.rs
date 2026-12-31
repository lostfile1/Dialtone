//! Clubs: people who belong together in a world, with a channel, a home
//! and a shelf of files that are theirs.

use serde::{Deserialize, Serialize};

pub const NAME_MAX: usize = 16;
pub const ABOUT_MAX: usize = 160;
pub const PEOPLE_MAX: usize = 200;
/// how many someone can belong to, and lead
pub const BELONG_MAX: usize = 10;
pub const LEAD_MAX: usize = 3;

/// What someone is in a club.
pub const NONE: u8 = 0;
pub const MEMBER: u8 = 1;
/// may let people in and put them out
pub const OFFICER: u8 = 2;
pub const LEADER: u8 = 3;

pub fn standing(n: u8) -> &'static str {
    match n { MEMBER => "member", OFFICER => "officer", LEADER => "leader", _ => "" }
}

/// A club, as shown to someone.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Card {
    /// also the name of its channel
    pub name: String,
    pub about: String,
    /// can anyone join, or only who is let in?
    pub open: bool,
    pub size: u32,
    pub leader: String,
    /// what the one who asks is in it
    #[serde(default)]
    pub mine: u8,
    /// they asked to join, or were invited
    #[serde(default)]
    pub asked: bool,
    #[serde(default)]
    pub invited: bool,
    // --- only for those who belong to it ---
    #[serde(default)]
    pub home: Option<String>,
    /// where its files are, in Storage
    #[serde(default)]
    pub shelf: Option<String>,
    /// name, what they are, and whether they are here now
    #[serde(default)]
    pub people: Vec<(String, u8, bool)>,
    /// who asks to join, for those who may let them in
    #[serde(default)]
    pub wants: Vec<String>,
}
