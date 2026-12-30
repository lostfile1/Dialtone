//! Connecting pieces that react, and working them.

use super::*;
use proto::wires::{gadget, Gadget, How, SOUNDS};
use std::collections::{BTreeMap, HashSet};

#[derive(Default)]
pub struct Wired {
    pub lit: HashSet<u32>,
    links: Vec<(u32, u32)>,
    hows: BTreeMap<u32, How>,
    /// the piece a connection starts from
    from: Option<u32>,
    /// a lever we are walking to
    pub toward: Option<u32>,
    pub areas: Vec<Zone>,
    pub runs_areas: bool,
    /// big screens that somebody shows something on, and who
    pub showing: HashMap<u32, String>,
}

impl App {
    pub fn wires_moved_on(&mut self) {
        self.wired = Wired::default();
    }
    pub fn wires_msg(&mut self, m: S2C) {
        match m {
            S2C::Lit { on } => {
                let new: HashSet<u32> = on.into_iter().collect();
                let changed: Vec<(String, i32, i32)> = match &self.screen {
                    Screen::World(s) => s.furniture.iter().filter(|f| new.contains(&f.id) != self.wired.lit.contains(&f.id)).map(|f| (f.kind.clone(), f.x, f.y)).collect(),
                    Screen::Menu => vec![],
                };
                self.wired.lit = new;
                for (kind, x, y) in changed {
                    match gadget(&kind) {
                        Some(Gadget::Lever | Gadget::Button | Gadget::Plate) => self.sound_at(dtsound::Fx::Click, x, y, 0.7),
                        Some(Gadget::Way) => self.sound_at(if kind == "gate" { dtsound::Fx::Door } else { dtsound::Fx::Creak }, x, y, 0.6),
                        _ => {}
                    }
                }
                self.furniture_changed();
            }
            S2C::Rang { piece, sound } => {
                use dtsound::Fx::*;
                let f = [Bell, Knock, Creak, Thunder, Wind, Portal, ToneHigh, Door][(sound as usize).min(7)];
                let at = match &self.screen { Screen::World(s) => s.furniture.iter().find(|f| f.id == piece).map(|f| (f.x, f.y)), _ => None };
                if let Some((x, y)) = at {
                    self.sound_at(f, x, y, 1.0);
                }
            }
            S2C::Wires { links, hows } => (self.wired.links, self.wired.hows) = (links, hows.into_iter().collect()),
            S2C::Showing { list } => {
                for (piece, by) in &list {
                    if !self.wired.showing.contains_key(piece) {
                        self.log.push((pal::TITLE, format!("{} shows something on the big screen. Click it to watch.", clean_text(by, 30))));
                    }
                }
                self.wired.showing = list.into_iter().collect();
            }
            S2C::Screen { pass, place, .. } => {
                // it goes on by itself, with a line of its own to the world
                if pass.len() <= 128 && pass.bytes().all(|b| b.is_ascii_hexdigit()) {
                    dtui::spawn(&format!("dtcast {} {pass} {}", dtlaunch::quote(&self.addr), dtlaunch::quote(&clean_text(&place, 40))));
                }
            }
            S2C::Areas { areas, runs } => (self.wired.areas, self.wired.runs_areas) = (areas, runs),
            _ => {}
        }
    }

    pub fn gadget_at(&self, x: i32, y: i32) -> Option<&proto::furniture::Furn> {
        let Screen::World(s) = &self.screen else { return None };
        let on = |f: &&proto::furniture::Furn, up: i32| self.furnish.def(&f.kind).is_some_and(|d| (f.x..f.x + d.w).contains(&x) && (f.y - if up > 0 { d.up } else { 0 }..f.y + d.h).contains(&y));
        let g = |f: &&proto::furniture::Furn| gadget(&f.kind).is_some();
        // what stands on the tile before what is only as tall as that
        s.furniture.iter().filter(g).find(|f| on(f, 0)).or_else(|| s.furniture.iter().filter(g).find(|f| on(f, 1)))
    }

    // ---- big screens ----

    pub fn screen_at(&self, x: i32, y: i32) -> Option<u32> {
        let Screen::World(s) = &self.screen else { return None };
        s.furniture.iter().find(|f| f.kind == "bigscreen" && (f.x..f.x + 3).contains(&x) && (f.y - 1..=f.y).contains(&y)).map(|f| f.id)
    }
    pub fn screen_near(&self) -> Option<u32> {
        let Screen::World(s) = &self.screen else { return None };
        let p = s.players.get(&s.you)?;
        [(0, -1), (0, 1), (-1, 0), (1, 0)].iter().find_map(|(a, b)| s.furniture.iter().find(|f| f.kind == "bigscreen" && (f.x..f.x + 3).contains(&(p.x + a)) && f.y == p.y + b)).map(|f| f.id)
    }

    // ---- working them ----

    /// A lever or button at a tile that was clicked.
    pub fn lever_at(&self, x: i32, y: i32) -> Option<(u32, i32, i32)> {
        self.gadget_at(x, y).filter(|f| matches!(gadget(&f.kind), Some(Gadget::Lever | Gadget::Button))).map(|f| (f.id, f.x, f.y))
    }
    pub fn lever_near(&self) -> Option<u32> {
        let Screen::World(s) = &self.screen else { return None };
        let p = s.players.get(&s.you)?;
        s.furniture.iter().filter(|f| matches!(gadget(&f.kind), Some(Gadget::Lever | Gadget::Button)) && (f.x - p.x).abs() + (f.y - p.y).abs() == 1).map(|f| f.id).next()
    }
    /// Go there first if it is out of reach.
    pub fn work_lever(&mut self, (piece, x, y): (u32, i32, i32)) {
        let Screen::World(s) = &mut self.screen else { return };
        let Some((px, py)) = s.players.get(&s.you).map(|p| (p.x, p.y)) else { return };
        self.wired.toward = None;
        if (px - x).abs().max((py - y).abs()) <= 1 {
            s.path.clear();
            return self.send(C2S::Pull { piece });
        }
        s.path = route(s, x, y).into();
        if !s.path.is_empty() {
            self.wired.toward = Some(piece);
        }
    }
    /// Called again and again: have we got there?
    pub fn at_lever(&mut self) {
        let Some(piece) = self.wired.toward else { return };
        let Screen::World(s) = &self.screen else { return };
        let there = s.furniture.iter().find(|f| f.id == piece).zip(s.players.get(&s.you)).map(|(f, p)| (f.x - p.x).abs().max((f.y - p.y).abs()) <= 1);
        if there == Some(true) {
            self.wired.toward = None;
            self.send(C2S::Pull { piece });
        } else if there.is_none() || s.path.is_empty() {
            self.wired.toward = None;
        }
    }

    // ---- connecting them ----

    pub fn wires_wanted(&mut self) {
        self.wired.from = None;
        self.send(C2S::Wires);
        let any = matches!(&self.screen, Screen::World(s) if s.furniture.iter().any(|f| gadget(&f.kind).is_some()));
        if !any {
            self.say(pal::TITLE, "Put down a lever and a lamp or a gate first: F, under Standard.".into());
        }
    }
    pub fn wire_click(&mut self, x: i32, y: i32) {
        let Some((id, kind)) = self.gadget_at(x, y).map(|f| (f.id, f.kind.clone())) else {
            self.wired.from = None;
            return;
        };
        match self.wired.from {
            None => self.wired.from = Some(id),
            Some(f) if f == id => self.wired.from = None,
            Some(f) => {
                if gadget(&kind).is_some_and(|g| g.starts()) {
                    // it can only be a start
                    self.wired.from = Some(id);
                } else {
                    self.send(C2S::Link { from: f, to: id });
                }
            }
        }
    }
    /// Keys that change the chosen piece. Did one apply?
    pub fn wire_key(&mut self, c: char) -> bool {
        let Some((id, g)) = self.wired.from.and_then(|id| Some((id, self.gadget_of(id)?))) else { return false };
        let mut h = self.wired.hows.get(&id).cloned().unwrap_or_default();
        match c {
            'a' if !g.starts() => h.all = !h.all,
            'n' if !g.starts() => h.not = !h.not,
            's' if g == Gadget::Sounder => h.sound = (h.sound + 1) % SOUNDS.len() as u8,
            'r' if g == Gadget::Lever => h.back = !h.back,
            _ => return false,
        }
        if c == 's' {
            self.wires_msg(S2C::Rang { piece: id, sound: h.sound });
        }
        self.wired.hows.insert(id, h.clone());
        self.send(C2S::How { piece: id, how: h });
        true
    }
    fn gadget_of(&self, id: u32) -> Option<Gadget> {
        let Screen::World(s) = &self.screen else { return None };
        s.furniture.iter().find(|f| f.id == id).and_then(|f| gadget(&f.kind))
    }
    /// What the chosen piece does, and the keys that change it.
    pub fn wire_hint(&self) -> Vec<String> {
        let Some((id, g)) = self.wired.from.and_then(|id| Some((id, self.gadget_of(id)?))) else { return vec!["Click a lever, button or plate, then what it should work".into(), "Esc: back to the brush".into()] };
        let h = self.wired.hows.get(&id).cloned().unwrap_or_default();
        let mut v = vec![];
        if g.starts() {
            v.push("Now click what it should work".into());
        } else {
            v.push(format!("{} when {} of them {} on", if g == Gadget::Way { "Open" } else { "On" }, if h.all { "all" } else { "any" }, if h.all { "are" } else { "is" }) + if h.not { ", the other way round" } else { "" });
            v.push("A: any or all".into());
            v.push("N: other way round".into());
        }
        if g == Gadget::Sounder {
            v.push(format!("S: sound ({})", SOUNDS[(h.sound as usize).min(SOUNDS.len() - 1)]));
        }
        if g == Gadget::Lever {
            v.push(format!("R: falls back when the room is empty ({})", if h.back { "yes" } else { "no" }));
        }
        v
    }

    /// Lines between what is connected, with a head where they lead.
    pub fn draw_wires(&self, s: &Session, cx: i32, cy: i32) {
        const FROM: u32 = 0xf8f0a0;
        const ON: u32 = 0x40e870;
        const OFF: u32 = 0xf09040;
        let ui = &self.ui;
        let mid = |id: u32| s.furniture.iter().find(|f| f.id == id).map(|f| { let w = self.furnish.def(&f.kind).map_or(1, |d| d.w); (f.x * TS + w * TS / 2 - cx, f.y * TS + TS / 2 - cy) });
        for f in s.furniture.iter().filter(|f| gadget(&f.kind).is_some()) {
            let w = self.furnish.def(&f.kind).map_or(1, |d| d.w) * TS;
            let (x, y) = (f.x * TS - cx, f.y * TS - cy);
            let c = if self.wired.from == Some(f.id) { FROM } else if self.wired.lit.contains(&f.id) { ON } else { OFF };
            for (a, b, c2, d) in [(x, y, w, 2), (x, y + TS - 2, w, 2), (x, y, 2, TS), (x + w - 2, y, 2, TS)] {
                ui.fill(self.buf, c, a, b, c2, d);
            }
        }
        let line = |a: (i32, i32), b: (i32, i32), c: u32| {
            let n = (b.0 - a.0).abs().max((b.1 - a.1).abs()).max(1);
            for (wide, col) in [(5, 0x201810), (3, c)] {
                for i in (0..=n).step_by(2) {
                    let (x, y) = (a.0 + (b.0 - a.0) * i / n, a.1 + (b.1 - a.1) * i / n);
                    if self.in_view(x, y, 6, 6) {
                        ui.fill(self.buf, col, x - wide / 2, y - wide / 2, wide, wide);
                    }
                }
            }
        };
        for (f, t) in &self.wired.links {
            if let Some((a, b)) = mid(*f).zip(mid(*t)) {
                let c = if self.wired.lit.contains(f) { ON } else { OFF };
                line(a, b, c);
                ui.fill(self.buf, 0x201810, b.0 - 6, b.1 - 6, 12, 12);
                ui.fill(self.buf, c, b.0 - 4, b.1 - 4, 8, 8);
            }
        }
        if let Some(a) = self.wired.from.and_then(mid) {
            line(a, self.furnish.mouse, FROM);
        }
    }

    /// The parts of this land where we may build, or that we look after.
    pub fn draw_areas(&self, cx: i32, cy: i32) {
        for a in &self.wired.areas {
            let (x, y, w, h) = (a.x * TS - cx, a.y * TS - cy, a.w * TS, a.h * TS);
            if !self.in_view(x, y, w, h) {
                continue;
            }
            // dashes, so it can't be taken for a tool's outline
            let (x1, y1) = (x.max(-TS), y.max(-TS));
            let (x2, y2) = ((x + w).min(self.w + TS), (y + h).min(self.h + TS));
            for i in (x1 - x) / 16..=(x2 - x) / 16 {
                let (a, l) = (x + i * 16, 9.min(x + w - x - i * 16));
                for b in [y, y + h - 3] {
                    self.ui.fill(self.buf, 0x201810, a, b, l, 3);
                    self.ui.fill(self.buf, 0x60d0ff, a, b, l, 2);
                }
            }
            for i in (y1 - y) / 16..=(y2 - y) / 16 {
                let (b, l) = (y + i * 16, 9.min(h - i * 16));
                for a in [x, x + w - 3] {
                    self.ui.fill(self.buf, 0x201810, a, b, 3, l);
                    self.ui.fill(self.buf, 0x60d0ff, a, b, 2, l);
                }
            }
            let name = clean_text(&a.name, 20);
            let (tw, th) = (self.ui.text_w(&name) + 10, self.ui.ch as i32 + 4);
            let (lx, ly) = (x.max(4), y.max(72));
            if lx + tw < x + w && ly + th < y + h {
                self.ui.fill(self.buf, 0x1c3a50, lx, ly, tw, th);
                self.ui.text(self.buf, lx + 5, ly + 2, 0xc8f0ff, 0x1c3a50, &name);
            }
        }
    }
}
