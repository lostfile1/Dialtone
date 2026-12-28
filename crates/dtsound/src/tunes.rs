//! The jukebox's own tunes: written for Dialtone, and played by a few
//! simple waves the way an old sound chip would.

use crate::RATE;

pub struct Tune {
    pub id: &'static str,
    pub bpm: f32,
    /// eighth notes in a bar
    pub beat: usize,
    /// one chord a bar: root (MIDI number) and the notes above it
    chords: &'static [(i32, &'static [i32])],
    /// eighth notes; "-" holds, "." rests, "|" is only for reading
    melody: &'static str,
    /// chord notes to run through, in sixteenths
    arp: &'static [usize],
    /// per sixteenth: k kick, s snare, h hat
    drums: &'static str,
    /// per eighth: does the bass strike?
    bass: &'static str,
    pub rounds: usize,
    lead: Wave,
}

#[derive(Clone, Copy)]
enum Wave {
    Pulse(f32),
    Triangle,
    Soft,
}

const MAJ: &[i32] = &[0, 4, 7, 12];
const MIN: &[i32] = &[0, 3, 7, 12];
const MAJ7: &[i32] = &[0, 4, 7, 11];
const MIN7: &[i32] = &[0, 3, 7, 10];
const DOM: &[i32] = &[0, 4, 7, 10];

pub const TUNES: [Tune; 5] = [
    Tune {
        id: "dialup", bpm: 120.0, beat: 8, rounds: 4, lead: Wave::Pulse(0.25),
        chords: &[(48, MAJ), (43, MAJ), (45, MIN), (41, MAJ), (48, MAJ), (43, MAJ), (41, MAJ), (43, DOM)],
        melody: "c5 - e5 g5 - e5 g5 a5 | b5 - g5 d5 - g5 - . | a5 - e5 c5 - e5 a5 g5 | f5 - a5 c6 - a5 f5 . | e5 - g5 c6 - g5 e5 c5 | d5 - g5 b5 - g5 d5 . | c5 f5 a5 c6 - a5 f5 a5 | g5 - f5 d5 b4 - g4 .",
        arp: &[0, 1, 2, 3, 2, 1, 2, 1], drums: "k.h.s.h.k.hks.h.", bass: "x.xx.xx.",
    },
    Tune {
        id: "teal", bpm: 78.0, beat: 8, rounds: 3, lead: Wave::Soft,
        chords: &[(41, MAJ7), (40, MIN7), (38, MIN7), (48, MAJ7), (41, MAJ7), (43, DOM), (45, MIN7), (43, DOM)],
        melody: ". . a4 - c5 - e5 - | d5 - - b4 - - g4 - | . . f4 - a4 - c5 - | b4 - - - g4 - e4 - | . . c5 - e5 - g5 - | f5 - e5 - d5 - b4 - | c5 - - - a4 - - - | g4 - - - . . . .",
        arp: &[0, 2, 1, 3, 2, 3, 1, 2], drums: "k...h...s..kh.h.", bass: "x..x....",
    },
    Tune {
        id: "market", bpm: 104.0, beat: 8, rounds: 4, lead: Wave::Pulse(0.5),
        chords: &[(45, MIN), (41, MAJ), (43, MAJ), (40, MIN), (45, MIN), (41, MAJ), (38, MIN), (40, DOM)],
        melody: "a4 - c5 e5 d5 - c5 b4 | c5 - a4 f4 - a4 c5 - | b4 - d5 g5 f5 - d5 b4 | e5 - - b4 - g4 e4 . | a4 b4 c5 e5 a5 - g5 e5 | f5 - e5 c5 a4 - c5 - | d5 - f5 a5 - f5 e5 d5 | e5 - g#4 - b4 - e4 .",
        arp: &[3, 2, 1, 2, 0, 2, 1, 2], drums: "k..hs.h.k.k.s.hh", bass: "x.x.xx.x",
    },
    Tune {
        id: "waltz", bpm: 150.0, beat: 6, rounds: 8, lead: Wave::Triangle,
        chords: &[(43, MAJ), (50, MAJ), (40, MIN), (48, MAJ), (43, MAJ), (50, MAJ), (48, MAJ), (43, MAJ)],
        melody: "d5 - - g5 - b5 | a5 - - f#5 - d5 | g5 - - e5 - b4 | c5 - e5 g5 - - | b5 - - g5 - d5 | f#5 - a5 d6 - - | e5 - g5 c6 b5 a5 | g5 - - - . .",
        arp: &[0, 1, 2, 3, 2, 1], drums: "k...h.s.h...", bass: "x.....",
    },
    Tune {
        id: "boiler", bpm: 126.0, beat: 8, rounds: 4, lead: Wave::Pulse(0.12),
        chords: &[(40, MIN), (40, MIN), (48, MAJ), (50, MAJ), (40, MIN), (40, MIN), (43, MAJ), (45, MAJ)],
        melody: "e5 . e5 . g5 . e5 . | . . b4 d5 e5 - - . | c5 . c5 . e5 . g5 . | f#5 - d5 - a4 - . . | b5 . b5 . g5 . e5 . | . . d5 e5 g5 - - . | b4 d5 g5 - d5 - b4 . | c#5 - e5 - a5 - - .",
        arp: &[0, 0, 3, 0, 2, 0, 3, 1], drums: "k.h.k.h.k.hsk.hh", bass: "xxxxxxxx",
    },
];

fn hz(midi: f32) -> f32 {
    440.0 * 2f32.powf((midi - 69.0) / 12.0)
}

fn midi(s: &str) -> i32 {
    let b = s.as_bytes();
    let base = match b[0] { b'c' => 0, b'd' => 2, b'e' => 4, b'f' => 5, b'g' => 7, b'a' => 9, _ => 11 };
    let sharp = (b[1] == b'#') as i32;
    let oct = (b[b.len() - 1] - b'0') as i32;
    12 * (oct + 1) + base + sharp
}

/// Quiet pseudo-random noise that is the same every time.
fn noise(n: u32) -> f32 {
    let mut h = n.wrapping_mul(0x9e3779b1);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85ebca77);
    h ^= h >> 13;
    h as f32 / u32::MAX as f32 * 2.0 - 1.0
}

struct Score {
    out: Vec<f32>,
}

impl Score {
    /// Add one note. `keep` is how long it is held, in samples.
    fn note(&mut self, at: usize, keep: usize, f: f32, wave: Wave, vol: f32, pan: f32) {
        let tail = RATE as usize / 12;
        let (l, r) = ((1.0 - pan).min(1.0), (1.0 + pan).min(1.0));
        // a softened pulse: one that jumps straight up and down rasps
        let mut low = 0.0f32;
        for i in 0..keep + tail {
            let k = (at + i) * 2;
            if k + 1 >= self.out.len() {
                return;
            }
            let t = i as f32 / RATE as f32;
            let ph = (f * t).fract();
            let raw = match wave {
                Wave::Pulse(d) => if ph < d { 1.0 } else { -d / (1.0 - d) },
                Wave::Triangle => 1.0 - 4.0 * (ph - 0.5).abs(),
                Wave::Soft => { let v = (5.0 * t * std::f32::consts::TAU).sin() * 0.002; let p = f * t + v; (p * std::f32::consts::TAU).sin() + 0.25 * (2.0 * p * std::f32::consts::TAU).sin() }
            };
            low += (raw - low) * 0.35;
            let attack = (i as f32 / (0.006 * RATE as f32)).min(1.0);
            let release = if i < keep { 1.0 } else { 1.0 - (i - keep) as f32 / tail as f32 };
            let env = attack * release * (0.45 + 0.55 * (-t * 4.0).exp());
            let v = low * env * vol;
            self.out[k] += v * l;
            self.out[k + 1] += v * r;
        }
    }

    fn drum(&mut self, at: usize, kind: u8) {
        let (n, vol) = match kind { b'k' => (0.22, 0.5), b's' => (0.16, 0.2), _ => (0.05, 0.07) };
        let mut last = 0.0;
        for i in 0..(n * RATE as f32) as usize {
            let k = (at + i) * 2;
            if k + 1 >= self.out.len() {
                return;
            }
            let t = i as f32 / RATE as f32;
            let fade = (1.0 - t / n).powi(2);
            let hiss = noise((at + i) as u32);
            let v = match kind {
                // a falling tone; the phase is the falling pitch summed up
                b'k' => ((48.0 * t + 2.2 * (1.0 - (-t * 38.0).exp())) * std::f32::consts::TAU).sin(),
                b's' => hiss * 0.8 + (185.0 * t * std::f32::consts::TAU).sin() * 0.5,
                // only the bright part of the noise
                _ => hiss - last,
            };
            last = hiss;
            let v = v * fade * vol;
            self.out[k] += v;
            self.out[k + 1] += v;
        }
    }
}

impl Tune {
    fn step(&self) -> f32 {
        30.0 / self.bpm
    }
    /// One time through the chords, in samples.
    fn round(&self) -> usize {
        (self.step() * (self.beat * self.chords.len()) as f32 * RATE as f32) as usize
    }
    pub fn len_ms(&self) -> u32 {
        (self.round() as u64 * self.rounds as u64 * 1000 / RATE as u64) as u32
    }

    /// The whole tune as stereo samples.
    pub fn render(&self) -> Vec<f32> {
        let sr = RATE as f32;
        let round = self.round();
        let mut s = Score { out: vec![0.0; round * self.rounds * 2] };
        let notes: Vec<&str> = self.melody.split_whitespace().filter(|t| *t != "|").collect();
        for r in 0..self.rounds {
            let base = r * round;
            let last = r + 1 == self.rounds;
            for (bar, (root, up)) in self.chords.iter().enumerate() {
                let at = |eighths: f32| base + (((bar * self.beat) as f32 + eighths) * self.step() * sr) as usize;
                for (i, c) in self.bass.bytes().enumerate().filter(|(_, c)| *c == b'x') {
                    let _ = c;
                    let up8 = if i % 4 == 3 { 12 } else { 0 };
                    s.note(at(i as f32), (self.step() * 0.8 * sr) as usize, hz((root - 12 + up8) as f32), Wave::Triangle, 0.34, 0.0);
                }
                for i in 0..self.beat * 2 {
                    let n = up[self.arp[i % self.arp.len()] % up.len()];
                    let pan = if i % 2 == 0 { -0.45 } else { 0.45 };
                    s.note(at(i as f32 / 2.0), (self.step() * 0.35 * sr) as usize, hz((root + 12 + n) as f32), Wave::Pulse(0.5), 0.055, pan);
                }
                // the first time round builds up; drums come in half way
                if r > 0 || bar * 2 >= self.chords.len() {
                    for (i, d) in self.drums.bytes().enumerate().filter(|(_, d)| *d != b'.') {
                        s.drum(at(i as f32 / 2.0), d);
                    }
                }
            }
            // the melody waits for the second time round
            if r > 0 {
                let mut i = 0;
                while i < notes.len() {
                    let held = 1 + notes[i + 1..].iter().take_while(|t| **t == "-").count();
                    if notes[i] != "." && notes[i] != "-" {
                        let at = base + (i as f32 * self.step() * sr) as usize;
                        let keep = (held as f32 * self.step() * 0.9 * sr) as usize;
                        let f = hz(midi(notes[i]) as f32);
                        s.note(at, keep, f, self.lead, 0.15, 0.1);
                        // an echo off to one side
                        s.note(at + (self.step() * 1.5 * sr) as usize, keep / 2, f, self.lead, 0.045, -0.7);
                    }
                    i += held;
                }
            }
            if last {
                let n = s.out.len();
                let fade = (sr * 3.0) as usize * 2;
                for i in 0..fade.min(n) {
                    s.out[n - 1 - i] *= i as f32 / fade as f32;
                }
            }
        }
        s.out
    }

    #[cfg(test)]
    fn check(&self) {
        let n = self.melody.split_whitespace().filter(|t| *t != "|").count();
        assert_eq!(n, self.beat * self.chords.len(), "{} melody", self.id);
        for (i, bar) in self.melody.split('|').enumerate() {
            assert_eq!(bar.split_whitespace().count(), self.beat, "{} bar {}", self.id, i + 1);
        }
        assert_eq!(self.drums.len(), self.beat * 2, "{} drums", self.id);
        assert_eq!(self.bass.len(), self.beat, "{} bass", self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scores_add_up() {
        for t in &TUNES {
            t.check();
        }
        assert_eq!((midi("a4"), midi("c4"), midi("g#4")), (69, 60, 68));
    }
    #[test]
    fn levels_are_sensible() {
        for t in &TUNES {
            let p = t.render();
            assert_eq!((p.len() / 2) as u64 * 1000 / RATE as u64, t.len_ms() as u64);
            let peak = p.iter().fold(0.0f32, |a, b| a.max(b.abs()));
            let rms = (p.iter().map(|x| x * x).sum::<f32>() / p.len() as f32).sqrt();
            assert!(peak < 1.4 && rms > 0.05 && rms < 0.35, "{}: peak {peak}, rms {rms}", t.id);
        }
    }
}
