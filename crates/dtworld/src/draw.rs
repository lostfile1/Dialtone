//! Everything the world browser draws.

use super::*;
use x11rb::wrapper::ConnectionExt as _;

const SKIN: [u32; 6] = [0xf6d3b0, 0xe8b98a, 0xc68e5e, 0x9a6740, 0x6e4628, 0x4a2e1a];
const DYE: [u32; 8] = [0x2a2420, 0x6b4526, 0xd8b040, 0xb8402c, 0xe0408a, 0x4b2a8c, 0x18a0a0, 0xe8e8e8];
const HAIR_NAMES: [&str; 5] = ["none", "short", "long", "spiky", "bob"];
const HAT_NAMES: [&str; 11] = ["none", "cap", "top hat", "beanie", "crown", "party hat", "straw hat", "flowers", "witch's hat", "bobble hat", "rabbit ears"];
const DYE_NAMES: [&str; 8] = ["black", "brown", "gold", "red", "pink", "violet", "teal", "white"];

fn key_color(key: &str) -> u32 {
    let b = unhex(key.get(0..6).unwrap_or("808080")).unwrap_or(vec![128, 128, 128]);
    let f = |v: u8| 70 + (v as u32 * 150 / 255);
    f(b[0]) << 16 | f(b[1]) << 8 | f(b[2])
}

pub fn hash(x: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h ^ (h >> 16)
}


/// The same colour in the shade.
fn dim(c: u32) -> u32 {
    (c >> 2 & 0x3f3f3f) * 3
}

impl App {
    pub fn draw(&self) {
        match &self.screen {
            Screen::Menu => self.draw_menu(),
            Screen::World(s) => self.draw_world(s),
        }
        match &self.overlay {
            Overlay::None => {}
            Overlay::Wardrobe(row) => self.draw_wardrobe(*row),
            Overlay::Map if self.endless() => self.draw_far(),
            Overlay::Map => self.draw_map(),
            Overlay::Plan(row) => self.draw_plan(*row),
            Overlay::Furnish => self.draw_furnish(),
            Overlay::Welcome => self.draw_welcome(),
            Overlay::Picture => self.draw_big(),
            _ if self.poses.clean => {}
            Overlay::Shop(_) => {
                self.draw_list();
                self.draw_goods();
            }
            _ => self.draw_list(),
        }
        self.draw_landing();
        if self.poses.clean {
            return;
        }
        let _ = self.ui.conn.copy_area(self.buf, self.win, self.ui.gc, 0, 0, 0, 0, self.w.max(1) as u16, self.h.max(1) as u16);
    }
    /// Say where the screensaver can see the world we are in, if we are.
    pub fn show_view(&mut self) {
        let now = if matches!(self.screen, Screen::World(_)) { Some([self.buf, self.w.max(1) as u32, self.map_h().max(1) as u32]) } else { None };
        if self.view != now {
            self.view = now;
            let (c, a) = (&self.ui.conn, self.ui.atom("_DIALTONE_VIEW"));
            let _ = match now {
                Some(v) => c.change_property32(PropMode::REPLACE, self.ui.root, a, AtomEnum::CARDINAL, &v),
                None => c.delete_property(self.ui.root, a),
            };
        }
    }

    fn draw_menu(&self) {
        let ui = &self.ui;
        let (b, w, h) = (self.buf, self.w, self.h);
        let ch = ui.ch as i32;
        let th = ui.theme;
        ui.fill(b, pal::FACE, 0, 0, w, h);
        ui.fill(b, th.title, 0, 0, w, 56);
        for k in 0..24 {
            ui.fill(b, th.title2, w - 240 + k * 10, 0, 1 + k / 3, 56);
        }
        ui.fill(b, th.accent, 0, 56, w, 3);
        ui.fill(b, pal::HOT, 0, 59, w, 2);
        ui.text(b, 16, 12, pal::WHITE, th.title, "D I A L T O N E");
        ui.text(b, 16, 14 + ch, th.accent, th.title, "worlds without a centre");
        ui.text(b, 16, 72, pal::BLACK, pal::FACE, &format!("You are {}#{}", self.nick, tag(&self.me)));
        ui.text(b, 16, 74 + ch, pal::SHADE, pal::FACE, &dtui::Ui::cut(&self.me, ((w - 32) / ui.cw as i32).max(8) as usize));
        for (i, (label, _)) in MENU_BUTTONS.iter().enumerate() {
            let (x, bw) = self.menu_button(i);
            ui.button(b, x, 110, bw, 24, label, false);
        }
        let (y0, row_h, vis, top) = self.menu_list();
        ui.bevel(b, 12, y0 - 4, w - 24, vis * row_h + 8, false, pal::PAPER);
        for (row, (i, (addr, name))) in self.bookmarks.iter().enumerate().skip(top).take(vis as usize).enumerate() {
            let y = y0 + row as i32 * row_h;
            let on = i == self.sel;
            let (fg, bg) = if on { (pal::WHITE, th.title) } else { (pal::BLACK, pal::PAPER) };
            if on {
                ui.fill(b, bg, 14, y, w - 28, row_h);
            }
            let n = dtui::Ui::cut(&name, 28);
            ui.text(b, 22, y + 5, fg, bg, &n);
            // friends who let us see they are there
            let who: Vec<&str> = self.whereabouts.iter().filter(|(_, a)| a == addr).filter_map(|(k, _)| self.friends.iter().find(|f| f.key == *k)).map(|f| f.name.split('#').next().unwrap_or("")).collect();
            let at = dtnet::short_addr(addr);
            let right = if who.is_empty() { at } else { format!("{at}  * {}", who.join(", ")) };
            ui.text(b, 22 + 30 * ui.cw as i32, y + 5, if on { th.accent } else { pal::SHADE }, bg, &right);
        }
        let y = y0 + vis * row_h + 16;
        ui.text(b, 16, y + 6, pal::BLACK, pal::FACE, "Go to address:");
        let ix = 16 + 15 * ui.cw as i32;
        ui.bevel(b, ix, y, w - ix - 12, ch + 12, false, pal::FIELD);
        let room = ((w - ix - 40) / ui.cw as i32).max(8) as usize;
        let n = self.input.chars().count();
        let shown: String = self.input.chars().skip(n.saturating_sub(room)).collect();
        ui.text(b, ix + 6, y + 6, pal::BLACK, pal::FIELD, &format!("{shown}_"));
        ui.text(b, 16, y + ch + 22, pal::SHADE, pal::FACE, &dtui::hints(&["Enter or click: go", "Ctrl+V: paste", "Ctrl+D: forget a world"], ((w - 32) / ui.cw as i32) as usize));
        let per = ((w - 32) / ui.cw as i32).max(10) as usize;
        if self.bookmarks.is_empty() {
            for (i, l) in dtui::wrap("No worlds yet. If someone sent you an address, paste it below. To have one of your own, put the Dialtone server on a machine that stays on.", ((w - 60) / ui.cw as i32) as usize).iter().enumerate() {
                ui.text(b, 22, y0 + 6 + i as i32 * (ch + 3), pal::SHADE, pal::PAPER, l);
            }
        }
        if let Some(v) = &self.newer {
            let t = format!("Dialtone {v} is out. Click here to update.");
            ui.text(b, 16, self.h - ch - 8, th.title, pal::FACE, &dtui::Ui::cut(&t, per));
        }
        for (i, line) in dtui::wrap(&self.msg, per).iter().take(3).enumerate() {
            ui.text(b, 16, y + 2 * ch + 28 + i as i32 * (ch + 2), pal::HOT, pal::FACE, line);
        }
    }

    pub fn draw_tile(&self, t: u8, tx: i32, ty: i32, x: i32, y: i32) {
        let ui = &self.ui;
        let b = self.buf;
        if let Some(sheet) = self.tileset {
            let _ = ui.conn.copy_area(sheet, b, ui.gc, (t as i32 * TS) as i16, 0, x as i16, y as i16, TS as u16, TS as u16);
            return;
        }
        let hsh = hash(tx, ty);
        let grass = |ui: &Ui| {
            ui.fill(b, 0x3c9a44, x, y, TS, TS);
            for k in 0..4 {
                let v = hsh >> (k * 6);
                ui.fill(b, 0x2f8338, x + (v % 28) as i32, y + ((v >> 3) % 28) as i32, 2, 3);
            }
        };
        match t {
            T_WATER => {
                ui.fill(b, 0x2a66c8, x, y, TS, TS);
                let ph = ((self.frame + hsh) % 4) as i32 * 4;
                ui.fill(b, 0x6fa8ee, x + 4 + ph, y + 8, 8, 2);
                ui.fill(b, 0x6fa8ee, x + 18 - ph, y + 22, 8, 2);
            }
            T_WALL => {
                ui.fill(b, 0x9a5a48, x, y, TS, TS);
                for r in 0..4 {
                    ui.fill(b, 0x5e3328, x, y + r * 8 + 7, TS, 1);
                    ui.fill(b, 0x5e3328, x + if r % 2 == 0 { 8 } else { 24 }, y + r * 8, 1, 8);
                }
                ui.fill(b, 0xc07a64, x, y, TS, 2);
            }
            T_FLOOR => {
                ui.fill(b, 0xcaa46c, x, y, TS, TS);
                for r in 1..4 {
                    ui.fill(b, 0xa9844f, x, y + r * 8, TS, 1);
                }
                ui.fill(b, 0xa9844f, x + (hsh % 24) as i32 + 4, y, 1, 8);
            }
            T_PATH => {
                ui.fill(b, 0xb39a70, x, y, TS, TS);
                for k in 0..3 {
                    let v = hsh >> (k * 7);
                    ui.fill(b, 0x94794f, x + (v % 26) as i32, y + ((v >> 4) % 26) as i32, 4, 3);
                }
            }
            T_TREE => {
                grass(ui);
                ui.fill(b, 0x6b4526, x + 13, y + 20, 6, 10);
                ui.fill(b, 0x1e5f2a, x + 4, y + 6, 24, 16);
                ui.fill(b, 0x1e5f2a, x + 8, y + 2, 16, 24);
                ui.fill(b, 0x2f8a3e, x + 8, y + 6, 10, 8);
            }
            T_SAND => {
                ui.fill(b, 0xe4d48c, x, y, TS, TS);
                ui.fill(b, 0xc9b76c, x + (hsh % 26) as i32, y + ((hsh >> 5) % 26) as i32, 3, 2);
            }
            T_FLOWERS => {
                grass(ui);
                for k in 0..3 {
                    let v = hsh >> (k * 8);
                    let col = [pal::HOT, pal::ACCENT, pal::WHITE][(v % 3) as usize];
                    let (fx, fy) = (x + 3 + (v % 22) as i32, y + 3 + ((v >> 4) % 22) as i32);
                    ui.fill(b, col, fx, fy + 1, 5, 3);
                    ui.fill(b, col, fx + 1, fy, 3, 5);
                }
            }
            _ => grass(ui),
        }
    }

    /// A 12x12 item icon.
    pub fn draw_icon(&self, kind: u8, x: i32, y: i32) {
        let (ui, b) = (&self.ui, self.buf);
        let f = |c: u32, dx: i32, dy: i32, w: i32, h: i32| ui.fill(b, c, x + dx, y + dy, w, h);
        match kind {
            0 => {
                f(pal::DARK, 0, 2, 7, 7);
                f(pal::ACCENT, 1, 3, 5, 5);
                f(pal::DARK, 3, 5, 1, 1);
                f(pal::DARK, 6, 4, 6, 3);
                f(pal::ACCENT, 6, 5, 5, 1);
                f(pal::DARK, 9, 6, 1, 3);
                f(pal::DARK, 11, 6, 1, 2);
            }
            1 => {
                f(0x1e5f2a, 5, 6, 2, 6);
                f(pal::HOT, 3, 0, 6, 6);
                f(pal::HOT, 2, 1, 8, 4);
                f(pal::ACCENT, 5, 2, 2, 2);
            }
            2 => {
                f(pal::DARK, 2, 1, 8, 1);
                for r in 0..5 {
                    f(pal::DARK, r, 2 + r * 2, 12 - 2 * r, 2);
                    f(if r == 0 { 0xa0f0f0 } else { 0x30c8d0 }, r + 1, 2 + r * 2, 10 - 2 * r, 2);
                }
            }
            3 => {
                f(pal::DARK, 4, 0, 4, 12);
                f(pal::DARK, 0, 4, 12, 4);
                f(pal::DARK, 2, 2, 8, 8);
                f(pal::ACCENT, 5, 1, 2, 10);
                f(pal::ACCENT, 1, 5, 10, 2);
                f(pal::ACCENT, 3, 3, 6, 6);
            }
            4 => {
                f(pal::DARK, 1, 2, 8, 9);
                f(pal::WHITE, 2, 3, 6, 7);
                f(0x6b4526, 2, 3, 6, 2);
                f(pal::DARK, 9, 4, 3, 1);
                f(pal::DARK, 11, 4, 1, 4);
                f(pal::DARK, 9, 8, 3, 1);
            }
            5 => {
                f(pal::DARK, 1, 1, 10, 11);
                f(pal::TITLE, 2, 2, 8, 9);
                f(pal::WHITE, 9, 2, 1, 9);
                f(pal::ACCENT, 4, 4, 4, 2);
            }
            6 => {
                f(pal::DARK, 0, 0, 12, 12);
                f(0x3a4658, 1, 1, 10, 10);
                f(0xc8ccd0, 3, 1, 6, 4);
                f(pal::DARK, 6, 2, 2, 2);
                f(pal::WHITE, 2, 7, 8, 4);
            }
            KIND_FILE => {
                f(pal::DARK, 1, 0, 10, 12);
                f(pal::WHITE, 2, 1, 8, 10);
                f(ui.theme.title2, 3, 3, 6, 1);
                f(ui.theme.title2, 3, 5, 6, 1);
                f(ui.theme.title2, 3, 7, 4, 1);
            }
            KIND_BOARD => {
                f(pal::DARK, 0, 0, 12, 9);
                f(pal::WHITE, 1, 1, 10, 7);
                f(0x2050c0, 2, 5, 3, 1);
                f(0x2050c0, 5, 3, 2, 2);
                f(0xc03028, 8, 2, 2, 4);
                f(pal::DARK, 2, 9, 1, 3);
                f(pal::DARK, 9, 9, 1, 3);
            }
            KIND_DOC => {
                f(pal::DARK, 1, 0, 10, 12);
                f(pal::WHITE, 2, 1, 8, 10);
                for r in 0..4 {
                    f(0x2050c0, 3, 2 + r * 2, if r == 3 { 3 } else { 6 }, 1);
                }
                f(pal::ACCENT, 7, 7, 4, 4);
            }
            KIND_NOTE => {
                f(pal::DARK, 0, 1, 12, 9);
                f(0xf7e27a, 1, 2, 10, 7);
                f(pal::DARK, 3, 4, 6, 1);
                f(pal::DARK, 3, 6, 4, 1);
                f(pal::HOT, 5, 0, 2, 2);
            }
            KIND_FISH => {
                f(0x2c5890, 1, 4, 8, 5);
                f(0x5c98d8, 2, 3, 6, 6);
                f(0xb8dcf8, 2, 7, 5, 2);
                f(0x2c5890, 9, 3, 3, 3);
                f(0x2c5890, 9, 7, 3, 3);
                f(pal::DARK, 3, 5, 1, 1);
            }
            KIND_FIND => {
                f(pal::DARK, 3, 0, 6, 2);
                f(0xb0683c, 4, 1, 4, 2);
                f(pal::DARK, 1, 3, 10, 8);
                f(0xb0683c, 2, 3, 8, 7);
                f(0xe0a060, 2, 6, 8, 1);
                f(0xe0a060, 3, 4, 1, 5);
            }
            KIND_MEAL => {
                f(pal::DARK, 0, 6, 12, 5);
                f(0xf0f0f0, 1, 7, 10, 3);
                f(0xc87830, 3, 4, 6, 4);
                f(0xe8a850, 4, 4, 4, 2);
                f(0xd8d8d8, 5, 0, 1, 3);
                f(0xd8d8d8, 7, 1, 1, 2);
            }
            KIND_CROP => {
                f(0x246a2c, 5, 5, 2, 7);
                f(0x3a9a3c, 1, 7, 4, 2);
                f(0x3a9a3c, 7, 8, 4, 2);
                f(pal::HOT, 3, 0, 6, 6);
                f(pal::ACCENT, 5, 2, 2, 2);
            }
            _ => {
                f(pal::DARK, 3, 1, 6, 10);
                f(pal::DARK, 1, 3, 10, 6);
                f(pal::ACCENT, 3, 2, 6, 8);
                f(pal::ACCENT, 2, 3, 8, 6);
                f(0xb08810, 5, 4, 2, 4);
            }
        }
    }

    /// Where to draw someone: on their tile or on the way to it, and higher
    /// on a seat.
    pub fn stands(&self, s: &Session, p: &Player, cx: i32, cy: i32) -> (i32, i32) {
        let (x, y) = s.at(p);
        let there = (x - p.x * TS).abs().max((y - p.y * TS).abs()) < TS / 2;
        (x - cx, y - cy - if there && self.seated(s, p.x, p.y) { 7 } else { 0 })
    }
    /// An avatar standing on the tile whose top-left corner is (x, y).
    /// `leg` is the one that is out: 1 left, 2 right, or 0 for neither.
    /// `pose` is what they do, 1 more than its place in EMOTES.
    #[allow(clippy::too_many_arguments)]
    fn draw_avatar(&self, x: i32, y: i32, look: Look, sprite: Option<&str>, key: &str, dir: u8, leg: u8, pose: u8) {
        let (ui, b) = (&self.ui, self.buf);
        let beat = (self.frame / 2 % 2) as i32;
        // one that walks has no hand free for it
        let pose = if leg > 0 { 0 } else { pose };
        let (x, dir, leg) = match pose {
            2 => (x + beat * 4 - 2, [0, 1, 0, 2][(self.frame / 4 % 4) as usize], 1 + beat as u8),
            _ => (x, dir, leg),
        };
        let down = matches!(pose, 3 | 8);
        let (ground, y) = (y, if down { y + 5 } else if matches!(pose, 4 | 5) { y - beat * 2 } else { y });
        let f = |c: u32, dx: i32, dy: i32, w: i32, h: i32| ui.fill(b, c, x + dx, y + dy, w, h);
        if let Some(px) = sprite.and_then(unhex).filter(|p| p.len() == 768) {
            // a picture of the player's own: 16x16, drawn double size
            ui.fill(b, 0x1a3a22, x + 7, ground + 28, 18, 3);
            // it hops a little, and the half with the lifted foot goes up
            let hop = i32::from(leg > 0) * 2;
            // who sits has their feet under them
            for row in 0..if down { 13 } else { 16usize } {
                let mut c = 0;
                while c < 16 {
                    let half = if c < 8 { 8 } else { 16 };
                    let foot = i32::from(row >= 13 && leg == if c < 8 { 1 } else { 2 }) * 2;
                    let at = |c: usize| { let i = (row * 16 + c) * 3; (px[i] as u32) << 16 | (px[i + 1] as u32) << 8 | px[i + 2] as u32 };
                    let col = at(c);
                    let mut e = c + 1;
                    while e < half && at(e) == col {
                        e += 1;
                    }
                    if col != 0xff00ff {
                        f(col, c as i32 * 2, row as i32 * 2 - 2 - if row < 13 { hop } else { foot }, (e - c) as i32 * 2, 2);
                    }
                    c = e;
                }
            }
            return;
        }
        let look = look.clamped();
        let skin = SKIN[look.skin as usize];
        let shirt = if look.shirt == 0 { key_color(key) } else { DYE[look.shirt as usize - 1] };
        let pants = DYE[look.pants as usize];
        let hair = DYE[look.hair_col as usize];
        ui.fill(b, 0x1a3a22, x + 7, ground + 28, 18, 3);
        let side = dir == 1 || dir == 2;
        // legs, two each: from the side they swing, else one is lifted
        let swing = match (leg, dir) { (0, _) => 0, (1, 2) | (2, 1) => 4, _ => -4 };
        if down {
            // on the ground, the feet before them
            let (fx, fw) = match dir { 1 => (4, 18), 2 => (10, 18), _ => (7, 18) };
            f(pal::DARK, fx, 20, fw, 7);
            f(pants, fx + 1, 21, fw - 2, 5);
            if side {
                f(0x3a2a20, if dir == 1 { fx + 1 } else { fx + fw - 4 }, 21, 3, 5);
            } else {
                f(pal::DARK, 15, 22, 2, 5);
                f(0x3a2a20, fx + 1, 24, 7, 2);
                f(0x3a2a20, 17, 24, 7, 2);
            }
        } else if side && leg > 0 {
            // the far one first; each bends to its foot
            for (s, c) in [(-swing, dim(pants)), (swing, pants)] {
                f(pal::DARK, 13 + s / 2, 20, 6, 6);
                f(pal::DARK, 13 + s, 24, 6, 6);
                f(c, 14 + s / 2, 20, 4, 6);
                f(c, 14 + s, 24, 4, 5);
            }
        } else if side {
            f(pal::DARK, 12, 21, 8, 9);
            f(dim(pants), 13, 21, 3, 8);
            f(pants, 16, 21, 3, 8);
        } else {
            for (x, up) in [(10, leg == 1), (17, leg == 2)] {
                let l = if up { 5 } else { 8 };
                f(pal::DARK, x, 21, 5, l + 1);
                f(pants, x + 1, 21, 3, l);
            }
        }
        // the rest is a little higher in the middle of a step
        let f = |c: u32, dx: i32, dy: i32, w: i32, h: i32| f(c, dx, dy - i32::from(leg > 0), w, h);
        // body and hands, which go against the legs
        if side {
            f(pal::DARK, 9, 10, 14, 12);
            f(shirt, 10, 11, 12, 10);
            f(dim(shirt), 14 - swing / 2, 12, 4, 5);
            f(skin, 14 - swing, 16, 4, 4);
        } else {
            f(pal::DARK, 8, 10, 16, 12);
            f(shirt, 9, 11, 14, 10);
            let (l, r) = match leg { 1 => (1, -2), 2 => (-2, 1), _ => (0, 0) };
            let up = |side: i32, high: i32| {
                let x = if side == 0 { 5 } else { 24 };
                f(pal::DARK, x - 1, 2 - high, 5, 13 + high);
                f(shirt, x, 7 - high, 3, 7 + high);
                f(skin, x, 3 - high, 3, 4);
            };
            match pose {
                1 => {
                    f(skin, 7, 14, 2, 5);
                    up(1, beat * 3);
                }
                4 => {
                    up(0, beat * 2);
                    up(1, beat * 2);
                }
                2 => {
                    up(beat, 2);
                    f(skin, if beat == 0 { 23 } else { 7 }, 12, 2, 5);
                }
                _ => {
                    f(skin, 7, 14 + l, 2, 5);
                    f(skin, 23, 14 + r, 2, 5);
                }
            }
        }
        // clothes that cost something go over one's own
        if look.outfit > 0 {
            let (bx, bw) = if side { (10, 12) } else { (9, 14) };
            let mid = bx + bw / 2;
            match look.outfit {
                1 => {
                    f(0x2c3048, bx, 11, bw, 10);
                    f(0xf4f0e8, mid - 2, 11, 4, 5);
                    f(0xc03040, mid - 1, 12, 2, 6);
                }
                2 => {
                    f(0xa8b0bc, bx, 11, bw, 10);
                    f(0xd8dce4, bx + 2, 12, 4, 3);
                    f(0x7c8494, bx, 16, bw, 1);
                    f(0x7c8494, bx - 1, 10, 4, 3);
                    f(0x7c8494, bx + bw - 3, 10, 4, 3);
                }
                3 => {
                    f(0xf0f0f0, bx, 11, bw, 10);
                    f(0x4080e0, mid - 3, 13, 6, 4);
                    f(0xe04040, mid - 1, 14, 2, 2);
                    f(0xf2a020, bx, 19, bw, 2);
                }
                _ => {
                    f(0x6a3a8c, bx, 11, bw, 10);
                    if !down {
                        f(pal::DARK, bx - 1, 21, bw + 2, 7);
                        f(0x6a3a8c, bx, 21, bw, 6);
                    }
                    f(0xf2c230, mid - 1, 11, 2, if down { 10 } else { 16 });
                }
            }
        }
        // head
        f(pal::DARK, 9, -2, 14, 13);
        f(skin, 10, -1, 12, 11);
        match dir {
            0 => {
                f(pal::DARK, 13, 4, 2, 2);
                f(pal::DARK, 18, 4, 2, 2);
            }
            1 => f(pal::DARK, 11, 4, 2, 2),
            2 => f(pal::DARK, 19, 4, 2, 2),
            _ => {}
        }
        if look.hair > 0 {
            if dir == 3 {
                f(hair, 10, -1, 12, 9);
            }
            match look.hair {
                1 => f(hair, 10, -1, 12, 3),
                2 => {
                    f(hair, 10, -1, 12, 3);
                    f(hair, 9, 0, 2, 12);
                    f(hair, 21, 0, 2, 12);
                }
                3 => {
                    f(hair, 10, -1, 12, 2);
                    for k in 0..3 {
                        f(hair, 10 + k * 4, -4, 3, 3);
                    }
                }
                _ => {
                    f(hair, 10, -1, 12, 4);
                    f(hair, 9, 0, 3, 8);
                    f(hair, 20, 0, 3, 8);
                }
            }
        }
        match look.fancy {
            // a crown
            1 => {
                f(pal::DARK, 9, -6, 14, 6);
                for k in 0..3 {
                    f(pal::DARK, 9 + k * 5, -10, 4, 5);
                    f(0xf2c230, 10 + k * 5, -9, 2, 4);
                }
                f(0xf2c230, 10, -5, 12, 4);
                f(0xfff0a0, 10, -5, 12, 1);
                f(0xd03040, 15, -4, 2, 2);
            }
            // a halo
            2 => {
                f(0xc89a18, 9, -10, 14, 4);
                f(0xf8e070, 10, -9, 12, 2);
                f(0xfff8c0, 11, -9, 10, 1);
            }
            // a pirate's
            3 => {
                f(0x1c1a18, 5, -4, 22, 4);
                f(0x1c1a18, 8, -10, 16, 7);
                f(0xfaf8f0, 14, -8, 4, 3);
                f(0x1c1a18, 15, -7, 2, 1);
                f(0xc8a860, 5, -2, 22, 1);
            }
            // a helmet for space
            4 => {
                f(0x8090a0, 7, -4, 18, 16);
                f(0xd8e8f4, 8, -3, 16, 3);
                f(0xd8e8f4, 8, 0, 2, 11);
                f(0xd8e8f4, 22, 0, 2, 11);
                f(0xf0f0f0, 8, 10, 16, 2);
                f(0x8090a0, 15, -8, 2, 4);
                f(0xe04040, 14, -10, 4, 3);
            }
            // headphones
            5 => {
                f(0x2c2834, 9, -3, 14, 2);
                for x in [6, 22] {
                    f(0x2c2834, x, 0, 4, 8);
                    f(0xe0488c, x + 1, 2, 2, 4);
                }
            }
            _ => {}
        }
        match if look.fancy > 0 { 0 } else { look.hat } {
            1 => {
                f(pal::DARK, 9, -4, 14, 5);
                f(pal::HOT, 10, -3, 12, 3);
                let bx = if dir == 1 { 5 } else if dir == 2 { 21 } else { 10 };
                f(pal::DARK, bx, 0, if dir == 0 || dir == 3 { 12 } else { 6 }, 2);
            }
            2 => {
                f(pal::DARK, 11, -10, 10, 9);
                f(pal::HOT, 11, -4, 10, 2);
                f(pal::DARK, 7, -2, 18, 2);
            }
            3 => {
                f(pal::DARK, 9, -5, 14, 6);
                f(pal::TITLE2, 10, -4, 12, 4);
                f(pal::WHITE, 14, -7, 4, 3);
            }
            4 => {
                f(pal::ACCENT, 10, -4, 12, 4);
                for k in 0..3 {
                    f(pal::ACCENT, 10 + k * 5, -7, 2, 3);
                }
                f(pal::HOT, 15, -3, 2, 2);
            }
            // for a party: a cone with stripes
            5 => {
                for (k, c) in [(0, 0xe0488c), (1, 0xf2c230), (2, 0xe0488c), (3, 0x60c4bc)] {
                    f(pal::DARK, 14 - k * 2 - 1, -11 + k * 3, 4 + k * 4 + 2, 3);
                    f(c, 14 - k * 2, -11 + k * 3, 4 + k * 4, 3);
                }
                f(0xffffff, 14, -14, 4, 4);
            }
            // straw, with a ribbon
            6 => {
                f(pal::DARK, 3, -3, 26, 4);
                f(0xe8d08c, 4, -2, 24, 2);
                f(pal::DARK, 9, -8, 14, 6);
                f(0xe8d08c, 10, -7, 12, 5);
                f(0xc8a860, 10, -7, 12, 1);
                f(0x3a6ec8, 10, -4, 12, 2);
            }
            // a ring of flowers
            7 => {
                f(0x348440, 9, -3, 14, 3);
                for (k, c) in [0xf4a8c4, 0xfaf8f0, 0xf2c230, 0xf4a8c4].iter().enumerate() {
                    f(*c, 9 + k as i32 * 4, -5, 3, 4);
                    f(if *c == 0xf2c230 { 0xe87828 } else { 0xf2c230 }, 10 + k as i32 * 4, -4, 1, 2);
                }
            }
            // a witch's
            8 => {
                f(0x1c1a18, 3, -2, 26, 3);
                for k in 0..5 {
                    f(0x1c1a18, 14 - k - i32::from(k > 1), -14 + k * 3, 4 + k * 2, 3);
                    f(0x4a3a68, 15 - k, -14 + k * 3, 2 + k * 2, 3);
                }
                f(0xe87828, 10, -4, 12, 2);
                f(0xf2c230, 14, -4, 4, 2);
            }
            // red, with white below and a bobble
            9 => {
                f(pal::DARK, 9, -9, 15, 7);
                f(0xb84038, 10, -8, 13, 6);
                f(0x88282c, 18, -8, 5, 3);
                f(pal::DARK, 21, -6, 6, 6);
                f(0xfaf8f0, 22, -5, 4, 4);
                f(pal::DARK, 8, -3, 16, 5);
                f(0xfaf8f0, 9, -2, 14, 3);
            }
            10 => {
                for x in [10, 17] {
                    f(pal::DARK, x, -14, 5, 14);
                    f(0xfaf8f0, x + 1, -13, 3, 12);
                    f(0xf4a8c4, x + 2, -11, 1, 8);
                }
                f(0xe0488c, 9, -2, 14, 2);
            }
            _ => {}
        }
    }

    /// A small dialog box in the middle of the window; returns its corner.
    pub fn dialog(&self, w: i32, h: i32, title: &str) -> (i32, i32) {
        let (ui, b) = (&self.ui, self.buf);
        let (x, y) = ((self.w - w) / 2, (self.h - h) / 2);
        ui.fill(b, pal::DARK, x + 4, y + 4, w, h);
        ui.bevel(b, x, y, w, h, true, pal::FACE);
        ui.fill(b, ui.theme.title, x + 4, y + 4, w - 8, ui.ch as i32 + 6);
        ui.text(b, x + 10, y + 7, pal::WHITE, ui.theme.title, title);
        (x, y + ui.ch as i32 + 14)
    }

    fn draw_wardrobe(&self, row: usize) {
        let (ui, b) = (&self.ui, self.buf);
        let ch = ui.ch as i32;
        let rh = ch + 10;
        let (x, y) = self.dialog(540, 12 * rh + 2 * ch + 60, "Wardrobe");
        ui.bevel(b, x + 14, y + 6, 76, 76, false, 0x3c9a44);
        self.draw_avatar(x + 36, y + 34, self.look, self.sprite.as_deref(), &self.me, 0, 0, 0);
        let l = self.look;
        let shirt = if l.shirt == 0 { "your key's colour" } else { DYE_NAMES[l.shirt as usize - 1] };
        let skin = format!("tone {}", l.skin + 1);
        let pic = if self.sprite.is_some() { "avatar.png" } else { "off" };
        let pet = if l.pet == 0 { "none".to_string() } else { dtui::PETS[l.pet as usize - 1].0.to_lowercase() };
        if l.pet > 0 {
            let face = 0x3c9a44;
            ui.bevel(b, x + 14, y + 90, 76, 50, false, face);
            let px = dtui::pet(l.pet as usize - 1, l.coat as usize, 0, true);
            let big: Vec<u32> = (0..48 * 36).map(|p| { let c = px[p / 48 / 3 * 16 + p % 48 / 3]; if c >> 24 > 0 { c & 0xffffff } else { face } }).collect();
            ui.picture(b, x + 28, y + 97, 48, &big);
        }
        let worn = [self.worn_row(0), self.worn_row(1), self.worn_row(2)];
        let rows: [(&str, &str); 12] = [("Skin", &skin), ("Hair", HAIR_NAMES[l.hair as usize]), ("Hair colour", DYE_NAMES[l.hair_col as usize]), ("Shirt", shirt), ("Trousers", DYE_NAMES[l.pants as usize]), ("Hat", HAT_NAMES[l.hat as usize]), ("Pet", &pet), ("Its coat", dtui::COATS[l.coat as usize].0), ("Own picture", pic), (fair::WORN[0].0, &worn[0]), (fair::WORN[1].0, &worn[1]), (fair::WORN[2].0, &worn[2])];
        for (i, (name, val)) in rows.iter().enumerate() {
            let ry = y + 4 + i as i32 * rh;
            let (fg, bg) = if i == row { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::FACE) };
            ui.fill(b, bg, x + 104, ry, 422, rh - 2);
            ui.text(b, x + 110, ry + 4, fg, bg, name);
            ui.text(b, x + 110 + 19 * ui.cw as i32, ry + 4, fg, bg, &dtui::Ui::cut(&format!("< {val} >"), ((416 - 19 * ui.cw as i32) / ui.cw as i32).max(8) as usize));
        }
        ui.text(b, x + 14, y + 12 * rh + 14, pal::SHADE, pal::FACE, "Left/Right: change   Enter: buy   Esc: done");
        let note = if self.picture_error.is_empty() { "Own picture: a 16x16 ~/Dialtone/avatar.png".to_string() } else { self.picture_error.clone() };
        ui.text(b, x + 14, y + 12 * rh + 16 + ch, pal::SHADE, pal::FACE, &dtui::Ui::cut(&note, (512 / ui.cw as i32) as usize));
    }

    fn draw_list(&self) {
        let l = self.list();
        let g = self.list_box(&l);
        let (ui, b) = (&self.ui, self.buf);
        let title = dtui::Ui::cut(&l.title, (g.w / ui.cw as i32 - 4).max(8) as usize);
        self.dialog(g.w, g.full_h, &title);
        ui.bevel(b, g.x + 10, g.y - 3, g.w - 20, g.rows * g.row_h + 6, false, pal::PAPER);
        if l.rows.is_empty() {
            for (i, line) in dtui::wrap(l.empty, ((g.w - 48) / ui.cw as i32) as usize).iter().enumerate() {
                ui.text(b, g.x + 20, g.y + 5 + i as i32 * (ui.ch as i32 + 2), pal::SHADE, pal::PAPER, line);
            }
        }
        for (row, (i, r)) in l.rows.iter().enumerate().skip(g.top).take(g.rows as usize).enumerate() {
            let y = g.y + row as i32 * g.row_h;
            let on = i == l.sel;
            let (fg, bg) = if on { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::PAPER) };
            if on {
                ui.fill(b, bg, g.x + 12, y, g.w - 24, g.row_h);
            }
            let mut tx = g.x + 18;
            match r.icon {
                Icon::None => {}
                Icon::Thing(k) => {
                    self.draw_icon(k, tx, y + (g.row_h - 12) / 2);
                    tx += 20;
                }
                Icon::Tint(ref v) => {
                    let fy = y + (g.row_h - 12) / 2;
                    for (k, c) in v.iter().take(6).enumerate() {
                        ui.fill(b, pal::DARK, tx + k as i32 * 9, fy, 10, 12);
                        ui.fill(b, *c, tx + 1 + k as i32 * 9, fy + 1, 8, 10);
                    }
                    tx += if v.is_empty() { 0 } else { v.len().min(6) as i32 * 9 + 8 };
                }
                Icon::Folder => {
                    let (fx, fy) = (tx, y + (g.row_h - 12) / 2);
                    ui.fill(b, pal::DARK, fx, fy + 2, 13, 10);
                    ui.fill(b, pal::DARK, fx, fy, 7, 3);
                    ui.fill(b, ui.theme.accent, fx + 1, fy + 3, 11, 8);
                    ui.fill(b, ui.theme.accent, fx + 1, fy + 1, 5, 2);
                    tx += 20;
                }
            }
            let rw = ui.text_w(&r.right);
            let room = ((g.x + g.w - 26 - rw - tx) / ui.cw as i32).max(4) as usize;
            ui.text(b, tx, y + 5, fg, bg, &dtui::Ui::cut(&r.left, room));
            ui.text(b, g.x + g.w - 18 - rw, y + 5, if on { ui.theme.accent } else { pal::SHADE }, bg, &r.right);
        }
        for (i, line) in self.list_foot(&l, g.w).iter().enumerate() {
            ui.text(b, g.x + 12, g.y + g.rows * g.row_h + 8 + i as i32 * (ui.ch as i32 + 2), pal::SHADE, pal::FACE, line);
        }
    }

    fn draw_world(&self, s: &Session) {
        let ui = &self.ui;
        let (b, w, h) = (self.buf, self.w, self.h);
        let ch = ui.ch as i32;
        let mh = self.map_h();
        let (cx, cy) = self.camera(s);
        ui.fill(b, 0x101820, 0, 0, w, mh);
        let (x0, y0) = (cx.div_euclid(TS), cy.div_euclid(TS));
        let near: Vec<_> = s.houses.iter().filter(|h| self.in_view(h.x * TS - cx, h.y * TS - cy, h.w * TS, h.h * TS)).collect();
        for ty in y0..=y0 + mh / TS + 1 {
            for tx in x0..=x0 + w / TS + 1 {
                let Some(mut t) = s.tile(tx, ty) else { continue };
                if t == T_WALL && near.iter().any(|h| h.covers(tx, ty)) {
                    t = self.ground_under(tx, ty);
                }
                self.draw_tile(t, tx, ty, tx * TS - cx, ty * TS - cy);
            }
        }
        let seen = |x: i32, y: i32| self.in_view(x * TS - cx, y * TS - cy, 3 * TS, 3 * TS);
        for f in s.furniture.iter().filter(|f| seen(f.x, f.y) && self.flat(f)) {
            self.draw_piece(f, cx, cy);
        }
        self.draw_hung(s, cx, cy);
        self.draw_outside(cx, cy);
        for (x, y) in &s.path {
            ui.fill(b, ui.theme.accent, x * TS - cx + 14, y * TS - cy + 14, 4, 4);
        }
        // doors to other rooms, then portals to other worlds
        self.draw_houses(s, cx, cy);
        for d in s.doors.iter().filter(|d| seen(d.x, d.y) && !near.iter().any(|h| h.covers(d.x, d.y))) {
            let (x, y) = (d.x * TS - cx, d.y * TS - cy);
            if d.stairs != 0 {
                self.draw_stairs(d.stairs > 0, x, y);
                ui.text(b, x + TS / 2 - ui.text_w(&d.label) / 2, y - ch - 1, pal::BLACK, pal::FACE, &d.label);
                continue;
            }
            ui.fill(b, 0x3a2412, x + 3, y, TS - 6, TS);
            ui.fill(b, 0x8a5a2c, x + 6, y + 3, TS - 12, TS - 3);
            ui.fill(b, 0x5e3a1a, x + TS / 2 - 1, y + 3, 2, TS - 3);
            ui.fill(b, ui.theme.accent, x + TS / 2 + 3, y + 17, 3, 3);
            // where people come up to it from above, the name goes below
            let ly = if s.tile(d.x, d.y - 1).is_some_and(|t| t != T_WALL) { y + TS + 2 } else { y - ch - 1 };
            ui.text(b, x + TS / 2 - ui.text_w(&d.label) / 2, ly, pal::BLACK, pal::FACE, &d.label);
        }
        for p in s.portals.iter().filter(|p| seen(p.x, p.y)) {
            let (x, y) = (p.x * TS - cx, p.y * TS - cy);
            let cols = [pal::HOT, pal::ACCENT, pal::TITLE2, pal::TITLE];
            for r in 0..4 {
                ui.fill(b, cols[((r + self.frame) % 4) as usize], x + 2 + r as i32 * 4, y + 2 + r as i32 * 4, TS - 4 - r as i32 * 8, TS - 4 - r as i32 * 8);
            }
            ui.text(b, x + TS / 2 - ui.text_w(&p.label) / 2, y - ch - 2, pal::WHITE, pal::TITLE, &p.label);
        }
        let mine = s.players.get(&s.you).map(|p| (p.x, p.y));
        for it in s.items.iter().filter(|i| seen(i.x, i.y)) {
            let (x, y) = (it.x * TS - cx, it.y * TS - cy);
            let bob = if it.kind >= KIND_NOTE { 0 } else { ((self.frame / 2 + hash(it.x, it.y)) % 2) as i32 };
            ui.fill(b, 0x1a3a22, x + 10, y + 25, 12, 3);
            self.draw_icon(it.kind, x + 10, y + 9 - bob);
        }
        // people, drawn back to front
        let mut people: Vec<&Player> = s.players.values().filter(|p| !p.away && seen(p.x, p.y)).collect();
        people.sort_by_key(|p| (s.at(p).1, p.id));
        let mut standing: Vec<&proto::furniture::Furn> = s.furniture.iter().filter(|f| seen(f.x, f.y) && !self.flat(f)).collect();
        standing.sort_by_key(|f| (self.foot(f), f.x));
        let mut standing = standing.into_iter().peekable();
        for p in &people {
            // furniture further back, or that this person sits on, first
            // and on their way they are in the row they have come nearest to
            let row = (s.at(p).1 + TS / 2).div_euclid(TS);
            while let Some(f) = standing.next_if(|f| self.foot(f) <= row || (f.y <= p.y && self.seated(s, p.x, p.y))) {
                self.draw_piece(f, cx, cy);
            }
            let (x, y) = self.stands(s, p, cx, cy);
            // a pet that is further back is drawn first
            let behind = s.pet_at(p).1 <= s.at(p).1;
            if behind {
                self.draw_pet(s, p, cx, cy);
            }
            let (dir, leg) = s.motion.get(&p.id).map_or((0, 0), |m| (m.dir, m.leg(s.moment)));
            let pose = self.pose_of(p);
            // these are done to be seen
            let dir = if matches!(pose, 1 | 4) { 0 } else { dir };
            // on a chair one sits already
            let pose = if pose == 3 && self.seated(s, p.x, p.y) { 0 } else { pose };
            let afloat = s.tile(p.x, p.y) == Some(T_WATER);
            self.draw_avatar(x, y, p.look, p.sprite.as_deref(), &p.key, dir, if afloat || p.ride { 0 } else { leg }, pose);
            self.draw_ride(s, p, x, y, dir);
            if !behind {
                self.draw_pet(s, p, cx, cy);
            }
            if self.talking(p.id) {
                self.draw_talk(x, y);
            }
            if let Some(hd) = &p.held {
                self.draw_icon(hd.kind, x + 21, y + 13);
                if hd.kind == KIND_FILE {
                    ui.text(b, x + 36, y + 12, pal::BLACK, pal::WHITE, &dtui::Ui::cut(&hd.name, 24));
                }
            }
        }
        for f in standing {
            self.draw_piece(f, cx, cy);
        }
        if let Some((jx, jy)) = self.jukebox().filter(|j| seen(j.0, j.1)) {
            self.draw_notes(jx * TS - cx, (jy - 1) * TS - cy);
        }
        self.draw_sky(s, cx, cy);
        self.draw_flag(s, cx, cy);
        self.draw_lines(s, cx, cy);
        // names last, so no wardrobe hides them
        for p in people {
            let (x, y) = self.stands(s, p, cx, cy);
            self.draw_feeling(p, x, y);
            if self.poses.photo == Some(false) {
                continue;
            }
            // a star marks a friend, matched on their whole key
            let star = if self.friends.iter().any(|f| f.key == p.key) { "* " } else { "" };
            let label = format!("{star}{}", p.name);
            let (fg, bg) = if p.id == s.you { (pal::BLACK, pal::ACCENT) } else { (pal::WHITE, pal::DARK) };
            let badge = p.badge.as_ref().map(|b| (b.rgb(), format!(" {} ", b.text)));
            let bw = badge.as_ref().map_or(0, |b| ui.text_w(&b.1));
            let lx = x + TS / 2 - (ui.text_w(&label) + bw) / 2;
            if let Some((col, t)) = &badge {
                ui.text(b, lx, y - ch - 11, 0xffffff, *col, t);
            }
            ui.text(b, lx + bw, y - ch - 11, fg, bg, &label);
            // a little medal after the name, with how many badges
            if p.badges > 0 {
                let mx = lx + bw + ui.text_w(&label) + 2;
                let t = p.badges.to_string();
                ui.fill(b, pal::DARK, mx, y - ch - 11, ui.text_w(&t) + 13, ch as i32);
                ui.fill(b, 0xf2c230, mx + 2, y - ch - 9, 7, 7);
                ui.fill(b, 0xfff0a0, mx + 4, y - ch - 7, 3, 3);
                ui.fill(b, 0xd03838, mx + 3, y - ch - 2, 2, 3);
                ui.fill(b, 0x3a6ec8, mx + 6, y - ch - 2, 2, 3);
                ui.text(b, mx + 11, y - ch - 11, 0xf2c230, pal::DARK, &t);
            }
        }
        if self.poses.photo.is_some() {
            return self.draw_photo_bar();
        }
        if self.overlay == Overlay::None {
            self.draw_carry(s, cx, cy);
            if s.build {
                self.draw_areas(cx, cy);
            }
            self.draw_tool(s, cx, cy);
            self.draw_placing(s, cx, cy);
        }
        // what you are standing on
        if let Some(it) = s.items.iter().find(|i| Some((i.x, i.y)) == mine) {
            let (x, y) = (it.x * TS - cx, it.y * TS - cy);
            if let Some(note) = &it.note {
                let lines = dtui::wrap(&clean_text(note, 400), 44);
                let nw = 44 * ui.cw as i32 + 20;
                let nh = (lines.len() as i32 + 1) * (ch + 2) + 14;
                let nx = (x + TS / 2 - nw / 2).clamp(4, (w - nw - 4).max(4));
                let ny = (y + TS + 4).min(mh - nh - 4 - self.tour_h()).max(4);
                ui.bevel(b, nx, ny, nw, nh, true, 0xf7e27a);
                for (i, l) in lines.iter().enumerate() {
                    ui.text(b, nx + 10, ny + 7 + i as i32 * (ch + 2), pal::BLACK, 0xf7e27a, l);
                }
                ui.text(b, nx + 10, ny + 7 + lines.len() as i32 * (ch + 2), 0x8a7420, 0xf7e27a, &clean_text(&it.name, 44));
            } else {
                let what = match &it.file {
                    Some(f) => format!("{} ({}) - Space takes a copy", clean_text(&it.name, 40), human(f.size)),
                    None if it.thing.is_some() => format!("{} - Space opens it", clean_text(&it.name, 40)),
                    None => format!("{} - Space to take", it.name),
                };
                ui.text(b, x + TS / 2 - ui.text_w(&what) / 2, y + TS + 2, pal::BLACK, pal::ACCENT, &what);
            }
        }
        if s.build {
            let fb = furniture_button(ui);
            ui.bevel(b, 4, 2, fb.0 + fb.1 + 2, 30, true, pal::FACE);
            ui.button(b, fb.0, 5, fb.1, 24, "Furniture", self.furnish.carry.is_some());
            let tools = tools::tool_buttons(ui, w, self.wired.runs_areas);
            let end = tools[tools.len() - 1].0 + tools[tools.len() - 1].2;
            ui.bevel(b, tools[0].0 - 4, tools[0].1 - 3, end - tools[0].0 + 8, 30, true, pal::FACE);
            for (i, t) in tools.iter().enumerate().filter(|t| t.1.2 > 0) {
                let (name, tool) = tools::TOOLS[i];
                ui.button(b, t.0, t.1, t.2, 24, name, tool == Some(s.tool) && self.furnish.carry.is_none());
            }
            for t in 0..TILE_COUNT {
                let x = 8 + t as i32 * 30;
                ui.fill(b, if t == s.brush && matches!(s.tool, tools::Tool::Brush | tools::Tool::Box | tools::Tool::Fill) { pal::HOT } else { pal::DARK }, x, 4, 28, 26);
                if let Some(sheet) = self.tileset {
                    let _ = ui.conn.copy_area(sheet, b, ui.gc, (t as i32 * TS + 5) as i16, 6, x as i16 + 3, 7, 22, 20);
                } else {
                    let col = [0x3c9a44, 0x2a66c8, 0x9a5a48, 0xcaa46c, 0xb39a70, 0x1e5f2a, 0xe4d48c, 0xe0408a][t as usize];
                    ui.fill(b, col, x + 3, 7, 22, 20);
                }
            }
            ui.text(b, 12 + TILE_COUNT as i32 * 30, 2 + (30 - ch) / 2, pal::BLACK, pal::FACE, TILE_NAMES[s.brush as usize]);
        } else if s.room != "main" {
            ui.text(b, 8, 6, pal::WHITE, pal::DARK, &format!(" {} ", clean_text(&s.room, 44)));
        }
        self.draw_time();
        self.draw_contest();
        // one line under the world: the latest news for a moment, else hints
        ui.bevel(b, 0, mh, w, h - mh, true, pal::FACE);
        let per = ((w - 20) / ui.cw as i32).max(10) as usize;
        let all: &[&str] = if self.homes.placing.is_some() {
            &["Click: your house goes there", "Esc: leave it"]
        } else if self.furnish.carry.is_some() {
            &["Click: put it down", "R: turn it", "Right-click or Esc: let go"]
        } else if s.build {
            match s.tool {
                tools::Tool::Erase => &["Click or drag: delete", "Shift+drag: a whole box", "Z: undo", "Esc: back to the brush"],
                tools::Tool::Box => &["Drag: a filled box", "Shift+drag: only its edge", "Z: undo", "Esc: back to the brush"],
                tools::Tool::Fill => &["Click: fill all that is joined up", "Z: undo", "Esc: back to the brush"],
                tools::Tool::Wire => &[],
                tools::Tool::Area => &["Drag over the land that a rank may build on", "/area: names and ranks", "Esc: back to the brush"],
                tools::Tool::Copy => &["Drag over what to copy", "Esc: back to the brush"],
                tools::Tool::Paste => &["Click: put it there", "Z: undo", "Esc: put it away"],
                tools::Tool::Brush => &["Click or drag: paint", "Z: undo", "1-8: tile", "F: furniture", "W: connect", "Right-click: move", "B: stop building"],
            }
        } else if s.can_build {
            &["Enter: chat", "V: talk", "B: build", "U: furniture", "I: inventory", "Tab: wardrobe", "F: friends", "M: mail", "H: homes", "N: map", "E: explore", "C: finds", "Q: wave, dance, sit", "K: camera", "R: bike", "T: the best here", "L: auctions", "O: open a present"]
        } else {
            &["Enter: chat", "V: talk", "I: inventory", "Tab: wardrobe", "F: friends", "M: mail", "H: homes", "N: map", "E: explore", "C: finds", "Q: wave, dance, sit", "K: camera", "R: bike", "T: the best here", "L: auctions", "O: open a present"]
        };
        let near = if s.build || self.furnish.carry.is_some() { None } else if self.shelf_near().is_some() { Some("Space: look at it") } else if self.screen_near().is_some() { Some("Space: the big screen") } else if self.lever_near().is_some() { Some("Space: work it") } else if self.shop_near().is_some() { Some("Space: what is for sale") } else { self.field_here().map(|f| f.1) };
        let wired = if s.build && s.tool == tools::Tool::Wire && self.furnish.carry.is_none() { self.wire_hint() } else { vec![] };
        let all: Vec<&str> = near.into_iter().chain(wired.iter().map(|w| w.as_str())).chain(all.iter().copied()).collect();
        let hint = &dtui::hints(&all, per);
        match self.log.iter().rev().find(|l| talk::for_all(&l.1)).filter(|_| self.heard.1.elapsed() < FRESH) {
            Some((col, text)) => ui.text(b, 10, mh + 5, *col, pal::FACE, &dtui::Ui::cut(dtnet::talk::split_badge(text).0, per)),
            None => ui.text(b, 10, mh + 5, pal::SHADE, pal::FACE, hint),
        }
        self.draw_mic();
        self.draw_tour();
    }
}
