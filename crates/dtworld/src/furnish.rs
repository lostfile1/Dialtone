//! Furnishing a room: choosing a piece, putting it down, moving it, and
//! bringing in ones people have made.

use super::*;
use proto::furniture::{builtin, Furn, FurnDef, Kind, Made, BUILTIN, SEASONAL};
use std::collections::HashSet;

/// A picture ready to stamp onto the view: colours and a see-through mask.
pub struct Stamp {
    pix: Pixmap,
    mask: Pixmap,
    w: i32,
    h: i32,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Standard,
    Seasons,
    World,
    Mine,
}

/// The piece in our hands.
#[derive(Clone)]
pub struct Carry {
    kind: String,
    flip: bool,
}

pub struct Furnish {
    stamps: HashMap<(String, bool, bool), Stamp>,
    stamp_gc: Gcontext,
    made: HashMap<String, Made>,
    /// kinds we have asked the world for
    asked: HashSet<String>,
    /// what the world has: kind, description, maker
    catalogue: Vec<(String, FurnDef, String)>,
    mine: Vec<(PathBuf, Made)>,
    tab: Tab,
    sel: usize,
    note: String,
    /// a price being typed, and for what
    price: Option<(String, String)>,
    pub carry: Option<Carry>,
    pub mouse: (i32, i32),
}

const CW: i32 = 100;
const CH: i32 = 96;
const COLS: usize = 6;
const TABS: [&str; 5] = ["Standard", "Seasons", "This world", "My own", "Make one..."];

impl Furnish {
    pub fn new(ui: &Ui, win: Window) -> Res<Furnish> {
        let stamp_gc = ui.conn.generate_id()?;
        ui.conn.create_gc(stamp_gc, win, &CreateGCAux::new().graphics_exposures(0))?;
        Ok(Furnish { stamps: HashMap::new(), stamp_gc, made: HashMap::new(), asked: HashSet::new(), catalogue: vec![], mine: vec![], tab: Tab::Standard, sel: 0, note: String::new(), price: None, carry: None, mouse: (0, 0) })
    }

    pub fn def(&self, kind: &str) -> Option<FurnDef> {
        builtin(kind).or_else(|| self.made.get(kind).map(|m| m.def.clone()))
    }
}

/// Which tiles solid furniture blocks.
pub fn blocked(list: &[Furn], f: &Furnish, open: &HashSet<u32>) -> HashSet<(i32, i32)> {
    let mut t = HashSet::new();
    for p in list {
        if let Some(d) = f.def(&p.kind).filter(|d| d.is == Kind::Solid && !(open.contains(&p.id) && proto::wires::gadget(&p.kind) == Some(proto::wires::Gadget::Way))) {
            t.extend((0..d.h).flat_map(|b| (0..d.w).map(move |a| (a, b))).map(|(a, b)| (p.x + a, p.y + b)));
        }
    }
    t
}

impl App {
    // ---- pictures ----

    /// Make sure a piece can be drawn; `small` is half size, for the picker.
    fn prepare(&mut self, kind: &str, flip: bool, small: bool) {
        let key = (kind.to_string(), flip, small);
        if self.furnish.stamps.contains_key(&key) {
            return;
        }
        let Some(m) = self.furnish.made.get(kind).cloned().or_else(|| dtnet::furniture::builtin_made(kind)) else { return };
        let Some(px) = unhex(&m.pixels) else { return };
        let (w, h) = m.def.picture();
        let z = if small { 1 } else { TS / 16 };
        let c = &self.ui.conn;
        let made = (|| -> Res<Stamp> {
            let (pix, mask, bits) = (c.generate_id()?, c.generate_id()?, c.generate_id()?);
            c.create_pixmap(self.ui.depth, pix, self.win, (w * z) as u16, (h * z) as u16)?;
            c.create_pixmap(1, mask, self.win, (w * z) as u16, (h * z) as u16)?;
            c.create_gc(bits, mask, &CreateGCAux::new().foreground(0))?;
            c.poly_fill_rectangle(mask, bits, &[Rectangle { x: 0, y: 0, width: (w * z) as u16, height: (h * z) as u16 }])?;
            c.change_gc(bits, &ChangeGCAux::new().foreground(1))?;
            for y in 0..h {
                // runs of one colour, so a piece takes few requests
                let mut x = 0;
                while x < w {
                    let at = |x: i32| { let sx = if flip { w - 1 - x } else { x }; let i = ((y * w + sx) * 3) as usize; [px[i], px[i + 1], px[i + 2]] };
                    let col = at(x);
                    let a = x;
                    while x < w && at(x) == col {
                        x += 1;
                    }
                    if col != dtnet::furniture::CLEAR {
                        self.ui.fill(pix, (col[0] as u32) << 16 | (col[1] as u32) << 8 | col[2] as u32, a * z, y * z, (x - a) * z, z);
                        c.poly_fill_rectangle(mask, bits, &[Rectangle { x: (a * z) as i16, y: (y * z) as i16, width: ((x - a) * z) as u16, height: z as u16 }])?;
                    }
                }
            }
            c.free_gc(bits)?;
            Ok(Stamp { pix, mask, w: w * z, h: h * z })
        })();
        if let Ok(s) = made {
            self.furnish.stamps.insert(key, s);
        }
    }

    pub fn stamp_size(&self, kind: &str) -> Option<(i32, i32)> {
        self.furnish.stamps.get(&(kind.to_string(), false, false)).map(|s| (s.w, s.h))
    }
    pub fn fetch_goods(&mut self, kinds: Vec<String>) {
        self.fetch(kinds);
    }
    /// What it costs, if we would have to buy it.
    fn price_of(&self, kind: &str) -> Option<&proto::shop::Good> {
        self.shop.all.iter().find(|g| g.kind == kind)
    }
    pub fn stamp(&self, kind: &str, flip: bool, small: bool, x: i32, y: i32) {
        let Some(s) = self.furnish.stamps.get(&(kind.to_string(), flip, small)) else { return };
        let c = &self.ui.conn;
        let _ = c.change_gc(self.furnish.stamp_gc, &ChangeGCAux::new().clip_mask(s.mask).clip_x_origin(x).clip_y_origin(y));
        let _ = c.copy_area(s.pix, self.buf, self.furnish.stamp_gc, 0, 0, x as i16, y as i16, s.w as u16, s.h as u16);
    }

    /// Get every picture ready before drawing, since drawing can't.
    pub fn prepare_furniture(&mut self) {
        let mut want: Vec<(String, bool, bool)> = vec![];
        if let Screen::World(s) = &self.screen {
            want.extend(s.furniture.iter().map(|f| (self.looks(f), f.flip, false)));
        }
        want.extend(self.furnish.carry.iter().map(|c| (c.kind.clone(), c.flip, false)));
        want.extend(self.clip.iter().flat_map(|c| &c.furniture).map(|f| (f.0.clone(), f.3, false)));
        want.extend(self.shop_sees().map(|k| (k, false, false)));
        if self.overlay == Overlay::Furnish {
            let (top, n) = self.shown_cells();
            want.extend(self.cells().into_iter().skip(top).take(n).map(|(k, _, _)| (k, false, true)));
        }
        for (k, f, s) in want {
            self.prepare(&k, f, s);
        }
    }

    /// The picture it shows now: some have another one while they are on.
    fn looks(&self, f: &Furn) -> String {
        if self.wired.lit.contains(&f.id) || self.wired.showing.contains_key(&f.id) { format!("{}+", f.kind) } else { f.kind.clone() }
    }
    /// Draw one standing piece; (cx, cy) is the camera.
    pub fn draw_piece(&self, f: &Furn, cx: i32, cy: i32) {
        match self.furnish.def(&f.kind) {
            Some(d) => self.stamp(&self.looks(f), f.flip, false, f.x * TS - cx, (f.y - d.up) * TS - cy),
            // still on its way: a plain crate-coloured square
            None => self.ui.bevel(self.buf, f.x * TS - cx + 4, f.y * TS - cy + 4, TS - 8, TS - 8, true, 0xb0a080),
        }
    }

    /// The piece in hand, with its floor outlined in green or red.
    pub fn draw_carry(&self, s: &Session, cx: i32, cy: i32) {
        let Some(c) = &self.furnish.carry else { return };
        let Some(d) = self.furnish.def(&c.kind) else { return };
        let (tx, ty) = self.aim(&d);
        let (x, y) = (tx * TS - cx, ty * TS - cy);
        self.stamp(&c.kind, c.flip, false, x, y - d.up * TS);
        let col = if self.fits(s, &d, tx, ty) { 0x30e060 } else { 0xf03030 };
        let (w, h) = (d.w * TS, d.h * TS);
        for (a, b, ww, hh) in [(0, 0, w, 2), (0, h - 2, w, 2), (0, 0, 2, h), (w - 2, 0, 2, h)] {
            self.ui.fill(self.buf, col, x + a, y + b, ww, hh);
        }
    }

    /// The top left tile for a piece held at the mouse by its middle.
    fn aim(&self, d: &FurnDef) -> (i32, i32) {
        let Screen::World(s) = &self.screen else { return (0, 0) };
        let (cx, cy) = self.camera(s);
        let (mx, my) = self.furnish.mouse;
        ((mx + cx - (d.w - 1) * TS / 2).div_euclid(TS), (my + cy - (d.h - 1) * TS / 2).div_euclid(TS))
    }

    /// The same rules the world will apply, so the outline tells the truth.
    fn fits(&self, s: &Session, d: &FurnDef, x: i32, y: i32) -> bool {
        (y..y + d.h).all(|ty| {
            (x..x + d.w).all(|tx| {
                let floor = s.tile(tx, ty).is_some_and(walkable);
                let special = s.doors.iter().any(|q| (q.x, q.y) == (tx, ty)) || s.portals.iter().any(|q| (q.x, q.y) == (tx, ty));
                let other = d.is != Kind::Rug && s.furniture.iter().any(|f| self.furnish.def(&f.kind).is_some_and(|o| o.is != Kind::Rug && o.covers((f.x, f.y), tx, ty)));
                let solid = d.is == Kind::Solid && (s.items.iter().any(|i| (i.x, i.y) == (tx, ty)) || s.players.values().any(|p| (p.x, p.y) == (tx, ty)));
                floor && !special && !other && !solid
            })
        })
    }

    /// Is someone at this tile sitting on something?
    pub fn seated(&self, s: &Session, x: i32, y: i32) -> bool {
        s.furniture.iter().any(|f| self.furnish.def(&f.kind).is_some_and(|d| d.is == Kind::Seat && d.covers((f.x, f.y), x, y)))
    }

    pub fn flat(&self, f: &Furn) -> bool {
        self.furnish.def(&f.kind).is_some_and(|d| d.is == Kind::Rug)
    }
    pub fn foot(&self, f: &Furn) -> i32 {
        f.y + self.furnish.def(&f.kind).map_or(1, |d| d.h) - 1
    }

    // ---- from the world ----

    /// The room's furniture changed: work out what blocks the way, and get
    /// any pieces we don't know yet.
    pub fn furniture_changed(&mut self) {
        let mut want = vec![];
        if let Screen::World(s) = &self.screen {
            for f in &s.furniture {
                if builtin(&f.kind).is_none() && !self.furnish.made.contains_key(&f.kind) && !want.contains(&f.kind) {
                    want.push(f.kind.clone());
                }
            }
        }
        self.fetch(want);
        if let Screen::World(s) = &mut self.screen {
            s.blocked = blocked(&s.furniture, &self.furnish, &self.wired.lit);
        }
    }

    fn fetch(&mut self, kinds: Vec<String>) {
        let mut ask = vec![];
        for k in kinds {
            if self.furnish.made.contains_key(&k) {
                continue;
            }
            if let Some(m) = dtnet::furniture::cached_made(&k) {
                self.furnish.made.insert(k, m);
            } else if self.furnish.asked.insert(k.clone()) {
                ask.push(k);
            }
        }
        for part in ask.chunks(50) {
            self.send(C2S::GetMade { kinds: part.to_vec() });
        }
    }

    /// A different world: what we asked the last one for won't come.
    pub fn furniture_moved_on(&mut self) {
        self.furnish.asked.clear();
        self.furnish.catalogue.clear();
        self.furnish.carry = None;
        self.furniture_changed();
    }

    pub fn furn_msg(&mut self, m: S2C) {
        match m {
            S2C::Placed { piece } => {
                self.sound_at(dtsound::Fx::Thud, piece.x, piece.y, 0.5);
                if let Screen::World(s) = &mut self.screen {
                    s.furniture.push(piece);
                }
                self.furniture_changed();
            }
            S2C::Unplaced { id } => {
                let at = match &mut self.screen {
                    Screen::World(s) => {
                        let at = s.furniture.iter().find(|f| f.id == id).map(|f| (f.x, f.y));
                        s.furniture.retain(|f| f.id != id);
                        at
                    }
                    Screen::Menu => None,
                };
                if let Some((x, y)) = at {
                    self.sound_at(dtsound::Fx::Lift, x, y, 0.5);
                }
                self.furniture_changed();
            }
            S2C::Catalogue { made } => {
                self.furnish.catalogue = made.into_iter().filter(|m| m.1.ok()).collect();
                self.furnish.catalogue.sort_by_key(|m| m.1.name.to_lowercase());
                let kinds = self.furnish.catalogue.iter().map(|m| m.0.clone()).collect();
                self.fetch(kinds);
            }
            S2C::Made { kind, made } => {
                if dtnet::furniture::cache_made(&kind, &made) {
                    self.furnish.made.insert(kind, made);
                    self.furniture_changed();
                }
            }
            S2C::Uploaded { kind } => {
                if self.furnish.def(&kind).is_some() {
                    self.overlay = Overlay::None;
                    self.furnish.carry = Some(Carry { kind, flip: false });
                }
            }
            S2C::Discarded { kind } => {
                self.furnish.catalogue.retain(|m| m.0 != kind);
                if self.furnish.carry.as_ref().is_some_and(|c| c.kind == kind) {
                    self.furnish.carry = None;
                }
            }
            _ => {}
        }
    }

    // ---- choosing ----
    pub fn open_furnish(&mut self) {
        if !matches!(&self.screen, Screen::World(s) if s.can_build) {
            return self.say(pal::HOT, "You can furnish a home of your own: press H, or type /home. This place is for others to change.".into());
        }
        if let Screen::World(s) = &mut self.screen {
            s.build = true;
        }
        self.furnish.carry = None;
        self.furnish.note.clear();
        self.overlay = Overlay::Furnish;
        self.look_at_mine();
        self.send(C2S::Catalogue);
        self.shop_ask(proto::shop::Ask::Goods { piece: None });
    }

    fn look_at_mine(&mut self) {
        let (mine, bad) = dtnet::furniture::my_furniture();
        for (_, m) in &mine {
            self.furnish.made.insert(m.id(), m.clone());
        }
        self.furnish.mine = mine;
        if let Some(b) = bad.first() {
            self.furnish.note = format!("Can't use {b}");
        }
    }

    /// What the open tab shows: kind, name, maker.
    fn cells(&self) -> Vec<(String, String, String)> {
        match self.furnish.tab {
            Tab::Standard | Tab::Seasons => BUILTIN[if self.furnish.tab == Tab::Standard { 0..SEASONAL } else { SEASONAL..BUILTIN.len() }].iter().map(|b| (b.0.to_string(), b.1.to_string(), String::new())).collect(),
            Tab::World => self.furnish.catalogue.iter().map(|(k, d, by)| (k.clone(), d.name.clone(), clean_text(by, 30))).collect(),
            Tab::Mine => self.furnish.mine.iter().map(|(_, m)| (m.id(), m.def.name.clone(), String::new())).collect(),
        }
    }

    /// x, y, width, height of the picker, and rows of cells in view.
    fn picker(&self) -> (i32, i32, i32, i32, i32) {
        let ch = self.ui.ch as i32;
        let w = COLS as i32 * CW + 24;
        let chrome = ch + 14 + 32 + 2 * ch + 16;
        let rows = ((self.h - chrome - 16) / CH).clamp(1, 4);
        let h = chrome + rows * CH;
        ((self.w - w) / 2, (self.h - h) / 2, w, h, rows)
    }

    /// The first cell in view and how many there is space for.
    fn shown_cells(&self) -> (usize, usize) {
        let rows = self.picker().4 as usize;
        ((self.furnish.sel / COLS + 1).saturating_sub(rows) * COLS, rows * COLS)
    }

    fn tab_x(&self, i: usize) -> (i32, i32) {
        let w = |i: usize| self.ui.text_w(TABS[i]) + 20;
        (12 + (0..i).map(|j| w(j) + 4).sum::<i32>(), w(i))
    }

    pub fn draw_furnish(&self) {
        let (ui, b) = (&self.ui, self.buf);
        let ch = ui.ch as i32;
        let (x, y, w, h, rows) = self.picker();
        self.dialog(w, h, &if self.shop.coins > 0 { format!("Furniture. You have {}", shop::coins(self.shop.coins)) } else { "Furniture".into() });
        let ty = y + ch + 14;
        for (i, t) in TABS.iter().enumerate() {
            let (tx, tw) = self.tab_x(i);
            ui.button(b, x + tx, ty, tw, 24, t, i == self.furnish.tab as usize);
        }
        let gy = ty + 32;
        ui.bevel(b, x + 10, gy - 2, w - 20, rows * CH + 4, false, 0xcaa46c);
        let cells = self.cells();
        if cells.is_empty() {
            let t = if self.furnish.tab == Tab::Mine { "Nothing of yours yet. Press \"Make one...\" to draw a piece, or put 16-pixel PNG pictures in ~/Dialtone/Furniture." } else { "Nobody has brought anything into this world yet. Pieces from \"My own\" end up here." };
            for (i, l) in dtui::wrap(t, 56).iter().enumerate() {
                ui.text(b, x + 24, gy + 12 + i as i32 * (ch + 2), pal::BLACK, 0xcaa46c, l);
            }
        }
        let (top, n) = self.shown_cells();
        for (i, (kind, name, _)) in cells.iter().enumerate().skip(top).take(n) {
            let (cx, cy) = (x + 12 + ((i - top) % COLS) as i32 * CW, gy + ((i - top) / COLS) as i32 * CH);
            let on = i == self.furnish.sel;
            if on {
                ui.fill(b, ui.theme.accent, cx + 1, cy + 1, CW - 2, CH - 2);
            }
            if let Some(s) = self.furnish.stamps.get(&(kind.clone(), false, true)) {
                self.stamp(kind, false, true, cx + (CW - s.w) / 2, cy + 2 + (64 - s.h) / 2);
            }
            if let Some(g) = self.price_of(kind).filter(|_| self.furnish.tab != Tab::Mine) {
                let t = if g.mine { format!("({})", g.price) } else if g.have { "bought".into() } else if g.left == Some(0) { "sold out".into() } else { g.price.to_string() };
                ui.text(b, cx + CW - 6 - ui.text_w(&t), cy + 3, pal::BLACK, if g.mine || g.have { 0xcaa46c } else { pal::ACCENT }, &t);
            }
            // a long name takes two lines, under a picture that leaves room
            let mut lines = dtui::wrap(name, ((CW - 4) / ui.cw as i32) as usize);
            lines.truncate(2);
            for (k, l) in lines.iter().enumerate() {
                ui.text(b, cx + (CW - ui.text_w(l)) / 2, cy + CH - 2 - (lines.len() - k) as i32 * (ch - 1), pal::BLACK, if on { ui.theme.accent } else { 0xcaa46c }, l);
            }
        }
        let fy = gy + rows * CH + 8;
        let what = cells.get(self.furnish.sel).map(|(k, n, by)| {
            let is = match self.furnish.def(k).map(|d| d.is) {
                Some(Kind::Seat) => " - you can sit on it",
                Some(Kind::Rug) => " - lies flat",
                _ => "",
            };
            let of = proto::furniture::season(k).map_or(String::new(), |s| format!(", for {s}"));
            format!("{n}{of}{is}{}", if by.is_empty() { String::new() } else { format!(" - by {by}") })
        });
        let what = match cells.get(self.furnish.sel).and_then(|c| self.price_of(&c.0)).filter(|_| self.furnish.tab != Tab::Mine) {
            Some(g) if g.mine => what.map(|w| format!("{w} - you ask {}, sold {}x", shop::coins(g.price as u64), g.sold)),
            Some(g) if !g.have => what.map(|w| format!("{w} - {}{}", shop::coins(g.price as u64), match g.left { Some(0) => ", sold out".into(), Some(n) => format!(", only {n} left"), None => String::new() })),
            _ => what,
        };
        let what = self.furnish.price.as_ref().map(|(_, d)| format!("What does it cost? {d}_ coins   (0: free)")).or(what);
        let line = if self.furnish.note.is_empty() { what.unwrap_or_default() } else { self.furnish.note.clone() };
        ui.text(b, x + 14, fy, pal::BLACK, pal::FACE, &dtui::Ui::cut(&line, ((w - 28) / ui.cw as i32) as usize));
        let hint = match self.furnish.tab {
            _ if self.furnish.price.is_some() => "Enter: that much   Esc: leave it as it is".into(),
            Tab::World => dtui::hints(&[if cells.get(self.furnish.sel).and_then(|c| self.price_of(&c.0)).is_some_and(|g| !g.mine && !g.have) { "Enter: buy it" } else { "Enter: take it" }, "P: ask coins for yours", "Tab: next page", "X: remove from world", "Esc: close"], ((w - 28) / ui.cw as i32) as usize),
            _ => "Click or Enter: take it   Tab: next page   Esc: close".into(),
        };
        ui.text(b, x + 14, fy + ch + 2, pal::SHADE, pal::FACE, &hint);
    }

    fn turn_to(&mut self, i: usize) {
        self.furnish.note.clear();
        self.furnish.price = None;
        match i {
            0 => self.furnish.tab = Tab::Standard,
            1 => self.furnish.tab = Tab::Seasons,
            2 => self.furnish.tab = Tab::World,
            3 => {
                self.furnish.tab = Tab::Mine;
                self.look_at_mine();
            }
            _ => {
                dtui::spawn("dtfurn");
                self.furnish.note = "Save it there, then look under \"My own\".".into();
                self.furnish.tab = Tab::Mine;
            }
        }
        self.furnish.sel = 0;
    }

    fn take_piece(&mut self) {
        let Some((kind, _, _)) = self.cells().get(self.furnish.sel).cloned() else { return };
        if self.furnish.tab == Tab::Mine {
            let Some(made) = self.furnish.made.get(&kind).cloned() else { return };
            self.furnish.note = "Bringing it into this world...".into();
            return self.send(C2S::Upload { made });
        }
        if self.price_of(&kind).is_some_and(|g| !g.mine && !g.have) {
            return self.shop_ask(proto::shop::Ask::Buy { kind });
        }
        if self.furnish.def(&kind).is_some() {
            self.overlay = Overlay::None;
            self.furnish.carry = Some(Carry { kind, flip: false });
        }
    }

    pub fn furnish_key(&mut self, k: Key) {
        if let Some((kind, digits)) = &mut self.furnish.price {
            match k {
                Key::Char(c) if c.is_ascii_digit() && digits.len() < 4 => digits.push(c),
                Key::Backspace => { digits.pop(); }
                Key::Escape => self.furnish.price = None,
                Key::Enter => {
                    let ask = proto::shop::Ask::Price { kind: kind.clone(), coins: digits.parse().unwrap_or(0) };
                    self.furnish.price = None;
                    self.shop_ask(ask);
                }
                _ => {}
            }
            return;
        }
        let n = self.cells().len();
        let sel = self.furnish.sel;
        let go = |d: i32| (sel as i32 + d).clamp(0, n.saturating_sub(1) as i32) as usize;
        match k {
            Key::Left => self.furnish.sel = go(-1),
            Key::Right => self.furnish.sel = go(1),
            Key::Up if sel >= COLS => self.furnish.sel = go(-(COLS as i32)),
            Key::Down => self.furnish.sel = go(COLS as i32),
            Key::Tab => self.turn_to((self.furnish.tab as usize + 1) % 4),
            Key::Enter => self.take_piece(),
            Key::Escape => self.overlay = Overlay::None,
            Key::Char('p' | 'P') if self.furnish.tab == Tab::World || (self.furnish.tab != Tab::Mine && matches!(&self.screen, Screen::World(s) if s.owner && s.ver >= 14)) => {
                if let Some((kind, _, _)) = self.cells().get(sel).cloned() {
                    self.furnish.price = Some((kind, String::new()));
                }
            }
            Key::Char('x') | Key::Char('X') if self.furnish.tab == Tab::World => {
                if let Some((kind, _, _)) = self.cells().get(sel).cloned() {
                    self.send(C2S::Discard { kind });
                }
            }
            _ => {}
        }
    }

    pub fn furnish_click(&mut self, x: i32, y: i32) {
        let (px, py, w, h, rows) = self.picker();
        if x < px || y < py || x >= px + w || y >= py + h {
            self.overlay = Overlay::None;
            return;
        }
        let ty = py + self.ui.ch as i32 + 14;
        if y >= ty && y < ty + 24 {
            let hit = (0..TABS.len()).find(|i| { let (tx, tw) = self.tab_x(*i); x >= px + tx && x < px + tx + tw });
            if let Some(i) = hit {
                self.turn_to(i);
            }
            return;
        }
        let gy = ty + 32;
        let (cx, cy) = ((x - px - 12).div_euclid(CW), (y - gy).div_euclid(CH));
        if (0..COLS as i32).contains(&cx) && (0..rows).contains(&cy) {
            let i = self.shown_cells().0 + (cy as usize) * COLS + cx as usize;
            if i < self.cells().len() {
                self.furnish.sel = i;
                self.take_piece();
            }
        }
    }

    // ---- putting down and picking up ----

    /// Put down what we carry. It stays in hand, to put down another.
    pub fn put_down(&mut self) -> bool {
        let Some(c) = self.furnish.carry.clone() else { return false };
        if let Some(d) = self.furnish.def(&c.kind) {
            let (x, y) = self.aim(&d);
            self.send(C2S::Place { kind: c.kind, x, y, flip: c.flip });
            self.tried(tour::BUILD);
        }
        true
    }

    /// The piece on a tile. What stands on a rug comes before the rug.
    fn piece_at(&self, s: &Session, tx: i32, ty: i32) -> Option<Furn> {
        let on = |f: &&Furn| self.furnish.def(&f.kind).is_none_or(|d| d.covers((f.x, f.y), tx, ty) || (d.up > 0 && d.covers((f.x, f.y - 1), tx, ty))) && (f.x - tx).abs() < 4 && (f.y - ty).abs() < 4;
        s.furniture.iter().rev().filter(on).min_by_key(|f| self.flat(f)).cloned()
    }
    /// What a click with the rubber would hit: its tile, width and height.
    pub fn doomed(&self, s: &Session, tx: i32, ty: i32) -> (i32, i32, i32, i32) {
        let f = self.piece_at(s, tx, ty).and_then(|f| Some((f.x, f.y, self.furnish.def(&f.kind)?)));
        f.map_or((tx, ty, 1, 1), |(x, y, d)| (x, y, d.w, d.h))
    }
    /// The right button while building: let go of the piece in hand, or
    /// lift the one under the mouse.
    pub fn lift(&mut self, x: i32, y: i32) {
        if self.furnish.carry.take().is_some() {
            return;
        }
        let Screen::World(s) = &self.screen else { return };
        if !s.build || y >= self.map_h() {
            return;
        }
        let (cx, cy) = self.camera(s);
        let (tx, ty) = ((x + cx).div_euclid(TS), (y + cy).div_euclid(TS));
        if let Some(f) = self.piece_at(s, tx, ty) {
            self.send(C2S::Unplace { id: f.id });
            self.furnish.carry = Some(Carry { kind: f.kind, flip: f.flip });
        }
    }

    pub fn flip_carry(&mut self) {
        if let Some(c) = &mut self.furnish.carry {
            c.flip = !c.flip;
        }
    }
}
