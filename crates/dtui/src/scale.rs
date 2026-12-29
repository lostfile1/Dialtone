//! Everything twice or three times as large, for screens with small points.
//!
//! The programs draw and think in points of their own. This connection sits
//! between them and the X server: what goes out is multiplied, what comes
//! back is divided. So no program has to know, and points stay square and
//! sharp. Programs that aren't ours keep their own size.

use std::collections::HashMap;
use std::io::IoSlice;
use std::sync::Mutex;
use x11rb::connection::*;
use x11rb::cookie::{Cookie, CookieWithFds, VoidCookie};
use x11rb::errors::*;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::utils::RawFdContainer;
use x11rb::x11_utils::{ExtensionInformation, TryParse, TryParseFd, X11Error};

type Raw = RustConnection;

/// A font, drawn once for each block of 256 letters.
struct Page {
    /// one bit deep, the letters side by side at their full size
    sheet: Pixmap,
    /// for each letter the rows of points in it: x, y, how many
    runs: Vec<Vec<(i16, i16, u16)>>,
}
#[derive(Clone, Copy)]
struct Face {
    font: Font,
    w: i32,
    h: i32,
    up: i32,
}

pub struct Conn {
    raw: Raw,
    k: i32,
    setup: Setup,
    root: Window,
    depth: u8,
    plain: bool,
    shape: u8,
    render: u8,
    face: Mutex<Option<Face>>,
    pages: Mutex<HashMap<u8, Page>>,
    /// replies to come that have sizes in them: the kind of request, and
    /// how wide a picture is
    seen: Mutex<HashMap<SequenceNumber, (u8, usize)>>,
}

fn i(b: &[u8], at: usize) -> i32 {
    i16::from_ne_bytes([b[at], b[at + 1]]) as i32
}
fn u(b: &[u8], at: usize) -> i32 {
    u16::from_ne_bytes([b[at], b[at + 1]]) as i32
}
fn long(b: &[u8], at: usize) -> u32 {
    u32::from_ne_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
fn set_i(b: &mut [u8], at: usize, v: i32) {
    b[at..at + 2].copy_from_slice(&(v.clamp(-32768, 32767) as i16).to_ne_bytes());
}
fn set_u(b: &mut [u8], at: usize, v: i32) {
    b[at..at + 2].copy_from_slice(&(v.clamp(0, 65535) as u16).to_ne_bytes());
}
fn set_long(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_ne_bytes());
}
fn up(v: i32, k: i32) -> i32 {
    (v + k - 1).div_euclid(k)
}
/// The length goes into the request itself, in fours of bytes. One that is
/// too long for that gets another form further down.
fn sealed(mut b: Vec<u8>) -> Vec<u8> {
    b.resize(b.len().next_multiple_of(4), 0);
    let n = (b.len() / 4) as u32;
    let n = u16::try_from(n).unwrap_or(0);
    b[2..4].copy_from_slice(&n.to_ne_bytes());
    b
}
fn head(op: u8, detail: u8, ids: &[u32]) -> Vec<u8> {
    let mut v = vec![op, detail, 0, 0];
    ids.iter().for_each(|x| v.extend(x.to_ne_bytes()));
    v
}

/// How large things should be on a screen, if nobody says: by how close its
/// points are, as long as enough of them remain.
pub fn fitting(w: i32, h: i32, mm: i32) -> i32 {
    let near = if mm > 100 { (w as f32 * 25.4 / mm as f32 / 110.0).round() as i32 } else { 1 };
    let k = near.clamp(1, 3).max(if h >= 2000 { 2 } else { 1 });
    (1..=k).rev().find(|k| w / k >= 1200 && h / k >= 700).unwrap_or(1)
}

impl Conn {
    /// Connect, and find out how large things are to be: `size` is asked with
    /// the width, height and millimetres of the main screen.
    pub fn open(size: impl Fn(i32, i32, i32) -> i32) -> Result<(Conn, usize), ConnectError> {
        let (raw, n) = x11rb::connect(None)?;
        let mut setup = raw.setup().clone();
        let s = &setup.roots[n];
        let (root, depth) = (s.root, s.root_depth);
        // only screens whose pictures are four bytes to a point
        let plain = depth >= 24 && setup.image_byte_order == ImageOrder::LSB_FIRST && setup.pixmap_formats.iter().any(|f| f.depth == depth && f.bits_per_pixel == 32);
        let (w, h, mm) = main_screen(&raw, root).unwrap_or((s.width_in_pixels as i32, s.height_in_pixels as i32, s.width_in_millimeters as i32));
        let k = if plain { size(w, h, mm).clamp(1, 3) } else { 1 };
        for s in &mut setup.roots {
            s.width_in_pixels = up(s.width_in_pixels as i32, k) as u16;
            s.height_in_pixels = up(s.height_in_pixels as i32, k) as u16;
        }
        let code = |n| raw.extension_information(n).ok().flatten().map_or(0, |e| e.major_opcode);
        let (shape, render) = if k > 1 { (code("SHAPE"), code("RENDER")) } else { (0, 0) };
        Ok((Conn { raw, k, setup, root, depth, plain, shape, render, face: Mutex::new(None), pages: Default::default(), seen: Default::default() }, n))
    }
    /// How many real points one of ours is across.
    pub fn size(&self) -> i32 {
        self.k
    }
    /// How large things would be if we began now.
    pub fn best(&self, size: impl Fn(i32, i32, i32) -> i32) -> i32 {
        let g = self.raw.get_geometry(self.root).ok().and_then(|r| r.reply().ok()).map_or((1024, 768), |g| (g.width as i32, g.height as i32));
        let (w, h, mm) = main_screen(&self.raw, self.root).unwrap_or((g.0, g.1, 0));
        if self.plain { size(w, h, mm).clamp(1, 3) } else { 1 }
    }
    /// Past all this, for what knows the real size of things.
    pub fn raw(&self) -> &RustConnection {
        &self.raw
    }
    /// The font that is written with: we draw it larger ourselves.
    pub fn set_font(&self, font: Font, w: i32, h: i32, up: i32) {
        *self.face.lock().unwrap() = Some(Face { font, w, h, up });
    }

    /// Have the letters of one block ready.
    fn page(&self, block: u8, f: Face, pages: &mut HashMap<u8, Page>) -> Option<()> {
        if pages.contains_key(&block) {
            return Some(());
        }
        let (c, k) = (&self.raw, self.k);
        let (pix, gc) = (c.generate_id().ok()?, c.generate_id().ok()?);
        let w = 256 * f.w;
        c.create_pixmap(self.depth, pix, self.root, w as u16, f.h as u16).ok()?;
        c.create_gc(gc, pix, &CreateGCAux::new().font(f.font).foreground(0).background(0).graphics_exposures(0)).ok()?;
        c.poly_fill_rectangle(pix, gc, &[Rectangle { x: 0, y: 0, width: w as u16, height: f.h as u16 }]).ok()?;
        c.change_gc(gc, &ChangeGCAux::new().foreground(0xffffff)).ok()?;
        // one at a time, since some have a width of their own
        for n in 0..=255u8 {
            c.image_text16(pix, gc, (n as i32 * f.w) as i16, f.up as i16, &[Char2b { byte1: block, byte2: n }]).ok()?;
        }
        let img = c.get_image(ImageFormat::Z_PIXMAP, pix, 0, 0, w as u16, f.h as u16, !0).ok()?.reply().ok()?;
        let _ = c.free_gc(gc);
        let _ = c.free_pixmap(pix);
        let on = |x: i32, y: i32| img.data.get(((y * w + x) * 4) as usize).is_some_and(|b| *b > 127);
        let runs: Vec<Vec<(i16, i16, u16)>> = (0..256).map(|n| {
            let mut v = vec![];
            for y in 0..f.h {
                let mut x = 0;
                while x < f.w {
                    let from = x;
                    while x < f.w && on(n * f.w + x, y) {
                        x += 1;
                    }
                    if x > from {
                        v.push((from as i16, y as i16, (x - from) as u16));
                    }
                    x += 1;
                }
            }
            v
        }).collect();
        let (sheet, gc) = (c.generate_id().ok()?, c.generate_id().ok()?);
        c.create_pixmap(1, sheet, self.root, (w * k) as u16, (f.h * k) as u16).ok()?;
        c.create_gc(gc, sheet, &CreateGCAux::new().foreground(0)).ok()?;
        c.poly_fill_rectangle(sheet, gc, &[Rectangle { x: 0, y: 0, width: (w * k) as u16, height: (f.h * k) as u16 }]).ok()?;
        c.change_gc(gc, &ChangeGCAux::new().foreground(1)).ok()?;
        let all: Vec<Rectangle> = runs.iter().enumerate().flat_map(|(n, v)| v.iter().map(move |r| Rectangle { x: ((n as i32 * f.w + r.0 as i32) * k) as i16, y: (r.1 as i32 * k) as i16, width: r.2 * k as u16, height: k as u16 })).collect();
        for part in all.chunks(4000) {
            c.poly_fill_rectangle(sheet, gc, part).ok()?;
        }
        let _ = c.free_gc(gc);
        pages.insert(block, Page { sheet, runs });
        Some(())
    }
    /// Letters, with their ground or without.
    fn letters(&self, d: Drawable, gc: Gcontext, x: i32, y: i32, chars: &[(u8, u8)], ground: bool) -> Vec<Vec<u8>> {
        let Some(f) = *self.face.lock().unwrap() else { return vec![] };
        let mut pages = self.pages.lock().unwrap();
        let k = self.k;
        let mut out = vec![];
        let mut rects = head(70, 0, &[d, gc]);
        for (n, (block, c)) in chars.iter().enumerate() {
            if self.page(*block, f, &mut pages).is_none() {
                continue;
            }
            let p = &pages[block];
            let (px, py) = (x + n as i32 * f.w, y - f.up);
            if ground {
                let mut r = head(63, 0, &[p.sheet, d, gc]);
                r.resize(32, 0);
                set_i(&mut r, 16, *c as i32 * f.w * k);
                set_i(&mut r, 20, px * k);
                set_i(&mut r, 22, py * k);
                set_u(&mut r, 24, f.w * k);
                set_u(&mut r, 26, f.h * k);
                set_long(&mut r, 28, 1);
                out.push(sealed(r));
            } else {
                for (rx, ry, rw) in &p.runs[*c as usize] {
                    let at = rects.len();
                    rects.resize(at + 8, 0);
                    set_i(&mut rects, at, (px + *rx as i32) * k);
                    set_i(&mut rects, at + 2, (py + *ry as i32) * k);
                    set_u(&mut rects, at + 4, *rw as i32 * k);
                    set_u(&mut rects, at + 6, k);
                }
            }
        }
        if rects.len() > 12 {
            out.push(sealed(rects));
        }
        out
    }

    /// A request as the server is to have it. Mostly one, sometimes more.
    fn larger(&self, mut b: Vec<u8>) -> Vec<Vec<u8>> {
        let k = self.k;
        let at = |b: &mut [u8], signed: &[usize], sizes: &[usize]| {
            for o in signed {
                let v = i(b, *o) * k;
                set_i(b, *o, v);
            }
            for o in sizes {
                let v = u(b, *o) * k;
                set_u(b, *o, v);
            }
        };
        let rects = |b: &mut [u8], from: usize, step: usize| {
            for o in (from..b.len()).step_by(step) {
                at(b, &[o, o + 2], &[o + 4, o + 6]);
            }
        };
        match b[0] {
            // a window
            1 => at(&mut b, &[12, 14], &[16, 18, 20]),
            7 => at(&mut b, &[12, 14], &[]),
            12 => {
                let n = (u(&b, 8) & 0x1f).count_ones() as usize;
                for o in (0..n).map(|n| 12 + n * 4) {
                    let v = (long(&b, o) as i32).saturating_mul(k);
                    set_long(&mut b, o, v as u32);
                }
            }
            25 if b[12] & 0x7f == CONFIGURE_NOTIFY_EVENT => at(&mut b, &[28, 30], &[32, 34, 36]),
            40 => at(&mut b, &[12, 14], &[]),
            53 => at(&mut b, &[], &[12, 14]),
            // how to draw
            55 | 56 => {
                let (m, mut o) = if b[0] == 55 { (12, 16) } else { (8, 12) };
                let mask = long(&b, m);
                for bit in 0..23 {
                    if mask >> bit & 1 == 1 {
                        match bit {
                            // the thinnest line is one of our points
                            4 => {
                                let v = long(&b, o).max(1) * k as u32;
                                set_long(&mut b, o, v);
                            }
                            12 | 13 | 17 | 18 => {
                                let v = (long(&b, o) as i32).saturating_mul(k);
                                set_long(&mut b, o, v as u32);
                            }
                            _ => {}
                        }
                        o += 4;
                    }
                }
            }
            59 => {
                at(&mut b, &[8, 10], &[]);
                rects(&mut b, 12, 8);
            }
            61 => at(&mut b, &[8, 10], &[12, 14]),
            62 | 63 => at(&mut b, &[16, 18, 20, 22], &[24, 26]),
            // points become squares
            64 => {
                let mut r = head(70, 0, &[long(&b, 4), long(&b, 8)]);
                let (mut x, mut y) = (0, 0);
                for o in (12..b.len()).step_by(4) {
                    (x, y) = if b[1] == 1 { (x + i(&b, o), y + i(&b, o + 2)) } else { (i(&b, o), i(&b, o + 2)) };
                    let n = r.len();
                    r.resize(n + 8, 0);
                    set_i(&mut r, n, x * k);
                    set_i(&mut r, n + 2, y * k);
                    set_u(&mut r, n + 4, k);
                    set_u(&mut r, n + 6, k);
                }
                return vec![sealed(r)];
            }
            // lines go through the middle of a point
            65 | 66 => {
                for o in (12..b.len()).step_by(4) {
                    let mid = if b[0] == 65 && b[1] == 1 && o > 12 { 0 } else { k / 2 };
                    let (x, y) = (i(&b, o) * k + mid, i(&b, o + 2) * k + mid);
                    set_i(&mut b, o, x);
                    set_i(&mut b, o + 2, y);
                }
            }
            67 | 70 => rects(&mut b, 12, 8),
            68 | 71 => rects(&mut b, 12, 12),
            // a picture, four bytes to a point: each of them several times
            72 if b[1] == 2 && b[21] >= 24 => {
                let (w, h) = (u(&b, 12) as usize, u(&b, 14) as usize);
                let n = k as usize;
                let mut r = b[..24].to_vec();
                r.reserve(w * h * 4 * n * n);
                for row in b[24..].chunks_exact(w * 4).take(h) {
                    let from = r.len();
                    for p in row.chunks_exact(4) {
                        (0..n).for_each(|_| r.extend(p));
                    }
                    let to = r.len();
                    (1..n).for_each(|_| r.extend_from_within(from..to));
                }
                at(&mut r, &[16, 18], &[12, 14]);
                return vec![sealed(r)];
            }
            73 => at(&mut b, &[8, 10], &[12, 14]),
            // letters
            74 | 75 | 76 | 77 => {
                let wide = b[0] % 2 == 1;
                let (d, gc, x, y) = (long(&b, 4), long(&b, 8), i(&b, 12), i(&b, 14));
                let read = |s: &[u8]| -> Vec<(u8, u8)> { if wide { s.chunks_exact(2).map(|c| (c[0], c[1])).collect() } else { s.iter().map(|c| (0, *c)).collect() } };
                let step = 1 + wide as usize;
                let v = if b[0] >= 76 {
                    self.letters(d, gc, x, y, &read(&b[16..16 + b[1] as usize * step]), true)
                } else {
                    let mut all = vec![];
                    let mut o = 16;
                    while o + 2 <= b.len() && b[o] > 0 && b[o] < 255 {
                        let to = (o + 2 + b[o] as usize * step).min(b.len());
                        all.extend(read(&b[o + 2..to]));
                        o = to;
                    }
                    self.letters(d, gc, x, y, &all, false)
                };
                // something always goes out, since an answer may be awaited
                return if v.is_empty() { vec![sealed(vec![127, 0, 1, 0])] } else { v };
            }
            // pointers
            93 => at(&mut b, &[], &[28, 30]),
            op if op == self.render && b[1] == 27 => at(&mut b, &[], &[12, 14]),
            op if op == self.shape && op > 0 && b[1] == 1 => {
                at(&mut b, &[12, 14], &[]);
                rects(&mut b, 16, 8);
            }
            _ => {}
        }
        vec![b]
    }

    /// Something that happened, in our points.
    fn smaller(&self, b: &mut [u8]) {
        let k = self.k;
        let at = |b: &mut [u8], places: &[usize], sizes: &[usize]| {
            for o in places {
                let v = i(b, *o).div_euclid(k);
                set_i(b, *o, v);
            }
            for o in sizes {
                let v = up(u(b, *o), k);
                set_u(b, *o, v);
            }
        };
        match b[0] & 0x7f {
            2..=8 => at(b, &[20, 22, 24, 26], &[]),
            // all of it, also where only a part of a point is bare
            12 | 13 => {
                let (x, y, w, h) = (u(b, 8), u(b, 10), u(b, 12), u(b, 14));
                let (x1, y1) = (x / k, y / k);
                set_u(b, 8, x1);
                set_u(b, 10, y1);
                set_u(b, 12, up(x + w, k) - x1);
                set_u(b, 14, up(y + h, k) - y1);
            }
            16 => at(b, &[12, 14], &[16, 18, 20]),
            21 => at(b, &[16, 18], &[]),
            22 | 23 => at(b, &[16, 18], &[20, 22, 24]),
            _ => {}
        }
    }
    fn answer(&self, seq: SequenceNumber, mut b: Vec<u8>) -> Vec<u8> {
        let Some((op, w)) = self.seen.lock().unwrap().remove(&seq) else { return b };
        let k = self.k;
        if b[0] != 1 {
            return b;
        }
        match op {
            14 => {
                for (o, size) in [(12, false), (14, false), (16, true), (18, true), (20, true)] {
                    let v = if size { up(u(&b, o), k) } else { i(&b, o).div_euclid(k) };
                    if size { set_u(&mut b, o, v) } else { set_i(&mut b, o, v) }
                }
            }
            38 => [16, 18, 20, 22].into_iter().for_each(|o| { let v = i(&b, o).div_euclid(k); set_i(&mut b, o, v) }),
            73 => return self.picture(w, b),
            40 => [12, 14].into_iter().for_each(|o| { let v = i(&b, o).div_euclid(k); set_i(&mut b, o, v) }),
            _ => {}
        }
        b
    }
    /// A picture that came back: one point out of each square.
    fn picture(&self, w: usize, b: Vec<u8>) -> Vec<u8> {
        let k = self.k as usize;
        if b[0] != 1 || b[1] < 24 || w == 0 {
            return b;
        }
        let mut r = b[..32].to_vec();
        for row in b[32..].chunks_exact(w * k * 4).step_by(k) {
            row.chunks_exact(4 * k).for_each(|p| r.extend(&p[..4]));
        }
        let n = (r.len() - 32) as u32 / 4;
        set_long(&mut r, 4, n);
        r
    }

    fn all(&self, bufs: &[IoSlice<'_>]) -> Vec<Vec<u8>> {
        self.larger(bufs.iter().flat_map(|b| b.iter().copied()).collect())
    }
    /// What the length field says has to be so for the layer below.
    fn put(&self, b: &[u8]) -> Result<SequenceNumber, ConnectionError> {
        let c = self.raw.send_request_without_reply(&[IoSlice::new(b)], vec![])?;
        let s = c.sequence_number();
        std::mem::forget(c);
        Ok(s)
    }
}

/// Width, height and millimetres of the screen that is the main one.
fn main_screen(c: &Raw, root: Window) -> Option<(i32, i32, i32)> {
    use x11rb::protocol::randr::ConnectionExt as _;
    c.extension_information("RANDR").ok()??;
    let v = c.randr_query_version(1, 5).ok()?.reply().ok()?;
    if (v.major_version, v.minor_version) < (1, 5) {
        return None;
    }
    let m = c.randr_get_monitors(root, true).ok()?.reply().ok()?.monitors;
    let m = m.iter().find(|m| m.primary).or(m.first())?;
    Some((m.width as i32, m.height as i32, m.width_in_millimeters as i32))
}

impl RequestConnection for Conn {
    type Buf = Vec<u8>;

    fn send_request_with_reply<R: TryParse>(&self, bufs: &[IoSlice<'_>], fds: Vec<RawFdContainer>) -> Result<Cookie<'_, Self, R>, ConnectionError> {
        if self.k == 1 {
            let c = self.raw.send_request_with_reply::<R>(bufs, fds)?;
            let s = c.sequence_number();
            std::mem::forget(c);
            return Ok(Cookie::new(self, s));
        }
        let w = if bufs[0][0] == 73 { u(&bufs[0], 12) } else { 0 };
        let b = self.all(bufs).pop().unwrap_or_default();
        let c = self.raw.send_request_with_reply::<R>(&[IoSlice::new(&b)], fds)?;
        let s = c.sequence_number();
        std::mem::forget(c);
        if matches!(b[0], 14 | 38 | 40 | 73) {
            self.seen.lock().unwrap().insert(s, (b[0], w as usize));
        }
        Ok(Cookie::new(self, s))
    }
    fn send_request_with_reply_with_fds<R: TryParseFd>(&self, bufs: &[IoSlice<'_>], fds: Vec<RawFdContainer>) -> Result<CookieWithFds<'_, Self, R>, ConnectionError> {
        let c = self.raw.send_request_with_reply_with_fds::<R>(bufs, fds)?;
        let s = c.sequence_number();
        std::mem::forget(c);
        Ok(CookieWithFds::new(self, s))
    }
    fn send_request_without_reply(&self, bufs: &[IoSlice<'_>], fds: Vec<RawFdContainer>) -> Result<VoidCookie<'_, Self>, ConnectionError> {
        if self.k == 1 {
            let c = self.raw.send_request_without_reply(bufs, fds)?;
            let s = c.sequence_number();
            std::mem::forget(c);
            return Ok(VoidCookie::new(self, s));
        }
        let mut s = 0;
        for b in self.all(bufs) {
            s = self.put(&b)?;
        }
        Ok(VoidCookie::new(self, s))
    }
    fn discard_reply(&self, sequence: SequenceNumber, kind: RequestKind, mode: DiscardMode) {
        if self.k > 1 {
            self.seen.lock().unwrap().remove(&sequence);
        }
        self.raw.discard_reply(sequence, kind, mode)
    }
    fn prefetch_extension_information(&self, name: &'static str) -> Result<(), ConnectionError> {
        self.raw.prefetch_extension_information(name)
    }
    fn extension_information(&self, name: &'static str) -> Result<Option<ExtensionInformation>, ConnectionError> {
        self.raw.extension_information(name)
    }
    fn wait_for_reply_or_raw_error(&self, sequence: SequenceNumber) -> Result<ReplyOrError<Vec<u8>>, ConnectionError> {
        Ok(match self.raw.wait_for_reply_or_raw_error(sequence)? {
            ReplyOrError::Reply(b) if self.k > 1 => ReplyOrError::Reply(self.answer(sequence, b)),
            r => r,
        })
    }
    fn wait_for_reply(&self, sequence: SequenceNumber) -> Result<Option<Vec<u8>>, ConnectionError> {
        Ok(self.raw.wait_for_reply(sequence)?.map(|b| if self.k > 1 { self.answer(sequence, b) } else { b }))
    }
    fn wait_for_reply_with_fds_raw(&self, sequence: SequenceNumber) -> Result<ReplyOrError<BufWithFds<Vec<u8>>, Vec<u8>>, ConnectionError> {
        self.raw.wait_for_reply_with_fds_raw(sequence)
    }
    fn check_for_raw_error(&self, sequence: SequenceNumber) -> Result<Option<Vec<u8>>, ConnectionError> {
        self.raw.check_for_raw_error(sequence)
    }
    fn prefetch_maximum_request_bytes(&self) {
        self.raw.prefetch_maximum_request_bytes()
    }
    /// A picture grows on its way, and has to fit then too.
    fn maximum_request_bytes(&self) -> usize {
        self.raw.maximum_request_bytes() / (self.k * self.k) as usize
    }
    fn parse_error(&self, error: &[u8]) -> Result<X11Error, ParseError> {
        self.raw.parse_error(error)
    }
    fn parse_event(&self, event: &[u8]) -> Result<Event, ParseError> {
        self.raw.parse_event(event)
    }
}
impl Connection for Conn {
    fn wait_for_raw_event_with_sequence(&self) -> Result<RawEventAndSeqNumber<Vec<u8>>, ConnectionError> {
        let (mut b, s) = self.raw.wait_for_raw_event_with_sequence()?;
        if self.k > 1 {
            self.smaller(&mut b);
        }
        Ok((b, s))
    }
    fn poll_for_raw_event_with_sequence(&self) -> Result<Option<RawEventAndSeqNumber<Vec<u8>>>, ConnectionError> {
        Ok(self.raw.poll_for_raw_event_with_sequence()?.map(|(mut b, s)| {
            if self.k > 1 {
                self.smaller(&mut b);
            }
            (b, s)
        }))
    }
    fn flush(&self) -> Result<(), ConnectionError> {
        self.raw.flush()
    }
    fn setup(&self) -> &Setup {
        &self.setup
    }
    fn generate_id(&self) -> Result<u32, ReplyOrIdError> {
        self.raw.generate_id()
    }
}
