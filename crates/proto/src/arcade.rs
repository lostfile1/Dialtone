//! Crosstalk, the arcade cabinet's game.
//!
//! Tones of two colours fall down the line. You are a receiver that hears
//! one colour at a time and can switch: catch what matches, let nothing
//! wrong touch you, and keep clear of static.
//!
//! It uses whole numbers only, so the same start and the same controls
//! give the same game everywhere. A world replays a finished game to see
//! that a score is real.

use serde::{Deserialize, Serialize};

pub const W: i32 = 160;
pub const H: i32 = 120;
/// positions are kept in sixteenths of a pixel
pub const SUB: i32 = 16;
pub const TICK_MS: u64 = 20;
/// where the receiver is, and how wide
pub const Y: i32 = 106;
pub const HALF: i32 = 8;
/// twenty minutes; nobody lasts that long
pub const TICKS_MAX: u32 = 60_000;
pub const RUNS_MAX: usize = 40_000;

pub const LEFT: u8 = 1;
pub const RIGHT: u8 = 2;
pub const SWITCH: u8 = 4;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Tone(u8),
    Gold,
    Static,
}

#[derive(Clone, Copy, Debug)]
pub struct Thing {
    pub kind: Kind,
    pub x: i32,
    pub y: i32,
    fall: i32,
}

impl Thing {
    pub fn half(&self) -> i32 {
        if self.kind == Kind::Static { 13 } else { 5 }
    }
}

/// What happened in a tick, for sounds and sparks.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    Caught(u8, i32),
    Gold(i32),
    Hurt,
    Missed,
    Level,
}

#[derive(Clone, Debug)]
pub struct Run {
    rng: u64,
    pub tick: u32,
    pub x: i32,
    pub tone: u8,
    pub lives: i32,
    pub score: u32,
    pub chain: u32,
    pub things: Vec<Thing>,
    next: u32,
    /// ticks left of being safe after a knock
    pub safe: u32,
    held: u8,
    pub events: Vec<Event>,
}

impl Run {
    pub fn new(seed: u64) -> Run {
        Run { rng: seed ^ 0x9e37_79b9_7f4a_7c15 | 1, tick: 0, x: W / 2 * SUB, tone: 0, lives: 3, score: 0, chain: 0, things: vec![], next: 30, safe: 0, held: 0, events: vec![] }
    }
    fn roll(&mut self, n: u32) -> u32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        ((self.rng >> 32) as u32) % n
    }
    /// Goes up every twelve seconds.
    pub fn level(&self) -> u32 {
        self.tick / 600
    }
    /// What catching is worth now: more for an unbroken run.
    pub fn times(&self) -> u32 {
        1 + (self.chain / 5).min(7)
    }
    pub fn over(&self) -> bool {
        self.lives <= 0 || self.tick >= TICKS_MAX
    }

    pub fn step(&mut self, input: u8) {
        if self.over() {
            return;
        }
        self.events.clear();
        self.tick += 1;
        if self.tick.is_multiple_of(600) {
            self.events.push(Event::Level);
        }
        self.safe = self.safe.saturating_sub(1);
        let go = (input & RIGHT != 0) as i32 - (input & LEFT != 0) as i32;
        self.x = (self.x + go * 40).clamp(HALF * SUB, (W - HALF) * SUB);
        // only pressing switches, not holding
        if input & SWITCH != 0 && self.held & SWITCH == 0 {
            self.tone = 1 - self.tone;
        }
        self.held = input;

        let level = self.level().min(12);
        self.next -= 1;
        if self.next == 0 {
            self.next = 44 - level * 2 - self.roll(8);
            let kind = match self.roll(100) {
                0..=5 => Kind::Gold,
                r if r < 14 + level * 2 => Kind::Static,
                _ => Kind::Tone(self.roll(2) as u8),
            };
            let half = if kind == Kind::Static { 13 } else { 5 };
            let x = (half + self.roll((W - 2 * half) as u32) as i32) * SUB;
            let fall = 11 + level as i32 + self.roll(5) as i32;
            self.things.push(Thing { kind, x, y: -6 * SUB, fall });
        }

        let (x, tone) = (self.x, self.tone);
        let mut all = std::mem::take(&mut self.things);
        all.retain_mut(|t| {
            t.y += t.fall;
            let touch = (t.x - x).abs() < (t.half() + HALF) * SUB && t.y > (Y - 4) * SUB && t.y < (Y + 8) * SUB;
            if touch {
                match t.kind {
                    Kind::Tone(c) if c == tone => {
                        let won = 10 * self.times();
                        self.score += won;
                        self.chain += 1;
                        self.events.push(Event::Caught(c, t.x / SUB));
                        return false;
                    }
                    Kind::Gold => {
                        self.score += 50 * self.times();
                        self.events.push(Event::Gold(t.x / SUB));
                        return false;
                    }
                    _ if self.safe > 0 => return true,
                    _ => {
                        self.lives -= 1;
                        self.chain = 0;
                        self.safe = 60;
                        self.events.push(Event::Hurt);
                        return false;
                    }
                }
            }
            if t.y > (H + 6) * SUB {
                // a tone that gets by breaks the run
                if matches!(t.kind, Kind::Tone(_)) && self.chain > 0 {
                    self.chain = 0;
                    self.events.push(Event::Missed);
                }
                return false;
            }
            true
        });
        self.things = all;
    }
}

/// The controls of a whole game, as (what was held, for how many ticks).
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Tape(pub Vec<(u8, u16)>);

impl Tape {
    pub fn add(&mut self, input: u8) {
        match self.0.last_mut() {
            Some((i, n)) if *i == input && *n < u16::MAX => *n += 1,
            _ => self.0.push((input, 1)),
        }
    }
    pub fn ticks(&self) -> u32 {
        self.0.iter().map(|r| r.1 as u32).fold(0, u32::saturating_add)
    }
    /// Play it again. The score, if it is one whole finished game.
    pub fn replay(&self, seed: u64) -> Option<u32> {
        if self.0.len() > RUNS_MAX || self.ticks() > TICKS_MAX {
            return None;
        }
        let mut r = Run::new(seed);
        for (i, n) in &self.0 {
            for _ in 0..*n {
                if r.over() {
                    return None;
                }
                r.step(*i);
            }
        }
        r.over().then_some(r.score)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Score {
    pub key: String,
    pub name: String,
    pub score: u32,
    pub time: u64,
}

pub const SCORES_MAX: usize = 10;

#[cfg(test)]
mod tests {
    use super::*;
    /// A simple player: go for the lowest thing worth having.
    fn bot(r: &Run) -> u8 {
        let safe = |t: &&Thing| t.kind != Kind::Static && t.y < Y * SUB;
        let mut i = 0;
        let want = r.things.iter().filter(safe).max_by_key(|t| t.y);
        if let Some(t) = want {
            if let Kind::Tone(c) = t.kind {
                if c != r.tone && r.held & SWITCH == 0 {
                    i |= SWITCH;
                }
            }
            if t.x < r.x - 2 * SUB {
                i |= LEFT;
            } else if t.x > r.x + 2 * SUB {
                i |= RIGHT;
            }
        }
        i
    }

    #[test]
    fn a_game_replays_to_the_same_score() {
        let mut scores = vec![];
        for seed in 1..40u64 {
            let (mut r, mut tape) = (Run::new(seed), Tape::default());
            while !r.over() {
                let i = bot(&r);
                tape.add(i);
                r.step(i);
            }
            assert_eq!(tape.replay(seed), Some(r.score));
            // touched up in any way, it is no longer that game
            let mut longer = tape.clone();
            longer.add(0);
            assert_eq!(longer.replay(seed), None);
            let mut shorter = tape.clone();
            shorter.0.pop();
            assert_eq!(shorter.replay(seed), None);
            scores.push((r.score, r.tick / 50));
        }
        scores.sort();
        let mid = scores[scores.len() / 2];
        // long enough to be fun, short enough to want another go
        assert!(mid.0 > 200 && mid.1 > 15 && mid.1 < 400, "a middling game: {mid:?}");
    }
    #[test]
    fn doing_nothing_ends_by_itself() {
        for seed in 1..20 {
            let mut r = Run::new(seed);
            while !r.over() {
                r.step(0);
            }
            assert!(r.tick < TICKS_MAX / 4, "{}", r.tick);
        }
    }
    #[test]
    fn silly_tapes() {
        assert_eq!(Tape::default().replay(5), None);
        assert_eq!(Tape(vec![(255, u16::MAX); 3]).replay(5), None);
    }
}
