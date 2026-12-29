//! Chess, by the full rules: castling, taking in passing, promotion, and
//! draws by stalemate, repetition, fifty quiet moves or too few pieces.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const WHITE: u8 = 0;
pub const BLACK: u8 = 1;
pub const PAWN: u8 = 1;
pub const KNIGHT: u8 = 2;
pub const BISHOP: u8 = 3;
pub const ROOK: u8 = 4;
pub const QUEEN: u8 = 5;
pub const KING: u8 = 6;

/// 64 squares from the top left as white sees them (a8 is 0, h1 is 63).
/// 0 is empty, 1 to 6 are white pieces, 9 to 14 black ones.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Game {
    pub cells: Vec<u8>,
    pub turn: u8,
    /// still allowed: white king side, white queen side, black the same
    pub castle: [bool; 4],
    /// the square a pawn just stepped over
    pub passing: Option<u8>,
    /// half moves since a pawn moved or something was taken
    pub quiet: u16,
    pub last: Option<(u8, u8)>,
    /// how often each position has been there; only the world keeps count
    #[serde(skip)]
    seen: HashMap<Vec<u8>, u8>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum End {
    Mate(u8),
    Stalemate,
    Repeated,
    Fifty,
    TooFew,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub from: u8,
    pub to: u8,
    /// what a pawn becomes on the last row, else 0
    pub into: u8,
}

pub fn side(p: u8) -> Option<u8> {
    (p != 0).then_some(p >> 3)
}

impl Default for Game {
    fn default() -> Game {
        let back = [ROOK, KNIGHT, BISHOP, QUEEN, KING, BISHOP, KNIGHT, ROOK];
        let mut cells = vec![0; 64];
        for c in 0..8 {
            cells[c] = back[c] | 8;
            cells[8 + c] = PAWN | 8;
            cells[48 + c] = PAWN;
            cells[56 + c] = back[c];
        }
        let mut g = Game { cells, turn: WHITE, castle: [true; 4], passing: None, quiet: 0, last: None, seen: HashMap::new() };
        g.count();
        g
    }
}

const STRAIGHT: [(i8, i8); 4] = [(0, 1), (0, -1), (1, 0), (-1, 0)];
const ASLANT: [(i8, i8); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];
const HOPS: [(i8, i8); 8] = [(1, 2), (2, 1), (-1, 2), (-2, 1), (1, -2), (2, -1), (-1, -2), (-2, -1)];

fn at(r: i8, c: i8) -> Option<usize> {
    ((0..8).contains(&r) && (0..8).contains(&c)).then(|| (r * 8 + c) as usize)
}

impl Game {
    /// Nothing in it that could trip up whoever draws it.
    pub fn ok(&self) -> bool {
        self.cells.len() == 64 && self.turn < 2 && self.cells.iter().all(|p| *p == 0 || (1..=6).contains(&(p & 7)) && *p < 16) && self.last.is_none_or(|l| l.0 < 64 && l.1 < 64) && self.passing.is_none_or(|p| p < 64) && [WHITE, BLACK].iter().all(|s| self.cells.iter().filter(|p| **p == KING | s << 3).count() == 1)
    }

    fn attacked(&self, sq: usize, by: u8) -> bool {
        let (r, c) = ((sq / 8) as i8, (sq % 8) as i8);
        let is = |r: i8, c: i8, k: u8| at(r, c).is_some_and(|i| self.cells[i] == k | by << 3);
        // white pawns stand below what they attack
        let up = if by == WHITE { 1 } else { -1 };
        if is(r + up, c - 1, PAWN) || is(r + up, c + 1, PAWN) || HOPS.iter().any(|(a, b)| is(r + a, c + b, KNIGHT)) || STRAIGHT.iter().chain(&ASLANT).any(|(a, b)| is(r + a, c + b, KING)) {
            return true;
        }
        let line = |dirs: &[(i8, i8)], k: u8| {
            dirs.iter().any(|(a, b)| {
                let mut n = 1;
                while let Some(i) = at(r + a * n, c + b * n) {
                    let p = self.cells[i];
                    if p != 0 {
                        return p == k | by << 3 || p == QUEEN | by << 3;
                    }
                    n += 1;
                }
                false
            })
        };
        line(&STRAIGHT, ROOK) || line(&ASLANT, BISHOP)
    }

    pub fn in_check(&self, s: u8) -> bool {
        self.cells.iter().position(|p| *p == KING | s << 3).is_some_and(|k| self.attacked(k, 1 - s))
    }

    /// Moves by how the pieces go, some of which would leave the king open.
    fn loose(&self, only_takes: bool) -> Vec<Move> {
        let me = self.turn;
        let mut v = Vec::with_capacity(48);
        for i in 0..64 {
            let p = self.cells[i];
            if side(p) != Some(me) {
                continue;
            }
            let (r, c) = ((i / 8) as i8, (i % 8) as i8);
            let mut add = |to: usize| {
                if (p & 7) == PAWN && (to < 8 || to >= 56) {
                    v.extend([QUEEN, KNIGHT, ROOK, BISHOP].map(|into| Move { from: i as u8, to: to as u8, into }));
                } else {
                    v.push(Move { from: i as u8, to: to as u8, into: 0 });
                }
            };
            let free = |to: usize| self.cells[to] == 0;
            let theirs = |to: usize| side(self.cells[to]) == Some(1 - me);
            match p & 7 {
                PAWN => {
                    let up = if me == WHITE { -1 } else { 1 };
                    if let Some(a) = at(r + up, c).filter(|a| free(*a)) {
                        if !only_takes || a < 8 || a >= 56 {
                            add(a);
                        }
                        if r == if me == WHITE { 6 } else { 1 } && !only_takes {
                            if let Some(b) = at(r + 2 * up, c).filter(|b| free(*b)) {
                                add(b);
                            }
                        }
                    }
                    for d in [-1, 1] {
                        if let Some(a) = at(r + up, c + d).filter(|a| theirs(*a) || self.passing == Some(*a as u8)) {
                            add(a);
                        }
                    }
                }
                k @ (KNIGHT | KING) => {
                    let steps: Vec<(i8, i8)> = if k == KNIGHT { HOPS.to_vec() } else { STRAIGHT.iter().chain(&ASLANT).copied().collect() };
                    for (a, b) in steps {
                        if let Some(t) = at(r + a, c + b).filter(|t| theirs(*t) || (!only_takes && free(*t))) {
                            add(t);
                        }
                    }
                    if k == KING && !only_takes {
                        let home = if me == WHITE { 60 } else { 4 };
                        let s = me as usize * 2;
                        let safe = |t: usize| !self.attacked(t, 1 - me);
                        if i == home && (self.castle[s] || self.castle[s + 1]) && safe(home) {
                            if self.castle[s] && free(home + 1) && free(home + 2) && safe(home + 1) {
                                add(home + 2);
                            }
                            if self.castle[s + 1] && free(home - 1) && free(home - 2) && free(home - 3) && safe(home - 1) {
                                add(home - 2);
                            }
                        }
                    }
                }
                k => {
                    let dirs: &[&[(i8, i8)]] = match k { ROOK => &[&STRAIGHT], BISHOP => &[&ASLANT], _ => &[&STRAIGHT, &ASLANT] };
                    for (a, b) in dirs.iter().flat_map(|d| d.iter()) {
                        let mut n = 1;
                        while let Some(t) = at(r + a * n, c + b * n) {
                            if theirs(t) || (free(t) && !only_takes) {
                                add(t);
                            }
                            if !free(t) {
                                break;
                            }
                            n += 1;
                        }
                    }
                }
            }
        }
        v
    }

    /// Make a move without asking whether it is allowed.
    fn make(&mut self, m: Move) {
        let (f, t) = (m.from as usize, m.to as usize);
        let p = self.cells[f];
        let me = self.turn;
        let took = self.cells[t] != 0;
        self.cells[f] = 0;
        self.cells[t] = if m.into != 0 { m.into | me << 3 } else { p };
        let passed = self.passing.take();
        if p & 7 == PAWN {
            if passed == Some(m.to) {
                self.cells[if me == WHITE { t + 8 } else { t - 8 }] = 0;
            }
            if f.abs_diff(t) == 16 {
                self.passing = Some(((f + t) / 2) as u8);
            }
        }
        if p & 7 == KING {
            if f.abs_diff(t) == 2 {
                let (from, to) = if t > f { (f + 3, f + 1) } else { (f - 4, f - 1) };
                self.cells[to] = std::mem::take(&mut self.cells[from]);
            }
            self.castle[me as usize * 2] = false;
            self.castle[me as usize * 2 + 1] = false;
        }
        for (k, corner) in [63, 56, 7, 0].into_iter().enumerate() {
            if f == corner || t == corner {
                self.castle[k] = false;
            }
        }
        self.quiet = if took || p & 7 == PAWN { 0 } else { self.quiet + 1 };
        self.last = Some((m.from, m.to));
        self.turn = 1 - me;
    }

    fn legal(&self, m: Move) -> bool {
        let mut g = self.bare();
        g.make(m);
        !g.in_check(self.turn)
    }
    fn bare(&self) -> Game {
        Game { cells: self.cells.clone(), turn: self.turn, castle: self.castle, passing: self.passing, quiet: self.quiet, last: self.last, seen: HashMap::new() }
    }

    pub fn moves(&self) -> Vec<Move> {
        self.loose(false).into_iter().filter(|m| self.legal(*m)).collect()
    }

    fn count(&mut self) -> u8 {
        // taking in passing only counts where it can be done
        let can = self.passing.filter(|p| self.moves().iter().any(|m| m.to == *p && self.cells[m.from as usize] & 7 == PAWN));
        let mut k = self.cells.clone();
        k.extend([self.turn, self.castle.iter().fold(0, |a, b| a * 2 + *b as u8), can.map_or(64, |p| p)]);
        let n = self.seen.entry(k).or_default();
        *n += 1;
        *n
    }

    /// Play a move. `into` may be left 0 for a queen. False if it isn't one.
    pub fn play(&mut self, from: u8, to: u8, into: u8) -> bool {
        let into = if into == 0 { QUEEN } else { into };
        let Some(m) = self.moves().into_iter().find(|m| m.from == from && m.to == to && (m.into == 0 || m.into == into)) else { return false };
        if self.end().is_some() {
            return false;
        }
        self.make(m);
        if self.quiet == 0 {
            // nothing from before can come back
            self.seen.clear();
        }
        self.count();
        true
    }

    pub fn end(&self) -> Option<End> {
        if self.moves().is_empty() {
            return Some(if self.in_check(self.turn) { End::Mate(1 - self.turn) } else { End::Stalemate });
        }
        if self.quiet >= 100 {
            return Some(End::Fifty);
        }
        if self.seen.values().any(|n| *n >= 3) {
            return Some(End::Repeated);
        }
        // bare kings, with at most one bishop or knight, can't mate
        let rest: Vec<u8> = self.cells.iter().map(|p| p & 7).filter(|p| *p != 0 && *p != KING).collect();
        (rest.is_empty() || rest.len() == 1 && matches!(rest[0], KNIGHT | BISHOP)).then_some(End::TooFew)
    }

    // ---- the computer ----

    /// How good it looks for whoever is to move, in hundredths of a pawn.
    fn worth(&self) -> i32 {
        let mut v = 0;
        let men = self.cells.iter().filter(|p| **p != 0).count();
        for (i, p) in self.cells.iter().enumerate().filter(|p| *p.1 != 0) {
            let s = p >> 3;
            let (r, c) = ((if s == WHITE { 7 - i / 8 } else { i / 8 }) as i32, (i % 8) as i32);
            let middle = 6 - (2 * r - 7).abs().max((2 * c - 7).abs());
            let w = match p & 7 {
                PAWN => 100 + r * r + if (3..=4).contains(&c) && r >= 3 { 14 } else { 0 },
                KNIGHT => 315 + middle * 6,
                BISHOP => 330 + middle * 4 + if r == 0 { -8 } else { 0 },
                ROOK => 500 + if r == 6 { 20 } else { 0 },
                QUEEN => 900 + middle * 2,
                // hidden while there are many pieces, out in front at the end
                _ => if men > 14 { if r == 0 && (c <= 2 || c == 6) { 30 } else { -r * 12 } } else { middle * 8 },
            };
            v += if s == self.turn { w } else { -w };
        }
        v
    }

    fn look(&self, depth: i32, mut best: i32, top: i32, left: &mut i32) -> i32 {
        *left -= 1;
        if depth <= 0 {
            // only quiet positions can be judged at a glance
            let w = self.worth();
            if w >= top || depth < -4 || *left < 0 {
                return w;
            }
            best = best.max(w);
        }
        let mut ms = self.loose(depth <= 0);
        ms.sort_by_key(|m| -self.promise(m));
        let mut any = false;
        for m in ms {
            let mut g = self.bare();
            g.make(m);
            if g.in_check(self.turn) {
                continue;
            }
            any = true;
            best = best.max(-g.look(depth - 1, -top, -best, left));
            if best >= top || *left < 0 {
                break;
            }
        }
        if !any && depth > 0 {
            return if self.in_check(self.turn) { -100_000 - depth } else { 0 };
        }
        best
    }
    fn promise(&self, m: &Move) -> i32 {
        const V: [i32; 8] = [0, 1, 3, 3, 5, 9, 0, 0];
        let took = V[(self.cells[m.to as usize] & 7) as usize];
        (if took > 0 { took * 10 - V[(self.cells[m.from as usize] & 7) as usize] + 10 } else { 0 }) + m.into as i32 * 10
    }

    /// A move for whoever's turn it is; `luck` picks among equals. It looks
    /// at a limited number of positions, so it never takes long.
    pub fn think(&self, luck: u32) -> Option<Move> {
        let mut ms = self.moves();
        ms.sort_by_key(|m| -self.promise(m));
        let mut left = 30_000;
        let mut scored: Vec<(i32, Move)> = vec![];
        let mut best = -200_000;
        for m in ms {
            let mut g = self.bare();
            g.make(m);
            // a little slack, so that nearly equal moves are told apart too
            let again = self.seen.iter().any(|(k, n)| *n >= 2 && k[..64] == g.cells[..] && k[64] == g.turn);
            let v = if again { 0 } else { -g.look(2, -200_000, -(best - 12), &mut left) };
            best = best.max(v);
            scored.push((v, m));
        }
        let good: Vec<Move> = scored.iter().filter(|s| s.0 >= best - 8).map(|s| s.1).collect();
        good.get(luck as usize % good.len().max(1)).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read a position in the usual notation.
    fn fen(s: &str) -> Game {
        let f: Vec<&str> = s.split(' ').collect();
        let mut cells = vec![];
        for c in f[0].chars().filter(|c| *c != '/') {
            match c.to_digit(10) {
                Some(n) => cells.extend(vec![0; n as usize]),
                None => cells.push(" pnbrqk".find(c.to_ascii_lowercase()).unwrap() as u8 | if c.is_lowercase() { 8 } else { 0 }),
            }
        }
        let passing = (f[3] != "-").then(|| { let b = f[3].as_bytes(); (b'8' - b[1]) * 8 + b[0] - b'a' });
        Game { cells, turn: (f[1] == "b") as u8, castle: ['K', 'Q', 'k', 'q'].map(|c| f[2].contains(c)), passing, quiet: 0, last: None, seen: HashMap::new() }
    }
    fn perft(g: &Game, depth: u32) -> u64 {
        let ms = g.moves();
        if depth == 1 {
            return ms.len() as u64;
        }
        ms.into_iter().map(|m| { let mut n = g.bare(); n.make(m); perft(&n, depth - 1) }).sum()
    }

    /// Published counts of every line of play from known hard positions.
    #[test]
    fn counts_every_move() {
        for (p, counts) in [
            ("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", vec![20, 400, 8902, 197_281]),
            ("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1", vec![48, 2039, 97_862]),
            ("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1", vec![14, 191, 2812, 43_238]),
            ("r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1", vec![6, 264, 9467]),
            ("rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8", vec![44, 1486, 62_379]),
        ] {
            let g = fen(p);
            for (i, n) in counts.iter().enumerate() {
                assert_eq!(perft(&g, i as u32 + 1), *n, "{p} at {}", i + 1);
            }
        }
    }

    fn sq(s: &str) -> u8 {
        let b = s.as_bytes();
        (b'8' - b[1]) * 8 + b[0] - b'a'
    }

    #[test]
    fn endings() {
        let mut g = Game::default();
        for m in ["f2f3", "e7e5", "g2g4", "d8h4"] {
            assert!(g.end().is_none() && g.play(sq(&m[..2]), sq(&m[2..]), 0), "{m}");
        }
        assert_eq!(g.end(), Some(End::Mate(BLACK)));
        assert!(!g.play(sq("a2"), sq("a3"), 0));
        assert_eq!(fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").end(), Some(End::Stalemate));
        assert_eq!(fen("7k/8/6K1/8/8/8/8/6N1 b - - 0 1").end(), Some(End::TooFew));
        let mut g = Game::default();
        for m in ["g1f3", "g8f6", "f3g1", "f6g8"].iter().cycle().take(8) {
            assert!(g.end().is_none() && g.play(sq(&m[..2]), sq(&m[2..]), 0));
        }
        assert_eq!(g.end(), Some(End::Repeated));
        let mut g = fen("8/P6k/8/8/8/8/8/K7 w - - 0 1");
        assert!(g.play(sq("a7"), sq("a8"), KNIGHT));
        assert_eq!(g.cells[0], KNIGHT);
    }

    #[test]
    fn the_computer_plays() {
        // takes what is free, and mates when it can
        let m = fen("6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1").think(0).unwrap();
        assert_eq!((m.from, m.to), (sq("a1"), sq("a8")));
        let m = fen("4k3/8/8/3q4/4P3/8/8/4K3 w - - 0 1").think(5).unwrap();
        assert_eq!((m.from, m.to), (sq("e4"), sq("d5")));
        let mut g = Game::default();
        let t = std::time::Instant::now();
        let mut n = 0;
        while g.end().is_none() && n < 60 {
            let m = g.think(n * 7).unwrap();
            assert!(g.play(m.from, m.to, m.into));
            assert!(g.ok());
            n += 1;
        }
        eprintln!("{n} moves, {:?} each", t.elapsed() / n);
    }
}
