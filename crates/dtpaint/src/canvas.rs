//! The picture itself, and what the tools do to it.

#[derive(Clone, PartialEq)]
pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

pub type At = (i32, i32);

impl Canvas {
    pub fn new(w: i32, h: i32) -> Canvas {
        Canvas { w, h, px: vec![0xffffff; (w * h) as usize] }
    }
    pub fn get(&self, (x, y): At) -> Option<u32> {
        ((0..self.w).contains(&x) && (0..self.h).contains(&y)).then(|| self.px[(y * self.w + x) as usize])
    }
    pub fn dot(&mut self, (x, y): At, c: u32) {
        if (0..self.w).contains(&x) && (0..self.h).contains(&y) {
            self.px[(y * self.w + x) as usize] = c;
        }
    }
    pub fn rect(&mut self, a: At, b: At, c: u32) {
        let (x0, x1) = (a.0.min(b.0).max(0), a.0.max(b.0).min(self.w - 1));
        for y in a.1.min(b.1).max(0)..=a.1.max(b.1).min(self.h - 1) {
            for x in x0..=x1 {
                self.dot((x, y), c);
            }
        }
    }
    /// A round brush, `size` across.
    pub fn dab(&mut self, (x, y): At, size: i32, c: u32) {
        if size <= 1 {
            return self.dot((x, y), c);
        }
        let from = -(size / 2);
        for dy in 0..size {
            for dx in 0..size {
                // from the middle, in halves
                let (u, v) = (2 * dx + 1 - size, 2 * dy + 1 - size);
                if u * u + v * v <= size * size || size < 4 {
                    self.dot((x + from + dx, y + from + dy), c);
                }
            }
        }
    }
    pub fn line(&mut self, a: At, b: At, size: i32, c: u32) {
        let (dx, dy) = ((b.0 - a.0).abs(), -(b.1 - a.1).abs());
        let (sx, sy) = ((b.0 - a.0).signum(), (b.1 - a.1).signum());
        let (mut p, mut e) = (a, dx + dy);
        loop {
            self.dab(p, size, c);
            if p == b {
                return;
            }
            let e2 = 2 * e;
            if e2 >= dy { e += dy; p.0 += sx }
            if e2 <= dx { e += dx; p.1 += sy }
        }
    }
    pub fn frame(&mut self, a: At, b: At, size: i32, c: u32) {
        for (p, q) in [(a, (b.0, a.1)), ((b.0, a.1), b), (b, (a.0, b.1)), ((a.0, b.1), a)] {
            self.line(p, q, size, c);
        }
    }
    /// An oval that fits between two corners; an outline if `size` is set.
    pub fn oval(&mut self, a: At, b: At, size: Option<i32>, c: u32) {
        let (x0, x1, y0, y1) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
        let (rx, ry) = ((x1 - x0 + 1) as f64 / 2.0, (y1 - y0 + 1) as f64 / 2.0);
        let (mx, my) = (x0 as f64 + rx, y0 as f64 + ry);
        let inside = |x: i32, y: i32, less: f64| {
            let (rx, ry) = (rx - less, ry - less);
            rx > 0.0 && ry > 0.0 && ((x as f64 + 0.5 - mx) / rx).powi(2) + ((y as f64 + 0.5 - my) / ry).powi(2) <= 1.0
        };
        for y in y0.max(0)..=y1.min(self.h - 1) {
            for x in x0.max(0)..=x1.min(self.w - 1) {
                if inside(x, y, 0.0) && size.is_none_or(|s| !inside(x, y, s as f64)) {
                    self.dot((x, y), c);
                }
            }
        }
    }
    /// Everything of one colour that hangs together.
    pub fn fill(&mut self, p: At, c: u32) {
        let Some(old) = self.get(p).filter(|o| *o != c) else { return };
        let mut todo = vec![p];
        while let Some((x, y)) = todo.pop() {
            if self.get((x, y)) != Some(old) {
                continue;
            }
            let mut a = x;
            while self.get((a - 1, y)) == Some(old) { a -= 1 }
            let mut b = x;
            while self.get((b + 1, y)) == Some(old) { b += 1 }
            for i in a..=b {
                self.dot((i, y), c);
            }
            for ny in [y - 1, y + 1] {
                let mut run = false;
                for i in a..=b {
                    let same = self.get((i, ny)) == Some(old);
                    if same && !run {
                        todo.push((i, ny));
                    }
                    run = same;
                }
            }
        }
    }
    /// A few points here and there; `n` makes each puff another one.
    pub fn spray(&mut self, p: At, size: i32, c: u32, n: u32) {
        let r = size.max(2) * 2;
        for i in 0..(size * 3 + 6) as u32 {
            let mut h = (n.wrapping_mul(97) + i).wrapping_mul(0x9e37_79b1);
            h ^= h >> 15;
            h = h.wrapping_mul(0x85eb_ca77);
            h ^= h >> 13;
            let (dx, dy) = ((h & 0xffff) as i32 % (2 * r + 1) - r, (h >> 16) as i32 % (2 * r + 1) - r);
            if dx * dx + dy * dy <= r * r {
                self.dot((p.0 + dx, p.1 + dy), c);
            }
        }
    }
    /// The same picture on a sheet of another size: what is over is cut.
    pub fn sheet(&self, w: i32, h: i32) -> Canvas {
        let mut n = Canvas::new(w, h);
        for y in 0..h.min(self.h) {
            for x in 0..w.min(self.w) {
                n.dot((x, y), self.px[(y * self.w + x) as usize]);
            }
        }
        n
    }
    pub fn flip(&self) -> Canvas {
        let px = self.px.chunks(self.w as usize).flat_map(|r| r.iter().rev().copied()).collect();
        Canvas { px, ..*self }
    }
    /// A quarter turn to the right.
    pub fn turn(&self) -> Canvas {
        let (w, h) = (self.h, self.w);
        let px = (0..w * h).map(|i| { let (x, y) = (i % w, i / w); self.px[((self.h - 1 - x) * self.w + y) as usize] }).collect();
        Canvas { w, h, px }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn count(c: &Canvas, v: u32) -> usize {
        c.px.iter().filter(|p| **p == v).count()
    }
    #[test]
    fn tools() {
        let mut c = Canvas::new(40, 30);
        c.frame((5, 5), (20, 20), 1, 1);
        assert_eq!(count(&c, 1), 60);
        c.fill((10, 10), 2);
        assert_eq!(count(&c, 2), 14 * 14);
        c.fill((0, 0), 3);
        assert_eq!(count(&c, 3), 40 * 30 - 16 * 16);
        // the same colour again, and off the sheet, does nothing
        c.fill((0, 0), 3);
        c.fill((99, 0), 4);
        c.line((-50, -20), (90, 80), 5, 9);
        c.rect((-5, -5), (1, 1), 7);
        assert_eq!(count(&c, 7), 4);
        let mut o = Canvas::new(21, 11);
        o.oval((0, 0), (20, 10), None, 1);
        assert!(o.get((10, 5)) == Some(1) && o.get((0, 0)) == Some(0xffffff) && o.get((0, 5)) == Some(1) && o.get((20, 5)) == Some(1));
        o.oval((3, 3), (3, 3), Some(2), 2);
        o.oval((-900, 0), (900, 10), Some(1), 5);
        c.spray((0, 0), 16, 1, 5);
        c.dab((39, 29), 24, 1);
    }
    #[test]
    fn turning() {
        let mut c = Canvas::new(3, 2);
        c.px = vec![1, 2, 3, 4, 5, 6];
        assert_eq!(c.flip().px, [3, 2, 1, 6, 5, 4]);
        let t = c.turn();
        assert_eq!((t.w, t.h, t.px.as_slice()), (2, 3, &[4, 1, 5, 2, 6, 3][..]));
        assert!(t.turn().turn().turn() == c);
        assert_eq!(c.sheet(2, 3).px, [1, 2, 4, 5, 0xffffff, 0xffffff]);
    }
}
