//! Boards on a wall that do something: things to do, a poll, notices, and
//! what is on and when. And the book that lies in every home.

use serde::{Deserialize, Serialize};

pub const LINES_MAX: usize = 100;
pub const ANSWERS_MAX: usize = 12;
pub const TEXT_MAX: usize = 160;
/// how far ahead something may be put on
pub const AHEAD_MAX: u64 = 400 * 86_400;
/// what is on stays listed this long after it began
pub const OVER_AFTER: u64 = 6 * 3600;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Todo,
    Poll,
    Notices,
    Events,
}

impl Kind {
    /// What a piece of furniture is, if it is one of these.
    pub fn of(piece: &str) -> Option<Kind> {
        Some(match piece {
            "todo" => Kind::Todo,
            "poll" => Kind::Poll,
            "noticeboard" => Kind::Notices,
            "eventboard" => Kind::Events,
            _ => return None,
        })
    }
    /// May everyone write on a new one, or only those who build there?
    pub fn starts_open(self) -> bool {
        matches!(self, Kind::Todo | Kind::Notices)
    }
}

/// One line of a board or a guestbook as someone is shown it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub id: u32,
    pub text: String,
    pub by: String,
    /// when it was written
    pub at: u64,
    /// when it is on
    #[serde(default)]
    pub when: u64,
    #[serde(default)]
    pub done: bool,
    /// how many votes, or people coming; the names of some of them; and
    /// whether we are among them
    #[serde(default)]
    pub n: u32,
    #[serde(default)]
    pub who: Vec<String>,
    #[serde(default)]
    pub me: bool,
    /// may we take it away?
    #[serde(default)]
    pub mine: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct View {
    pub piece: u32,
    pub kind: Kind,
    /// what a poll asks, or what a board is about
    pub title: String,
    pub open: bool,
    /// may we write on it, and may we say who else may?
    pub can: bool,
    pub runs: bool,
    pub lines: Vec<Line>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Act {
    /// Show it, and what changes on it, until `Leave`.
    Look,
    Leave,
    Title { text: String },
    Add {
        text: String,
        #[serde(default)]
        when: u64,
    },
    /// Tick it off, vote for it, or come; or no longer.
    Mark { id: u32 },
    Remove { id: u32 },
    Open { on: bool },
    /// Take away what is done, or all the votes.
    Clear,
}

/// A home seen from its doorstep.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Porch {
    pub name: String,
    pub by: String,
    pub key: String,
    pub about: String,
    pub who: crate::homes::Who,
    pub mine: bool,
    /// may we just go in?
    pub open: bool,
    /// is there someone who could let us in?
    pub answers: bool,
    /// may we read the book? Anybody may write in it.
    pub reads: bool,
    pub book: Vec<Line>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Ask {
    Look,
    Sign { text: String },
    Remove { id: u32 },
    Ring,
    /// Whether whoever rang, with this key, may come in.
    Answer { key: String, yes: bool },
}
