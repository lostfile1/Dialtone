//! Taking pictures of the screen or a window, and cutting them up.

use proto::cast::{H_MAX, TILE_H, TILE_W, W_MAX};
use x11rb::connection::Connection;
use x11rb::protocol::composite::{ConnectionExt as _, Redirect};
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;

/// What to show.
#[derive(Clone, PartialEq)]
pub enum What {
    /// a part of the screen
    Part(i32, i32, i32, i32),
    Window(Window),
    Picture(std::path::PathBuf),
}

pub struct Shot {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

pub struct Grabber {
    c: RustConnection,
    root: Window,
    what: What,
    /// as large as it is, not as large as a world shows it
    pub whole: bool,
}

impl Grabber {
    pub fn new(what: What) -> Result<Grabber, String> {
        let (c, n) = x11rb::connect(None).map_err(|e| e.to_string())?;
        let s = &c.setup().roots[n];
        let (root, ok) = (s.root, matches!(s.root_depth, 24 | 32));
        if !ok {
            return Err("this screen has too few colours for that".into());
        }
        if let What::Window(w) = what {
            // so that it can be seen while something else is in front
            let _ = c.composite_query_version(0, 4).ok().and_then(|r| r.reply().ok()).ok_or("this X server can't show single windows")?;
            c.composite_redirect_window(w, Redirect::AUTOMATIC).map_err(|e| e.to_string())?;
        }
        Ok(Grabber { c, root, what, whole: false })
    }

    /// `Ok(None)`: it can't be seen now, but may come back.
    pub fn take(&self) -> Result<Option<Shot>, String> {
        let c = &self.c;
        match &self.what {
            What::Picture(p) => {
                let i = dtwall::open(p)?;
                Ok(Some(shrink(Shot { w: i.w, h: i.h, px: i.px })))
            }
            What::Part(x, y, w, h) => {
                let Some(mut s) = self.read(self.root, *x, *y, *w, *h) else { return Ok(None) };
                self.pointer(&mut s, *x, *y);
                Ok(Some(if self.whole { s } else { shrink(s) }))
            }
            What::Window(win) => {
                let Some(g) = c.get_geometry(*win).ok().and_then(|r| r.reply().ok()) else { return Err("That window was closed.".into()) };
                if !c.get_window_attributes(*win).ok().and_then(|r| r.reply().ok()).is_some_and(|a| a.map_state == MapState::VIEWABLE) {
                    return Ok(None);
                }
                let Ok(p) = c.generate_id() else { return Ok(None) };
                if c.composite_name_window_pixmap(*win, p).ok().and_then(|r| r.check().ok()).is_none() {
                    return Ok(None);
                }
                let b = g.border_width as i32;
                let s = self.read(p, b, b, g.width as i32, g.height as i32);
                let _ = c.free_pixmap(p);
                let Some(mut s) = s else { return Ok(None) };
                if let Some(at) = c.translate_coordinates(*win, self.root, 0, 0).ok().and_then(|r| r.reply().ok()) {
                    self.pointer(&mut s, at.dst_x as i32, at.dst_y as i32);
                }
                Ok(Some(if self.whole { s } else { shrink(s) }))
            }
        }
    }

    fn read(&self, d: Drawable, x: i32, y: i32, w: i32, h: i32) -> Option<Shot> {
        if w < 1 || h < 1 {
            return None;
        }
        let rows = (8_000_000 / (w * 4)).max(1);
        let mut px = Vec::with_capacity((w * h) as usize);
        let mut at = 0;
        while at < h {
            let n = rows.min(h - at);
            let i = self.c.get_image(ImageFormat::Z_PIXMAP, d, x as i16, (y + at) as i16, w as u16, n as u16, !0).ok()?.reply().ok()?;
            px.extend(i.data.chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], 0])));
            at += n;
        }
        (px.len() == (w * h) as usize).then_some(Shot { w: w as usize, h: h as usize, px })
    }

    /// The pointer isn't part of the picture, so draw one.
    fn pointer(&self, s: &mut Shot, x: i32, y: i32) {
        let Some(q) = self.c.query_pointer(self.root).ok().and_then(|r| r.reply().ok()) else { return };
        let (px, py) = (q.root_x as i32 - x, q.root_y as i32 - y);
        // larger where the picture will be made smaller
        let k = if self.whole { 1 } else { (s.w.div_ceil(W_MAX).max(s.h.div_ceil(H_MAX)) as i32).max(1) };
        for b in 0..17 * k {
            for a in 0..12 * k {
                let (i, j) = (a / k, b / k);
                let wide = if j < 12 { j } else { 16 - j };
                if i > wide || (j >= 12 && i > 4) || px + a < 0 || py + b < 0 || px + a >= s.w as i32 || py + b >= s.h as i32 {
                    continue;
                }
                let edge = i == 0 || i == wide || j == 16 || (j >= 11 && i > 3);
                s.px[(py + b) as usize * s.w + (px + a) as usize] = if edge { 0 } else { 0xffffff };
            }
        }
    }
}

/// How large it is shown.
pub fn fit(w: usize, h: usize) -> (usize, usize) {
    if w <= W_MAX && h <= H_MAX {
        return (w, h);
    }
    let k = (W_MAX as f64 / w as f64).min(H_MAX as f64 / h as f64);
    (((w as f64 * k) as usize).clamp(1, W_MAX), ((h as f64 * k) as usize).clamp(1, H_MAX))
}
fn shrink(s: Shot) -> Shot {
    let (w, h) = fit(s.w, s.h);
    if (w, h) == (s.w, s.h) { s } else { Shot { w, h, px: scale(&s.px, s.w, s.h, w, h) } }
}

/// Every point is the middle of all that it stands for.
pub fn scale(px: &[u32], w: usize, h: usize, nw: usize, nh: usize) -> Vec<u32> {
    if nw >= w && nh >= h {
        return (0..nw * nh).map(|p| px[(p / nw * h / nh) * w + p % nw * w / nw]).collect();
    }
    let cols: Vec<(usize, usize)> = (0..nw).map(|x| (x * w / nw, ((x + 1) * w).div_ceil(nw).min(w))).collect();
    let mut out = Vec::with_capacity(nw * nh);
    let mut sums = vec![[0u32; 3]; w];
    for y in 0..nh {
        let (a, b) = (y * h / nh, ((y + 1) * h).div_ceil(nh).min(h));
        sums.fill([0; 3]);
        for r in a..b {
            for (s, p) in sums.iter_mut().zip(&px[r * w..(r + 1) * w]) {
                s[0] += p >> 16 & 255;
                s[1] += p >> 8 & 255;
                s[2] += p & 255;
            }
        }
        for (x0, x1) in &cols {
            let mut t = [0u32; 3];
            for s in &sums[*x0..*x1] {
                (0..3).for_each(|i| t[i] += s[i]);
            }
            let n = ((x1 - x0) * (b - a)) as u32;
            out.push((t[0] / n) << 16 | (t[1] / n) << 8 | t[2] / n);
        }
    }
    out
}

/// Where a tile is: x, y, width and height.
pub fn tile(i: usize, w: usize, h: usize) -> (usize, usize, usize, usize) {
    let cols = w.div_ceil(TILE_W);
    let (x, y) = (i % cols * TILE_W, i / cols * TILE_H);
    (x, y, TILE_W.min(w - x), TILE_H.min(h.saturating_sub(y)))
}
pub fn cut(s: &Shot, i: usize) -> Vec<u32> {
    let (x, y, w, h) = tile(i, s.w, s.h);
    (y..y + h).flat_map(|r| s.px[r * s.w + x..r * s.w + x + w].iter().map(|p| p & 0xffffff)).collect()
}

/// As a PNG if that is small, as it is for text and buttons, or else a JPEG.
pub fn pack(px: &[u32], w: usize, h: usize) -> Option<Vec<u8>> {
    let rgb: Vec<u8> = px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
    let mut png = vec![];
    {
        let mut e = png::Encoder::new(&mut png, w as u32, h as u32);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        e.set_compression(png::Compression::Fast);
        e.write_header().and_then(|mut w| w.write_image_data(&rgb)).ok()?;
    }
    if png.len() < 6000 {
        return Some(png);
    }
    for q in [82, 60, 35] {
        let mut jpg = vec![];
        let mut e = jpeg_encoder::Encoder::new(&mut jpg, q);
        e.set_sampling_factor(jpeg_encoder::SamplingFactor::F_1_1);
        e.encode(&rgb, w as u16, h as u16, jpeg_encoder::ColorType::Rgb).ok()?;
        if png.len() <= jpg.len() * 5 / 4 && png.len() * 2 <= proto::cast::TILE_MAX {
            return Some(png);
        }
        if jpg.len() * 2 <= proto::cast::TILE_MAX {
            return Some(jpg);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn there_and_back() {
        for (w, h) in [(1280, 720), (333, 100), (90, 700), (1, 1)] {
            let s = Shot { w, h, px: (0..w * h).map(|p| (p as u32).wrapping_mul(if p / w > 200 { 0x9e3779b1 } else { 1 }) >> 8 & 0xf0f0f0).collect() };
            for i in 0..proto::cast::tiles(w, h) {
                let (_, _, tw, th) = tile(i, w, h);
                let c = cut(&s, i);
                assert_eq!(c.len(), tw * th);
                let p = pack(&c, tw, th).unwrap();
                assert!(p.len() * 2 <= proto::cast::TILE_MAX);
                assert_eq!(dtwall::tile(&p, tw, th).unwrap().px.len(), c.len());
                assert!(dtwall::tile(&p, tw + 1, th).is_none());
            }
        }
        assert_eq!((fit(1920, 1080), fit(1080, 1920), fit(640, 480)), ((1280, 720), (405, 720), (640, 480)));
        assert_eq!(scale(&[0x100000, 0x300000, 0x100000, 0x300000], 2, 2, 1, 1), [0x200000]);
    }
}
