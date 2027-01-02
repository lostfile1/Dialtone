//! Night, rain, snow and fog over the map, and the map of a whole room.
//!
//! Night is drawn as in the old days, by sprinkling dark dots more or less
//! thickly, and thinner near anything that shines.

use super::draw::hash;
use super::*;
use proto::sky::{dark, Season, Weather, DAY_MINUTES};

/// half a tile: how finely the light falls off
const HALF: i32 = TS / 2;
const STEPS: usize = 13;
/// each kind of tile on a map
pub const MAP_COLOURS: [u32; 8] = [0x3c9a44, 0x2a66c8, 0x9a5a48, 0xcaa46c, 0xb39a70, 0x1e5f2a, 0xe4d48c, 0x64a84c];
const ORDER: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

pub struct Sky {
    now: Option<Now>,
    /// for each step of darkness, dots that thick; and one for fog
    night: Vec<Gcontext>,
    fog: Vec<Gcontext>,
    rained: Instant,
}

struct Now {
    outdoors: bool,
    minute: u16,
    pace: u32,
    at: Instant,
    weather: Weather,
    season: Option<Season>,
}

impl Sky {
    pub fn new(ui: &Ui, win: Window) -> Res<Sky> {
        let c = &ui.conn;
        let dots = |thick: usize, colour: u32| -> Res<Gcontext> {
            let (pix, bits, gc) = (c.generate_id()?, c.generate_id()?, c.generate_id()?);
            c.create_pixmap(1, pix, win, 4, 4)?;
            c.create_gc(bits, pix, &CreateGCAux::new().foreground(0))?;
            c.poly_fill_rectangle(pix, bits, &[Rectangle { x: 0, y: 0, width: 4, height: 4 }])?;
            c.change_gc(bits, &ChangeGCAux::new().foreground(1))?;
            let on: Vec<Point> = (0..16).filter(|i| (ORDER[*i as usize] as usize) < thick).map(|i| Point { x: i % 4, y: i / 4 }).collect();
            c.poly_point(CoordMode::ORIGIN, pix, bits, &on)?;
            c.create_gc(gc, win, &CreateGCAux::new().foreground(colour).fill_style(FillStyle::STIPPLED).stipple(pix).graphics_exposures(0))?;
            c.free_gc(bits)?;
            Ok(gc)
        };
        Ok(Sky { now: None, night: (0..STEPS).map(|i| dots(i, 0x0a1034)).collect::<Res<_>>()?, fog: (0..STEPS).map(|i| dots(i, 0xd4dce0)).collect::<Res<_>>()?, rained: Instant::now() })
    }
}

/// Where someone at these pixels is in half tiles.
fn middle(at: (i32, i32)) -> (f32, f32) {
    (at.0 as f32 / HALF as f32 + 1.0, at.1 as f32 / HALF as f32 + 1.0)
}

impl App {
    pub fn sky_msg(&mut self, outdoors: bool, minute: u16, pace: u32, weather: Weather, season: Option<Season>) {
        if let Some(n) = &self.sky.now {
            if let Some(s) = season.filter(|s| n.season.is_some_and(|was| was != *s)) {
                let t = match s {
                    Season::Spring => "Spring is here. /season says what it brings.",
                    Season::Summer => "Summer is here. /season says what it brings.",
                    Season::Autumn => "Autumn is here. /season says what it brings.",
                    Season::Winter => "Winter is here. /season says what it brings.",
                };
                self.log.push((pal::SHADE, t.into()));
            }
            if outdoors && n.outdoors && n.weather != weather {
                let t = match weather {
                    Weather::Clear => "It clears up.",
                    Weather::Rain => "It starts to rain.",
                    Weather::Snow => "It starts to snow.",
                    Weather::Fog => "Fog comes up.",
                };
                self.log.push((pal::SHADE, t.into()));
            }
        }
        self.sky.now = Some(Now { outdoors, minute: minute % DAY_MINUTES, pace, at: Instant::now(), weather, season });
    }
    pub fn sky_gone(&mut self) {
        self.sky.now = None;
    }
    fn above(&self) -> Option<(u16, Weather)> {
        let n = self.sky.now.as_ref().filter(|n| n.outdoors)?;
        let gone = if n.pace == 0 { 0 } else { n.at.elapsed().as_millis() as u64 / n.pace as u64 };
        Some((((n.minute as u64 + gone) % DAY_MINUTES as u64) as u16, n.weather))
    }
    fn season(&self) -> Option<Season> {
        self.sky.now.as_ref().and_then(|n| n.season)
    }
    /// Is something falling that has to be drawn more often?
    pub fn falling(&self) -> bool {
        matches!(self.above(), Some((_, Weather::Rain | Weather::Snow)))
    }
    pub fn hear_sky(&mut self) {
        if self.sky.rained.elapsed() > Duration::from_millis(1100) && matches!(self.above(), Some((_, Weather::Rain))) {
            self.sky.rained = Instant::now();
            self.sound_here(dtsound::Fx::Rain, 0.35);
        }
    }

    /// Everything that shines: middle in half tiles, and how far. What
    /// people carry goes with them between the tiles.
    fn lights(&self, s: &Session, cx: i32, cy: i32) -> Vec<(f32, f32, f32)> {
        let near = |x: i32, y: i32| self.in_view(x * TS - cx, y * TS - cy, 5 * TS, 5 * TS);
        let mut v: Vec<(i32, i32, i32)> = s.furniture.iter().filter(|f| near(f.x, f.y)).filter_map(|f| {
            let r = match f.kind.as_str() {
                "streetlamp" | "lanterns" => 10,
                "fir" | "lights" => 9,
                "pumpkin" | "ninecandles" | "feast" | "barbecue" => 6,
                "campfire" => 9,
                "lamp" | "fireplace" => 8,
                "signallamp" if self.wired.lit.contains(&f.id) => 8,
                "bigscreen" if self.wired.showing.contains_key(&f.id) => 6,
                "phonebox" => 7,
                "fountain" => 6,
                "homeboard" | "mapboard" | "eventboard" | "noticeboard" => 6,
                "jukebox" | "arcade" | "tv" | "computer" | "fishtank" => 4,
                _ => return None,
            };
            let w = self.furnish.def(&f.kind).map_or(1, |d| d.w);
            Some((f.x * 2 + w, f.y * 2 + 1, r))
        }).collect();
        // lit windows, and the ground in front of them
        v.extend(s.houses.iter().filter(|h| h.lit && self.in_view(h.x * TS - cx, h.y * TS - cy, h.w * TS, h.h * TS)).flat_map(|h| [1, h.w / 2, h.w - 2].map(|a| ((h.x + a) * 2 + 1, (h.y + h.h) * 2 - 1, 7))));
        v.extend(s.portals.iter().filter(|p| near(p.x, p.y)).map(|p| (p.x * 2 + 1, p.y * 2 + 1, 6)));
        v.extend(s.doors.iter().filter(|p| near(p.x, p.y)).map(|d| (d.x * 2 + 1, d.y * 2 + 2, 5)));
        // everyone carries a little light, so nobody gets lost in the dark
        let mut v: Vec<(f32, f32, f32)> = v.into_iter().map(|l| (l.0 as f32, l.1 as f32, l.2 as f32)).collect();
        v.extend(s.players.values().filter(|p| near(p.x, p.y)).map(|p| {
            let (x, y) = middle(s.at(p));
            (x, y, if p.id == s.you { 6.0 } else { 4.0 })
        }));
        v
    }

    pub fn draw_sky(&self, s: &Session, cx: i32, cy: i32) {
        let Some((minute, weather)) = self.above() else { return };
        let (c, b, w, h) = (&self.ui.conn, self.buf, self.w, self.map_h());
        let dim = if weather == Weather::Rain { 2 } else { 0 };
        let level = dark(minute).max(dim);
        if level > 0 {
            let lights = self.lights(s, cx, cy);
            self.sprinkle(&self.sky.night, cx, cy, |hx, hy| {
                // how much of the dark the nearest light takes away
                let lit = lights.iter().map(|l| { let (dx, dy) = (l.0 - hx as f32, l.1 - hy as f32); 12.0 - 12.0 * (dx * dx + dy * dy) / (l.2 * l.2) }).fold(0.0, f32::max).ceil() as i32;
                (level - lit).max(0) as usize
            });
        }
        let t = self.sky_clock();
        let set = |colour: u32| {
            let _ = c.change_gc(self.ui.gc, &ChangeGCAux::new().foreground(colour));
        };
        match weather {
            Weather::Clear => {}
            Weather::Rain => {
                let drops: Vec<Segment> = (0..w * h / 4200).map(|i| {
                    let r = hash(i, 77) as i32 & 0xffff;
                    let y = (r * 13 + t * (40 + r % 14) / 90) % (h + 30) - 15;
                    let x = (r * 7 + i * 131 - y / 4).rem_euclid(w + 20) - 10;
                    Segment { x1: x as i16, y1: y as i16, x2: (x - 3) as i16, y2: (y + 12) as i16 }
                }).collect();
                set(0xa8c4e8);
                let _ = c.poly_segment(b, self.ui.gc, &drops);
            }
            Weather::Snow => {
                let flakes: Vec<Rectangle> = (0..w * h / 3600).map(|i| {
                    let r = hash(i, 31) as i32 & 0xffff;
                    let y = (r * 13 + t * (5 + r % 5) / 130) % (h + 8) - 4;
                    let sway = ((t / 60 + r) % 40 - 20).abs() / 3;
                    let size = 2 + (r % 3 == 0) as u16;
                    Rectangle { x: ((r * 7 + i * 131 + sway - cx % w).rem_euclid(w)) as i16, y: y as i16, width: size, height: size }
                }).collect();
                set(0xf8fafc);
                let _ = c.poly_fill_rectangle(b, self.ui.gc, &flakes);
            }
            Weather::Fog => {
                let me = s.players.get(&s.you).map_or((0.0, 0.0), |p| middle(s.at(p)));
                let drift = t as f32 / 1600.0;
                self.sprinkle(&self.sky.fog, cx, cy, |hx, hy| {
                    let thick = 2.0 + 9.0 * bank(hx as f32 / 13.0 + drift / 5.0, hy as f32 / 7.0) * bank(hx as f32 / 5.0 - drift / 9.0, hy as f32 / 4.0 + 40.0).sqrt();
                    // it is thinner close by
                    let d2 = (hx as f32 - me.0).powi(2) + (hy as f32 - me.1).powi(2);
                    (thick * (d2 / 90.0).clamp(0.25, 1.0)) as usize
                });
            }
        }
    }
    /// Dots over the whole view, as thick at each half tile as `level` says.
    fn sprinkle(&self, dots: &[Gcontext], cx: i32, cy: i32, level: impl Fn(i32, i32) -> usize) {
        let (w, h) = (self.w, self.map_h());
        let (hx0, hy0) = (cx.div_euclid(HALF), cy.div_euclid(HALF));
        let mut runs: Vec<Vec<Rectangle>> = vec![vec![]; STEPS];
        for hy in hy0..=hy0 + h / HALF + 1 {
            let mut run = (0usize, hx0);
            for hx in hx0..=hx0 + w / HALF + 2 {
                let k = if hx > hx0 + w / HALF + 1 { STEPS } else { level(hx, hy).min(STEPS - 1) };
                if k != run.0 {
                    if run.0 > 0 {
                        runs[run.0].push(Rectangle { x: (run.1 * HALF - cx) as i16, y: (hy * HALF - cy) as i16, width: ((hx - run.1) * HALF) as u16, height: HALF as u16 });
                    }
                    run = (k, hx);
                }
            }
        }
        for (k, r) in runs.iter().enumerate().filter(|r| !r.1.is_empty()) {
            // the dots stay with the ground when we walk
            let _ = self.ui.conn.change_gc(dots[k], &ChangeGCAux::new().tile_stipple_x_origin((-cx).rem_euclid(4)).tile_stipple_y_origin((-cy).rem_euclid(4)));
            for part in r.chunks(500) {
                let _ = self.ui.conn.poly_fill_rectangle(self.buf, dots[k], part);
            }
        }
    }
    fn sky_clock(&self) -> i32 {
        (now_ms() % 10_000_000) as i32
    }
    /// The time there, for the corner.
    pub fn draw_time(&self) {
        // below the tools while building
        let y = if matches!(&self.screen, Screen::World(s) if s.build) { 72 } else { 6 };
        let Some((m, w)) = self.above() else { return self.draw_coins(y) };
        let clock = if self.ui.theme.clock24 { format!("{}:{:02}", m / 60, m % 60) } else { format!("{}:{:02} {}", (m / 60 + 11) % 12 + 1, m % 60, if m < 720 { "am" } else { "pm" }) };
        // the season where the world says it, then what falls
        let sky: Vec<&str> = self.season().map(|s| s.name()).into_iter().chain((w != Weather::Clear).then(|| w.name())).collect();
        let t = if sky.is_empty() { format!(" {clock} ") } else { format!(" {clock}  {} ", sky.join(", ")) };
        self.ui.text(self.buf, self.w - self.ui.text_w(&t) - 8, y, pal::WHITE, pal::DARK, &t);
        self.draw_coins(y + self.ui.ch as i32 + 3);
    }

    // ---- the map of the room ----

    /// Pixels to a tile, and where its corner is.
    fn map_place(&self, s: &Session) -> (i32, i32, i32) {
        let ch = self.ui.ch as i32;
        let z = ((self.w - 40) / s.w).min((self.h - 3 * ch - 50) / s.h).clamp(1, 12);
        ((self.w - s.w * z) / 2, (self.h - s.h * z - 2 * ch - 20) / 2 + ch + 10, z)
    }
    pub fn draw_map(&self) {
        let Screen::World(s) = &self.screen else { return };
        let (x0, y0, z) = self.map_place(s);
        let (ui, b, ch) = (&self.ui, self.buf, self.ui.ch as i32);
        let (w, h) = (s.w * z, s.h * z);
        let bw = (w + 20).max(36 * ui.cw as i32 + 20);
        let bx = (self.w - bw) / 2;
        ui.bevel(b, bx, y0 - ch - 14, bw, h + 2 * ch + 30, true, pal::FACE);
        ui.fill(b, ui.theme.title, bx + 4, y0 - ch - 10, bw - 8, ch + 6);
        let title = if s.room == "main" { s.name.clone() } else { format!("{}: {}", s.name, clean_text(&s.room, 30)) };
        ui.text(b, bx + 10, y0 - ch - 7, pal::WHITE, ui.theme.title, &dtui::Ui::cut(&title, ((bw - 20) / ui.cw as i32) as usize));
        let mut runs: Vec<Vec<Rectangle>> = vec![vec![]; TILE_COUNT as usize];
        for y in 0..s.h {
            let mut x = 0;
            while x < s.w {
                let (a, t) = (x, s.tiles[(y * s.w + x) as usize]);
                while x < s.w && s.tiles[(y * s.w + x) as usize] == t {
                    x += 1;
                }
                if let Some(r) = runs.get_mut(t as usize) {
                    r.push(Rectangle { x: (x0 + a * z) as i16, y: (y0 + y * z) as i16, width: ((x - a) * z) as u16, height: z as u16 });
                }
            }
        }
        for (t, r) in runs.iter().enumerate() {
            let _ = ui.conn.change_gc(ui.gc, &ChangeGCAux::new().foreground(MAP_COLOURS[t]));
            for part in r.chunks(1000) {
                let _ = ui.conn.poly_fill_rectangle(b, ui.gc, part);
            }
        }
        for f in s.furniture.iter().filter(|f| !self.flat(f)) {
            ui.fill(b, 0x6a4a2a, x0 + f.x * z, y0 + f.y * z, z, z);
        }
        let dot = |x: i32, y: i32, r: i32, c: u32| {
            let (px, py) = (x0 + x * z + z / 2, y0 + y * z + z / 2);
            ui.fill(b, pal::DARK, px - r - 1, py - r - 1, 2 * r + 2, 2 * r + 2);
            ui.fill(b, c, px - r, py - r, 2 * r, 2 * r);
        };
        for d in &s.doors {
            dot(d.x, d.y, 3, 0x8a5a2c);
        }
        for p in &s.portals {
            dot(p.x, p.y, 3, pal::HOT);
        }
        for p in s.players.values().filter(|p| !p.away) {
            let friend = self.friends.iter().any(|f| f.key == p.key);
            dot(p.x, p.y, if p.id == s.you { 4 } else { 3 }, if p.id == s.you { pal::ACCENT } else if p.bot != 0 { ui.theme.title2 } else if friend { 0xff80c0 } else { pal::WHITE });
        }
        // names of the ways out, where they fit
        for (x, y, l) in s.doors.iter().map(|d| (d.x, d.y, &d.label)).chain(s.portals.iter().map(|p| (p.x, p.y, &p.label))) {
            let l: String = clean_text(l, 18);
            let tw = ui.text_w(&l);
            let tx = (x0 + x * z + z / 2 - tw / 2).clamp(x0.min(bx + 6), (x0 + w - tw).max(bx + 6));
            let ty = if y * z > ch + 8 { y0 + y * z - ch - 4 } else { y0 + y * z + z + 5 };
            ui.text(b, tx, ty, pal::WHITE, pal::DARK, &l);
        }
        ui.text(b, bx + 10, y0 + h + 7, pal::SHADE, pal::FACE, "Click: walk there   Any key: close");
    }
    pub fn click_map(&mut self, x: i32, y: i32) {
        self.overlay = Overlay::None;
        let Screen::World(s) = &self.screen else { return };
        let (x0, y0, z) = self.map_place(s);
        let (tx, ty) = ((x - x0).div_euclid(z), (y - y0).div_euclid(z));
        // on a small map it is easy to be a little off
        let path = [(0, 0), (0, 1), (0, -1), (1, 0), (-1, 0), (1, 1), (-1, -1), (2, 0), (0, 2), (-2, 0), (0, -2)].iter().map(|(a, b)| route(s, tx + a, ty + b)).find(|p| !p.is_empty()).unwrap_or_default();
        if let Screen::World(s) = &mut self.screen {
            s.path = path.into();
        }
    }
}

/// Smooth lumps between 0 and 1.
fn bank(x: f32, y: f32) -> f32 {
    let at = |a: f32, b: f32| (hash(a as i32, b as i32) & 0xff) as f32 / 255.0;
    let (cx, cy) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (fx, fy) = (ease(x - cx), ease(y - cy));
    (at(cx, cy) * (1.0 - fx) + at(cx + 1.0, cy) * fx) * (1.0 - fy) + (at(cx, cy + 1.0) * (1.0 - fx) + at(cx + 1.0, cy + 1.0) * fx) * fy
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
