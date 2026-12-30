//! Furniture pictures: the built-in sheet, the user's own pieces (PNG files
//! in ~/Dialtone/Furniture), and copies of what other people made.

use super::*;
use proto::furniture::{builtin, FurnDef, Kind, Made, BUILTIN, H_MAX, PX, UP_MAX, W_MAX};
use std::sync::OnceLock;

/// See-through pixels are stored as this colour.
pub const CLEAR: [u8; 3] = [255, 0, 255];
const CELL: (usize, usize) = (48, 64);

/// Decode a PNG to width, height and RGB with CLEAR for see-through.
fn decode<R: std::io::Read>(r: R, limit: u32) -> Result<(u32, u32, Vec<u8>, Option<String>), String> {
    let mut d = png::Decoder::new(r);
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut r = d.read_info().map_err(|e| e.to_string())?;
    let (w, h) = (r.info().width, r.info().height);
    if w > limit || h > limit {
        return Err(format!("it is {w}x{h}, which is too big"));
    }
    let mut buf = vec![0; r.output_buffer_size()];
    let i = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let n = i.color_type.samples();
    let px = buf[..i.buffer_size()]
        .chunks(n)
        .flat_map(|p| {
            let alpha = if n == 2 || n == 4 { p[n - 1] } else { 255 };
            let c = if n >= 3 { [p[0], p[1], p[2]] } else { [p[0]; 3] };
            if alpha < 128 { CLEAR } else if c == CLEAR { [254, 0, 255] } else { c }
        })
        .collect();
    let note = r.info().uncompressed_latin1_text.iter().find(|t| t.keyword == "dialtone").map(|t| t.text.clone());
    Ok((w, h, px, note))
}

/// The picture of a built-in piece.
pub fn builtin_made(kind: &str) -> Option<Made> {
    static SHEET: OnceLock<(usize, Vec<u8>)> = OnceLock::new();
    let (sw, px) = SHEET.get_or_init(|| {
        let (w, _, px, _) = decode(&include_bytes!("furniture.png")[..], 4096).expect("built-in furniture sheet");
        (w as usize, px)
    });
    // `lever+` is one that is on
    let (kind, on) = kind.strip_suffix('+').map_or((kind, false), |k| (k, true));
    let i = if on { BUILTIN.len() + proto::furniture::LIT.iter().position(|b| *b == kind)? } else { BUILTIN.iter().position(|b| b.0 == kind)? };
    let def = builtin(kind)?;
    let (w, h) = def.picture();
    let per = sw / CELL.0;
    let (cx, cy) = (i % per * CELL.0, i / per * CELL.1);
    let mut out = vec![];
    for y in 0..h as usize {
        let a = ((cy + y) * sw + cx) * 3;
        out.extend_from_slice(&px[a..a + w as usize * 3]);
    }
    Some(Made { def, pixels: hex(&out) })
}

pub fn furniture_dir() -> PathBuf {
    home().join("Dialtone").join("Furniture")
}

/// Read a piece from a PNG. One saved by the Furniture Maker says what it
/// is; for any other picture we go by its size.
pub fn load_furniture(path: &Path) -> Result<Made, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let (w, h, px, note) = decode(std::io::BufReader::new(f), 1024)?;
    let (tw, th) = (w as i32 / PX, h as i32 / PX);
    if w as i32 % PX != 0 || h as i32 % PX != 0 || !(1..=W_MAX).contains(&tw) || !(1..=H_MAX + UP_MAX).contains(&th) {
        return Err(format!("it is {w}x{h}; it must be 16, 32 or 48 wide and 16, 32, 48 or 64 high"));
    }
    let stem = path.file_stem().map(|s| clean_text(&s.to_string_lossy(), 30)).unwrap_or_default();
    let up = (th > 1) as i32;
    let plain = FurnDef { name: if stem.is_empty() { "Piece".into() } else { stem }, w: tw, h: th - up, up, is: Kind::Solid };
    let def = note.and_then(|n| serde_json::from_str::<FurnDef>(&n).ok()).filter(|d| d.ok() && d.picture() == (w as i32, h as i32)).unwrap_or(plain);
    let m = Made { def, pixels: hex(&px) };
    if m.ok() { Ok(m) } else { Err("its name is not usable".into()) }
}

pub fn save_furniture(path: &Path, m: &Made) -> Result<(), String> {
    let e = |x: &dyn std::fmt::Display| x.to_string();
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|x| e(&x))?;
    }
    let rgb = unhex(&m.pixels).ok_or("bad picture")?;
    let rgba: Vec<u8> = rgb.chunks(3).flat_map(|p| if p == CLEAR { [0, 0, 0, 0] } else { [p[0], p[1], p[2], 255] }).collect();
    let (w, h) = m.def.picture();
    let tmp = path.with_extension("tmp");
    let f = std::fs::File::create(&tmp).map_err(|x| e(&x))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    // text in a PNG is Latin-1, so keep what we write to plain ASCII
    let note: String = serde_json::to_string(&m.def).map_err(|x| e(&x))?.chars().map(|c| if c.is_ascii() { c } else { '?' }).collect();
    enc.add_text_chunk("dialtone".into(), note).map_err(|x| e(&x))?;
    enc.write_header().and_then(|mut w| w.write_image_data(&rgba)).map_err(|x| e(&x))?;
    std::fs::rename(&tmp, path).map_err(|x| e(&x))
}

/// The user's own pieces, by name, and the files that couldn't be used.
pub fn my_furniture() -> (Vec<(PathBuf, Made)>, Vec<String>) {
    let (mut good, mut bad) = (vec![], vec![]);
    if let Ok(rd) = std::fs::read_dir(furniture_dir()) {
        for p in rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("png"))) {
            match load_furniture(&p) {
                Ok(m) => good.push((p, m)),
                Err(e) => bad.push(format!("{}: {e}", p.file_name().unwrap_or_default().to_string_lossy())),
            }
        }
    }
    good.sort_by_key(|(_, m)| m.def.name.to_lowercase());
    (good, bad)
}

fn made_path(kind: &str) -> PathBuf {
    let ok = kind.len() == 64 && kind.bytes().all(|b| b.is_ascii_hexdigit());
    home().join(".cache/dialtone/furniture").join(if ok { kind } else { "bad" })
}

pub fn cached_made(kind: &str) -> Option<Made> {
    serde_json::from_str::<Made>(&std::fs::read_to_string(made_path(kind)).ok()?).ok().filter(|m| m.ok() && m.id() == kind)
}

/// Keep a piece a world sent, but only if it is the one its name promises.
pub fn cache_made(kind: &str, m: &Made) -> bool {
    if !m.ok() || m.id() != kind {
        return false;
    }
    if let Ok(s) = serde_json::to_string(m) {
        let _ = write_file(&made_path(kind), &s);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_built_in_piece_has_a_picture() {
        for b in BUILTIN {
            let m = builtin_made(b.0).unwrap();
            assert!(m.ok(), "{}", b.0);
            let px = unhex(&m.pixels).unwrap();
            let drawn = px.chunks(3).filter(|p| *p != CLEAR).count();
            assert!(drawn > 40, "{} looks empty", b.0);
        }
    }
    #[test]
    fn saved_pieces_come_back_the_same() {
        let p = std::env::temp_dir().join(format!("dt-furn-{}.png", nonce()));
        let mut m = builtin_made("sofa").unwrap();
        m.def.name = "My \"sofa\"".into();
        save_furniture(&p, &m).unwrap();
        let back = load_furniture(&p).unwrap();
        assert_eq!((back.id(), back.def), (m.id(), m.def));
        std::fs::remove_file(p).ok();
    }
}
