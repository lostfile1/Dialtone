//! Voices, squeezed the way telephone exchanges did it: IMA ADPCM, four
//! bits to a sample. Each packet stands alone.

/// samples a second, and in one packet (40 ms)
pub const VOICE_RATE: u32 = 16_000;
pub const VOICE_FRAME: usize = 640;
/// longest a packet can be, as text
pub const VOICE_MAX: usize = 440;
/// how far a voice carries, in tiles, and how many are heard at once
pub const VOICE_REACH: i32 = 16;
pub const VOICES_MAX: usize = 8;

const STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484,
    7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];
const TURN: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];

/// Where the coder is: the last sample, and how big its steps are. The
/// speaker keeps it from packet to packet.
#[derive(Clone, Copy, Default)]
pub struct Coder {
    at: i32,
    step: i32,
}

impl Coder {
    /// The sample a code stands for, moving on to it.
    fn take(&mut self, code: u8) -> i16 {
        let s = STEPS[self.step as usize];
        let c = code as i32;
        let mut d = s >> 3;
        d += if c & 4 != 0 { s } else { 0 } + if c & 2 != 0 { s >> 1 } else { 0 } + if c & 1 != 0 { s >> 2 } else { 0 };
        self.at = (self.at + if c & 8 != 0 { -d } else { d }).clamp(-32768, 32767);
        self.step = (self.step + TURN[(c & 7) as usize]).clamp(0, 88);
        self.at as i16
    }
    fn give(&mut self, x: i16) -> u8 {
        let s = STEPS[self.step as usize];
        let mut d = x as i32 - self.at;
        let mut c = 0;
        if d < 0 {
            c = 8;
            d = -d;
        }
        for (bit, part) in [(4, s), (2, s >> 1), (1, s >> 2)] {
            if d >= part {
                c |= bit;
                d -= part;
            }
        }
        self.take(c);
        c
    }
    pub fn pack(&mut self, pcm: &[i16]) -> String {
        let a = (self.at as i16).to_le_bytes();
        let mut b = vec![a[0], a[1], self.step as u8];
        b.extend(pcm.chunks(2).map(|p| self.give(p[0]) | (p.get(1).map_or(0, |x| self.give(*x)) << 4)));
        to_text(&b)
    }
}

pub fn unpack(text: &str) -> Option<Vec<i16>> {
    if text.len() > VOICE_MAX {
        return None;
    }
    let b = from_text(text)?;
    let (head, rest) = b.split_at_checked(3)?;
    let mut c = Coder { at: i16::from_le_bytes([head[0], head[1]]) as i32, step: head[2] as i32 };
    if c.step > 88 {
        return None;
    }
    Some(rest.iter().flat_map(|b| [c.take(b & 15), c.take(b >> 4)]).collect())
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn to_text(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 4 / 3 + 3);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            s.push(LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    s
}

fn from_text(s: &str) -> Option<Vec<u8>> {
    let mut v = Vec::with_capacity(s.len() * 3 / 4);
    for c in s.as_bytes().chunks(4) {
        if c.len() == 1 {
            return None;
        }
        let mut n = 0u32;
        for i in 0..4 {
            let x = match c.get(i) {
                Some(b @ b'A'..=b'Z') => b - b'A',
                Some(b @ b'a'..=b'z') => b - b'a' + 26,
                Some(b @ b'0'..=b'9') => b - b'0' + 52,
                Some(b'+') => 62,
                Some(b'/') => 63,
                Some(_) => return None,
                None => 0,
            };
            n = n << 6 | x as u32;
        }
        v.extend(&n.to_be_bytes()[1..c.len()]);
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_voice_survives() {
        // two tones that swell, like a vowel
        let pcm: Vec<i16> = (0..VOICE_FRAME * 25).map(|i| {
            let t = i as f32 / VOICE_RATE as f32;
            let tone = |f: f32| (t * f * std::f32::consts::TAU).sin();
            ((tone(220.0) * 0.6 + tone(700.0) * 0.4) * 9000.0 * (t * 3.0).sin().abs()) as i16
        }).collect();
        let mut c = Coder::default();
        let mut out = vec![];
        for f in pcm.chunks(VOICE_FRAME) {
            let p = c.pack(f);
            assert!(p.len() <= VOICE_MAX, "{}", p.len());
            out.extend(unpack(&p).unwrap());
        }
        assert_eq!(out.len(), pcm.len());
        let (mut sig, mut err) = (0f64, 0f64);
        for (a, b) in pcm.iter().zip(&out) {
            sig += (*a as f64).powi(2);
            err += (*a as f64 - *b as f64).powi(2);
        }
        assert!(10.0 * (sig / err).log10() > 22.0, "{}", 10.0 * (sig / err).log10());
    }
    #[test]
    fn rubbish() {
        for s in ["", "A", "AAA", "AAB/", "!!!!", "é", &"A".repeat(VOICE_MAX + 1)] {
            let _ = unpack(s);
        }
        assert!(unpack("").is_none() && unpack("AAD/").is_none() && unpack("AA!A").is_none());
        for n in 0..50u8 {
            let b: Vec<u8> = (0..n).map(|i| i.wrapping_mul(37)).collect();
            assert_eq!(from_text(&to_text(&b)).unwrap(), b);
        }
    }
}
