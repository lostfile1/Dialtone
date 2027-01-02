//! dtfurn - the Furniture Maker: draw a piece of furniture for Dialtone.
//!
//! Pieces are saved as ordinary PNG files in ~/Dialtone/Furniture, so any
//! other paint program can be used on them too.

use dtnet::furniture::{builtin_made, furniture_dir, load_furniture, my_furniture, save_furniture, CLEAR};
use dtui::{pal, Key, Res, Ui};
use proto::furniture::{FurnDef, Kind, Made, BUILTIN, PX};
use std::path::PathBuf;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const W: i32 = 700;
const H: i32 = 536;
/// the drawing area
const AREA: (i32, i32, i32, i32) = (12, 44, 400, 446);
/// where the right-hand column starts
const SIDE: i32 = 428;
const PAL_Y: i32 = 262;
const SW: i32 = 30;

const COLOURS: [u32; 32] = [
    0x1c1a18, 0x4a4844, 0x686662, 0x96948e, 0xceccc4, 0xfaf8f0, 0xe8dcbc, 0xc8925a, //
    0xa46a3a, 0x804e2a, 0x5a361c, 0x3a2412, 0x88282c, 0xb84038, 0xdc6c5c, 0xe87828, //
    0xc48c1c, 0xf2c230, 0xf8e890, 0x1e5c30, 0x348440, 0x6eb85c, 0x166268, 0x248c8c, //
    0x60c4bc, 0x22468e, 0x3a6ec8, 0x8cbef0, 0x482c7c, 0x6848a8, 0x967ad0, 0xe0488c,
];

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Pencil,
    Fill,
    Erase,
}

const TOP: [&str; 8] = ["Pencil", "Fill", "Erase", "Undo", "Redo", "New", "Start from...", "Save"];

struct Maker {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    def: FurnDef,
    px: Vec<[u8; 3]>,
    path: Option<PathBuf>,
    tool: Tool,
    ink: [u8; 3],
    mirror: bool,
    undo: Vec<(FurnDef, Vec<[u8; 3]>)>,
    redo: Vec<(FurnDef, Vec<[u8; 3]>)>,
    drawing: bool,
    last: Option<(i32, i32)>,
    saved: bool,
    /// asked once whether to throw unsaved work away
    warned: bool,
    note: String,
    /// the list to start from, when open: name, where from, selection
    list: Option<(Vec<(String, From)>, usize)>,
}

#[derive(Clone)]
enum From {
    Mine(PathBuf),
    BuiltIn(&'static str),
}

fn rgb(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

fn main() -> Res<()> {
    let ui = Ui::new()?;
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::BUTTON_MOTION;
    let win = ui.window(0, 0, W as u16, H as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Furniture Maker");
    ui.one_size(win, W, H);
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, W as u16, H as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let def = FurnDef { name: "My piece".into(), w: 1, h: 1, up: 0, is: Kind::Solid };
    let px = vec![CLEAR; 256];
    let mut m = Maker { ui, win, buf, def, px, path: None, tool: Tool::Pencil, ink: rgb(COLOURS[8]), mirror: false, undo: vec![], redo: vec![], drawing: false, last: None, saved: true, warned: false, note: String::new(), list: None };
    if let Some(p) = std::env::args().nth(1).map(PathBuf::from) {
        m.open(From::Mine(p));
    }
    loop {
        m.draw();
        m.ui.flush();
        let mut next = Some(m.ui.conn.wait_for_event()?);
        while let Some(ev) = next {
            m.ui.settings_changed(&ev);
            match ev {
                Event::KeyPress(e) => {
                    let st = u16::from(e.state);
                    m.key(keys.lookup(e.detail, st), st & 4 != 0);
                }
                Event::ButtonPress(e) => m.press(e.event_x as i32, e.event_y as i32, e.detail),
                Event::MotionNotify(e) if m.drawing => m.paint(e.event_x as i32, e.event_y as i32, u16::from(e.state) & 0x400 != 0),
                Event::ButtonRelease(_) => {
                    m.drawing = false;
                    m.last = None;
                }
                Event::ClientMessage(e) if e.data.as_data32()[0] == del
                    && m.may_drop("Close again to throw it away, or Save first.") => {
                        return Ok(());
                    }
                _ => {}
            }
            next = m.ui.conn.poll_for_event()?;
        }
    }
}

impl Maker {
    fn size(&self) -> (i32, i32) {
        self.def.picture()
    }
    /// Screen pixels to a drawn pixel, and the picture's corner.
    fn view(&self) -> (i32, i32, i32) {
        let (w, h) = self.size();
        let z = (AREA.2 / w).min(AREA.3 / h).min(22);
        (z, AREA.0 + (AREA.2 - w * z) / 2, AREA.1 + (AREA.3 - h * z) / 2)
    }

    /// Unsaved work is given up only on the second asking.
    fn may_drop(&mut self, ask: &str) -> bool {
        if self.saved || self.warned {
            return true;
        }
        self.warned = true;
        self.note = format!("This piece isn't saved. {ask}");
        false
    }

    fn keep(&mut self) {
        self.undo.push((self.def.clone(), self.px.clone()));
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.saved = false;
        self.warned = false;
        self.note.clear();
    }

    fn swap(&mut self, back: bool) {
        let from = if back { &mut self.undo } else { &mut self.redo };
        let Some((d, p)) = from.pop() else { return };
        let now = (std::mem::replace(&mut self.def, d), std::mem::replace(&mut self.px, p));
        if back { self.redo.push(now) } else { self.undo.push(now) }
        self.saved = false;
    }

    /// Change the size, keeping what is drawn where it stands on the floor.
    fn resize(&mut self, w: i32, h: i32, up: i32) {
        if (w, h, up) == (self.def.w, self.def.h, self.def.up) {
            return;
        }
        self.keep();
        let (ow, oh) = self.size();
        (self.def.w, self.def.h, self.def.up) = (w, h, up);
        let (nw, nh) = self.size();
        let old = std::mem::replace(&mut self.px, vec![CLEAR; (nw * nh) as usize]);
        for y in 0..oh.min(nh) {
            for x in 0..ow.min(nw) {
                self.px[((nh - 1 - y) * nw + x) as usize] = old[((oh - 1 - y) * ow + x) as usize];
            }
        }
    }

    fn open(&mut self, f: From) {
        let (r, path) = match f {
            From::Mine(p) => (load_furniture(&p), Some(p)),
            From::BuiltIn(k) => (
                builtin_made(k).ok_or_else(|| "no such piece".to_string()).map(|mut m| {
                    m.def.name = format!("My {}", m.def.name.to_lowercase());
                    m
                }),
                None,
            ),
        };
        match r {
            Ok(m) => {
                self.px = proto::unhex(&m.pixels).unwrap_or_default().chunks(3).map(|c| [c[0], c[1], c[2]]).collect();
                self.def = m.def;
                self.path = path;
                self.undo.clear();
                self.redo.clear();
                self.saved = true;
                self.warned = false;
                self.note.clear();
            }
            Err(e) => self.note = format!("Can't open that: {e}"),
        }
    }

    fn save(&mut self) {
        if self.px.iter().all(|p| *p == CLEAR) {
            self.note = "There is nothing drawn yet.".into();
            return;
        }
        self.def.name = self.def.name.trim().to_string();
        let m = Made { def: self.def.clone(), pixels: proto::hex(&self.px.concat()) };
        if !m.ok() {
            self.note = "Give it a name first.".into();
            return;
        }
        // the same piece goes back to its own file; a new name is a new one
        let file = format!("{}.png", dtnet::safe_name(&self.def.name));
        let path = match &self.path {
            Some(p) if p.file_name().is_some_and(|n| n.to_string_lossy() == file) => p.clone(),
            _ => dtnet::fresh_path(&furniture_dir(), &file),
        };
        self.note = match save_furniture(&path, &m) {
            Ok(()) => {
                self.path = Some(path);
                self.saved = true;
                "Saved. In a room: B, then F, then \"My own\".".into()
            }
            Err(e) => format!("Could not save: {e}"),
        };
    }

    // ---- drawing on the picture ----
    fn set(&mut self, x: i32, y: i32, c: [u8; 3]) {
        let (w, h) = self.size();
        if x < 0 || y < 0 || x >= w || y >= h {
            return;
        }
        self.px[(y * w + x) as usize] = c;
        if self.mirror {
            self.px[(y * w + w - 1 - x) as usize] = c;
        }
    }

    fn paint(&mut self, sx: i32, sy: i32, right: bool) {
        let (z, ox, oy) = self.view();
        let (x, y) = ((sx - ox).div_euclid(z), (sy - oy).div_euclid(z));
        let c = if right || self.tool == Tool::Erase { CLEAR } else { self.ink };
        // join up with the last point, so quick strokes have no gaps
        let (ax, ay) = self.last.unwrap_or((x, y));
        let n = (x - ax).abs().max((y - ay).abs()).max(1);
        for i in 0..=n {
            self.set(ax + (x - ax) * i / n, ay + (y - ay) * i / n, c);
        }
        self.last = Some((x, y));
    }

    fn fill(&mut self, x: i32, y: i32, c: [u8; 3]) {
        let (w, h) = self.size();
        let old = self.px[(y * w + x) as usize];
        if old == c {
            return;
        }
        let mut todo = vec![(x, y)];
        while let Some((x, y)) = todo.pop() {
            if x < 0 || y < 0 || x >= w || y >= h || self.px[(y * w + x) as usize] != old {
                continue;
            }
            self.px[(y * w + x) as usize] = c;
            todo.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
        }
    }

    // ---- controls ----
    fn top_x(&self, i: usize) -> (i32, i32) {
        let w = |i: usize| self.ui.text_w(TOP[i]) + 16;
        (12 + (0..i).map(|j| w(j) + 5).sum::<i32>(), w(i))
    }

    /// The choices in the right-hand column: y, label, options, chosen.
    fn choices(&self) -> [(i32, &'static str, Vec<&'static str>, usize); 5] {
        let nums = vec!["1", "2", "3"];
        [
            (104, "Wide", nums.clone(), self.def.w as usize - 1),
            (134, "Deep", nums, self.def.h as usize - 1),
            (164, "Tall", vec!["No", "Yes"], self.def.up as usize),
            (194, "It is", vec!["Solid", "Seat", "Rug"], self.def.is as usize),
            (224, "Mirror", vec!["Off", "On"], self.mirror as usize),
        ]
    }

    fn press(&mut self, x: i32, y: i32, button: u8) {
        if self.list.is_some() {
            return self.list_press(x, y, button);
        }
        if y < 40 {
            let hit = (0..TOP.len()).find(|i| { let (bx, bw) = self.top_x(*i); x >= bx && x < bx + bw });
            match hit {
                Some(0) => self.tool = Tool::Pencil,
                Some(1) => self.tool = Tool::Fill,
                Some(2) => self.tool = Tool::Erase,
                Some(3) => self.swap(true),
                Some(4) => self.swap(false),
                Some(5) => {
                    if self.may_drop("Press New again to start over.") {
                        self.def = FurnDef { name: "My piece".into(), w: 1, h: 1, up: 0, is: Kind::Solid };
                        self.px = vec![CLEAR; 256];
                        self.path = None;
                        self.undo.clear();
                        self.redo.clear();
                        self.saved = true;
                        self.warned = false;
                        self.note.clear();
                    }
                }
                Some(6) => {
                    if self.may_drop("Press it again to go on without it.") {
                        let mut l: Vec<(String, From)> = my_furniture().0.into_iter().map(|(p, m)| (format!("{} (yours)", m.def.name), From::Mine(p))).collect();
                        l.extend(BUILTIN.iter().map(|b| (b.1.to_string(), From::BuiltIn(b.0))));
                        self.list = Some((l, 0));
                    }
                }
                Some(_) => self.save(),
                None => {}
            }
            return;
        }
        if x >= SIDE {
            for (r, (cy, _, opts, _)) in self.choices().into_iter().enumerate() {
                let i = (x - SIDE - 70).div_euclid(62);
                if y >= cy && y < cy + 26 && (0..opts.len() as i32).contains(&i) {
                    let d = &self.def;
                    match r {
                        0 => self.resize(i + 1, d.h, d.up),
                        1 => self.resize(d.w, i + 1, d.up),
                        2 => self.resize(d.w, d.h, i),
                        3 => {
                            self.keep();
                            self.def.is = [Kind::Solid, Kind::Seat, Kind::Rug][i as usize];
                        }
                        _ => self.mirror = i == 1,
                    }
                    return;
                }
            }
            let (c, r) = ((x - SIDE).div_euclid(SW), (y - PAL_Y).div_euclid(SW));
            if (0..8).contains(&c) && (0..4).contains(&r) {
                self.ink = rgb(COLOURS[(r * 8 + c) as usize]);
                if self.tool == Tool::Erase {
                    self.tool = Tool::Pencil;
                }
            }
            return;
        }
        let (z, ox, oy) = self.view();
        let (w, h) = self.size();
        let (px, py) = ((x - ox).div_euclid(z), (y - oy).div_euclid(z));
        if px < 0 || py < 0 || px >= w || py >= h {
            return;
        }
        match button {
            // the middle button picks up a colour from the picture
            2 => {
                let c = self.px[(py * w + px) as usize];
                if c != CLEAR {
                    self.ink = c;
                }
            }
            1 | 3 => {
                self.keep();
                if self.tool == Tool::Fill {
                    let c = if button == 3 { CLEAR } else { self.ink };
                    self.fill(px, py, c);
                } else {
                    self.drawing = true;
                    self.paint(x, y, button == 3);
                }
            }
            _ => {}
        }
    }

    fn list_press(&mut self, x: i32, y: i32, button: u8) {
        let row_h = self.ui.ch as i32 + 8;
        let Some((l, sel)) = &mut self.list else { return };
        let vis = ((AREA.3 - 20) / row_h) as usize;
        let top = (*sel + 1).saturating_sub(vis);
        match button {
            4 => *sel = sel.saturating_sub(1),
            5 => *sel = (*sel + 1).min(l.len() - 1),
            _ => {
                let i = top + ((y - AREA.1 - 8).max(0) / row_h) as usize;
                if x < AREA.0 || x >= AREA.0 + AREA.2 || y < AREA.1 || i >= l.len() || i >= top + vis {
                    self.list = None;
                } else {
                    let f = l[i].1.clone();
                    self.list = None;
                    self.open(f);
                }
            }
        }
    }

    fn key(&mut self, k: Key, ctrl: bool) {
        if let Some((l, sel)) = &mut self.list {
            match k {
                Key::Up => *sel = sel.saturating_sub(1),
                Key::Down => *sel = (*sel + 1).min(l.len() - 1),
                Key::Enter => {
                    let f = l[*sel].1.clone();
                    self.list = None;
                    self.open(f);
                }
                Key::Escape => self.list = None,
                _ => {}
            }
            return;
        }
        match k {
            Key::Char('z') if ctrl => self.swap(true),
            Key::Char('y') if ctrl => self.swap(false),
            Key::Char('s') if ctrl => self.save(),
            // everything else typed goes into the name
            Key::Char(c) if !ctrl && self.def.name.len() < 30 => {
                self.def.name.push(c);
                self.saved = false;
            }
            Key::Backspace => {
                self.def.name.pop();
                self.saved = false;
            }
            _ => {}
        }
    }

    fn draw(&self) {
        let (ui, b) = (&self.ui, self.buf);
        let ch = ui.ch as i32;
        ui.fill(b, pal::FACE, 0, 0, W, H);
        for (i, t) in TOP.iter().enumerate() {
            let (x, w) = self.top_x(i);
            let down = matches!((i, self.tool), (0, Tool::Pencil) | (1, Tool::Fill) | (2, Tool::Erase));
            ui.button(b, x, 8, w, 26, t, down);
        }
        let (z, ox, oy) = self.view();
        let (w, h) = self.size();
        ui.bevel(b, AREA.0 - 4, AREA.1 - 4, AREA.2 + 8, AREA.3 + 8, false, 0x8a877e);
        for y in 0..h {
            for x in 0..w {
                let c = self.px[(y * w + x) as usize];
                let (sx, sy) = (ox + x * z, oy + y * z);
                if c == CLEAR {
                    // a chequer shows what is see-through; the part that
                    // rises above the floor is a shade bluer
                    let above = y < self.def.up * PX;
                    let light = (x + y) % 2 == 0;
                    ui.fill(b, match (above, light) { (true, true) => 0xc8d4e4, (true, false) => 0xb8c6da, (false, true) => 0xd8d4c8, _ => 0xc8c4b8 }, sx, sy, z, z);
                } else {
                    ui.fill(b, (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32, sx, sy, z, z);
                }
            }
        }
        for t in 1..self.def.w {
            ui.fill(b, pal::SHADE, ox + t * PX * z, oy, 1, h * z);
        }
        for t in 1..self.def.h + self.def.up {
            ui.fill(b, if t == self.def.up { pal::HOT } else { pal::SHADE }, ox, oy + t * PX * z, w * z, 1);
        }
        // name and choices
        ui.text(b, SIDE, 48, pal::BLACK, pal::FACE, "Name (type to change)");
        ui.bevel(b, SIDE, 66, W - SIDE - 14, 26, false, pal::FIELD);
        ui.text(b, SIDE + 8, 66 + (26 - ch) / 2, pal::BLACK, pal::FIELD, &format!("{}_", self.def.name));
        for (y, label, opts, on) in self.choices() {
            ui.text(b, SIDE, y + (26 - ch) / 2, pal::BLACK, pal::FACE, label);
            for (i, o) in opts.iter().enumerate() {
                ui.button(b, SIDE + 70 + i as i32 * 62, y, 58, 26, o, i == on);
            }
        }
        for (i, c) in COLOURS.iter().enumerate() {
            let (x, y) = (SIDE + i as i32 % 8 * SW, PAL_Y + i as i32 / 8 * SW);
            let on = rgb(*c) == self.ink;
            ui.fill(b, if on { pal::HOT } else { pal::DARK }, x, y, SW - 3, SW - 3);
            let m = if on { 3 } else { 1 };
            ui.fill(b, *c, x + m, y + m, SW - 3 - 2 * m, SW - 3 - 2 * m);
        }
        // how it will look in a room, beside a person-sized shape
        let vy = PAL_Y + 4 * SW + 8;
        let vh = AREA.1 + AREA.3 - vy;
        ui.bevel(b, SIDE, vy, W - SIDE - 14, vh, false, 0xcaa46c);
        // the largest pieces are shown at half the size
        let k = if h * 2 + 12 > vh { 1 } else { 2 };
        let (bx, by) = (SIDE + 20, vy + vh - h * k - 6);
        for y in 0..h {
            for x in 0..w {
                let c = self.px[(y * w + x) as usize];
                if c != CLEAR {
                    ui.fill(b, (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32, bx + x * k, by + y * k, k, k);
                }
            }
        }
        let (mx, my) = (SIDE + 40 + w * k + 6 * k, vy + vh - 6 - 16 * k);
        for (x, y, pw, ph) in [(9, 0, 14, 13), (8, 12, 16, 12), (10, 24, 5, 8), (17, 24, 5, 8)] {
            ui.fill(b, 0xa9844f, mx + x * k / 2, my + y * k / 2, (pw * k + 1) / 2, (ph * k + 1) / 2);
        }

        if let Some((l, sel)) = &self.list {
            let row_h = ch + 8;
            ui.bevel(b, AREA.0 - 4, AREA.1 - 4, AREA.2 + 8, AREA.3 + 8, true, pal::PAPER);
            let vis = ((AREA.3 - 20) / row_h) as usize;
            let top = (*sel + 1).saturating_sub(vis);
            for (row, (i, (name, _))) in l.iter().enumerate().skip(top).take(vis).enumerate() {
                let y = AREA.1 + 8 + row as i32 * row_h;
                let (fg, bg) = if i == *sel { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::PAPER) };
                ui.fill(b, bg, AREA.0, y, AREA.2, row_h);
                ui.text(b, AREA.0 + 12, y + 4, fg, bg, name);
            }
        }
        let foot = if self.note.is_empty() { "Left: draw   Right: rub out   Middle: pick a colour from the picture" } else { &self.note };
        ui.text(b, 12, H - ch - 9, pal::BLACK, pal::FACE, foot);
        let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, W as u16, H as u16);
    }
}
