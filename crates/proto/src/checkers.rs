//! Checkers, by the usual American rules: men move forward, captures must
//! be taken, several in one go if they are there, and a man that reaches
//! the far side becomes a king and ends the turn.

use serde::{Deserialize, Serialize};

pub const DARK: u8 = 0;
pub const LIGHT: u8 = 1;

/// The 32 dark squares, four to a row from the top. 0 is empty, 1 and 2
/// are men of dark and light, 3 and 4 their kings.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Game {
    pub cells: Vec<u8>,
    pub turn: u8,
    /// a piece in the middle of several captures; only it may move
    pub chain: Option<u8>,
    /// turns since a capture or a man's move
    pub quiet: u16,
    pub last: Option<(u8, u8)>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum End {
    Won(u8),
    Draw,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub from: u8,
    pub to: u8,
    pub takes: Option<u8>,
}

/// Row and column of a square, and back.
pub fn place(i: u8) -> (i32, i32) {
    let (r, c) = (i as i32 / 4, i as i32 % 4);
    (r, c * 2 + 1 - r % 2)
}
pub fn square(r: i32, c: i32) -> Option<u8> {
    ((0..8).contains(&r) && (0..8).contains(&c) && (r + c) % 2 == 1).then(|| (r * 4 + c / 2) as u8)
}

fn side(p: u8) -> Option<u8> {
    match p {
        1 | 3 => Some(DARK),
        2 | 4 => Some(LIGHT),
        _ => None,
    }
}

impl Default for Game {
    fn default() -> Game {
        let cells = (0..32).map(|i| match i { 0..=11 => 1, 20..=31 => 2, _ => 0 }).collect();
        Game { cells, turn: DARK, chain: None, quiet: 0, last: None }
    }
}

impl Game {
    /// Is this a board we can trust to index into?
    pub fn ok(&self) -> bool {
        self.cells.len() == 32 && self.cells.iter().all(|c| *c <= 4) && self.turn < 2 && self.chain.is_none_or(|c| c < 32)
    }

    fn from(&self, i: u8, jumps: bool, out: &mut Vec<Move>) {
        let p = self.cells[i as usize];
        let (r, c) = place(i);
        let ways: &[i32] = match p { 1 => &[1], 2 => &[-1], _ => &[1, -1] };
        for dr in ways {
            for dc in [-1, 1] {
                let Some(near) = square(r + dr, c + dc) else { continue };
                let there = self.cells[near as usize];
                if !jumps {
                    if there == 0 {
                        out.push(Move { from: i, to: near, takes: None });
                    }
                } else if side(there).is_some_and(|s| Some(s) != side(p)) {
                    if let Some(far) = square(r + 2 * dr, c + 2 * dc).filter(|f| self.cells[*f as usize] == 0) {
                        out.push(Move { from: i, to: far, takes: Some(near) });
                    }
                }
            }
        }
    }

    /// Every move allowed now.
    pub fn moves(&self) -> Vec<Move> {
        let mut out = vec![];
        if let Some(c) = self.chain {
            self.from(c, true, &mut out);
            return out;
        }
        for jumps in [true, false] {
            for i in (0..32).filter(|i| side(self.cells[*i as usize]) == Some(self.turn)) {
                self.from(i, jumps, &mut out);
            }
            if !out.is_empty() {
                break;
            }
        }
        out
    }

    fn make(&mut self, m: Move) {
        let p = std::mem::take(&mut self.cells[m.from as usize]);
        let row = m.to / 4;
        let crowned = (p == 1 && row == 7) || (p == 2 && row == 0);
        self.cells[m.to as usize] = if crowned { p + 2 } else { p };
        self.last = Some((m.from, m.to));
        self.quiet = if m.takes.is_some() || p < 3 { 0 } else { self.quiet + 1 };
        if let Some(t) = m.takes {
            self.cells[t as usize] = 0;
            if !crowned {
                let mut more = vec![];
                self.from(m.to, true, &mut more);
                if !more.is_empty() {
                    self.chain = Some(m.to);
                    return;
                }
            }
        }
        self.chain = None;
        self.turn = 1 - self.turn;
    }

    /// Make a move if the rules allow it.
    pub fn play(&mut self, from: u8, to: u8) -> bool {
        if self.end().is_some() {
            return false;
        }
        match self.moves().into_iter().find(|m| m.from == from && m.to == to) {
            Some(m) => {
                self.make(m);
                true
            }
            None => false,
        }
    }

    pub fn end(&self) -> Option<End> {
        if self.quiet >= 80 {
            Some(End::Draw)
        } else if self.moves().is_empty() {
            Some(End::Won(1 - self.turn))
        } else {
            None
        }
    }

    /// How things stand for the side to move.
    fn worth(&self) -> i32 {
        let mut v = 0;
        for i in 0..32u8 {
            let r = place(i).0;
            v += match self.cells[i as usize] {
                // men are worth more the further on they are, and at home
                // they guard the row where the others are crowned
                1 => 100 + r * 3 + if r == 0 { 8 } else { 0 },
                2 => -(100 + (7 - r) * 3 + if r == 7 { 8 } else { 0 }),
                3 => 165 - (r - 3).abs() * 2,
                4 => -(165 - (r - 4).abs() * 2),
                _ => 0,
            };
        }
        if self.turn == DARK { v } else { -v }
    }

    fn search(&self, depth: i32, mut best: i32, limit: i32, left: &mut u32) -> i32 {
        *left = left.saturating_sub(1);
        if self.quiet >= 80 {
            return 0;
        }
        let ms = self.moves();
        if ms.is_empty() {
            return -10_000 - depth;
        }
        // never stop in the middle of an exchange
        if (depth <= 0 && ms[0].takes.is_none()) || depth < -8 || *left == 0 {
            return self.worth();
        }
        for m in ms {
            let mut g = self.clone();
            g.make(m);
            let v = if g.turn == self.turn { g.search(depth, best, limit, left) } else { -g.search(depth - 1, -limit, -best, left) };
            best = best.max(v);
            if best >= limit {
                break;
            }
        }
        best
    }

    /// The computer's choice. `luck` varies play between equal moves.
    pub fn think(&self, luck: u32) -> Option<Move> {
        let ms = self.moves();
        let mut left = 40_000;
        let mut best: Option<(i32, Move)> = None;
        for (i, m) in ms.into_iter().enumerate() {
            let mut g = self.clone();
            g.make(m);
            let v = if g.turn == self.turn { g.search(4, -100_000, 100_000, &mut left) } else { -g.search(4, -100_000, 100_000, &mut left) };
            let v = v * 4 + (luck.wrapping_mul(2_654_435_761).rotate_left(i as u32 * 5) % 12) as i32;
            if best.is_none_or(|b| v > b.0) {
                best = Some((v, m));
            }
        }
        best.map(|b| b.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn empty(turn: u8, put: &[(i32, i32, u8)]) -> Game {
        let mut g = Game { cells: vec![0; 32], turn, chain: None, quiet: 0, last: None };
        for (r, c, p) in put {
            g.cells[square(*r, *c).unwrap() as usize] = *p;
        }
        g
    }
    fn sq(r: i32, c: i32) -> u8 {
        square(r, c).unwrap()
    }

    #[test]
    fn squares_go_there_and_back() {
        for i in 0..32 {
            let (r, c) = place(i);
            assert_eq!(square(r, c), Some(i));
        }
        assert_eq!(square(0, 0), None);
    }
    #[test]
    fn opening() {
        let mut g = Game::default();
        assert_eq!(g.moves().len(), 7);
        assert!(!g.play(sq(5, 0), sq(4, 1)), "light may not start");
        assert!(g.play(sq(2, 1), sq(3, 0)));
        assert_eq!(g.turn, LIGHT);
    }
    #[test]
    fn captures_are_forced_and_go_on() {
        let mut g = empty(DARK, &[(1, 2, 1), (2, 3, 2), (4, 5, 2), (0, 7, 1), (7, 0, 2)]);
        // the other man may not move while there is something to take
        assert!(!g.play(sq(0, 7), sq(1, 6)));
        assert!(g.play(sq(1, 2), sq(3, 4)));
        assert_eq!((g.turn, g.chain), (DARK, Some(sq(3, 4))));
        assert!(!g.play(sq(0, 7), sq(1, 6)));
        assert!(g.play(sq(3, 4), sq(5, 6)));
        assert_eq!((g.turn, g.chain), (LIGHT, None));
        assert_eq!(g.cells.iter().filter(|c| **c == 2).count(), 1);
    }
    #[test]
    fn crowning_ends_the_turn() {
        let mut g = empty(DARK, &[(5, 2, 1), (6, 3, 2), (6, 5, 2), (2, 1, 2)]);
        assert!(g.play(sq(5, 2), sq(7, 4)));
        assert_eq!(g.cells[sq(7, 4) as usize], 3);
        assert_eq!(g.turn, LIGHT, "a new king can't go on capturing");
        assert!(g.play(sq(2, 1), sq(1, 0)));
        // but next time it goes backwards
        assert!(g.play(sq(7, 4), sq(5, 6)));
    }
    #[test]
    fn being_stuck_loses() {
        let g = empty(LIGHT, &[(3, 0, 2), (2, 1, 1), (1, 2, 1)]);
        assert_eq!(g.end(), Some(End::Won(DARK)));
        assert_eq!(empty(DARK, &[(3, 0, 2)]).end(), Some(End::Won(LIGHT)));
    }
    #[test]
    fn the_computer_beats_someone_playing_at_random() {
        let mut seed = 99u32;
        let mut won = 0;
        for game in 0..12 {
            let me = game % 2;
            let mut g = Game::default();
            let mut n = 0;
            while g.end().is_none() {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let ms = g.moves();
                let m = if g.turn == me as u8 { g.think(seed).unwrap() } else { ms[(seed >> 9) as usize % ms.len()] };
                assert!(g.play(m.from, m.to));
                n += 1;
                assert!(n < 600);
            }
            won += (g.end() == Some(End::Won(me as u8))) as i32;
        }
        assert!(won >= 11, "won only {won} of 12");
    }
}
