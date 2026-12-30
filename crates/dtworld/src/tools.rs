//! The tools for building: a brush, boxes, filling, copying and the rubber.

use super::*;
use proto::furniture::Furn;
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Brush,
    Box,
    Fill,
    Copy,
    Paste,
    Erase,
    /// lines between levers and what they work
    Wire,
    /// a part of the land for a rank
    Area,
}
/// Their buttons, and two that do something at once.
pub const TOOLS: [(&str, Option<Tool>); 10] = [("Brush", Some(Tool::Brush)), ("Box", Some(Tool::Box)), ("Fill", Some(Tool::Fill)), ("Copy", Some(Tool::Copy)), ("Paste", Some(Tool::Paste)), ("Delete", Some(Tool::Erase)), ("Connect", Some(Tool::Wire)), ("Area", Some(Tool::Area)), ("Undo", None), ("Redo", None)];

/// The mouse is held down over the land.
pub struct Drag {
    from: (i32, i32),
    at: (i32, i32),
    /// where it has been
    spots: BTreeSet<(i32, i32)>,
}

/// x, y and width of each: beside the furniture, or below in a narrow window.
/// Areas are only for some, and have no width for the others.
pub fn tool_buttons(ui: &Ui, w: i32, areas: bool) -> [(i32, i32, i32); TOOLS.len()] {
    let f = furniture_button(ui);
    let wide = |t: &str| if t == "Area" && !areas { -4 } else { ui.text_w(t) + 18 };
    let all: i32 = TOOLS.iter().map(|t| wide(t.0) + 4).sum();
    let (mut x, y) = if f.0 + f.1 + 8 + all < w - 8 { (f.0 + f.1 + 8, 5) } else { (8, 37) };
    TOOLS.map(|t| {
        let at = (x, y, wide(t.0));
        x += at.2 + 4;
        at
    })
}

/// Every tile on the way from one to another, so that a quick hand leaves
/// no gaps.
fn between(a: (i32, i32), b: (i32, i32)) -> Vec<(i32, i32)> {
    let n = (b.0 - a.0).abs().max((b.1 - a.1).abs()).min(500);
    (0..=n).map(|i| if n == 0 { b } else { (a.0 + ((b.0 - a.0) * i * 2 + n * (b.0 - a.0).signum()) / (2 * n), a.1 + ((b.1 - a.1) * i * 2 + n * (b.1 - a.1).signum()) / (2 * n)) }).collect()
}
/// Corner and size of the box between two tiles.
fn boxed(a: (i32, i32), b: (i32, i32)) -> (i32, i32, i32, i32) {
    (a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs() + 1, (a.1 - b.1).abs() + 1)
}
fn inside((x, y, w, h): (i32, i32, i32, i32), hollow: bool) -> Vec<(i32, i32)> {
    (y..y + h).flat_map(|b| (x..x + w).map(move |a| (a, b))).filter(|(a, b)| !hollow || *a == x || *b == y || *a == x + w - 1 || *b == y + h - 1).collect()
}

impl App {
    fn under_mouse(&self, s: &Session) -> (i32, i32) {
        let (cx, cy) = self.camera(s);
        let (mx, my) = self.furnish.mouse;
        ((mx + cx).div_euclid(TS), (my.min(self.map_h() - 1) + cy).div_euclid(TS))
    }

    /// Take up a tool. The one in use, chosen again, gives the brush back.
    pub fn take_tool(&mut self, t: Tool) {
        // a piece in hand is gone at once
        let had = self.furnish.carry.take().is_some();
        let Screen::World(s) = &mut self.screen else { return };
        if had && t == Tool::Erase {
            return;
        }
        let need = match t { Tool::Brush => 0, Tool::Erase => 7, Tool::Wire | Tool::Area => 11, _ => 9 };
        if s.ver < need {
            return self.say(pal::HOT, "This world runs an older Dialtone, which can't do that.".into());
        }
        if t == Tool::Paste && self.clip.is_none() {
            return self.say(pal::HOT, "Copy something first: choose Copy and drag over it.".into());
        }
        s.tool = if s.tool == t { Tool::Brush } else { t };
        s.drag = None;
        if s.tool == Tool::Wire {
            self.wires_wanted();
        }
    }
    pub fn undo(&mut self, again: bool) {
        if matches!(&self.screen, Screen::World(s) if s.ver < 7) {
            return self.say(pal::HOT, "This world runs an older Dialtone, which can't delete or undo.".into());
        }
        // it may be the piece in hand that goes back
        self.furnish.carry = None;
        self.send(C2S::Undo { again });
    }

    /// The button went down on a tile while building.
    pub fn build_down(&mut self, x: i32, y: i32) {
        self.furnish.mouse = (x, y);
        let Screen::World(s) = &self.screen else { return };
        let at = self.under_mouse(s);
        let (tool, brush, old) = (s.tool, s.brush, s.ver < 9);
        match tool {
            Tool::Fill => self.send(C2S::Fill { x: at.0, y: at.1, tile: brush }),
            Tool::Paste => {
                if let Some(c) = self.clip.clone() {
                    let (x, y) = Self::paste_at(at, &c);
                    self.send(C2S::Paste { x, y, clip: c });
                }
            }
            Tool::Wire => self.wire_click(at.0, at.1),
            // that world only knows one at a time
            Tool::Brush if old => self.send(C2S::SetTile { x: at.0, y: at.1, tile: brush }),
            Tool::Erase if old => self.erase_one(at),
            _ => {
                if let Screen::World(s) = &mut self.screen {
                    s.drag = Some(Drag { from: at, at, spots: BTreeSet::from([at]) });
                }
            }
        }
    }
    /// The mouse moved with the button down.
    pub fn build_drag(&mut self) {
        let Screen::World(s) = &self.screen else { return };
        if s.drag.is_none() {
            return;
        }
        let to = self.under_mouse(s);
        if let Screen::World(s) = &mut self.screen {
            if let Some(d) = s.drag.as_mut().filter(|d| d.at != to) {
                if d.spots.len() < BULK_MAX {
                    d.spots.extend(between(d.at, to));
                }
                d.at = to;
            }
        }
    }
    /// And the button is let go.
    pub fn build_up(&mut self) {
        let shift = self.shift;
        let Screen::World(s) = &mut self.screen else { return };
        let Some(d) = s.drag.take() else { return };
        let (tool, brush) = (s.tool, s.brush);
        let area = boxed(d.from, d.at);
        let big = area.2 as i64 * area.3 as i64 > BULK_MAX as i64;
        if big && (tool == Tool::Box || tool == Tool::Copy || shift) {
            return self.say(pal::HOT, format!("That is {} by {}. Up to {BULK_MAX} tiles can be done at once.", area.2, area.3));
        }
        match tool {
            Tool::Brush if d.spots.len() == 1 => self.send(C2S::SetTile { x: d.at.0, y: d.at.1, tile: brush }),
            Tool::Brush => self.send(C2S::Paint { spots: d.spots.into_iter().take(BULK_MAX).collect(), tile: brush }),
            Tool::Box => self.send(C2S::Paint { spots: inside(area, shift), tile: brush }),
            Tool::Erase if shift => self.send(C2S::DeleteAll { spots: inside(area, false) }),
            Tool::Erase if d.spots.len() == 1 => self.erase_one(d.at),
            Tool::Erase => self.send(C2S::DeleteAll { spots: d.spots.into_iter().take(BULK_MAX).collect() }),
            Tool::Copy => self.copy(area),
            Tool::Area => self.send(C2S::Area { x: area.0, y: area.1, w: area.2, h: area.3 }),
            Tool::Fill | Tool::Paste | Tool::Wire => {}
        }
        self.tried(tour::BUILD);
    }
    fn erase_one(&mut self, (tx, ty): (i32, i32)) {
        let Screen::World(s) = &self.screen else { return };
        // the top of something tall belongs to what stands below
        let (x, y, w, h) = self.doomed(s, tx, ty);
        self.send(C2S::Delete { x: tx.clamp(x, x + w - 1), y: ty.clamp(y, y + h - 1) });
    }

    fn copy(&mut self, (x, y, w, h): (i32, i32, i32, i32)) {
        let Screen::World(s) = &self.screen else { return };
        let house = |x: i32, y: i32| s.houses.iter().any(|b| b.covers(x, y));
        let tiles: Vec<u8> = inside((x, y, w, h), false).into_iter().map(|(a, b)| s.tile(a, b).filter(|_| !house(a, b)).unwrap_or(255)).collect();
        // pieces that are all of them in it, rugs first
        let whole = |f: &&Furn| self.furnish.def(&f.kind).is_some_and(|d| f.x >= x && f.y >= y && f.x + d.w <= x + w && f.y + d.h <= y + h);
        let mut pieces: Vec<&Furn> = s.furniture.iter().filter(whole).collect();
        pieces.sort_by_key(|f| !self.flat(f));
        let n = pieces.len();
        let furniture = pieces.into_iter().map(|f| (f.kind.clone(), f.x - x, f.y - y, f.flip)).collect();
        self.clip = Some(Clip { w, h, tiles: hex(&tiles), furniture });
        if let Screen::World(s) = &mut self.screen {
            s.tool = Tool::Paste;
        }
        self.say(pal::TITLE, format!("Copied {w} by {h} tiles{}. Click where it should go; Esc puts it away.", match n { 0 => String::new(), 1 => " and a piece of furniture".into(), n => format!(" and {n} pieces of furniture") }));
    }
    fn paste_at(at: (i32, i32), c: &Clip) -> (i32, i32) {
        (at.0 - (c.w - 1) / 2, at.1 - (c.h - 1) / 2)
    }

    /// What the tool in hand would do.
    pub fn draw_tool(&self, s: &Session, cx: i32, cy: i32) {
        if !s.build || self.furnish.carry.is_some() || (self.furnish.mouse.1 >= self.map_h() && s.drag.is_none()) {
            return;
        }
        let ui = &self.ui;
        let line = |(x, y, w, h): (i32, i32, i32, i32), col: u32| {
            let (x, y, w, h) = (x * TS - cx, y * TS - cy, w * TS, h * TS);
            for (a, b, c, d) in [(x, y, w, 2), (x, y + h - 2, w, 2), (x, y, 2, h), (x + w - 2, y, 2, h)] {
                ui.fill(self.buf, col, a, b, c, d);
            }
        };
        let lay = |(x, y): (i32, i32), t: u8| {
            let (a, b) = (x * TS - cx, y * TS - cy);
            if self.in_view(a, b, TS, TS) {
                self.draw_tile(t, x, y, a, b);
            }
        };
        const RED: u32 = 0xf03030;
        const LIGHT: u32 = 0xf4f0e0;
        match (&s.drag, s.tool) {
            (Some(d), Tool::Brush) => d.spots.iter().for_each(|p| lay(*p, s.brush)),
            (Some(d), Tool::Box) => {
                let b = boxed(d.from, d.at);
                let big = b.2 as i64 * b.3 as i64 > BULK_MAX as i64;
                if !big {
                    inside(b, self.shift).into_iter().for_each(|p| lay(p, s.brush));
                }
                line(b, if big { RED } else { LIGHT });
            }
            (Some(d), Tool::Copy | Tool::Area) => line(boxed(d.from, d.at), LIGHT),
            (Some(d), Tool::Erase) if self.shift => line(boxed(d.from, d.at), RED),
            (Some(d), Tool::Erase) => d.spots.iter().for_each(|p| line((p.0, p.1, 1, 1), RED)),
            (_, Tool::Wire) => self.draw_wires(s, cx, cy),
            (_, Tool::Paste) => {
                let Some(c) = &self.clip else { return };
                let (x, y) = Self::paste_at(self.under_mouse(s), c);
                for (i, t) in unhex(&c.tiles).unwrap_or_default().into_iter().enumerate().filter(|t| t.1 < TILE_COUNT) {
                    lay((x + i as i32 % c.w, y + i as i32 / c.w), t);
                }
                for (kind, dx, dy, flip) in &c.furniture {
                    let up = self.furnish.def(kind).map_or(0, |d| d.up);
                    self.stamp(kind, *flip, false, (x + dx) * TS - cx, (y + dy - up) * TS - cy);
                }
                line((x, y, c.w, c.h), LIGHT);
            }
            (None, Tool::Erase) => {
                let p = self.under_mouse(s);
                line(self.doomed(s, p.0, p.1), RED);
            }
            (None, _) => {
                let p = self.under_mouse(s);
                line((p.0, p.1, 1, 1), LIGHT);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_gaps() {
        for (a, b) in [((0, 0), (7, 3)), ((5, 5), (-4, 9)), ((2, -3), (2, -9)), ((1, 1), (1, 1)), ((-7, 0), (3, -10))] {
            let v = between(a, b);
            assert_eq!((v[0], *v.last().unwrap()), (a, b));
            assert!(v.windows(2).all(|w| (w[0].0 - w[1].0).abs() <= 1 && (w[0].1 - w[1].1).abs() <= 1), "{v:?}");
        }
    }
    #[test]
    fn boxes() {
        assert_eq!(boxed((5, 2), (3, 4)), (3, 2, 3, 3));
        assert_eq!((inside((0, 0, 4, 3), false).len(), inside((0, 0, 4, 3), true).len(), inside((0, 0, 1, 1), true).len()), (12, 10, 1));
    }
}
