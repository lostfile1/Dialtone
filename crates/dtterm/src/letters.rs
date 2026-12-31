//! Letters that are drawn by us, for all sizes but the smallest, which is in
//! the font of the desktop. Fonts are those the system has.

use ab_glyph::{point, Font, FontVec, PxScale, ScaleFont};
use std::collections::HashMap;

/// a family that has both, with every letter as wide as the next
fn ask(what: &str) -> Option<(String, u32)> {
    let o = std::process::Command::new("fc-match").args(["-f", "%{file}\n%{index}", what]).output().ok()?;
    let s = String::from_utf8(o.stdout).ok()?;
    let (f, i) = s.split_once('\n')?;
    // the upper half of the index says which of several weights it is
    Some((f.to_string(), i.trim().parse::<u32>().unwrap_or(0) & 0xffff))
}
fn read(f: &(String, u32)) -> Option<FontVec> {
    FontVec::try_from_vec_and_index(std::fs::read(&f.0).ok()?, f.1).ok()
}

pub struct Letters {
    normal: FontVec,
    bold: Option<FontVec>,
    /// for what those lack, by file
    others: Vec<(String, FontVec)>,
    px: f32,
    /// a cell, in points of the screen
    pub w: usize,
    pub h: usize,
    up: f32,
    /// how solid each point of a letter is
    had: HashMap<(char, bool, bool), Vec<u8>>,
    /// letters no font has
    none: HashMap<char, Option<usize>>,
}

/// Which arms a line character has: left, right, up, down; 2 is thick.
fn arms(c: char) -> Option<[u8; 4]> {
    Some(match c {
        '─' => [1, 1, 0, 0],
        '━' => [2, 2, 0, 0],
        '│' => [0, 0, 1, 1],
        '┃' => [0, 0, 2, 2],
        '┌' | '╭' => [0, 1, 0, 1],
        '┐' | '╮' => [1, 0, 0, 1],
        '└' | '╰' => [0, 1, 1, 0],
        '┘' | '╯' => [1, 0, 1, 0],
        '┏' => [0, 2, 0, 2],
        '┓' => [2, 0, 0, 2],
        '┗' => [0, 2, 2, 0],
        '┛' => [2, 0, 2, 0],
        '├' => [0, 1, 1, 1],
        '┤' => [1, 0, 1, 1],
        '┬' => [1, 1, 0, 1],
        '┴' => [1, 1, 1, 0],
        '┼' => [1, 1, 1, 1],
        '╴' => [1, 0, 0, 0],
        '╵' => [0, 0, 1, 0],
        '╶' => [0, 1, 0, 0],
        '╷' => [0, 0, 0, 1],
        _ => return None,
    })
}
/// Lines and blocks have to meet those beside them exactly.
fn drawn(c: char, w: usize, h: usize) -> Option<Vec<u8>> {
    let mut v = vec![0u8; w * h];
    let mut fill = |x0: usize, y0: usize, x1: usize, y1: usize, s: u8| (y0..y1.min(h)).for_each(|y| (x0..x1.min(w)).for_each(|x| v[y * w + x] = s));
    if let Some([l, r, u, d]) = arms(c) {
        let t = |k: u8| (h / 16).max(1) * k as usize;
        let mid = |all: usize, k: usize| (all - k.min(all)) / 2;
        for (k, a, b) in [(l, 0, w / 2 + t(1).div_ceil(2)), (r, mid(w, t(1)), w)] {
            if k > 0 {
                fill(a, mid(h, t(k)), b, mid(h, t(k)) + t(k), 255);
            }
        }
        for (k, a, b) in [(u, 0, h / 2 + t(1).div_ceil(2)), (d, mid(h, t(1)), h)] {
            if k > 0 {
                fill(mid(w, t(k)), a, mid(w, t(k)) + t(k), b, 255);
            }
        }
        return Some(v);
    }
    let n = c as usize;
    match n {
        0x2580 => fill(0, 0, w, h / 2, 255),
        0x2581..=0x2588 => fill(0, h - h * (n - 0x2580) / 8, w, h, 255),
        0x2589..=0x258f => fill(0, 0, w * (0x2590 - n) / 8, h, 255),
        0x2590 => fill(w / 2, 0, w, h, 255),
        0x2591..=0x2593 => fill(0, 0, w, h, [64, 128, 192][n - 0x2591]),
        0x2594 => fill(0, 0, w, h / 8, 255),
        0x2595 => fill(w - w / 8, 0, w, h, 255),
        0x2596..=0x259f => {
            // quarters: top left, top right, low left, low right
            let q = [4, 8, 1, 13, 9, 7, 11, 2, 6, 14][n - 0x2596];
            for (i, (x, y)) in [(0, 0), (w / 2, 0), (0, h / 2), (w / 2, h / 2)].into_iter().enumerate() {
                if q >> i & 1 == 1 {
                    fill(x, y, if x == 0 { w / 2 } else { w }, if y == 0 { h / 2 } else { h }, 255);
                }
            }
        }
        _ => return None,
    }
    Some(v)
}

impl Letters {
    /// `points` as on paper, `k` how many points of the screen the desktop
    /// uses for one of its own.
    pub fn new(points: i32, k: usize) -> Option<Letters> {
        let normal = read(&ask("monospace")?)?;
        let bold = ask("monospace:bold").and_then(|f| read(&f));
        let em = points as f32 * 96.0 / 72.0;
        let px = em * normal.height_unscaled() / normal.units_per_em()?;
        let s = normal.as_scaled(PxScale::from(px));
        let up = s.ascent();
        let whole = |v: f32| (v.round().max(1.0) as usize).div_ceil(k) * k;
        let (w, h) = (whole(s.h_advance(s.glyph_id('M'))), whole(s.height().ceil()));
        Some(Letters { normal, bold, others: vec![], px, w, h, up, had: HashMap::new(), none: HashMap::new() })
    }
    fn other(&mut self, c: char) -> Option<usize> {
        if let Some(o) = self.none.get(&c) {
            return *o;
        }
        let found = (|| {
            if let Some(i) = self.others.iter().position(|o| o.1.glyph_id(c).0 != 0) {
                return Some(i);
            }
            if self.others.len() >= 6 {
                return None;
            }
            let f = ask(&format!(":charset={:x}", c as u32))?;
            let font = read(&f).filter(|n| n.glyph_id(c).0 != 0)?;
            self.others.push((f.0, font));
            Some(self.others.len() - 1)
        })();
        self.none.insert(c, found);
        found
    }
    /// A letter as wide as one cell or two.
    pub fn get(&mut self, c: char, bold: bool, wide: bool) -> &[u8] {
        let k = (c, bold, wide);
        if !self.had.contains_key(&k) {
            if self.had.len() > 4000 {
                self.had.clear();
            }
            let v = self.make(c, bold, wide);
            self.had.insert(k, v);
        }
        &self.had[&k]
    }
    fn make(&mut self, c: char, bold: bool, wide: bool) -> Vec<u8> {
        let (w, h) = (self.w * (1 + wide as usize), self.h);
        if let Some(v) = drawn(c, w, h) {
            return v;
        }
        let mut v = vec![0u8; w * h];
        let own = |f: &FontVec| f.glyph_id(c).0 != 0;
        let other = if own(&self.normal) { None } else { self.other(c) };
        let font = match other {
            Some(i) => &self.others[i].1,
            None if bold && self.bold.as_ref().is_some_and(own) => self.bold.as_ref().unwrap(),
            None => &self.normal,
        };
        // one from another font may be too large for the cell
        let mut px = self.px;
        if other.is_some() {
            let need = font.as_scaled(PxScale::from(px)).h_advance(font.glyph_id(c));
            if need > w as f32 {
                px *= w as f32 / need;
            }
        }
        let g = font.glyph_id(c).with_scale_and_position(px, point(0.0, self.up));
        if let Some(o) = font.outline_glyph(g) {
            let b = o.px_bounds();
            o.draw(|x, y, s| {
                let (x, y) = (x as i32 + b.min.x as i32, y as i32 + b.min.y as i32);
                if (0..w as i32).contains(&x) && (0..h as i32).contains(&y) {
                    let p = &mut v[y as usize * w + x as usize];
                    *p = (*p).max((s * 255.0) as u8);
                }
            });
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lines_meet() {
        for (w, h) in [(9, 15), (11, 23), (20, 41)] {
            let (a, b) = (drawn('─', w, h).unwrap(), drawn('┼', w, h).unwrap());
            for y in 0..h {
                assert_eq!(a[y * w + w - 1], b[y * w], "{w} by {h}");
            }
            assert!(drawn('█', w, h).unwrap().iter().all(|p| *p == 255));
        }
        assert!(drawn('a', 9, 15).is_none());
    }
}
