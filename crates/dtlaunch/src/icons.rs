//! Icons of programs, in the kinds of file that Linux and Windows programs
//! bring: PNG, SVG, XPM, ICO and JPEG.

use dtui::{pal, Ui};
use std::path::{Path, PathBuf};
use x11rb::connection::RequestConnection as _;
use x11rb::protocol::xproto::*;

use crate::Shortcut;

const KINDS: [&str; 6] = ["png", "svg", "svgz", "xpm", "ico", "jpg"];
const BYTES_MAX: u64 = 8_000_000;

/// Where icons that people chose are kept.
pub fn own_dir() -> PathBuf {
    dtui::home().join("Dialtone").join("Icons")
}

/// Can this be an icon, going by its name?
pub fn is_icon(p: &Path) -> bool {
    p.extension().is_some_and(|e| KINDS.iter().chain(&["jpeg"]).any(|k| e.eq_ignore_ascii_case(k)))
}

/// Keep a copy of a picture with the others and say where it is, so that it
/// stays when the first one goes.
pub fn keep(p: &Path) -> Result<PathBuf, String> {
    read(p)?;
    let dir = own_dir();
    if p.starts_with(&dir) {
        return Ok(p.into());
    }
    let bad = |e: std::io::Error| format!("it could not be kept: {e}");
    std::fs::create_dir_all(&dir).map_err(bad)?;
    let data = std::fs::read(p).map_err(bad)?;
    let (stem, ext) = (p.file_stem().unwrap_or_default().to_string_lossy(), p.extension().unwrap_or_default().to_string_lossy());
    for i in 1..1000 {
        let to = dir.join(if i == 1 { format!("{stem}.{ext}") } else { format!("{stem}-{i}.{ext}") });
        match std::fs::read(&to) {
            Ok(d) if d == data => return Ok(to),
            Ok(_) => {}
            Err(_) => return std::fs::write(&to, &data).map(|_| to).map_err(bad),
        }
    }
    Err("there are too many of that name".into())
}

fn themes(d: &Path) -> Vec<PathBuf> {
    // what every program must have comes first, then the usual ones
    let first = ["hicolor", "Adwaita", "gnome", "breeze", "Papirus", "Mint-Y", "Yaru", "elementary", "oxygen"];
    let mut v: Vec<PathBuf> = first.iter().map(|t| d.join(t)).filter(|p| p.is_dir()).collect();
    let mut rest: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir() && !v.contains(p)).collect();
    rest.sort();
    rest.truncate(30);
    v.extend(rest);
    v
}

/// Every file that could be the icon of that name, the best first.
fn find(name: &str) -> Vec<PathBuf> {
    find_in(name, None)
}
/// The same, first in a folder that a program has for its own.
fn find_in(name: &str, own: Option<&Path>) -> Vec<PathBuf> {
    if name.starts_with('/') {
        return vec![name.into()];
    }
    if name.is_empty() || name.starts_with('@') || name.contains("..") {
        return vec![];
    }
    // some give the name of a file where a plain name should be
    let bare = KINDS.iter().find_map(|k| name.strip_suffix(k)?.strip_suffix('.')).unwrap_or(name);
    let mut out = vec![];
    if let Some(d) = own {
        out.extend(KINDS.iter().map(|x| d.join(format!("{bare}.{x}"))).filter(|p| p.is_file()));
        if !out.is_empty() {
            return out;
        }
    }
    let mut dirs: Vec<PathBuf> = own.map(Path::to_path_buf).into_iter().chain([dtui::home().join(".icons")]).collect();
    dirs.extend(crate::data_dirs().into_iter().map(|d| d.join("icons")));
    // the size we draw at first, then larger ones, then small
    let sizes = ["32x32", "48x48", "64x64", "scalable", "128x128", "256x256", "512x512", "32", "48", "64", "24x24", "22x22", "16x16"];
    for t in dirs.iter().flat_map(|d| themes(d)) {
        for s in sizes {
            for k in ["apps", "legacy", "categories", "devices", "places", "mimetypes", "status", "actions", "panel"] {
                // most put the size first; some the kind
                let two = [t.join(s).join(k), t.join(k).join(s)];
                for d in two.iter().filter(|d| d.is_dir()) {
                    out.extend(KINDS.iter().map(|x| d.join(format!("{bare}.{x}"))).filter(|p| p.is_file()));
                }
            }
        }
        if out.len() > 3 {
            return out;
        }
    }
    for d in crate::data_dirs().into_iter().map(|d| d.join("pixmaps")).chain(dirs) {
        out.extend(KINDS.iter().map(|x| d.join(format!("{bare}.{x}"))).filter(|p| p.is_file()));
    }
    out
}

/// Points of (r, g, b, how solid).
type Points = Vec<[u32; 4]>;

/// Read a picture as 32 by 32 points.
pub fn read(p: &Path) -> Result<Points, String> {
    let m = std::fs::metadata(p).map_err(|_| "it isn't there any more".to_string())?;
    if !m.is_file() || m.len() > BYTES_MAX {
        return Err("that file is too big for an icon".into());
    }
    decode(&std::fs::read(p).map_err(|e| e.to_string())?).ok_or_else(|| "that file isn't a picture that can be an icon".into())
}

pub fn decode(b: &[u8]) -> Option<Points> {
    let (w, h, px) = if b.starts_with(b"\x89PNG") {
        dtwall::cursor::see_through_png(b).ok()?
    } else if b.starts_with(&[0xff, 0xd8]) {
        let i = dtwall::jpeg(b).ok()?;
        (i.w, i.h, i.px.into_iter().map(|p| p | 0xff000000).collect())
    } else if b.starts_with(&[0, 0, 1, 0]) || b.starts_with(&[0, 0, 2, 0]) {
        let c = dtwall::cursor::windows(b)?;
        (c.w, c.h, c.px)
    } else if b.starts_with(&[0x1f, 0x8b]) || b[..b.len().min(4096)].windows(4).any(|w| w == b"<svg") {
        svg(b)?
    } else {
        xpm(std::str::from_utf8(b).ok()?)?
    };
    let out = shrink(w, h, &px, 32);
    // a picture with nothing in it is no use as an icon
    out.iter().any(|p| p[3] > 24).then_some(out)
}

fn svg(b: &[u8]) -> Option<(usize, usize, Vec<u32>)> {
    use resvg::{tiny_skia, usvg};
    // an icon has no business opening other files
    let mut r = usvg::Resolvers::default();
    r.image_href.resolve_string = Box::new(|_, _, _| None);
    let t = usvg::Tree::from_data(b, &usvg::Options::default(), &r).ok()?;
    let (w, h) = (t.size().width(), t.size().height());
    const S: u32 = 64;
    let k = S as f32 / w.max(h);
    if !k.is_finite() || k <= 0.0 {
        return None;
    }
    let mut m = tiny_skia::Pixmap::new(S, S)?;
    let at = tiny_skia::Transform::from_scale(k, k).post_translate((S as f32 - w * k) / 2.0, (S as f32 - h * k) / 2.0);
    resvg::render(&t, at, &mut m.as_mut());
    let px = m.pixels().iter().map(|p| { let p = p.demultiply(); u32::from_be_bytes([p.alpha(), p.red(), p.green(), p.blue()]) }).collect();
    Some((S as usize, S as usize, px))
}

/// The old way of X: a picture written as a piece of C.
fn xpm(t: &str) -> Option<(usize, usize, Vec<u32>)> {
    if !t[..t.len().min(400)].contains("XPM") && !t.contains("static") {
        return None;
    }
    let mut lines = t.split('"').skip(1).step_by(2);
    let mut n = lines.next()?.split_whitespace().map(|v| v.parse::<usize>());
    let mut num = || n.next()?.ok();
    let (w, h, colours, chars) = (num()?, num()?, num()?, num()?);
    if w == 0 || h == 0 || w > 1024 || h > 1024 || colours == 0 || colours > 70_000 || !(1..=4).contains(&chars) {
        return None;
    }
    let mut table = std::collections::HashMap::new();
    for _ in 0..colours {
        let l = lines.next()?;
        let (key, rest) = (l.get(..chars)?, l.get(chars..)?);
        let words: Vec<&str> = rest.split_whitespace().collect();
        let pick = |k: &str| words.iter().step_by(2).position(|w| *w == k).and_then(|i| words.get(i * 2 + 1)).copied();
        table.insert(key, colour(pick("c").or_else(|| pick("g")).or_else(|| pick("m"))?));
    }
    let mut px = Vec::with_capacity(w * h);
    for _ in 0..h {
        let l = lines.next()?;
        for x in 0..w {
            px.push(*table.get(l.get(x * chars..(x + 1) * chars)?)?);
        }
    }
    Some((w, h, px))
}
fn colour(s: &str) -> u32 {
    if s.eq_ignore_ascii_case("none") {
        return 0;
    }
    if let Some(x) = s.strip_prefix('#').filter(|x| x.is_ascii()) {
        let n = x.len() / 3;
        if n > 0 && x.len() % 3 == 0 {
            let c = |i: usize| u32::from_str_radix(&x[i * n..i * n + n.min(2)], 16).map_or(0, |v| if n == 1 { v * 17 } else { v });
            return 0xff000000 | c(0) << 16 | c(1) << 8 | c(2);
        }
    }
    let l = s.to_ascii_lowercase();
    if let Some(v) = l.strip_prefix("gray").or_else(|| l.strip_prefix("grey")).and_then(|v| v.parse::<u32>().ok()) {
        return 0xff000000 | (v.min(100) * 255 / 100) * 0x010101;
    }
    0xff000000 | match l.as_str() {
        "white" => 0xffffff,
        "red" => 0xff0000,
        "green" => 0x00ff00,
        "blue" => 0x0000ff,
        "yellow" => 0xffff00,
        "cyan" => 0x00ffff,
        "magenta" => 0xff00ff,
        "orange" => 0xffa500,
        "brown" => 0xa52a2a,
        "navy" => 0x000080,
        "gray" | "grey" => 0xbebebe,
        "black" => 0,
        _ => 0x808080,
    }
}

/// To `n` points each way: the average of what is under each, its shape
/// kept and in the middle.
pub fn shrink(w: usize, h: usize, px: &[u32], n: usize) -> Points {
    let side = w.max(h).max(1);
    let (ox, oy) = ((side - w) / 2, (side - h) / 2);
    let mut out = Vec::with_capacity(n * n);
    for i in 0..n * n {
        let span = |v: usize| (v * side / n, ((v + 1) * side / n).max(v * side / n + 1));
        let ((x0, x1), (y0, y1)) = (span(i % n), span(i / n));
        let mut s = [0u64; 4];
        for y in y0.max(oy)..y1.min(oy + h) {
            for x in x0.max(ox)..x1.min(ox + w) {
                let p = px[(y - oy) * w + x - ox];
                let a = (p >> 24) as u64;
                for (k, sh) in [16, 8, 0].iter().enumerate() {
                    s[k] += (p >> sh & 255) as u64 * a;
                }
                s[3] += a;
            }
        }
        let cells = ((x1 - x0) * (y1 - y0)) as u64;
        out.push(if s[3] == 0 { [0; 4] } else { [(s[0] / s[3]) as u32, (s[1] / s[3]) as u32, (s[2] / s[3]) as u32, (s[3] / cells) as u32] });
    }
    out
}

/// The icon of a shortcut, ready to draw.
#[derive(Clone)]
pub struct Picture(Option<Points>);

impl Picture {
    pub fn of(s: &Shortcut) -> Picture {
        Picture::named(&s.icon)
    }
    pub fn named(icon: &str) -> Picture {
        Picture(find(icon).iter().find_map(|p| read(p).ok()))
    }
    pub fn none() -> Picture {
        Picture(None)
    }
    pub fn of_points(w: usize, h: usize, px: &[u32]) -> Picture {
        Picture((px.len() == w * h && w > 0).then(|| shrink(w, h, px, 32)))
    }
    /// By name, first in a folder of the program's own. None if there is none.
    pub fn named_in(icon: &str, dir: &str) -> Option<Picture> {
        let own = Some(Path::new(dir)).filter(|d| d.is_absolute());
        find_in(icon, own).iter().find_map(|p| read(p).ok()).map(|p| Picture(Some(p)))
    }
    /// The icon that a window of any program has set for itself.
    pub fn of_window(ui: &Ui, win: Window) -> Option<Picture> {
        let a = ui.atom("_NET_WM_ICON");
        let get = |at: u32, n: u32| ui.conn.get_property(false, win, a, AtomEnum::CARDINAL, at, n).ok()?.reply().ok().and_then(|r| r.value32().map(|v| v.collect::<Vec<u32>>()));
        let (mut at, mut best) = (0, None::<(u32, u32, u32, u32)>);
        for _ in 0..16 {
            let Some(&[w, h]) = get(at, 2).as_deref() else { break };
            if w == 0 || h == 0 || w > 512 || h > 512 {
                break;
            }
            // the smallest that isn't smaller than what we draw
            let score = if w >= 16 { w } else { 1000 - w };
            if best.is_none_or(|b| score < b.0) {
                best = Some((score, at + 2, w, h));
            }
            at += 2 + w * h;
        }
        let (_, at, w, h) = best?;
        if (w * h) as usize * 4 > ui.conn.maximum_request_bytes().max(1 << 20) {
            return None;
        }
        let px = get(at, w * h).filter(|v| v.len() == (w * h) as usize)?;
        Some(Picture(Some(shrink(w as usize, h as usize, &px, 32))))
    }

    /// Draw over a background of one colour.
    pub fn draw(&self, ui: &Ui, d: Drawable, x: i32, y: i32, bg: u32, s: &Shortcut) {
        let bg = ui.theme.show(bg);
        self.draw_over(ui, d, x, y, &|_, _| bg, s)
    }
    /// The same at half the size, for menus and bars.
    pub fn draw_small(&self, ui: &Ui, d: Drawable, x: i32, y: i32, bg: u32, s: &Shortcut) {
        let bg = ui.theme.show(bg);
        self.put(ui, d, x, y, 16, &|_, _| bg, s)
    }
    /// Draw over whatever `back` says is there, point by point.
    pub fn draw_over(&self, ui: &Ui, d: Drawable, x: i32, y: i32, back: &dyn Fn(i32, i32) -> u32, s: &Shortcut) {
        self.put(ui, d, x, y, 32, back, s)
    }

    fn put(&self, ui: &Ui, d: Drawable, x: i32, y: i32, n: usize, back: &dyn Fn(i32, i32) -> u32, s: &Shortcut) {
        let pack = |v: &Points| v.iter().map(|p| p[3] << 24 | p[0] << 16 | p[1] << 8 | p[2]).collect::<Vec<u32>>();
        let ours = |name: &str| dtui::icon(name, &ui.theme).map(|px| (0..n * n).map(|i| px[i / n * 16 / n * 16 + i % n * 16 / n]).collect::<Vec<u32>>());
        let px = match (&self.0, s.icon.strip_prefix('@')) {
            (Some(v), _) if n == 32 => Some(pack(v)),
            (Some(v), _) => Some(pack(&shrink(32, 32, &pack(v), n))),
            (None, Some(name)) => ours(name),
            _ => None,
        };
        if let Some(px) = px.filter(|_| ui.plain_pixels()) {
            let over: Vec<u32> = px.iter().enumerate().map(|(i, p)| {
                let bg = back((i % n) as i32, (i / n) as i32);
                let a = p >> 24;
                [16, 8, 0].iter().map(|sh| (((p >> sh & 255) * a + (bg >> sh & 255) * (255 - a)) / 255) << sh).sum()
            }).collect();
            return ui.picture(d, x, y, n, &over);
        }
        // no picture we can read: a tile with its first letter
        let h = s.name.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
        let c = [ui.theme.title, 0xb8402c, 0x208040, 0x2050c0, 0xc06020, 0x7a30a0, 0x187878][h as usize % 7];
        let (n, e) = (n as i32, if n == 32 { 4 } else { 0 });
        if e > 0 {
            ui.bevel(d, x, y, n, n, true, pal::FACE);
        }
        ui.fill(d, c, x + e, y + e, n - 2 * e, n - 2 * e);
        let l: String = s.name.chars().next().unwrap_or('?').to_uppercase().collect();
        ui.text(d, x + (n - ui.text_w(&l)) / 2, y + (n - ui.ch as i32) / 2, pal::WHITE, c, &l);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XPM: &str = "/* XPM */\nstatic char *a[] = {\n\"4 2 3 1\",\n\"  c None\",\n\"r s edge c red\",\n\"b c #00f\",\n\"rr  \",\n\"bbbb\"};";
    const SVG: &str = r##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="5" height="10" fill="#ff0000"/><image href="/etc/passwd" width="3" height="3"/></svg>"##;

    fn png(side: usize) -> Vec<u8> {
        let mut out = vec![];
        let mut e = png::Encoder::new(&mut out, side as u32, side as u32);
        e.set_color(png::ColorType::Rgba);
        e.write_header().unwrap().write_image_data(&[10, 200, 30, 255].repeat(side * side)).unwrap();
        out
    }
    /// An icon file with one 24-bit bitmap of 8 points each way.
    fn ico() -> Vec<u8> {
        let mut b = vec![0, 0, 1, 0, 1, 0, 8, 8, 0, 0, 1, 0, 24, 0];
        b.extend(((40 + 8 * 24 + 8 * 4) as u32).to_le_bytes());
        b.extend(22u32.to_le_bytes());
        for v in [40u32, 8, 16, 1 | 24 << 16, 0, 0, 0, 0, 0, 0] {
            b.extend(v.to_le_bytes());
        }
        b.extend([0, 0, 255].repeat(64));
        b.extend([0; 32]);
        b
    }

    #[test]
    fn every_kind() {
        let p = decode(&png(256)).unwrap();
        assert_eq!((p.len(), p[500]), (1024, [10, 200, 30, 255]));
        assert_eq!(decode(&ico()).unwrap()[33], [255, 0, 0, 255]);
        let p = decode(SVG.as_bytes()).unwrap();
        assert_eq!((p[32 * 20 + 4], p[32 * 20 + 28]), ([255, 0, 0, 255], [0; 4]));
        // twice as wide as it is high, so it sits in the middle
        let p = decode(XPM.as_bytes()).unwrap();
        assert_eq!((p[0], p[32 * 10 + 2], p[32 * 10 + 28], p[32 * 20 + 28]), ([0; 4], [255, 0, 0, 255], [0; 4], [0, 0, 255, 255]));
    }

    #[test]
    fn damaged() {
        let all = [png(20), ico(), SVG.as_bytes().to_vec(), XPM.as_bytes().to_vec()];
        for b in &all {
            for n in 0..b.len() {
                let _ = decode(&b[..n]);
                for v in [0, 0x22, 0x7f, 0xff] {
                    let mut c = b.clone();
                    c[n] = v;
                    let _ = decode(&c);
                }
            }
        }
        assert!(decode(b"").is_none() && decode(b"hello").is_none() && decode("é\"static".as_bytes()).is_none());
    }

    #[test]
    fn names() {
        let d = std::env::temp_dir().join(format!("dticons{}", std::process::id()));
        for (p, b) in [("share/icons/hicolor/scalable/apps/a.svg", SVG.as_bytes()), ("share/icons/other/apps/48/b.png", &png(48)), ("share/pixmaps/c.xpm", XPM.as_bytes()), ("share/icons/hicolor/48x48/apps/bad.png", b"no"), ("share/icons/hicolor/64x64/apps/bad.png", &png(64))] {
            std::fs::create_dir_all(d.join(p).parent().unwrap()).unwrap();
            std::fs::write(d.join(p), b).unwrap();
        }
        std::env::set_var("HOME", d.join("home"));
        std::env::set_var("XDG_DATA_DIRS", d.join("share"));
        // the last falls back to the one that can be read
        for n in ["a", "b", "c", "c.xpm", "bad"] {
            assert!(Picture::named(n).0.is_some(), "{n}");
        }
        assert!(Picture::named("nothing").0.is_none() && Picture::named("../../x").0.is_none());
        let c = d.join("share/pixmaps/c.xpm");
        let k = keep(&c).unwrap();
        assert!(k.starts_with(own_dir()) && keep(&c).unwrap() == k && keep(&k).unwrap() == k);
        std::fs::write(&c, SVG).unwrap();
        assert_ne!(keep(&c).unwrap(), k);
        let _ = std::fs::remove_dir_all(d);
    }
}
