//! Eights: put down a card that matches the last one by suit or number, or
//! an eight, which matches anything and names the next suit. Whoever gets
//! rid of all their cards first wins.

use serde::{Deserialize, Serialize};

pub const SEATS: usize = 4;
pub const SUITS: [&str; 4] = ["clubs", "diamonds", "hearts", "spades"];

/// 0 to 51: four suits of thirteen, ace first.
pub fn suit(c: u8) -> u8 {
    c / 13
}
/// 0 is an ace, 7 an eight, 12 a king.
pub fn rank(c: u8) -> u8 {
    c % 13
}
pub fn rank_name(c: u8) -> &'static str {
    ["A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K"][rank(c) as usize % 13]
}
pub fn wild(c: u8) -> bool {
    rank(c) == 7
}

/// A random number below `n`.
pub fn chance(n: usize) -> usize {
    let mut b = [0u8; 8];
    getrandom::getrandom(&mut b).expect("system randomness");
    (u64::from_le_bytes(b) % n.max(1) as u64) as usize
}

fn shuffled(mut v: Vec<u8>) -> Vec<u8> {
    for i in (1..v.len()).rev() {
        v.swap(i, chance(i + 1));
    }
    v
}

/// The whole table. Only the world has this; players see a `View`.
#[derive(Clone, Debug, Default)]
pub struct Round {
    /// None for a seat nobody plays from
    pub hands: [Option<Vec<u8>>; SEATS],
    stock: Vec<u8>,
    pile: Vec<u8>,
    /// the suit to match, which an eight can change
    pub suit: u8,
    pub turn: usize,
    /// whoever's turn it is has drawn a card and may still put one down
    pub drew: bool,
    /// turns in a row in which nobody could do anything
    stuck: usize,
    pub won: Option<usize>,
}

impl Round {
    pub fn deal(playing: [bool; SEATS]) -> Round {
        let n = playing.iter().filter(|p| **p).count();
        let mut stock = shuffled((0..52).collect());
        let each = if n <= 2 { 7 } else { 5 };
        let hands = playing.map(|p| p.then(|| stock.split_off(stock.len() - each)));
        // start on something that isn't wild
        let i = stock.iter().rposition(|c| !wild(*c)).unwrap();
        let up = stock.remove(i);
        let seats: Vec<usize> = (0..SEATS).filter(|s| playing[*s]).collect();
        Round { hands, stock, pile: vec![up], suit: suit(up), turn: seats[chance(seats.len())], drew: false, stuck: 0, won: None }
    }
    pub fn top(&self) -> u8 {
        *self.pile.last().unwrap()
    }
    pub fn fits(&self, c: u8) -> bool {
        wild(c) || suit(c) == self.suit || rank(c) == rank(self.top())
    }
    fn next(&mut self) {
        self.drew = false;
        for _ in 0..SEATS {
            self.turn = (self.turn + 1) % SEATS;
            if self.hands[self.turn].is_some() {
                return;
            }
        }
    }
    /// Put a card down; for an eight, `call` is the suit to follow.
    pub fn put(&mut self, seat: usize, c: u8, call: u8) -> bool {
        if self.won.is_some() || seat != self.turn || !self.fits(c) || call > 3 {
            return false;
        }
        let Some(h) = &mut self.hands[seat] else { return false };
        let Some(i) = h.iter().position(|x| *x == c) else { return false };
        h.remove(i);
        let out = h.is_empty();
        self.pile.push(c);
        self.suit = if wild(c) { call } else { suit(c) };
        self.stuck = 0;
        if out {
            self.won = Some(seat);
        } else {
            self.next();
        }
        true
    }
    /// Take a card; if it doesn't help, or there is none, the turn passes.
    pub fn draw(&mut self, seat: usize) -> bool {
        if self.won.is_some() || seat != self.turn || self.hands[seat].is_none() {
            return false;
        }
        if self.drew {
            self.next();
            return true;
        }
        if self.stock.is_empty() {
            let top = self.pile.pop().unwrap();
            self.stock = shuffled(std::mem::take(&mut self.pile));
            self.pile.push(top);
        }
        match self.stock.pop() {
            Some(c) => {
                self.hands[seat].as_mut().unwrap().push(c);
                self.stuck = 0;
                self.drew = true;
                if !self.hands[seat].as_ref().unwrap().iter().any(|c| self.fits(*c)) {
                    self.next();
                }
            }
            None => {
                self.stuck += 1;
                self.next();
                // nobody can go on: the fewest cards win
                if self.stuck > SEATS {
                    self.won = (0..SEATS).filter(|s| self.hands[*s].is_some()).min_by_key(|s| self.hands[*s].as_ref().unwrap().len());
                }
            }
        }
        true
    }
    /// Someone went and nobody took over: their cards go under the stock.
    pub fn drop_out(&mut self, seat: usize) {
        if let Some(h) = self.hands[seat].take() {
            self.stock.splice(0..0, h);
            if self.turn == seat {
                self.next();
            }
        }
    }
    /// What the computer does: its odd cards first, eights last.
    pub fn think(&mut self) {
        let s = self.turn;
        let Some(h) = self.hands[s].clone() else { return self.next() };
        let many = |x: u8| h.iter().filter(|c| suit(**c) == x && !wild(**c)).count();
        let best = h.iter().copied().filter(|c| self.fits(*c)).max_by_key(|c| (!wild(*c), many(suit(*c)), *c));
        match best {
            Some(c) => {
                self.put(s, c, (0..4).max_by_key(|x| many(*x)).unwrap());
            }
            None => {
                self.draw(s);
            }
        }
    }
    pub fn view(&self, you: Option<usize>) -> View {
        let mut hand = you.and_then(|y| self.hands[y].clone()).unwrap_or_default();
        hand.sort();
        View { hand, counts: std::array::from_fn(|i| self.hands[i].as_ref().map(|h| h.len() as u8)), stock: self.stock.len() as u8, top: self.top(), suit: self.suit, turn: self.turn as u8, drew: self.drew, won: self.won.map(|w| w as u8) }
    }
}

/// What one person at the table can see.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct View {
    pub hand: Vec<u8>,
    pub counts: [Option<u8>; SEATS],
    pub stock: u8,
    pub top: u8,
    pub suit: u8,
    pub turn: u8,
    pub drew: bool,
    pub won: Option<u8>,
}

impl View {
    pub fn ok(&self) -> bool {
        self.hand.len() <= 52 && self.hand.iter().all(|c| *c < 52) && self.top < 52 && self.suit < 4 && (self.turn as usize) < SEATS && self.won.is_none_or(|w| (w as usize) < SEATS)
    }
    pub fn fits(&self, c: u8) -> bool {
        wild(c) || suit(c) == self.suit || rank(c) == rank(self.top)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn all(r: &Round) -> usize {
        r.stock.len() + r.pile.len() + r.hands.iter().flatten().map(Vec::len).sum::<usize>()
    }
    #[test]
    fn rounds_end_and_no_card_is_lost() {
        for n in 0..300 {
            let mut r = Round::deal([true, n % 2 == 0, true, n % 3 == 0]);
            let mut turns = 0;
            while r.won.is_none() {
                r.think();
                assert_eq!(all(&r), 52);
                turns += 1;
                assert!(turns < 3000, "never ends");
                if turns == 9 && n % 6 == 0 {
                    r.drop_out(3);
                }
            }
            assert!(r.hands[r.won.unwrap()].is_some());
        }
    }
    #[test]
    fn only_what_is_allowed() {
        let mut r = Round::deal([true, true, false, false]);
        r.turn = 0;
        r.pile = vec![3];
        r.suit = 0;
        r.hands = [Some(vec![5, 7, 21, 29]), Some(vec![1]), None, None];
        assert!(!r.put(1, 1, 0), "not their turn");
        assert!(!r.put(0, 21, 0), "neither suit nor number");
        assert!(!r.put(0, 6, 0), "not in hand");
        assert!(r.clone().put(0, 29, 0), "same number");
        assert!(r.put(0, 7, 2) && r.suit == 2 && r.turn == 1);
        // others' cards are never shown
        let v = r.view(Some(1));
        assert_eq!((v.hand, v.counts), (vec![1], [Some(3), Some(1), None, None]));
        assert!(r.view(None).hand.is_empty());
    }
}
