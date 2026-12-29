//! The pointer: one of ours, in the colours of the theme, or somebody's own
//! from a PNG picture, a .cur or moving .ani file as Windows has them, or a
//! cursor file as Linux has them, moving or not.

use crate::Image;
use dtui::{mix, setting, set_setting, Theme, Ui};
use std::path::{Path, PathBuf};
use x11rb::connection::Connection as _;
use x11rb::protocol::render::{Animcursorelt, ConnectionExt as _, CreatePictureAux, PictType};
use x11rb::protocol::xproto::*;

/// Points across, at most.
pub const SIDE_MAX: usize = 64;
const BYTES_MAX: u64 = 16_000_000;
/// Pictures in one that moves, and steps before it begins again.
const FRAMES_MAX: usize = 200;
const STEPS_MAX: usize = 500;

/// A pointer: its picture, with how solid each point is in the top byte,
/// and the point that does the pointing.
#[derive(Clone, Debug, PartialEq)]
pub struct Cursor {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
    pub hot: (usize, usize),
    /// for one that moves, every picture it has, each the size of `px`, ...
    pub frames: Vec<Vec<u32>>,
    /// ... and which to show for how many thousandths of a second
    pub steps: Vec<(usize, u32)>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Which {
    Ours(usize),
    /// a file, and where it points if that was chosen
    Own(PathBuf, Option<(usize, usize)>),
}

/// '#' the edge, 'o' the body, '+' its shade, 'a' the accent.
type Drawn = (&'static str, &'static str, (usize, usize), &'static [&'static str]);
const ARROW: &[&str] = &["#", "##", "#o#", "#oo#", "#ooo#", "#oooo#", "#ooooo#", "#oooooo#", "#ooooooo#", "#oooooooo#", "#ooooo#####", "#oo#oo#", "#o# #oo#", "##  #oo#", "#    #oo#", "     #oo#", "      ##"];
pub const OURS: [Drawn; 10] = [
    ("arrow", "Arrow", (0, 0), ARROW),
    ("dark", "Dark arrow", (0, 0), ARROW),
    ("colour", "In colour", (0, 0), ARROW),
    ("hand", "Hand", (5, 0), &["    ###", "   #oo#", "   #oo#", "   #oo#", "   #oo###", "   #oo#oo###", "   #oo#oo#oo##", "   #oo#oo#oo#o#", "## #oo#oo#oo#o#", "#o##oooooooo#o#", "#oo#oooooooooo#", " #ooooooooooooo#", "  #ooooooooooo+#", "  #ooooooooooo+#", "   #ooooooooo+#", "   #ooooooooo+#", "    ##########", "    #aaaaaaaa#", "    ##########"]),
    ("cross", "Crosshair", (7, 7), &["      ###", "      #o#", "      #o#", "      #o#", "      #o#", "      ###", "###### a ######", "#oooo#a a#oooo#", "###### a ######", "      ###", "      #o#", "      #o#", "      #o#", "      #o#", "      ###"]),
    ("pencil", "Pencil", (0, 16), &["            ###", "           #aa##", "          #aaaa#", "         #oo#aa#", "        #oooo##", "       #oooo+#", "      #oooo+#", "     #oooo+#", "    #oooo+#", "   #oooo+#", "  #oooo+#", "  #ooo+#", " #+#o+#", " #++##", "##+#", "###", "#"]),
    ("wand", "Wand", (3, 3), &["   a", " a # a", "  #o#", "a#ooo#a", "  #o##", " a # ##", "   a ##+#", "      #o+#", "       #o+#", "        #o+#", "         #o+#", "          #o+#", "           #o+#", "            #o#", "             ##"]),
    ("phone", "Telephone", (0, 0), &["###", "#o##", "#oo##", "#ooo+#", " #oo+#", " #oo##", " #oo#", "  #oo#", "  #ooo#", "   #ooo#  ##", "    #ooo##oo##", "     #ooooooo##", "      #ooo++oo##", "       ###+ooooo#", "         ##+oooo#", "           ##oo#", "             ##"]),
    ("sword", "Sword", (0, 0), &["###", "#oo#", "#ooo#", " #ooo#", "  #ooo#", "   #ooo#", "    #ooo#", "     #ooo#  ##", "      #ooo##a#", "       #oo#aa#", "        ##aa#", "       ##aa#a#", "      #aaa##aa#", "       ##  #aa#", "            ##"]),
    ("ring", "Ring", (7, 7), &["     #####", "   ##ooooo##", "  #oo#####oo#", " #o##     ##o#", " #o#       #o#", "#o#         #o#", "#o#    a    #o#", "#o#   aaa   #o#", "#o#    a    #o#", "#o#         #o#", " #o#       #o#", " #o##     ##o#", "  #oo#####oo#", "   ##ooooo##", "     #####"]),
];

pub fn chosen() -> (Which, usize) {
    let k = setting("cursor").unwrap_or_default();
    let size = setting("cursorsize").and_then(|s| s.parse().ok()).filter(|s| (1..=3).contains(s)).unwrap_or(1);
    let which = if k == "own" {
        let hot = setting("cursorhot").and_then(|h| { let (x, y) = h.split_once(',')?; Some((x.parse().ok()?, y.parse().ok()?)) });
        setting("cursorfile").map(|f| Which::Own(f.into(), hot))
    } else {
        None
    };
    (which.unwrap_or_else(|| Which::Ours(OURS.iter().position(|o| o.0 == k).unwrap_or(0))), size)
}
pub fn keep(w: &Which, size: usize) {
    match w {
        Which::Ours(i) => set_setting("cursor", OURS[*i].0),
        Which::Own(p, hot) => {
            set_setting("cursorfile", &p.display().to_string());
            set_setting("cursorhot", &hot.map_or(String::new(), |h| format!("{},{}", h.0, h.1)));
            set_setting("cursor", "own");
        }
    }
    set_setting("cursorsize", &size.to_string());
}

pub fn ours(i: usize, t: &Theme) -> Cursor {
    let (id, _, hot, rows) = OURS[i.min(OURS.len() - 1)];
    let (edge, body) = match id {
        "dark" => (0xf4f0e8, 0x1c1a18),
        "colour" => (0x101010, t.hot),
        _ => (0x101010, 0xffffff),
    };
    let w = rows.iter().map(|r| r.len()).max().unwrap_or(1);
    let px = rows.iter().flat_map(|r| {
        (0..w).map(move |x| match r.as_bytes().get(x) {
            Some(b'#') => 0xff000000 | edge,
            Some(b'o') => 0xff000000 | body,
            Some(b'+') => 0xff000000 | mix(body, 0x605080, 0.35),
            Some(b'a') => 0xff000000 | t.accent,
            _ => 0,
        })
    }).collect();
    Cursor::still(w, rows.len(), px, hot)
}

impl Which {
    pub fn open(&self, t: &Theme) -> Result<Cursor, String> {
        match self {
            Which::Ours(i) => Ok(ours(*i, t)),
            Which::Own(p, hot) => {
                let c = read(p)?;
                let hot = hot.map_or(c.hot, |h| (h.0.min(c.w - 1), h.1.min(c.h - 1)));
                Ok(Cursor { hot, ..c })
            }
        }
    }
}

/// Could this be one, going by its name? Those of Linux have no ending.
pub fn is_cursor(p: &Path) -> bool {
    match p.extension() {
        Some(e) => ["png", "cur", "ani", "ico", "xcursor"].iter().any(|x| e.eq_ignore_ascii_case(x)),
        None => {
            let mut b = [0; 4];
            std::fs::metadata(p).is_ok_and(|m| m.is_file()) && std::fs::File::open(p).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b)).is_ok() && &b == b"Xcur"
        }
    }
}

pub fn read(p: &Path) -> Result<Cursor, String> {
    let m = std::fs::metadata(p).map_err(|_| "that cursor isn't there any more".to_string())?;
    if !m.is_file() || m.len() > BYTES_MAX {
        return Err("that file is too big for a cursor".into());
    }
    from_bytes(&std::fs::read(p).map_err(|e| e.to_string())?)
}
fn from_bytes(b: &[u8]) -> Result<Cursor, String> {
    let c = if b.starts_with(b"\x89PNG") {
        let (w, h, px) = see_through_png(b)?;
        Cursor::still(w, h, px, (0, 0))
    } else if b.starts_with(b"Xcur") {
        linux(b).ok_or("that cursor file is damaged")?
    } else if b.starts_with(&[0, 0, 2, 0]) || b.starts_with(&[0, 0, 1, 0]) {
        windows(b).ok_or("that kind of .cur file can't be read")?
    } else if b.starts_with(b"RIFF") {
        moving(b).ok_or("that .ani file is damaged, or of a kind that can't be read")?
    } else {
        return Err("a cursor is a PNG picture, a .cur or .ani file, or a Linux cursor file".into());
    };
    if c.px.iter().chain(c.frames.iter().flatten()).all(|p| p >> 24 < 40) {
        return Err("there is nothing to see in that picture".into());
    }
    Ok(smaller(c))
}
/// Bring a big picture down to what a pointer can be.
fn smaller(c: Cursor) -> Cursor {
    // a photo or a logo becomes a pointer of ordinary size
    let to = if c.w.max(c.h) > SIDE_MAX { 32 } else { return c };
    let big = c.w.max(c.h);
    let (w, h) = ((c.w * to / big).max(1), (c.h * to / big).max(1));
    let less = |px: &Vec<u32>| (0..w * h).map(|p| {
        let (x, y) = (p % w, p / w);
        let (x0, x1) = (x * c.w / w, ((x + 1) * c.w / w).max(x * c.w / w + 1));
        let (y0, y1) = (y * c.h / h, ((y + 1) * c.h / h).max(y * c.h / h + 1));
        let mut s = [0u64; 4];
        for q in y0..y1 {
            for v in &px[q * c.w + x0..q * c.w + x1] {
                let a = (v >> 24) as u64;
                s[0] += a;
                for (i, sh) in [16, 8, 0].into_iter().enumerate() {
                    s[i + 1] += (v >> sh & 255) as u64 * a;
                }
            }
        }
        let n = ((x1 - x0) * (y1 - y0)) as u64;
        let f = |v: u64| if s[0] == 0 { 0 } else { (v / s[0]) as u32 };
        ((s[0] / n) as u32) << 24 | f(s[1]) << 16 | f(s[2]) << 8 | f(s[3])
    }).collect::<Vec<u32>>();
    Cursor { w, h, px: less(&c.px), hot: (c.hot.0 * w / c.w, c.hot.1 * h / c.h), frames: c.frames.iter().map(less).collect(), steps: c.steps }
}

/// A picture with how solid each point is in the top byte.
pub fn see_through_png(data: &[u8]) -> Result<(usize, usize, Vec<u32>), String> {
    let mut d = png::Decoder::new(data);
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut r = d.read_info().map_err(|e| e.to_string())?;
    let (w, h) = (r.info().width as usize, r.info().height as usize);
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return Err(format!("it is {w} by {h}, which is too big for a cursor"));
    }
    let mut buf = vec![0; r.output_buffer_size()];
    let i = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let n = i.color_type.samples();
    let px: Vec<u32> = buf[..i.buffer_size()].chunks_exact(n).map(|p| {
        let (r, g, b, a) = match n { 1 => (p[0], p[0], p[0], 255), 2 => (p[0], p[0], p[0], p[1]), 3 => (p[0], p[1], p[2], 255), _ => (p[0], p[1], p[2], p[3]) };
        u32::from_be_bytes([a, r, g, b])
    }).collect();
    if px.len() == w * h { Ok((w, h, px)) } else { Err("it ends too soon".into()) }
}

fn le32(b: &[u8], at: usize) -> Option<usize> {
    b.get(at..at.checked_add(4)?).map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]) as usize)
}
fn le16(b: &[u8], at: usize) -> Option<usize> {
    b.get(at..at.checked_add(2)?).map(|v| u16::from_le_bytes([v[0], v[1]]) as usize)
}

/// The size nearest to 32 points of those in the file. One that moves has
/// more pictures of the same size, one after the other.
fn linux(b: &[u8]) -> Option<Cursor> {
    let (head, n) = (le32(b, 4)?, le32(b, 12)?.min(5000));
    let all: Vec<(usize, usize)> = (0..n).filter_map(|i| {
        let e = head.checked_add(i * 12)?;
        (le32(b, e)? == 0xfffd0002).then_some((le32(b, e + 4)?, le32(b, e + 8)?))
    }).collect();
    let size = all.iter().min_by_key(|e| e.0.abs_diff(32))?.0;
    let v = all.iter().filter(|e| e.0 == size).take(FRAMES_MAX).map(|e| linux_one(b, e.1)).collect::<Option<Vec<_>>>()?;
    let steps = v.iter().enumerate().map(|(i, (_, wait))| (i, *wait)).collect();
    Cursor::moving(v.into_iter().map(|c| c.0).collect(), steps)
}
/// One picture, and how long it shows.
fn linux_one(b: &[u8], at: usize) -> Option<(Cursor, u32)> {
    let f = |i: usize| le32(b, at.checked_add(i * 4)?);
    // header, type, size, version, then these
    let (w, h, x, y) = (f(4)?, f(5)?, f(6)?, f(7)?);
    if w == 0 || h == 0 || w > 512 || h > 512 {
        return None;
    }
    let from = at + f(0)?;
    let px = (0..w * h).map(|i| {
        let v = le32(b, from.checked_add(i * 4)?)? as u32;
        // its colours are already thinned by how solid they are
        let a = v >> 24;
        let c = |s: u32| if a == 0 { 0 } else { ((v >> s & 255) * 255 / a).min(255) << s };
        Some(a << 24 | c(16) | c(8) | c(0))
    }).collect::<Option<Vec<u32>>>()?;
    Some((Cursor::still(w, h, px, (x.min(w - 1), y.min(h - 1))), f(8)? as u32))
}

/// An .ani: a row of .cur files, with how long and in what order.
fn moving(b: &[u8]) -> Option<Cursor> {
    if b.get(8..12)? != b"ACON" {
        return None;
    }
    let (mut frames, mut head, mut rate, mut order) = (vec![], None, vec![], vec![]);
    let nums = |d: &[u8]| d.chunks_exact(4).take(STEPS_MAX).map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]) as usize).collect::<Vec<_>>();
    // what is to be read, and how far; a list holds more of the same
    let mut at = 12;
    while let Some(name) = b.get(at..at + 4) {
        let Some(n) = le32(b, at + 4) else { break };
        let from = at + 8;
        if name == b"LIST" {
            at = from + if b.get(from..from + 4) == Some(b"fram") { 4 } else { n.checked_add(n & 1)? };
            continue;
        }
        let d = b.get(from..from.checked_add(n)?)?;
        match name {
            b"anih" => head = Some((le32(d, 8)?, le32(d, 28)?, le32(d, 32)?)),
            b"rate" => rate = nums(d),
            b"seq " => order = nums(d),
            b"icon" if frames.len() < FRAMES_MAX => frames.push(windows(d)?),
            _ => {}
        }
        at = from + n + (n & 1);
    }
    let (steps, wait, flags) = head?;
    if flags & 1 == 0 || frames.is_empty() {
        return None;
    }
    let n = if order.is_empty() { frames.len() } else { steps.clamp(1, STEPS_MAX).min(order.len()) };
    // it counts in sixtieths of a second
    let ms = |t: usize| (t.min(6000) * 1000 / 60) as u32;
    let steps = (0..n).map(|i| (order.get(i).copied().unwrap_or(i), ms(*rate.get(i).unwrap_or(&wait)))).collect();
    Cursor::moving(frames, steps)
}

/// The biggest picture in the file that is no more than 64 points.
pub fn windows(b: &[u8]) -> Option<Cursor> {
    let cur = *b.get(2)? == 2;
    let side = |v: u8| if v == 0 { 256 } else { v as usize };
    let n = le16(b, 4)?.min(100);
    let e = (0..n).map(|i| 6 + i * 16).filter(|e| b.len() >= e + 16).max_by_key(|e| { let s = side(b[*e]); if s <= SIDE_MAX { 1000 + s } else { 1000 - s.min(999) } })?;
    let hot = if cur { (le16(b, e + 4)?, le16(b, e + 6)?) } else { (0, 0) };
    let at = le32(b, e + 12)?;
    let d = b.get(at..)?;
    let end = |w: usize, h: usize, px: Vec<u32>| Some(Cursor::still(w, h, px, (hot.0.min(w - 1), hot.1.min(h - 1))));
    if d.starts_with(b"\x89PNG") {
        let (w, h, px) = see_through_png(d).ok()?;
        return end(w, h, px);
    }
    // a bitmap, upside down, with a mask of the same size after it
    let (head, w, h2, bits, how) = (le32(d, 0)?, le32(d, 4)?, le32(d, 8)?, le16(d, 14)?, le32(d, 16)?);
    let h = h2 / 2;
    if head < 40 || w == 0 || h == 0 || w > 256 || h > 256 || how != 0 || !matches!(bits, 1 | 4 | 8 | 24 | 32) {
        return None;
    }
    let colours = match (bits, le32(d, 32)?) { (24 | 32, _) => 0, (_, 0) => 1 << bits, (_, n) => n.min(256) };
    let table = |i: usize| -> Option<u32> { (i < colours).then(|| le32(d, head + i * 4)).flatten().map(|c| c as u32 & 0xffffff) };
    let (row, mrow) = ((w * bits).div_ceil(32) * 4, w.div_ceil(32) * 4);
    let pix = head.checked_add(colours * 4)?;
    let mask = pix + row * h;
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        let r = pix + (h - 1 - y) * row;
        let m = mask + (h - 1 - y) * mrow;
        for x in 0..w {
            let c = match bits {
                32 => le32(d, r + x * 4)? as u32,
                24 => { let v = d.get(r + x * 3..r + x * 3 + 3)?; u32::from_le_bytes([v[0], v[1], v[2], 0]) }
                8 => table(*d.get(r + x)? as usize)?,
                4 => table((*d.get(r + x / 2)? >> (4 - x % 2 * 4) & 15) as usize)?,
                _ => table((*d.get(r + x / 8)? >> (7 - x % 8) & 1) as usize)?,
            };
            let clear = d.get(m + x / 8).is_some_and(|v| v >> (7 - x % 8) & 1 == 1);
            // where the mask is clear but the picture isn't, Windows turned
            // what is below inside out; black will do
            px.push(if clear { if c & 0xffffff == 0 || bits == 32 { 0 } else { 0xff000000 } } else if bits == 32 { c } else { 0xff000000 | c });
        }
    }
    if bits == 32 && px.iter().all(|p| p >> 24 == 0) {
        // made before there was a fourth byte: only the mask counts
        for (i, p) in px.iter_mut().enumerate() {
            let (x, y) = (i % w, h - 1 - i / w);
            if d.get(mask + y * mrow + x / 8).is_some_and(|v| v >> (7 - x % 8) & 1 == 0) {
                *p = 0xff000000 | le32(d, pix + y * row + x * 4)? as u32;
            }
        }
    }
    end(w, h, px)
}

impl Cursor {
    pub fn still(w: usize, h: usize, px: Vec<u32>, hot: (usize, usize)) -> Cursor {
        Cursor { w, h, px, hot, frames: vec![], steps: vec![] }
    }
    /// One that moves. All its pictures have to be of one size; it points
    /// where the first does.
    fn moving(v: Vec<Cursor>, steps: Vec<(usize, u32)>) -> Option<Cursor> {
        let first = v.first()?.clone();
        if v.iter().any(|c| (c.w, c.h) != (first.w, first.h)) || steps.iter().any(|s| s.0 >= v.len()) {
            return None;
        }
        if v.len() < 2 || steps.len() < 2 {
            return Some(first);
        }
        // none so short that it only flickers, or keeps the screen busy
        Some(Cursor { px: v[steps[0].0].px.clone(), frames: v.into_iter().map(|c| c.px).collect(), steps: steps.into_iter().map(|(i, ms)| (i, ms.clamp(20, 60_000))).collect(), ..first })
    }
    pub fn moves(&self) -> bool {
        self.steps.len() > 1
    }
    /// How it looks so many thousandths of a second after it began.
    pub fn at(&self, ms: u64) -> Cursor {
        let round: u64 = self.steps.iter().map(|s| s.1 as u64).sum();
        let mut left = ms % round.max(1);
        let now = self.steps.iter().find(|s| { let here = left < s.1 as u64; left = left.saturating_sub(s.1 as u64); here });
        Cursor::still(self.w, self.h, now.map_or(&self.px, |s| &self.frames[s.0]).clone(), self.hot)
    }
    pub fn bigger(&self, k: usize) -> Cursor {
        let k = k.clamp(1, (128 / self.w.max(self.h)).max(1));
        let more = |px: &Vec<u32>| (0..self.w * k * self.h * k).map(|p| px[p / (self.w * k) / k * self.w + p % (self.w * k) / k]).collect::<Vec<u32>>();
        Cursor { w: self.w * k, h: self.h * k, px: more(&self.px), hot: (self.hot.0 * k + k / 2, self.hot.1 * k + k / 2), frames: self.frames.iter().map(more).collect(), steps: self.steps.clone() }
    }
    /// As it looks on a ground of one colour.
    pub fn on(&self, back: u32) -> Image {
        let f = |p: &u32| { let a = p >> 24; mix(back, *p, a as f32 / 255.0) };
        Image { w: self.w, h: self.h, px: self.px.iter().map(f).collect() }
    }
    /// Make it known to the screen.
    pub fn load(&self, ui: &Ui) -> Option<x11rb::protocol::xproto::Cursor> {
        self.in_motion(ui).or_else(|| self.in_colour(ui, &self.px)).or_else(|| self.in_two(ui))
    }
    fn in_motion(&self, ui: &Ui) -> Option<x11rb::protocol::xproto::Cursor> {
        if !self.moves() {
            return None;
        }
        let c = &ui.conn;
        let ids: Vec<_> = self.frames.iter().map_while(|px| self.in_colour(ui, px)).collect();
        let cur = c.generate_id().ok()?;
        let ok = ids.len() == self.frames.len() && {
            let v: Vec<Animcursorelt> = self.steps.iter().map(|s| Animcursorelt { cursor: ids[s.0], delay: s.1 }).collect();
            c.render_create_anim_cursor(cur, &v).ok()?.check().is_ok()
        };
        // the screen keeps what the moving one is made of
        for i in ids {
            let _ = c.free_cursor(i);
        }
        ok.then_some(cur)
    }
    fn in_colour(&self, ui: &Ui, px: &[u32]) -> Option<x11rb::protocol::xproto::Cursor> {
        let c = &ui.conn;
        if !ui.plain_pixels() {
            return None;
        }
        let f = c.render_query_pict_formats().ok()?.reply().ok()?;
        let f = f.formats.iter().find(|f| f.type_ == PictType::DIRECT && f.depth == 32 && f.direct.alpha_mask == 255 && f.direct.alpha_shift == 24 && f.direct.red_shift == 16 && f.direct.blue_shift == 0)?.id;
        let (pix, gc, pic, cur) = (c.generate_id().ok()?, c.generate_id().ok()?, c.generate_id().ok()?, c.generate_id().ok()?);
        c.create_pixmap(32, pix, ui.root, self.w as u16, self.h as u16).ok()?;
        c.create_gc(gc, pix, &CreateGCAux::new()).ok()?;
        let data: Vec<u8> = px.iter().flat_map(|p| {
            let a = p >> 24;
            let m = |s: u32| ((p >> s & 255) * a / 255) as u8;
            [m(0), m(8), m(16), a as u8]
        }).collect();
        let _ = c.put_image(ImageFormat::Z_PIXMAP, pix, gc, self.w as u16, self.h as u16, 0, 0, 0, 32, &data);
        let _ = c.render_create_picture(pic, pix, f, &CreatePictureAux::new());
        let ok = c.render_create_cursor(cur, pic, self.hot.0 as u16, self.hot.1 as u16).ok()?.check().is_ok();
        let _ = c.render_free_picture(pic);
        let _ = c.free_gc(gc);
        let _ = c.free_pixmap(pix);
        ok.then_some(cur)
    }
    /// For screens that only know pointers of two colours.
    fn in_two(&self, ui: &Ui) -> Option<x11rb::protocol::xproto::Cursor> {
        let c = &ui.conn;
        let (src, mask, gc, cur) = (c.generate_id().ok()?, c.generate_id().ok()?, c.generate_id().ok()?, c.generate_id().ok()?);
        for p in [src, mask] {
            c.create_pixmap(1, p, ui.root, self.w as u16, self.h as u16).ok()?;
        }
        c.create_gc(gc, src, &CreateGCAux::new().foreground(0)).ok()?;
        for p in [src, mask] {
            let _ = c.poly_fill_rectangle(p, gc, &[Rectangle { x: 0, y: 0, width: self.w as u16, height: self.h as u16 }]);
        }
        let _ = c.change_gc(gc, &ChangeGCAux::new().foreground(1));
        let at = |want: &dyn Fn(u32) -> bool| self.px.iter().enumerate().filter(|(_, p)| **p >> 24 > 100 && want(**p)).map(|(i, _)| Point { x: (i % self.w) as i16, y: (i / self.w) as i16 }).collect::<Vec<_>>();
        for (p, v) in [(mask, at(&|_| true)), (src, at(&|p| dtui::bright(p) < 0.3))] {
            for part in v.chunks(2000) {
                let _ = c.poly_point(CoordMode::ORIGIN, p, gc, part);
            }
        }
        let ok = c.create_cursor(cur, src, mask, 0, 0, 0, 0xffff, 0xffff, 0xffff, self.hot.0 as u16, self.hot.1 as u16).ok()?.check().is_ok();
        let _ = c.free_gc(gc);
        let _ = c.free_pixmap(src);
        let _ = c.free_pixmap(mask);
        ok.then_some(cur)
    }
}

/// Use the pointer that was chosen, on the whole desktop. A file that is
/// gone or spoilt leaves the ordinary arrow.
pub fn put_on(ui: &Ui) {
    thread_local!(static LAST: std::cell::RefCell<Option<(Which, usize, Option<std::time::SystemTime>)>> = const { std::cell::RefCell::new(None) });
    let (which, size) = chosen();
    // one of our own files stays as it is when only the colours change
    let made = match &which {
        Which::Own(p, _) => std::fs::metadata(p).and_then(|m| m.modified()).ok(),
        _ => None,
    };
    let now = Some((which.clone(), size, made));
    if made.is_some() && LAST.with_borrow(|l| *l == now) {
        return;
    }
    LAST.set(now);
    let c = which.open(&ui.theme).unwrap_or_else(|_| ours(0, &ui.theme)).bigger(size);
    if let Some(id) = c.load(ui) {
        let _ = ui.conn.change_window_attributes(ui.root, &ChangeWindowAttributesAux::new().cursor(id));
        let _ = ui.conn.free_cursor(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn w16(v: usize) -> [u8; 2] {
        (v as u16).to_le_bytes()
    }
    fn w32(v: usize) -> [u8; 4] {
        (v as u32).to_le_bytes()
    }
    #[test]
    fn ours_are_whole() {
        let t = Theme::of(&dtui::THEMES[0].2);
        for i in 0..OURS.len() {
            let c = ours(i, &t);
            assert!(c.w <= 24 && c.h <= 24 && c.px.len() == c.w * c.h, "{}", OURS[i].0);
            assert!(c.hot.0 < c.w && c.hot.1 < c.h);
            for k in 1..=3 {
                let b = c.bigger(k);
                assert_eq!((b.w, b.px.len()), (c.w * k, c.px.len() * k * k));
                assert!(b.hot.0 < b.w && b.hot.1 < b.h);
            }
            // it points with something one can see, but for the middle of a cross
            let near = |r: usize| (0..c.px.len()).any(|p| (p % c.w).abs_diff(c.hot.0) <= r && (p / c.w).abs_diff(c.hot.1) <= r && c.px[p] >> 24 > 0);
            assert!(near(1), "{}", OURS[i].0);
        }
    }
    /// A .cur of two by two, four bits a point.
    fn old_cur() -> Vec<u8> {
        let mut v = vec![0, 0, 2, 0, 1, 0, 2, 2, 16, 0];
        v.extend([w16(1), w16(1)].concat());
        v.extend([w32(40 + 64 + 8 + 8), w32(22)].concat());
        v.extend([w32(40), w32(2), w32(4)].concat());
        v.extend([w16(1), w16(4)].concat());
        v.extend([0u8; 24]);
        for i in 0..16u32 {
            v.extend((i * 0x010203).to_le_bytes());
        }
        // from the bottom up: 3 4, then 1 2; the last is clear, and black
        v.extend([0x34, 0, 0, 0, 0x10, 0, 0, 0]);
        v.extend([0, 0, 0, 0, 0x40, 0, 0, 0]);
        v
    }
    #[test]
    fn those_of_windows() {
        let c = from_bytes(&old_cur()).unwrap();
        assert_eq!((c.w, c.h, c.hot), (2, 2, (1, 1)));
        assert_eq!(c.px, [0xff010203, 0, 0xff030609, 0xff04080c]);
    }
    #[test]
    fn those_of_linux() {
        let mut v = b"Xcur".to_vec();
        v.extend([w32(16), w32(0x10000), w32(2)].concat());
        // two sizes: the one of 32 is taken
        let first = 16 + 24;
        v.extend([w32(0xfffd0002), w32(96), w32(first), w32(0xfffd0002), w32(32), w32(first + 40)].concat());
        for (n, px) in [(96, 0xff111111usize), (32, 0x80402010)] {
            v.extend([w32(36), w32(0xfffd0002), w32(n), w32(1), w32(1), w32(1), w32(9), w32(0), w32(0), w32(px)].concat());
        }
        let c = from_bytes(&v).unwrap();
        assert_eq!((c.w, c.h, c.hot), (1, 1, (0, 0)));
        assert_eq!(c.px[0], 0x80_7f3f1f);
    }
    fn chunk(name: &[u8], d: &[u8]) -> Vec<u8> {
        let mut v = [name, &w32(d.len()), d].concat();
        v.resize(v.len().next_multiple_of(2), 0);
        v
    }
    /// Two pictures, shown first, second, second.
    fn ani() -> Vec<u8> {
        let mut two = old_cur();
        let n = two.len();
        two[n - 16] = 0x55;
        let frames = [b"fram".to_vec(), chunk(b"icon", &old_cur()), chunk(b"icon", &two)].concat();
        let head: Vec<u8> = [36, 2, 3, 0, 0, 0, 0, 6, 3].iter().flat_map(|v| w32(*v)).collect();
        let body = [b"ACON".to_vec(), chunk(b"LIST", b"INFOINAM\x03\0\0\0abc\0"), chunk(b"anih", &head), chunk(b"rate", &[w32(6), w32(12), w32(60)].concat()), chunk(b"seq ", &[w32(0), w32(1), w32(1)].concat()), chunk(b"LIST", &frames)].concat();
        chunk(b"RIFF", &body)
    }
    #[test]
    fn moving_ones_of_windows() {
        let c = from_bytes(&ani()).unwrap();
        assert_eq!((c.w, c.h, c.hot, c.frames.len()), (2, 2, (1, 1), 2));
        assert_eq!(c.steps, [(0, 100), (1, 200), (1, 1000)]);
        assert!(c.frames[0] != c.frames[1] && c.px == c.frames[0]);
        let px = |ms| c.at(ms).px;
        assert_eq!((px(0), px(99), px(100), px(1299), px(1300)), (c.px.clone(), c.px.clone(), c.frames[1].clone(), c.frames[1].clone(), c.px.clone()));
        let b = c.bigger(2);
        assert!(b.frames.iter().all(|f| f.len() == 16) && b.moves());
        let whole = ani();
        for i in 0..whole.len() {
            let _ = from_bytes(&whole[..i]);
            for b in [0, 1, 0x7f, 0xff] {
                let mut v = whole.clone();
                v[i] = b;
                if let Ok(c) = from_bytes(&v) {
                    c.at(12345);
                }
            }
        }
    }
    #[test]
    fn moving_ones_of_linux() {
        let mut v = b"Xcur".to_vec();
        v.extend([w32(16), w32(0x10000), w32(3)].concat());
        for i in 0..3 {
            v.extend([w32(0xfffd0002), w32(32), w32(16 + 36 + 40 * i)].concat());
        }
        for i in 0..3 {
            v.extend([w32(36), w32(0xfffd0002), w32(32), w32(1), w32(1), w32(1), w32(0), w32(0), w32(5 + 50 * i), w32(0xff000000 + i)].concat());
        }
        let c = from_bytes(&v).unwrap();
        assert_eq!(c.steps, [(0, 20), (1, 55), (2, 105)]);
        assert_eq!(c.at(80).px, [0xff000002]);
    }
    #[test]
    fn damaged_ones() {
        let whole = old_cur();
        // up to where its points end; the mask after them may be short
        for n in 0..22 + 40 + 64 + 5 {
            assert!(from_bytes(&whole[..n]).is_err(), "{n}");
        }
        // every byte wrong in turn: an answer or a no, never a crash
        for i in 0..whole.len() {
            for b in [0, 1, 0x7f, 0xff] {
                let mut v = whole.clone();
                v[i] = b;
                let _ = from_bytes(&v);
            }
        }
        for v in [&b"Xcur"[..], b"Xcur\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff", b"RIFF....ACON", b"\x89PNG", b"", b"GIF89a"] {
            assert!(from_bytes(v).is_err());
        }
    }
    #[test]
    fn a_big_picture_becomes_small() {
        let c = smaller(Cursor::still(200, 100, vec![0xffff0000; 20_000], (100, 50)));
        assert_eq!((c.w, c.h, c.hot, c.px[40]), (32, 16, (16, 8), 0xffff0000));
    }
}
