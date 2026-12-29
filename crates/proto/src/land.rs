//! Land without end. What lies at any tile is worked out from where it is,
//! so a world only has to remember what people changed.

use crate::*;

/// Tiles go in squares of this many a side.
pub const CHUNK: i32 = 32;
/// Squares sent round whoever walks: this many each way.
pub const REACH: i32 = 2;
/// The land ends this far from the middle, each way: 100 million tiles
/// across. A window can still be measured in pixels out there.
pub const EDGE: i32 = 50_000_000;
/// what a look from above holds
pub const FAR_W: i32 = 128;
pub const FAR_H: i32 = 88;
pub const FAR_STEPS: [i32; 6] = [1, 2, 4, 16, 64, 256];

/// Changes to how land is made need a new number here, and the old way kept
/// for worlds that began with it: people have built on what was there.
pub const KIND: u32 = 1;

fn mix(a: u64, b: u64) -> u64 {
    let mut h = a.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ b.wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
    h ^= h >> 29;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^ h >> 32
}
fn at(x: i32, y: i32) -> u64 {
    (x as u32 as u64) << 32 | y as u32 as u64
}

/// Smooth hills and hollows between 0 and 1.
fn swell(x: i32, y: i32, size: i32, seed: u64) -> f32 {
    let v = |cx: i32, cy: i32| (mix(seed, at(cx, cy)) >> 40) as f32 / (1u64 << 24) as f32;
    let (cx, cy) = (x.div_euclid(size), y.div_euclid(size));
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (fx, fy) = (ease(x.rem_euclid(size) as f32 / size as f32), ease(y.rem_euclid(size) as f32 / size as f32));
    let top = v(cx, cy) * (1.0 - fx) + v(cx + 1, cy) * fx;
    let low = v(cx, cy + 1) * (1.0 - fx) + v(cx + 1, cy + 1) * fx;
    top * (1.0 - fy) + low * fy
}
fn bumpy(x: i32, y: i32, size: i32, seed: u64) -> f32 {
    swell(x, y, size, seed) * 0.62 + swell(x, y, size / 3, seed ^ 0x51) * 0.26 + swell(x, y, (size / 8).max(2), seed ^ 0xa7) * 0.12
}

/// The tile at a place, for land that began with this seed.
pub fn land(seed: u64, x: i32, y: i32) -> u8 {
    if x.abs() >= EDGE || y.abs() >= EDGE {
        return T_WATER;
    }
    // near the start it is always easy going
    let start = ((x as f32).hypot(y as f32) / 60.0).min(1.0);
    let r = mix(seed ^ 0x77, at(x, y)) % 1000;
    if let Some(t) = ruin(seed, x, y) {
        return t;
    }
    // seas and continents, lakes, and rivers that wind between them
    let sea = bumpy(x, y, 420, seed ^ 0x5ea);
    let lake = bumpy(x, y, 44, seed ^ 0x1a);
    let depth = (0.30 - sea).max((0.235 - lake) * 0.9) * start - (1.0 - start) * 0.1;
    let bend = (bumpy(x, y, 230, seed ^ 0x21) - 0.5).abs();
    let river = bend < 0.0075 && start > 0.9 && sea > 0.32;
    // shallow here and there, so that no river shuts anyone in
    let ford = river && depth <= 0.0 && swell(x, y, 24, seed ^ 0xf0) > 0.74;
    // old trails: lines of the same height on another set of hills. Where
    // they meet water there is a bridge, unless it is open sea
    let trail = (bumpy(x, y, 150, seed ^ 0x7a) - 0.5).abs() < 0.0065;
    if trail && sea > 0.28 && start > 0.4 {
        return T_PATH;
    }
    if ford {
        return T_SAND;
    }
    if depth > 0.0 || river {
        return T_WATER;
    }
    if depth > -0.018 && start > 0.5 || (bend < 0.0125 && sea > 0.32 && start > 0.9) {
        return T_SAND;
    }
    let dry = bumpy(x, y, 560, seed ^ 0xd1);
    let wood = bumpy(x, y, 90, seed ^ 0x40);
    match () {
        // desert, with a palm here and there
        _ if dry > 0.66 && start >= 1.0 => if r < 12 { T_TREE } else if r < 15 { T_FLOWERS } else { T_SAND },
        // deep forest
        _ if wood > 0.63 => if r < 330 { T_TREE } else { T_GRASS },
        _ if wood > 0.55 => if r < 150 { T_TREE } else if r < 170 { T_FLOWERS } else { T_GRASS },
        // flower meadows
        _ if wood < 0.36 => if r < 260 { T_FLOWERS } else if r < 268 { T_TREE } else { T_GRASS },
        _ => if r < 28 { T_TREE } else if r < 55 { T_FLOWERS } else { T_GRASS },
    }
}

/// Is there room to set out from the middle with this seed? About two in
/// three are good; the rest begin at sea or hemmed in.
pub fn good_start(seed: u64) -> bool {
    const R: i32 = 160;
    let side = 2 * R + 1;
    let mut seen = vec![false; (side * side) as usize];
    let mut q: Vec<(i32, i32)> = (-20..=20).map(|x| (x, 0)).collect();
    let mut n = 0;
    while let Some((x, y)) = q.pop() {
        if x.abs() > R || y.abs() > R {
            continue;
        }
        let i = ((y + R) * side + x + R) as usize;
        if !std::mem::replace(&mut seen[i], true) && walkable(land(seed, x, y)) {
            n += 1;
            q.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
        }
    }
    n * 100 > side * side * 62
}

/// Now and then the walls of something that stood here once.
fn ruin(seed: u64, x: i32, y: i32) -> Option<u8> {
    const EACH: i32 = 160;
    let (cx, cy) = (x.div_euclid(EACH), y.div_euclid(EACH));
    let h = mix(seed ^ 0x40a5, at(cx, cy));
    // none by the start
    if h % 3 != 0 || cx.abs() <= 1 && cy.abs() <= 1 {
        return None;
    }
    let some = |shift: u32, n: i32| (h >> shift & 0xffff) as i32 % n;
    let (w, d) = (8 + some(8, 9), 7 + some(16, 7));
    let (ox, oy) = (4 + some(24, EACH - 30), 4 + some(40, EACH - 30));
    let (rx, ry) = (x.rem_euclid(EACH) - ox, y.rem_euclid(EACH) - oy);
    if rx < -1 || ry < -1 || rx > w || ry > d {
        return None;
    }
    let worn = mix(seed ^ 0x99, at(x, y)) % 100;
    let wall = rx == 0 || ry == 0 || rx == w - 1 || ry == d - 1;
    Some(match () {
        _ if rx < 0 || ry < 0 || rx >= w || ry >= d => T_GRASS,
        // the way in, and where it has fallen down
        _ if wall && (rx == w / 2 && ry == d - 1 || worn < 30) => T_GRASS,
        _ if wall => T_WALL,
        _ if worn < 22 => T_GRASS,
        _ if worn < 28 => T_FLOWERS,
        _ => T_FLOOR,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_can_set_out_from_the_start() {
        let good = (1..40u64).filter(|s| good_start(mix(*s, 9))).count();
        assert!(good > 20, "{good} of 39");
        for seed in (1..40u64).map(|s| mix(s, 9)).filter(|s| good_start(*s)) {
            // nothing in the way close by
            let open = (-14..=14).flat_map(|y| (-14..=14).map(move |x| (x, y))).filter(|(x, y)| walkable(land(seed, *x, *y))).count();
            assert!(open > 29 * 29 * 6 / 10, "{seed}: {open}");
        }
    }

    #[test]
    fn it_varies_and_never_changes() {
        let mut n = [0usize; 8];
        for i in 0..40_000i64 {
            // from all over, right up to the edge
            let (x, y) = ((i * 7_919_317 % (2 * EDGE as i64)) as i32 - EDGE, (i * 6_700_417 % (2 * EDGE as i64)) as i32 - EDGE);
            n[land(5, x, y) as usize] += 1;
        }
        for (t, c) in n.iter().enumerate() {
            assert!(*c > if t as u8 == T_WALL || t as u8 == T_FLOOR { 3 } else { 400 }, "{} came up {c} times: {n:?}", TILE_NAMES[t]);
        }
        assert!(n[T_WATER as usize] < 16_000, "{n:?}");
        // worlds that began with this kind of land must find it again
        let sum = |x0: i32, y0: i32| (0..4096).fold(7u64, |h, i| mix(h, land(1995, x0 + i % 64, y0 + i / 64) as u64));
        assert_eq!([sum(-32, -32), sum(1_000_000, -777_777), sum(-EDGE, EDGE - 64)], LAND_1);
        assert_eq!((land(5, EDGE, 0), land(5, 3, -EDGE)), (T_WATER, T_WATER));
    }
    const LAND_1: [u64; 3] = [7699843792992161562, 11091976322371486517, 2789458041075758179];

    #[test]
    fn quick_enough() {
        let t = std::time::Instant::now();
        let mut n = 0u32;
        for i in 0..25 * CHUNK * CHUNK {
            n += land(3, 40_000_000 + i % 160, i / 160) as u32;
        }
        eprintln!("what one person sees: {:?} ({n})", t.elapsed());
    }

    /// Not a test: draws a stretch, with `DRAW=file.ppm` set.
    #[test]
    fn draw() {
        let Ok(to) = std::env::var("DRAW") else { return };
        let step: i32 = std::env::var("STEP").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
        let c: [[u8; 3]; 8] = [[60, 154, 68], [42, 102, 200], [154, 90, 72], [202, 164, 108], [179, 154, 112], [30, 95, 42], [228, 212, 140], [120, 176, 86]];
        let mut b = b"P6 900 600 255\n".to_vec();
        for i in 0..900 * 600 {
            b.extend(c[land(1995, (i % 900 - 450) * step, (i / 900 - 300) * step) as usize]);
        }
        std::fs::write(to, b).unwrap();
    }
}
