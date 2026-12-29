//! What is said between a player and the world at a chess table, a card
//! table and a sketching easel. The world referees all of them.

use crate::{cards, chess, Stroke};
use serde::{Deserialize, Serialize};

pub const KINDS: [&str; 3] = ["chess", "cards", "easel"];
/// most who can play at an easel
pub const SKETCHERS: usize = 8;
pub const SKETCH_SECS: u64 = 90;
pub const GUESS_MAX: usize = 60;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Ask {
    /// Watch the one with this furniture id.
    Look { piece: u32 },
    Leave,
    Sit { seat: u8 },
    Stand,
    /// Put the computer in a free seat, or send it away.
    Computer { seat: u8 },
    /// Start, or set out again; in the middle of chess, give up.
    Again,
    Move { from: u8, to: u8, into: u8 },
    /// Put a card down; `call` is the suit to follow an eight.
    Card { card: u8, call: u8 },
    Draw,
    Stroke { stroke: Stroke },
    Wipe,
    /// The drawer would like another word, once a turn.
    Skip,
    Guess { text: String },
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Sketcher {
    pub name: String,
    pub score: u32,
    /// has guessed the word of this turn
    pub got: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Phase {
    /// waiting for someone to start
    Idle,
    Drawing,
    /// the word is out; the next turn starts in a moment
    Between,
    Done,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum View {
    Chess {
        game: chess::Game,
        seats: [Option<String>; 2],
        you: Option<u8>,
        end: Option<chess::End>,
        /// the side that gave up
        gave_up: Option<u8>,
    },
    Cards {
        table: Option<cards::View>,
        seats: [Option<String>; cards::SEATS],
        /// which of them are the computer
        bots: [bool; cards::SEATS],
        wins: [u16; cards::SEATS],
        you: Option<u8>,
    },
    Sketch {
        people: Vec<Sketcher>,
        /// which of them draws
        drawer: Option<u8>,
        you: Option<u8>,
        phase: Phase,
        /// the word for the drawer and once it is out, else its gaps
        word: String,
        secs: u16,
        turns_left: u16,
        can_skip: bool,
    },
    /// Everything on the easel so far, and then what is added.
    Strokes { strokes: Vec<Stroke> },
    Stroke { stroke: Stroke },
    Wiped,
    /// A wrong guess, or news of the game (`from` is then empty).
    Said { from: String, text: String },
}

pub const WORDS: [&str; 180] = [
    "anchor", "ant", "apple", "arrow", "axe", "balloon", "banana", "barn", "basket", "bat", "beach", "bear", "bed", "bee", "bell", "bicycle", "bird", "boat", "bone", "book", "bottle", "bow tie", "bridge", "broom", "bus", "butterfly", "cactus", "cake", "camel", "camera", "campfire", "candle", "car", "carrot", "castle", "cat",
    "caterpillar", "chain", "chair", "cheese", "cherry", "chimney", "church", "clock", "cloud", "clown", "compass", "cow", "crab", "crocodile", "crown", "cup", "desert", "dice", "dinosaur", "dog", "dolphin", "door", "dragon", "drum", "duck", "ear", "earth", "egg", "elephant", "envelope", "eye", "fence", "fire", "fish", "flag", "flower",
    "fork", "fountain", "fox", "frog", "ghost", "giraffe", "glasses", "glove", "grapes", "guitar", "hammer", "hand", "hat", "heart", "hedgehog", "helicopter", "helmet", "horse", "hospital", "house", "ice cream", "igloo", "island", "jellyfish", "kangaroo", "key", "keyboard", "kite", "knife", "ladder", "lamp", "leaf", "lighthouse", "lightning", "lion", "lizard",
    "lock", "magnet", "map", "mask", "mermaid", "microphone", "monkey", "moon", "mountain", "mouse", "mushroom", "nest", "octopus", "onion", "owl", "paintbrush", "palm tree", "pear", "pencil", "penguin", "piano", "pig", "pineapple", "pirate", "pizza", "potato", "pumpkin", "puzzle", "pyramid", "rabbit", "radio", "rain", "rainbow", "robot", "rocket", "roller skate",
    "sandwich", "scarf", "scissors", "shark", "sheep", "shoe", "skeleton", "snail", "snake", "snowman", "spider", "spoon", "star", "submarine", "sun", "swing", "sword", "table", "teapot", "telephone", "telescope", "tent", "tiger", "toothbrush", "tractor", "train", "treasure", "tree", "trumpet", "turtle", "umbrella", "volcano", "whale", "windmill", "witch", "zebra",
];

/// A word as those who guess see it; near the end with its first letter.
pub fn gaps(word: &str, hint: bool) -> String {
    word.chars().enumerate().map(|(i, c)| if c == ' ' { "  ".to_string() } else if hint && i == 0 { format!("{c} ") } else { "_ ".into() }).collect::<String>().trim_end().to_string()
}

fn plain(s: &str) -> Vec<char> {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}
pub fn same(a: &str, b: &str) -> bool {
    plain(a) == plain(b)
}
/// Only one letter wrong, missing or too many.
pub fn close(a: &str, b: &str) -> bool {
    let (a, b) = (plain(a), plain(b));
    if a == b || b.len() < 3 || a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count();
    a.len().max(b.len()) <= head + tail + 1
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guesses() {
        assert!(same("Ice-Cream", "ice cream") && !same("ice", "ice cream"));
        assert!(close("zebr", "zebra") && close("zibra", "zebra") && close("zeebra", "zebra"));
        assert!(!close("zebra", "zebra") && !close("cobra", "zebra") && !close("", "zebra"));
        assert_eq!(gaps("bow tie", true), "b _ _   _ _ _");
        let mut w = WORDS.to_vec();
        w.sort();
        w.dedup();
        assert_eq!(w.len(), WORDS.len());
    }
}
