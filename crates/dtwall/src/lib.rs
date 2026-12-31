//! What is behind the windows: one colour, a fade, a pattern, a scene drawn
//! in the colours of the theme, or a picture of one's own.

pub mod cursor;

use dtui::{mix, setting, set_setting, Theme};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fit {
    Fill,
    Whole,
    Stretch,
    Middle,
    Tiles,
}
pub const FITS: [(&str, &str, Fit); 5] = [("fill", "Fill", Fit::Fill), ("whole", "Whole", Fit::Whole), ("stretch", "Stretch", Fit::Stretch), ("middle", "Middle", Fit::Middle), ("tiles", "Tiles", Fit::Tiles)];

#[derive(Clone, PartialEq, Debug)]
pub enum Wall {
    Plain,
    Fade,
    /// one of PATTERNS, or of SCENES
    Pattern(usize),
    Scene(usize),
    Picture(PathBuf, Fit),
}

/// Eight rows of eight points each.
pub const PATTERNS: [(&str, &str, [u8; 8]); 10] = [
    ("dots", "Dots", [0b00000000, 0b01000000, 0b00000000, 0b00000000, 0b00000000, 0b00000100, 0b00000000, 0b00000000]),
    ("checks", "Checks", [0xf0, 0xf0, 0xf0, 0xf0, 0x0f, 0x0f, 0x0f, 0x0f]),
    ("weave", "Weave", [0b11111000, 0b01110100, 0b00100010, 0b01000111, 0b10001111, 0b00010111, 0b00100010, 0b01110001]),
    ("slant", "Slant", [0b11000000, 0b01100000, 0b00110000, 0b00011000, 0b00001100, 0b00000110, 0b00000011, 0b10000001]),
    ("bricks", "Bricks", [0xff, 0b10000000, 0b10000000, 0b10000000, 0xff, 0b00001000, 0b00001000, 0b00001000]),
    ("scales", "Scales", [0b10000010, 0b01000100, 0b00111000, 0b00000000, 0b00101000, 0b01000100, 0b10000011, 0b00000000]),
    ("grid", "Grid", [0xff, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80]),
    ("waves", "Waves", [0b00000000, 0b00110000, 0b01001000, 0b10000100, 0b00000011, 0b00000000, 0b00000000, 0b00000000]),
    ("zigzag", "Zigzag", [0b10000001, 0b01000010, 0b00100100, 0b00011000, 0b00000000, 0b00000000, 0b00000000, 0b00000000]),
    ("plus", "Crosses", [0b00010000, 0b00111000, 0b00010000, 0b00000000, 0b00000001, 0b10000011, 0b00000001, 0b00000000]),
];
/// the first of those for a season
const SEASONAL: usize = 6;
pub const SCENES: [(&str, &str); 12] = [("horizon", "Horizon"), ("hills", "Hills"), ("city", "City"), ("dial", "Dial"), ("space", "Space"), ("clouds", "Clouds"), ("spring", "Spring"), ("beach", "Beach"), ("autumn", "Autumn"), ("haunted", "Haunted"), ("snow", "Snow"), ("fireworks", "New Year")];

/// A picture bigger than this is not opened: points, and bytes on disk.
const POINTS_MAX: usize = 80_000_000;
const BYTES_MAX: u64 = 100_000_000;

impl Wall {
    pub fn load() -> Wall {
        let kind = setting("wall").unwrap_or_default();
        match kind.split_once(':') {
            Some(("pattern", n)) => PATTERNS.iter().position(|p| p.0 == n).map_or(Wall::Plain, Wall::Pattern),
            Some(("scene", n)) => SCENES.iter().position(|p| p.0 == n).map_or(Wall::Plain, Wall::Scene),
            _ if kind == "fade" => Wall::Fade,
            _ if kind == "picture" => {
                let fit = setting("wallfit").unwrap_or_default();
                setting("wallfile").map_or(Wall::Plain, |f| Wall::Picture(f.into(), FITS.iter().find(|x| x.0 == fit).map_or(Fit::Fill, |x| x.2)))
            }
            _ => Wall::Plain,
        }
    }
    pub fn keep(&self) {
        let kind = match self {
            Wall::Plain => "plain".into(),
            Wall::Fade => "fade".into(),
            Wall::Pattern(i) => format!("pattern:{}", PATTERNS[*i].0),
            Wall::Scene(i) => format!("scene:{}", SCENES[*i].0),
            Wall::Picture(p, fit) => {
                set_setting("wallfile", &p.display().to_string());
                set_setting("wallfit", FITS.iter().find(|f| f.2 == *fit).unwrap().0);
                "picture".into()
            }
        };
        set_setting("wall", &kind);
    }
    /// Is it for one season only?
    pub fn seasonal(&self) -> bool {
        matches!(self, Wall::Scene(i) if *i >= SEASONAL)
    }
    /// Everything there is but pictures.
    pub fn all() -> Vec<(Wall, &'static str)> {
        let mut v = vec![(Wall::Plain, "Plain"), (Wall::Fade, "Fade")];
        v.extend(SCENES.iter().enumerate().map(|(i, s)| (Wall::Scene(i), s.1)));
        v.extend(PATTERNS.iter().enumerate().map(|(i, p)| (Wall::Pattern(i), p.1)));
        v
    }
    /// As it is on a screen this big. A picture that can't be opened gives
    /// the reason.
    pub fn draw(&self, w: usize, h: usize, t: &Theme) -> Result<Vec<u32>, String> {
        Ok(match self {
            Wall::Plain => vec![t.desk; w * h],
            Wall::Fade => fade(w, h, t.desk, away(t.desk, 0.55)),
            Wall::Pattern(i) => {
                let (a, b, rows) = (t.desk, away(t.desk, 0.2), PATTERNS[*i].2);
                (0..w * h).map(|p| if rows[p / w / 2 % 8] >> (7 - p % w / 2 % 8) & 1 == 1 { b } else { a }).collect()
            }
            Wall::Scene(i) => scene(*i, w, h, t),
            Wall::Picture(p, fit) => place(&open(p)?, w, h, *fit, t.desk),
        })
    }
}

/// Further on, towards black, or from a dark colour towards white.
fn away(c: u32, by: f32) -> u32 {
    if dtui::bright(c) > 0.045 { mix(c, 0, by) } else { mix(c, 0xffffff, by * 0.45) }
}

const BAYER: [u32; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
/// One of two colours, by how far between them a point is; in dots, as it
/// used to be done.
fn dither(a: u32, b: u32, v: f32, x: usize, y: usize) -> u32 {
    const STEPS: f32 = 12.0;
    let s = v.clamp(0.0, 1.0) * STEPS;
    let up = s.fract() * 16.0 > BAYER[y % 4 * 4 + x % 4] as f32 + 0.5;
    mix(a, b, ((s.floor() + up as u32 as f32) / STEPS).min(1.0))
}
fn fade(w: usize, h: usize, a: u32, b: u32) -> Vec<u32> {
    (0..w * h).map(|p| dither(a, b, (p / w) as f32 / h.max(1) as f32, p % w / 2, p / w / 2)).collect()
}

// ---- scenes ----

/// The same small number for the same place each time.
fn dice(a: i32, b: i32) -> u32 {
    let mut h = (a as u32).wrapping_mul(0x9e37_79b1) ^ (b as u32).wrapping_mul(0x85eb_ca77);
    h ^= h >> 15;
    h = h.wrapping_mul(0xc2b2_ae3d);
    h ^ h >> 13
}

struct Canvas {
    w: i32,
    h: i32,
    px: Vec<u32>,
}
impl Canvas {
    fn set(&mut self, x: i32, y: i32, c: u32) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize] = c;
        }
    }
    fn block(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        for j in y.max(0)..(y + h).min(self.h) {
            for i in x.max(0)..(x + w).min(self.w) {
                self.set(i, j, c);
            }
        }
    }
    fn disc(&mut self, cx: i32, cy: i32, r: i32, c: impl Fn(i32, i32) -> Option<u32>) {
        for y in -r..=r {
            for x in -r..=r {
                if x * x + y * y <= r * r {
                    if let Some(c) = c(x, y) {
                        self.set(cx + x, cy + y, c);
                    }
                }
            }
        }
    }
    fn sky(&mut self, to: i32, a: u32, b: u32) {
        for y in 0..to.min(self.h) {
            for x in 0..self.w {
                let c = dither(a, b, y as f32 / to.max(1) as f32, x as usize, y as usize);
                self.set(x, y, c);
            }
        }
    }
    fn stars(&mut self, to: i32, c: &[u32], one_in: u32) {
        for y in 0..to.min(self.h) {
            for x in 0..self.w {
                let d = dice(x, y);
                if d % one_in == 0 {
                    self.set(x, y, c[(d >> 12) as usize % c.len()]);
                }
            }
        }
    }
}

/// One for each time of the year, in colours of its own with a little of the
/// theme's.
fn season(c: &mut Canvas, which: usize, t: &Theme) {
    let (w, h) = (c.w, c.h);
    let own = |x: u32| mix(x, t.desk, 0.1);
    let hill = |c: &mut Canvas, at: f32, up: f32, by: f32, col: u32| {
        for x in 0..w {
            let f = x as f32 / h as f32;
            let y = (h as f32 * (at + up * (f * 2.1 + by).sin() + up * 0.4 * (f * 5.3 + by * 3.0).sin())) as i32;
            c.block(x, y, 1, h - y, col);
        }
    };
    // a round tree: trunk, then heaps of leaves with the light from the left
    let tree = |c: &mut Canvas, x: i32, y: i32, r: i32, cols: [u32; 3], n: i32| {
        c.block(x - r / 7, y - r, (r / 4).max(2), r, own(0x5a3a26));
        for (pass, col) in cols.iter().enumerate() {
            for q in 0..8 {
                let d = dice(n * 31 + q, 5);
                let a = q as f32 * 0.9;
                // seven round one in the middle
                let out = if q == 7 { 0.0 } else { r as f32 };
                let (dx, dy) = ((a.cos() * out * 0.55) as i32, (a.sin() * out * 0.38) as i32);
                let s = r * (9 + (d % 4) as i32) / 24;
                c.disc(x + dx - pass as i32 * r / 9, y - r * 3 / 2 + dy - pass as i32 * r / 9, s - pass as i32 * r / 9, |a, b| (pass == 0 || dice(a + q * 40, b + n) % 5 > pass as u32).then_some(*col));
            }
        }
    };
    let house = |c: &mut Canvas, x: i32, y: i32, s: i32, wall: u32, roof: u32, lit: u32, snow: bool| {
        c.block(x, y - s, s * 3 / 2, s, wall);
        for r in 0..s * 3 / 4 {
            c.block(x - 2 + r, y - s - r, s * 3 / 2 + 4 - 2 * r, 1, if snow && r % (s * 3 / 4) > 1 { own(0xf4f8fc) } else { roof });
        }
        c.block(x + s / 5, y - s * 3 / 4, s / 3, s / 3, lit);
        c.block(x + s * 7 / 8, y - s * 2 / 3, s / 3, s * 2 / 3, roof);
    };
    match which {
        // spring: hills, and cherry trees in blossom
        0 => {
            c.sky(h * 7 / 10, own(0x7cc0ec), own(0xfce4ec));
            for n in 0..5 {
                let d = dice(n, 77);
                let (x, y) = ((d % w.max(1) as u32) as i32, h * (8 + n * 7) / 100);
                for q in 0..4 {
                    c.disc(x + q * 7, y, 6 - (q - 1).abs() * 2, |_, b| (b < 2).then_some(0xffffff));
                }
            }
            hill(c, 0.60, 0.05, 0.4, own(0x9ccc8c));
            hill(c, 0.70, 0.04, 2.2, own(0x74b464));
            let pink = [own(0xc86c98), own(0xf0a0c0), own(0xffd4e4)];
            tree(c, w * 16 / 100, h * 82 / 100, h * 17 / 100, pink, 1);
            tree(c, w * 34 / 100, h * 76 / 100, h * 9 / 100, pink, 2);
            hill(c, 0.82, 0.03, 4.0, own(0x4c9848));
            tree(c, w * 80 / 100, h * 94 / 100, h * 26 / 100, pink, 3);
            for y in h * 84 / 100..h {
                for x in 0..w {
                    let d = dice(x, y);
                    if d % 90 == 0 {
                        c.block(x, y, 2, 2, [0xffffff, 0xf8d848, 0xf49cc0, 0xe85c78][(d >> 9) as usize % 4]);
                    }
                }
            }
            for n in 0..90 {
                let d = dice(n, 3);
                c.block((d % w.max(1) as u32) as i32, ((d >> 12) % h.max(1) as u32) as i32, 2, 1, pink[1 + n as usize % 2]);
            }
        }
        // summer: the sea in the afternoon
        1 => {
            c.sky(h / 2, own(0x3c9ce0), own(0xd4f0f8));
            c.disc(w * 78 / 100, h * 16 / 100, h * 8 / 100, |_, _| Some(0xfff0a0));
            let line = h / 2;
            for y in line..h * 76 / 100 {
                for x in 0..w {
                    let v = (y - line) as f32 / (h * 26 / 100).max(1) as f32;
                    let p = dither(own(0x1c78b0), own(0x4cc4cc), v, x as usize, y as usize);
                    c.set(x, y, if dice(x / 7, y) % 23 == 0 { 0xd8f4f8 } else { p });
                }
            }
            for x in 0..w {
                let f = x as f32 / h as f32;
                let y = (h as f32 * (0.74 + 0.012 * (f * 6.0).sin() + 0.02 * (f * 1.7).cos())) as i32;
                c.block(x, y, 1, 3, 0xf4fcfc);
                c.block(x, y + 3, 1, 5, own(0xd0b478));
                c.block(x, y + 8, 1, h, own(0xecd49c));
            }
            // a sail far out
            let (x, y, s) = (w * 30 / 100, line + 5, h * 9 / 100);
            for r in 0..s {
                c.block(x - r / 2, y - s - 2 + r, r / 2, 1, 0xffffff);
                c.block(x + 2, y - s - 2 + r, r / 3, 1, own(0xe85840));
            }
            c.block(x - s / 2, y, s, 3, own(0x7a3c20));
            // an umbrella, and who was here left a towel
            let (x, y, r) = (w * 22 / 100, h * 90 / 100, h * 14 / 100);
            c.block(x, y - r, 2, r + 3, 0xf4f0e0);
            c.disc(x + 1, y - r, r, |a, b| (b < 0).then_some([own(0xd83c34), 0xf8f4ea, own(0xf0b830), 0xf8f4ea, own(0xd83c34)][(((a + r) * 5 / (2 * r + 1)) as usize).min(4)]));
            for q in 0..5 {
                c.block(x + r / 2 + q * 5, y + 1, 5, h * 4 / 100, if q % 2 == 0 { own(0x2c8cc0) } else { 0xf8f4ea });
            }
            for n in 0..200 {
                let d = dice(n, 12);
                c.set((d % w.max(1) as u32) as i32, h * 80 / 100 + ((d >> 14) % (h as u32 / 5).max(1)) as i32, own(0xc8a868));
            }
        }
        // autumn: a wood by a road
        2 => {
            c.sky(h * 7 / 10, own(0xe89858), own(0xfce8c0));
            c.disc(w * 36 / 100, h * 44 / 100, h * 9 / 100, |_, _| Some(0xfff4c8));
            hill(c, 0.58, 0.05, 1.0, own(0xb87848));
            let kinds = [[0x8c3818, 0xd86828, 0xf49c40], [0x7c1c1c, 0xb83428, 0xe06038], [0xa87018, 0xe0a830, 0xf8d870], [0x6c4418, 0x9c6c28, 0xc89840]].map(|k| k.map(own));
            for n in 0..(w * 14 / h.max(1)).min(60) {
                let d = dice(n, 41);
                tree(c, n * h / 13 + (d % 9) as i32, h * (69 + (d >> 8) as i32 % 5) / 100, h * (6 + (d >> 5) as i32 % 4) / 100, kinds[(d >> 13) as usize % 4], n);
            }
            hill(c, 0.72, 0.02, 3.0, own(0xa06830));
            // the road goes back between the fields
            for y in h * 73 / 100..h {
                let v = (y - h * 73 / 100) as f32 / (h * 27 / 100).max(1) as f32;
                let half = (h as f32 * (0.015 + 0.16 * v)) as i32;
                let mid = w / 2 + ((v * 3.0).sin() * h as f32 * 0.10) as i32;
                c.block(mid - half, y, 2 * half, 1, own(if y % 5 == 0 { 0xc49c68 } else { 0xd4b080 }));
            }
            tree(c, w * 12 / 100, h * 95 / 100, h * 25 / 100, kinds[0], 91);
            tree(c, w * 88 / 100, h * 90 / 100, h * 21 / 100, kinds[2], 92);
            for n in 0..500 {
                let d = dice(n, 8);
                let y = h * 74 / 100 + ((d >> 14) % (h as u32 / 4).max(1)) as i32;
                c.block((d % w.max(1) as u32) as i32, y, 2, 1, kinds[(d >> 9) as usize % 4][1 + (d >> 20) as usize % 2]);
            }
        }
        // a house on a hill, late in October
        3 => {
            c.sky(h, own(0x140a24), own(0x7c3018));
            c.stars(h / 2, &[0xf4ecd8, 0xc8a0e0], 420);
            c.disc(w * 64 / 100, h * 30 / 100, h * 15 / 100, |x, y| Some(if dice(x / 5, y / 4) % 9 == 0 { 0xecc070 } else { 0xf8d888 }));
            hill(c, 0.80, 0.05, 2.6, 0x1c1024);
            let (x, y, s) = (w * 60 / 100, h * 77 / 100, h * 15 / 100);
            let dark = 0x0c0612;
            c.block(x, y - s, s * 3 / 2, s * 3 / 2, dark);
            c.block(x + s, y - s * 9 / 5, s / 2, s * 2, dark);
            c.block(x - s / 3, y - s * 13 / 10, s / 2, s * 2, dark);
            for r in 0..s / 2 {
                c.block(x + s - 3 + r * (s / 2 + 6) / s, y - s * 9 / 5 - r, (s / 2 + 6) - 2 * r * (s / 2 + 6) / s, 1, dark);
                c.block(x - s / 3 - 3 + r * (s / 2 + 6) / s, y - s * 13 / 10 - r, (s / 2 + 6) - 2 * r * (s / 2 + 6) / s, 1, dark);
                c.block(x - 2 + r, y - s - r / 2, s * 3 / 2 + 4 - 2 * r, 1, dark);
            }
            for (a, b) in [(s * 6 / 5, -s * 3 / 2), (-s / 6, -s), (s / 3, -s * 3 / 5), (s * 4 / 5, -s * 3 / 5)] {
                c.block(x + a, y + b, s / 8 + 1, s / 5 + 1, 0xf8a020);
            }
            hill(c, 0.845, 0.05, 2.6, 0x1c1024);
            // a bare tree
            let (x, y) = (w * 24 / 100, h * 88 / 100);
            let mut twigs = vec![(x as f32, y as f32, -1.55f32, h as f32 * 0.17, 0)];
            while let Some((x, y, a, len, deep)) = twigs.pop() {
                let (nx, ny) = (x + a.cos() * len, y + a.sin() * len);
                let n = (len * 2.0) as i32;
                let thick = (6 - deep * 2).max(1);
                for i in 0..=n {
                    let v = i as f32 / n.max(1) as f32;
                    c.block((x + (nx - x) * v) as i32, (y + (ny - y) * v) as i32, thick, thick.min(2), dark);
                }
                if deep < 4 {
                    let d = dice(nx as i32, deep * 7 + 1) % 20;
                    twigs.push((nx, ny, a - 0.35 - d as f32 * 0.02, len * 0.68, deep + 1));
                    twigs.push((nx, ny, a + 0.55 - d as f32 * 0.015, len * 0.62, deep + 1));
                }
            }
            hill(c, 0.90, 0.02, 5.0, 0x0a0510);
            for (n, s) in [(8, 7), (15, 5), (38, 6), (46, 9), (84, 8), (91, 6)] {
                let (x, y, s) = (w * n / 100, h * 90 / 100, h * s / 200);
                c.disc(x, y, s, |a, _| Some(if a.abs() % (s / 2 + 2) == s / 3 { 0xb05010 } else { 0xe87820 }));
                c.block(x - 1, y - s - 2, 3, 4, 0x2c6428);
                c.block(x - s / 2, y - s / 3, s / 3, s / 3, 0xfff080);
                c.block(x + s / 5, y - s / 3, s / 3, s / 3, 0xfff080);
                c.block(x - s / 2, y + s / 4, s, s / 4, 0xfff080);
            }
            for n in 0..7 {
                let d = dice(n, 55);
                let (x, y) = (w * 38 / 100 + (d % (w as u32 / 2).max(1)) as i32, h * (10 + (d >> 9) as i32 % 40) / 100);
                c.block(x - 1, y, 3, 2, dark);
                for q in 0..5 {
                    c.block(x - 2 - q, y - 2 + (q - 2).abs(), 1, 2, dark);
                    c.block(x + 2 + q, y - 2 + (q - 2).abs(), 1, 2, dark);
                }
            }
        }
        // winter: a village under snow
        4 => {
            c.sky(h * 8 / 10, own(0x14204c), own(0x7c88b8));
            c.stars(h / 2, &[0xffffff, 0xfff0c0], 380);
            c.disc(w * 20 / 100, h * 18 / 100, h * 5 / 100, |_, _| Some(0xf8f4e0));
            hill(c, 0.52, 0.09, 0.2, own(0x8c9cc8));
            hill(c, 0.64, 0.05, 1.9, own(0xb0c0e0));
            let fir = |c: &mut Canvas, x: i32, y: i32, s: i32| {
                c.block(x - s / 14, y - s / 6, (s / 7).max(1), s / 6, 0x3c2818);
                for k in 0..3 {
                    for r in 0..s * 2 / 5 {
                        let (yy, half) = (y - s + k * s / 4 + r, r * (3 + k) / 5);
                        c.block(x - half, yy, 2 * half + 1, 1, own(0x1c4c40));
                        c.block(x - half, yy, half * 2 / 3, 1, if r % 4 < 3 { 0xe8f0fa } else { own(0x1c4c40) });
                    }
                }
            };
            for n in 0..(w * 9 / h.max(1)).min(50) {
                let d = dice(n, 23);
                fir(c, n * h / 8 + (d % 11) as i32, h * (72 + (d >> 7) as i32 % 5) / 100, h * (12 + (d >> 11) as i32 % 9) / 100);
            }
            hill(c, 0.76, 0.02, 3.7, own(0xd4def0));
            for (n, s, wall) in [(28, 9, 0x8c4434), (42, 11, 0x6c5438), (60, 10, 0x4c5c84), (74, 8, 0x8c6c34)] {
                house(c, w * n / 100, h * (81 + n % 4) / 100, h * s / 100, own(wall), 0x3c2c30, 0xffd870, true);
            }
            hill(c, 0.86, 0.02, 0.9, 0xeef4fc);
            fir(c, w * 9 / 100, h * 95 / 100, h * 34 / 100);
            fir(c, w * 90 / 100, h * 97 / 100, h * 40 / 100);
            for n in 0..w * h / 330 {
                let d = dice(n, 19);
                let s = 1 + (d >> 28) as i32 % 5 / 4;
                c.block((d % w.max(1) as u32) as i32, (dice(n, 20) % h.max(1) as u32) as i32, s, s, 0xffffff);
            }
        }
        // the last night of the year, over a town by the water
        _ => {
            c.sky(h * 78 / 100, own(0x080820), own(0x38285c));
            c.stars(h / 2, &[0xc8c8e8], 700);
            let line = h * 78 / 100;
            let gold = [0xffd860, 0xff5c90, 0x60e0f0, 0xa0f070, 0xffffff, 0xff9c40];
            for (n, (x, y, r)) in [(20, 26, 17), (44, 17, 12), (66, 30, 20), (86, 18, 13), (33, 46, 9), (54, 48, 8)].into_iter().enumerate() {
                let (x, y, r) = (w * x / 100, h * y / 100, h * r / 100);
                let col = gold[n];
                for ray in 0..22 {
                    let a = ray as f32 / 22.0 * std::f32::consts::TAU;
                    for i in r / 4..r {
                        let v = i as f32 / r as f32;
                        if i % 3 != 0 || v > 0.8 {
                            let fall = (v * v * r as f32 * 0.14) as i32;
                            let s = if i > r - 3 { 2 } else { 1 };
                            c.block(x + (a.cos() * i as f32) as i32, y + (a.sin() * i as f32) as i32 + fall, s, s, mix(0x181030, col, 0.25 + v * 0.75));
                        }
                    }
                }
                c.disc(x, y, r / 14, |_, _| Some(mix(col, 0xffffff, 0.6)));
            }
            let mut x = 0;
            let mut n = 0;
            while x < w {
                let d = dice(n, 66);
                let (bw, bh) = (9 + (d % 15) as i32, h * (5 + (d >> 8) as i32 % 15) / 100);
                c.block(x, line - bh, bw, bh, 0x100c1c);
                for wy in (line - bh + 3..line - 2).step_by(4) {
                    for wx in (x + 2..x + bw - 2).step_by(3) {
                        if dice(wx, wy) % 3 == 0 {
                            c.block(wx, wy, 1, 2, 0xf8c860);
                        }
                    }
                }
                x += bw + (d >> 20) as i32 % 2;
                n += 1;
            }
            // and all of it again in the water
            for y in line..h {
                for x in 0..w {
                    let up = (line - 1 - (y - line) * 3).max(0);
                    let xx = (x + (dice(y, 4) % 5) as i32 - 2).clamp(0, w - 1);
                    let p = c.px[(up * w + xx) as usize];
                    c.set(x, y, mix(p, 0x0c1030, 0.5));
                }
            }
        }
    }
}

fn scene(which: usize, w: usize, h: usize, t: &Theme) -> Vec<u32> {
    // drawn small, with points as big as they were on old screens
    let k = (h / 270).max(1);
    let (sw, sh) = (w.div_ceil(k) as i32, h.div_ceil(k) as i32);
    let mut c = Canvas { w: sw, h: sh, px: vec![t.desk; (sw * sh) as usize] };
    let night = mix(t.desk, 0x05040c, 0.62);
    let paper = 0xf4ecd8;
    match which {
        // a striped sun over a floor of lines
        0 => {
            let line = sh * 58 / 100;
            c.sky(line, night, mix(t.title, t.hot, 0.45));
            c.stars(line / 2, &[paper, t.title2], 260);
            let r = sh * 27 / 100;
            let (a, b, back) = (t.accent, t.hot, line - r / 3);
            c.disc(sw / 2, back, r, |x, y| {
                // slits that get wider towards the bottom
                let v = (y + r) as f32 / (2 * r) as f32;
                let slit = v > 0.45 && (y + r) % (r / 6).max(3) < ((v - 0.45) * r as f32 * 0.19) as i32 + 1;
                (!slit).then(|| dither(a, b, v * 1.15, (x + r) as usize, (y + r) as usize))
            });
            let floor = mix(night, t.title, 0.35);
            c.block(0, line, sw, sh - line, floor);
            let glow = mix(t.title2, 0xffffff, 0.15);
            c.block(0, line, sw, 1, glow);
            let mut y = 1.0f32;
            while (y as i32) < sh - line {
                c.block(0, line + y as i32, sw, 1, mix(floor, glow, (0.35 + y / (sh - line) as f32 * 0.6).min(0.9)));
                y = y * 1.32 + 1.0;
            }
            for y in 1..sh - line {
                let z = y as f32 / (sh - line) as f32;
                let col = mix(floor, glow, 0.25 + z * 0.6);
                for n in -24..=24 {
                    c.set(sw / 2 + (n as f32 * sw as f32 * (0.012 + 0.11 * z)) as i32, line + y, col);
                }
            }
        }
        // hills behind hills, and a moon
        1 => {
            c.sky(sh, night, mix(t.desk, t.title, 0.4));
            c.stars(sh * 6 / 10, &[paper, paper, t.accent], 340);
            let (mx, my, r) = (sw * 73 / 100, sh * 24 / 100, sh * 8 / 100);
            c.disc(mx, my, r, |x, y| Some(if [(-r / 3, -r / 4, r / 4), (r / 3, r / 5, r / 5), (-r / 8, r / 2, r / 6)].iter().any(|(a, b, q)| (x - a).pow(2) + (y - b).pow(2) < q * q) { mix(paper, t.desk, 0.25) } else { paper }));
            for n in 0..4 {
                let col = mix(mix(t.desk, t.title2, 0.25), 0x04040a, 0.2 + n as f32 * 0.22);
                let base = sh as f32 * (0.56 + n as f32 * 0.11);
                for x in 0..sw {
                    let f = x as f32 / sh as f32;
                    let q = n as f32;
                    let y = base + sh as f32 * (0.055 * (f * (2.3 + q * 0.7) + q * 2.1).sin() + 0.03 * (f * (5.1 + q) + q * 4.0).sin() + 0.006 * (f * 31.0 + q).sin());
                    c.block(x, y as i32, 1, sh - y as i32, col);
                }
            }
            // a house with somebody at home
            let (x, y) = (sw * 26 / 100, sh * 83 / 100);
            c.block(x, y, 16, 10, mix(t.desk, 0, 0.8));
            for r in 0..7 {
                c.block(x - 2 + r, y - r, 20 - 2 * r, 1, mix(t.desk, 0, 0.8));
            }
            c.block(x + 3, y + 3, 4, 4, t.accent);
            c.block(x + 10, y + 3, 3, 7, mix(t.accent, t.hot, 0.5));
        }
        // a town at night
        2 => {
            c.sky(sh, night, mix(t.title, t.hot, 0.35));
            c.stars(sh / 2, &[paper, t.title2], 420);
            for row in 0..3i32 {
                let col = mix(mix(t.desk, t.title, 0.3), 0x030308, 0.35 + row as f32 * 0.25);
                let mut x = -(dice(row, 7) as i32 % 14).abs();
                let mut n = 0;
                while x < sw {
                    let d = dice(n, row + 90);
                    let bw = 14 + (d % 22) as i32;
                    let bh = sh * (26 - row * 6 + (d >> 8) as i32 % 26) / 100;
                    let top = sh - bh;
                    c.block(x, top, bw, bh, col);
                    if (d >> 16) % 4 == 0 {
                        c.block(x + bw / 2, top - 8, 1, 8, col);
                        c.set(x + bw / 2, top - 9, t.hot);
                    }
                    for wy in (top + 4..sh - 3).step_by(5) {
                        for wx in (x + 3..x + bw - 3).step_by(4) {
                            let l = dice(wx * 3 + row, wy);
                            if l % 10 < 3 + row as u32 {
                                c.block(wx, wy, 2, 2, if l >> 8 & 7 == 0 { t.title2 } else { mix(t.accent, col, 0.12 * (l >> 12 & 3) as f32) });
                            }
                        }
                    }
                    x += bw + (d >> 20) as i32 % 3;
                    n += 1;
                }
            }
        }
        // the dial of a telephone
        3 => {
            c.sky(sh, t.desk, away(t.desk, 0.5));
            let (cx, cy, r) = (sw / 2, sh / 2, sh * 38 / 100);
            let dark = mix(t.desk, 0, 0.72);
            c.disc(cx + 4, cy + 5, r + 3, |_, _| Some(mix(t.desk, 0, 0.6)));
            c.disc(cx, cy, r + 3, |_, _| Some(dark));
            let (one, two) = (t.title, mix(t.title, 0, 0.35));
            c.disc(cx, cy, r, |x, y| Some(dither(mix(one, 0xffffff, 0.12), two, (x + y + 2 * r) as f32 / (4 * r) as f32, (x + r) as usize, (y + r) as usize)));
            let hole = r * 15 / 100;
            for n in 0..10 {
                let a = (-62.0 - n as f32 * 29.0).to_radians();
                let (x, y) = (cx + (a.cos() * r as f32 * 0.72) as i32, cy + (a.sin() * r as f32 * 0.72) as i32);
                c.disc(x, y, hole + 1, |_, _| Some(dark));
                c.disc(x, y, hole, |_, _| Some(paper));
                // as many dots as the number says
                let v = if n == 9 { 10 } else { n + 1 };
                for q in 0..v {
                    let (qx, qy) = (x - 6 + q % 5 * 3, y - if v > 5 { 2 } else { 0 } + q / 5 * 3);
                    c.block(qx + if v < 5 { (5 - v) * 3 / 2 } else { 0 }, qy, 2, 2, dark);
                }
            }
            c.disc(cx, cy, r * 38 / 100, |_, _| Some(dark));
            c.disc(cx, cy, r * 38 / 100 - 2, |_, y| Some(if y % 6 == 0 { mix(t.accent, 0, 0.12) } else { t.accent }));
            // the finger stop
            let a = 38f32.to_radians();
            for q in 0..r / 4 {
                let d = r as f32 * 0.86 + q as f32;
                c.block(cx + (a.cos() * d) as i32, cy + (a.sin() * d) as i32, 4, 4, mix(paper, 0, 0.25));
            }
        }
        // somewhere out there
        4 => {
            c.block(0, 0, sw, sh, night);
            for y in 0..sh {
                for x in 0..sw {
                    // a band of haze across it
                    let f = |a: f32, b: f32| (x as f32 / sh as f32 * a + y as f32 / sh as f32 * b).sin();
                    let d = (y as f32 / sh as f32 - 0.75 + x as f32 / sw as f32 * 0.55 + 0.05 * f(4.0, 3.0) + 0.03 * f(9.0, -7.0)).abs();
                    let v = (0.3 - d).max(0.0) * 1.5;
                    if v > 0.0 {
                        let p = dither(night, mix(t.title, t.hot, 0.3), v, x as usize, y as usize);
                        c.set(x, y, p);
                    }
                }
            }
            c.stars(sh, &[paper, paper, t.title2, t.accent], 170);
            let (px, py, r) = (sw * 70 / 100, sh * 38 / 100, sh * 17 / 100);
            let ring = |c: &mut Canvas, front: bool| {
                for i in 0..1440 {
                    let a = i as f32 / 1440.0 * std::f32::consts::TAU;
                    if (a.sin() > 0.0) == front {
                        for q in 0..6 {
                            let d = r as f32 * (1.45 + q as f32 * 0.055);
                            if q != 3 {
                                let (x, y) = (a.cos() * d, a.sin() * d * 0.26);
                                c.set(px + (x * 0.96 - y * 0.28) as i32, py + (x * 0.28 + y * 0.96) as i32, mix(t.accent, night, q as f32 * 0.1));
                            }
                        }
                    }
                }
            };
            ring(&mut c, false);
            let (a, b) = (t.title2, mix(t.title, night, 0.4));
            c.disc(px, py, r, |x, y| Some(dither(a, b, (x + y + 2 * r) as f32 / (3 * r) as f32 + 0.12 * (y as f32 * 9.0 / r as f32).sin(), (x + r) as usize, (y + r) as usize)));
            ring(&mut c, true);
        }
        SEASONAL.. => season(&mut c, which - SEASONAL, t),
        // a fair day
        _ => {
            let blue = mix(t.desk, 0xffffff, if dtui::bright(t.desk) > 0.05 { 0.12 } else { 0.05 });
            c.sky(sh, t.desk, mix(blue, 0xffffff, 0.3));
            for n in 0..9 {
                let d = dice(n, 31);
                let (x, y) = ((d % (sw as u32 + 60)) as i32 - 30, sh * (8 + n * 9) / 100 + (d >> 20) as i32 % 9);
                let big = 9 + (d >> 9) as i32 % 9 + n;
                let white = mix(0xffffff, t.desk, 0.05);
                for (pass, col, dy) in [(0, mix(white, t.desk, 0.28), 2), (1, white, 0)] {
                    for q in 0..6 {
                        let r = big * [6, 9, 11, 10, 8, 5][q as usize] / 14;
                        c.disc(x + q * big * 7 / 10, y + big - r / 2 + dy, r, |_, yy| (yy < r / 2 + pass - 1).then_some(col));
                    }
                }
            }
        }
    }
    (0..w * h).map(|p| c.px[(p / w / k) * sw as usize + p % w / k]).collect()
}

// ---- pictures ----

pub struct Image {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

/// Can this be a background, going by its name?
pub fn is_picture(p: &Path) -> bool {
    p.extension().is_some_and(|e| ["png", "jpg", "jpeg", "webp"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Can it be looked at, going by its name? Some that can may be no background.
pub fn is_shown(p: &Path) -> bool {
    is_picture(p) || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"))
}
/// A picture, or all of one that moves: each part, and for how many
/// thousandths of a second it stays.
pub fn moments(p: &Path) -> Result<Vec<(Image, u32)>, String> {
    let mut head = [0; 4];
    let gif = std::fs::File::open(p).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head)).is_ok() && &head == b"GIF8";
    if !gif {
        return open(p).map(|i| vec![(i, 0)]);
    }
    let bad = |e: gif::DecodingError| e.to_string();
    if std::fs::metadata(p).map_err(|e| e.to_string())?.len() > BYTES_MAX {
        return Err("it is too big".into());
    }
    let mut o = gif::DecodeOptions::new();
    o.set_color_output(gif::ColorOutput::RGBA);
    let mut d = o.read_info(std::io::BufReader::new(std::fs::File::open(p).map_err(|e| e.to_string())?)).map_err(bad)?;
    let (w, h) = (d.width() as usize, d.height() as usize);
    fits(w, h)?;
    let mut now = vec![0x808080u32; w * h];
    let mut out: Vec<(Image, u32)> = vec![];
    while let Some(f) = d.read_next_frame().map_err(bad)? {
        let before = (f.dispose == gif::DisposalMethod::Previous).then(|| now.clone());
        let (fx, fy, fw, fh) = (f.left as usize, f.top as usize, f.width as usize, f.height as usize);
        for (i, c) in f.buffer.chunks_exact(4).enumerate().filter(|(_, c)| c[3] > 127) {
            let (x, y) = (fx + i % fw.max(1), fy + i / fw.max(1));
            if x < w && y < h {
                now[y * w + x] = (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32;
            }
        }
        out.push((Image { w, h, px: now.clone() }, if f.delay < 2 { 100 } else { f.delay as u32 * 10 }));
        match f.dispose {
            gif::DisposalMethod::Background => (fy..(fy + fh).min(h)).for_each(|y| now[y * w + fx.min(w)..y * w + (fx + fw).min(w)].fill(0x808080)),
            gif::DisposalMethod::Previous => now = before.unwrap_or(now),
            _ => {}
        }
        // a long one is shown as far as there is room for it
        if out.len() * w * h > 60_000_000 {
            break;
        }
    }
    if out.is_empty() { Err("there is nothing in it".into()) } else { Ok(out) }
}

pub fn open(p: &Path) -> Result<Image, String> {
    let bad = |e: String| format!("that picture can't be opened: {e}");
    let m = std::fs::metadata(p).map_err(|_| "that picture isn't there any more".to_string())?;
    if !m.is_file() || m.len() > BYTES_MAX {
        return Err("that file is too big".into());
    }
    let data = std::fs::read(p).map_err(|e| bad(e.to_string()))?;
    if data.starts_with(b"\x89PNG") {
        png(&data).map_err(bad)
    } else if data.starts_with(&[0xff, 0xd8]) {
        jpeg(&data).map_err(bad)
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        webp(&data).map_err(bad)
    } else if data.get(4..8) == Some(b"ftyp") {
        // what many sites send now, whatever the name says
        Err("it is an AVIF or HEIC picture. Save it as PNG or JPEG first".into())
    } else {
        Err("it is no PNG, JPEG or WebP picture".into())
    }
}
fn fits(w: usize, h: usize) -> Result<(), String> {
    if w == 0 || h == 0 || w.saturating_mul(h) > POINTS_MAX { Err(format!("it is {w} by {h}")) } else { Ok(()) }
}
fn webp(data: &[u8]) -> Result<Image, String> {
    let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(data)).map_err(|e| e.to_string())?;
    let (w, h) = d.dimensions();
    let (w, h) = (w as usize, h as usize);
    fits(w, h)?;
    let mut buf = vec![0; d.output_buffer_size().ok_or("it is too big")?];
    d.read_image(&mut buf).map_err(|e| e.to_string())?;
    let n = if d.has_alpha() { 4 } else { 3 };
    let over = |v: u8, a: u8| (v as u32 * a as u32 + 0x80 * (255 - a as u32)) / 255;
    let px: Vec<u32> = buf.chunks_exact(n).map(|p| { let a = if n == 4 { p[3] } else { 255 }; over(p[0], a) << 16 | over(p[1], a) << 8 | over(p[2], a) }).collect();
    if px.len() != w * h { return Err("it ends too soon".into()) }
    Ok(Image { w, h, px })
}
pub fn png(data: &[u8]) -> Result<Image, String> {
    let mut d = png::Decoder::new(data);
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut r = d.read_info().map_err(|e| e.to_string())?;
    let (w, h) = (r.info().width as usize, r.info().height as usize);
    fits(w, h)?;
    let mut buf = vec![0; r.output_buffer_size()];
    let i = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let n = i.color_type.samples();
    // what is see-through shows grey, not whatever is under it
    let over = |v: u8, a: u8| (v as u32 * a as u32 + 0x80 * (255 - a as u32)) / 255;
    let px = buf[..i.buffer_size()].chunks_exact(n).map(|p| {
        let (r, g, b, a) = match n { 1 => (p[0], p[0], p[0], 255), 2 => (p[0], p[0], p[0], p[1]), 3 => (p[0], p[1], p[2], 255), _ => (p[0], p[1], p[2], p[3]) };
        over(r, a) << 16 | over(g, a) << 8 | over(b, a)
    }).collect::<Vec<_>>();
    if px.len() != w * h { return Err("it ends too soon".into()) }
    Ok(Image { w, h, px })
}
/// A small picture from someone else: it has to be as large as it should be.
pub fn tile(data: &[u8], w: usize, h: usize) -> Option<Image> {
    let (a, b) = if data.starts_with(b"\x89PNG") {
        let r = png::Decoder::new(data).read_info().ok()?;
        (r.info().width as usize, r.info().height as usize)
    } else {
        let mut d = jpeg_decoder::Decoder::new(data);
        d.read_info().ok()?;
        d.info().map(|i| (i.width as usize, i.height as usize))?
    };
    if (a, b) != (w, h) {
        return None;
    }
    if data.starts_with(b"\x89PNG") { png(data) } else { jpeg(data) }.ok()
}
pub fn jpeg(data: &[u8]) -> Result<Image, String> {
    use jpeg_decoder::PixelFormat as P;
    let mut d = jpeg_decoder::Decoder::new(data);
    d.read_info().map_err(|e| e.to_string())?;
    let i = d.info().ok_or("it says nothing about itself")?;
    let (w, h) = (i.width as usize, i.height as usize);
    fits(w, h)?;
    let buf = d.decode().map_err(|e| e.to_string())?;
    let turn = d.exif_data().map_or(1, turned);
    let c = |a: u8, b: u8, c: u8| (a as u32) << 16 | (b as u32) << 8 | c as u32;
    let px: Vec<u32> = match i.pixel_format {
        P::L8 => buf.iter().map(|v| c(*v, *v, *v)).collect(),
        P::L16 => buf.chunks_exact(2).map(|v| c(v[1], v[1], v[1])).collect(),
        P::RGB24 => buf.chunks_exact(3).map(|p| c(p[0], p[1], p[2])).collect(),
        P::CMYK32 => buf.chunks_exact(4).map(|p| { let f = |v: u8| ((255 - v as u32) * (255 - p[3] as u32) / 255) as u8; c(f(p[0]), f(p[1]), f(p[2])) }).collect(),
    };
    if px.len() != w * h { return Err("it ends too soon".into()) }
    Ok(turn_round(Image { w, h, px }, turn))
}
/// Which way up a camera was held, from what it wrote down.
fn turned(e: &[u8]) -> u16 {
    let big = e.starts_with(b"MM");
    let n16 = |at: usize| e.get(at..at + 2).map(|b| if big { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) });
    let n32 = |at: usize| e.get(at..at + 4).map(|b| if big { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) });
    let read = || {
        let at = n32(4)? as usize;
        (0..n16(at)? as usize).map(|i| at.saturating_add(2 + i * 12)).find(|f| n16(*f) == Some(0x112)).and_then(|f| n16(f + 8))
    };
    read().unwrap_or(1)
}
fn turn_round(i: Image, how: u16) -> Image {
    let (w, h) = (i.w, i.h);
    let from = |x: usize, y: usize| match how {
        2 => (w - 1 - x, y),
        3 => (w - 1 - x, h - 1 - y),
        4 => (x, h - 1 - y),
        5 => (y, x),
        6 => (y, h - 1 - x),
        7 => (w - 1 - y, h - 1 - x),
        8 => (w - 1 - y, x),
        _ => (x, y),
    };
    if !(2..=8).contains(&how) {
        return i;
    }
    let (nw, nh) = if how >= 5 { (h, w) } else { (w, h) };
    let px = (0..nw * nh).map(|p| { let (x, y) = from(p % nw, p / nw); i.px[y * w + x] }).collect();
    Image { w: nw, h: nh, px }
}

/// Fit a picture to a screen.
pub fn place(i: &Image, w: usize, h: usize, fit: Fit, back: u32) -> Vec<u32> {
    if fit == Fit::Tiles {
        return (0..w * h).map(|p| i.px[p / w % i.h * i.w + p % w % i.w]).collect();
    }
    let (sx, sy) = (w as f64 / i.w as f64, h as f64 / i.h as f64);
    let (kx, ky) = match fit {
        Fit::Fill => (sx.max(sy), sx.max(sy)),
        Fit::Whole => (sx.min(sy), sx.min(sy)),
        Fit::Stretch => (sx, sy),
        _ => (1.0, 1.0),
    };
    let (ox, oy) = ((w as f64 - i.w as f64 * kx) / 2.0, (h as f64 - i.h as f64 * ky) / 2.0);
    // each point is the mean of what it covers, looked at in a few places
    let n = |k: f64| ((1.0 / k).ceil() as usize).clamp(1, 4);
    let (nx, ny) = (n(kx), n(ky));
    let spots = |len: usize, o: f64, k: f64, n: usize, max: usize| -> Vec<Option<Vec<usize>>> {
        (0..len).map(|p| {
            let at = (p as f64 + 0.5 - o) / k;
            (at >= 0.0 && at < max as f64).then(|| (0..n).map(|q| (((p as f64 + (q as f64 + 0.5) / n as f64 - o) / k).max(0.0) as usize).min(max - 1)).collect())
        }).collect()
    };
    let (xs, ys) = (spots(w, ox, kx, nx, i.w), spots(h, oy, ky, ny, i.h));
    let all = (nx * ny) as u32;
    let mut out = Vec::with_capacity(w * h);
    for y in &ys {
        for x in &xs {
            let (Some(y), Some(x)) = (y, x) else {
                out.push(back);
                continue;
            };
            let (mut r, mut g, mut b) = (0, 0, 0);
            for q in y {
                for p in x {
                    let c = i.px[q * i.w + p];
                    r += c >> 16 & 255;
                    g += c >> 8 & 255;
                    b += c & 255;
                }
            }
            out.push(r / all << 16 | g / all << 8 | b / all);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_of_them_at_any_size() {
        for (_, _, c) in dtui::THEMES {
            let t = Theme::of(&c);
            for (w, h) in [(1, 1), (7, 3), (90, 56), (320, 200)] {
                for (wall, n) in Wall::all() {
                    assert_eq!(wall.draw(w, h, &t).unwrap().len(), w * h, "{n}");
                }
            }
        }
        let t = Theme::of(&dtui::THEMES[0].2);
        for (wall, n) in Wall::all().into_iter().skip(1) {
            let mut c = wall.draw(640, 360, &t).unwrap();
            c.sort();
            c.dedup();
            assert!(c.len() > 1, "{n} is empty");
        }
    }
    #[test]
    fn pictures_fit() {
        let i = Image { w: 4, h: 2, px: vec![1, 2, 3, 4, 5, 6, 7, 8] };
        assert_eq!(place(&i, 4, 2, Fit::Fill, 0), i.px);
        assert_eq!(place(&i, 4, 4, Fit::Middle, 9), [9, 9, 9, 9, 1, 2, 3, 4, 5, 6, 7, 8, 9, 9, 9, 9]);
        assert_eq!(place(&i, 4, 4, Fit::Whole, 9)[..4], [9; 4]);
        assert_eq!(place(&i, 2, 2, Fit::Fill, 9), [2, 3, 6, 7]);
        assert_eq!(place(&i, 5, 3, Fit::Tiles, 9), [1, 2, 3, 4, 1, 5, 6, 7, 8, 5, 1, 2, 3, 4, 1]);
        for f in FITS {
            for (w, h) in [(1, 1), (3, 100), (100, 3), (2000, 1)] {
                assert_eq!(place(&i, w, h, f.2, 0).len(), w * h);
            }
        }
        // on its side, as a phone writes it
        let t = turn_round(i, 6);
        assert_eq!((t.w, t.h, t.px), (2, 4, vec![5, 1, 6, 2, 7, 3, 8, 4]));
        assert_eq!(turned(b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0"), 6);
        assert_eq!((turned(b""), turned(b"II*\0\xff\xff\xff\xff")), (1, 1));
    }
    #[test]
    fn not_pictures() {
        let d = std::env::temp_dir().join(format!("dtwall-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for (n, b) in [("a.png", &b"\x89PNG\r\n\x1a\nnonsense"[..]), ("b.jpg", b"\xff\xd8\xff\xe0nope"), ("c.png", b"GIF89a"), ("d.png", b"")] {
            std::fs::write(d.join(n), b).unwrap();
            assert!(open(&d.join(n)).is_err(), "{n}");
        }
        assert!(open(&d.join("none.png")).is_err() && open(&d).is_err());
        assert!(is_picture(Path::new("x.JPG")) && !is_picture(Path::new("x.gif")));
        std::fs::remove_dir_all(d).unwrap();
    }
}
