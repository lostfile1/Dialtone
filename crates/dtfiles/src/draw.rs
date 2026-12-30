//! How it all looks.

use crate::act::{Do, MROW};
use crate::list::{day, human, MOST};
use crate::store::{is_mine, Spot, TABS_AT};
use crate::*;

impl Files {
    pub fn row_h(&self) -> i32 {
        self.ui.ch as i32 + 8
    }
    pub fn rows(&self) -> usize {
        ((self.h - self.list_top() - FOOT - 8) / self.row_h()).max(1) as usize
    }
    /// The first row of the drives.
    pub fn disks_at(&self) -> i32 {
        HEAD + 8 + self.places().len() as i32 * self.row_h() + self.ui.ch as i32 + 14
    }
    /// Where the list begins: in storage there are three parts to choose.
    pub fn list_top(&self) -> i32 {
        HEAD + if self.spot().is_some() { TABS } else { 0 }
    }
    /// The first row of the worlds with storage, below the drives.
    fn stores_at(&self) -> i32 {
        let d = self.disks.len() as i32;
        self.disks_at() + if d > 0 { d * self.row_h() + self.ui.ch as i32 + 14 } else { 0 }
    }
    /// The world at a height at the left.
    pub fn store_at(&self, y: i32) -> Option<Spot> {
        let i = usize::try_from((y - self.stores_at()).div_euclid(self.row_h())).ok()?;
        self.stores.get(i).map(|s| Spot::root(&s.0))
    }
    /// Which place, what it says, where it begins and how wide it is.
    pub fn tabs(&self) -> Vec<(usize, String, i32, i32)> {
        let mut x = SIDE;
        let new = self.how_many_new();
        let shelves = self.has_shelves() || self.spot().is_some_and(|s| s.tab() == 4);
        TABS_AT.iter().enumerate().take(if shelves { 5 } else { 4 }).map(|(i, t)| {
            let t = if i == 3 && new > 0 { format!("{t} ({new})") } else { t.to_string() };
            let bw = self.ui.text_w(&t) + 16;
            x += bw + 3;
            (i, t, x - bw - 3, bw)
        }).collect()
    }
    pub fn click_tabs(&mut self, x: i32) {
        let Some(t) = self.tabs().into_iter().find(|t| (t.2..t.2 + t.3).contains(&x)) else { return };
        if let Some(a) = self.spot().map(|s| s.addr.clone()) {
            self.go_store(Spot::in_tab(&a, t.0));
        }
    }
    fn cols(&self, px: i32) -> usize {
        (px / self.ui.cw as i32).max(0) as usize
    }

    fn icon(&self, x: i32, y: i32, dir: bool) {
        let (ui, b) = (&self.ui, self.buf);
        if dir {
            ui.fill(b, pal::DARK, x, y + 2, 16, 11);
            ui.fill(b, pal::DARK, x, y, 8, 3);
            ui.fill(b, ui.theme.accent, x + 1, y + 3, 14, 9);
            ui.fill(b, ui.theme.accent, x + 1, y + 1, 6, 2);
            ui.fill(b, pal::WHITE, x + 1, y + 3, 14, 1);
        } else {
            ui.fill(b, pal::DARK, x + 2, y, 12, 14);
            ui.fill(b, pal::WHITE, x + 3, y + 1, 10, 12);
            for l in 0..3 {
                ui.fill(b, pal::SHADE, x + 5, y + 4 + l * 3, 6, 1);
            }
        }
    }
    /// Two heads by the picture of what others can see.
    fn people(&self, x: i32, y: i32) {
        let ink = pal::ACCENT;
        for dx in [0, 5] {
            self.ui.fill(self.buf, pal::DARK, x + dx, y, 4, 4);
            self.ui.fill(self.buf, pal::DARK, x + dx - 1, y + 4, 6, 5);
            self.ui.fill(self.buf, ink, x + dx + 1, y + 1, 2, 2);
            self.ui.fill(self.buf, ink, x + dx, y + 5, 4, 3);
        }
    }
    /// A frame round what would take what is being dragged.
    fn ring(&self, x: i32, y: i32, w: i32, h: i32) {
        for (a, b, c, d) in [(x, y, w, 2), (x, y + h - 2, w, 2), (x, y, 2, h), (x + w - 2, y, 2, h)] {
            self.ui.fill(self.buf, pal::ACCENT, a, b, c, d);
        }
    }

    fn draw_side(&self, land: Option<&Where>) {
        let (ui, b, ch, rh) = (&self.ui, self.buf, self.ui.ch as i32, self.row_h());
        let row = |y: i32, t: &str, on: bool, room: i32| {
            let (fg, bg) = if on { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::FACE) };
            if y + rh < self.h - FOOT {
                ui.fill(b, bg, 6, y, SIDE - 10, rh);
                ui.text(b, 14, y + 4, fg, bg, &Ui::cut(t, self.cols(room)));
            }
            (fg, bg)
        };
        // the most particular place that this folder is in
        let places = self.places();
        let inside = |p: &Path| self.dir().is_some_and(|d| d.starts_with(p));
        let disk = self.disks.iter().position(|d| d.at.as_ref().is_some_and(|a| inside(a)));
        let here = match &self.at {
            Where::Trash => places.iter().position(|p| p.1 == Where::Trash),
            Where::Stored(_) => None,
            _ if disk.is_some() => None,
            _ => places.iter().enumerate().filter_map(|(i, p)| match &p.1 { Where::Folder(p) if inside(p) => Some((i, p.components().count())), _ => None }).max_by_key(|p| p.1).map(|p| p.0),
        };
        for (i, (n, w)) in places.iter().enumerate() {
            let y = HEAD + 4 + i as i32 * rh;
            row(y, n, here == Some(i), SIDE - 26);
            if land == Some(w) && *w != self.at {
                self.ring(6, y, SIDE - 10, rh);
            }
        }
        if !self.stores.is_empty() {
            let top = self.stores_at();
            if top < self.h - FOOT {
                ui.text(b, 14, top - ch - 4, pal::SHADE, pal::FACE, "Storage");
            }
            for (i, s) in self.stores.iter().enumerate() {
                let y = top + i as i32 * rh;
                let there = Where::Stored(Spot::root(&s.0));
                row(y, &s.1, self.spot().is_some_and(|x| x.addr == s.0), SIDE - 26);
                if land == Some(&there) && there != self.at && y + rh < self.h - FOOT {
                    self.ring(6, y, SIDE - 10, rh);
                }
            }
        }
        if self.disks.is_empty() {
            return;
        }
        let top = self.disks_at();
        ui.text(b, 14, top - ch - 4, pal::SHADE, pal::FACE, "Drives");
        for (i, d) in self.disks.iter().enumerate() {
            let y = top + i as i32 * rh;
            let (fg, bg) = row(y, &d.name, disk == Some(i), SIDE - 50);
            if d.at.is_some() && y + rh < self.h - FOOT {
                // the sign for taking it out
                let (ink, x, y) = (ui.theme.words(fg, bg).0, SIDE - 22, y + (rh - 10) / 2);
                for k in 0..5 {
                    ui.fill(b, ink, x + 4 - k, y + k, 2 * k + 2, 1);
                }
                ui.fill(b, ink, x, y + 7, 10, 2);
            }
            if d.at.is_some() && land == d.at.clone().map(Where::Folder).as_ref() {
                self.ring(6, y, SIDE - 10, rh);
            }
        }
    }

    pub fn draw(&self) {
        let (ui, b, w, h) = (&self.ui, self.buf, self.w, self.h);
        let ch = ui.ch as i32;
        ui.fill(b, pal::FACE, 0, 0, w, h);
        // where we are, or what is looked for
        ui.button(b, 6, 5, 40, HEAD - 10, "Up", false);
        ui.button(b, w - 134, 5, 62, HEAD - 10, "Search", self.find.is_some());
        ui.button(b, w - 68, 5, 62, HEAD - 10, "Menu", self.menu.is_some());
        let field = w - 52 - 140;
        ui.bevel(b, 52, 5, field, HEAD - 10, false, pal::FIELD);
        let (line, ink) = match &self.find {
            Some(f) if f.text.is_empty() && !f.typing => ("Search...".to_string(), pal::SHADE),
            Some(f) => (format!("Search: {}{}", f.text, if f.typing { "_" } else { "" }), pal::BLACK),
            None => (self.shown(), pal::BLACK),
        };
        let room = self.cols(field - 12).max(4);
        let line: String = line.chars().skip(line.chars().count().saturating_sub(room)).collect();
        ui.text(b, 58, 5 + (HEAD - 10 - ch) / 2, ink, pal::FIELD, &line);

        let land = self.coming.as_ref().and_then(|c| self.landing(c.at.0, c.at.1));
        self.draw_side(land.as_ref());
        let (lx, lw) = (SIDE, w - 6 - SIDE);
        let top = self.list_top();
        if let Some(s) = self.spot() {
            for (i, t, x, bw) in self.tabs() {
                ui.button(b, x, HEAD, bw, TABS - 4, &t, s.tab() == i);
                if land.is_some() && land == Some(Where::Stored(Spot::in_tab(&s.addr, i))) {
                    self.ring(x, HEAD, bw, TABS - 4);
                }
            }
        }
        ui.bevel(b, lx, top, lw, h - top - FOOT, false, pal::PAPER);
        let rh = self.row_h();
        // dates only where there is room for them
        let dates = lw > 420;
        let date_w = if dates { 13 * ui.cw as i32 + 10 } else { 0 };
        let size_w = 9 * ui.cw as i32;
        let cut = self.clip.as_ref().filter(|c| c.0).map(|c| &c.1);
        for (row, (i, e)) in self.entries.iter().enumerate().skip(self.top).take(self.rows()).enumerate() {
            let y = top + 4 + row as i32 * rh;
            let on = self.marked.contains(&e.path);
            let (mut fg, bg) = if on { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::PAPER) };
            if on {
                ui.fill(b, bg, lx + 2, y, lw - 4, rh);
            }
            // what was cut is paler until it is pasted
            if !on && cut.is_some_and(|c| c.contains(&e.path)) {
                fg = pal::SHADE;
            }
            self.icon(lx + 8, y + (rh - 14) / 2, e.dir);
            let k = e.kept.as_deref().filter(|_| is_mine(e));
            // elsewhere the place says it
            if k.is_some_and(|k| !k.with.is_empty()) && self.spot().is_some_and(|s| s.tab() == 0) {
                self.people(lx + 16, y + (rh - 14) / 2 + 6);
            }
            let end = lx + lw - 10;
            if let Some(ed) = self.edit.as_ref().filter(|ed| ed.path == e.path) {
                let fw = end - lx - 28;
                ui.bevel(b, lx + 28, y, fw, rh, false, pal::FIELD);
                let room = self.cols(fw - 14);
                let from = (ed.at + 1).saturating_sub(room);
                let x0 = lx + 34;
                for (k, c) in ed.text.iter().enumerate().skip(from).take(room) {
                    let lit = ed.fresh.is_some_and(|n| k < n);
                    let (f, g) = if lit { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::FIELD) };
                    ui.text(b, x0 + (k - from) as i32 * ui.cw as i32, y + 4, f, g, &c.to_string());
                }
                ui.fill(b, pal::HOT, x0 + (ed.at - from) as i32 * ui.cw as i32 - 1, y + 3, 2, rh - 6);
                continue;
            }
            let size = match k {
                Some(k) if !k.whole() => format!("{}% in", k.got),
                _ if e.dir => String::new(),
                _ => human(e.size),
            };
            ui.text(b, end - ui.text_w(&size), y + 4, fg, bg, &size);
            if dates {
                let t = match &e.item {
                    Some(i) => list::day_of(&i.when),
                    None => day(e.when),
                };
                ui.text(b, end - size_w - date_w, y + 4, if on { fg } else { pal::SHADE }, bg, &t);
            }
            let from_w = if e.from.is_empty() { 0 } else { 11 * ui.cw as i32 };
            if from_w > 0 {
                ui.text(b, end - size_w - date_w - from_w, y + 4, if on { fg } else { pal::SHADE }, bg, &Ui::cut(&e.from, 10));
            }
            if self.is_new(e) {
                // not looked at yet
                ui.fill(b, pal::HOT, lx + 3, y + rh / 2 - 3, 4, 6);
            }
            ui.text(b, lx + 32, y + 4, fg, bg, &Ui::cut(&e.name, self.cols(end - size_w - date_w - from_w - lx - 44).max(4)));
            if land.is_some() && e.dir && (land == Some(Where::Folder(e.path.clone())) || land == self.spot_in(e).map(Where::Stored)) {
                self.ring(lx + 2, y, lw - 4, rh);
            }
            let _ = i;
        }
        if land.is_some() && land.as_ref() == Some(&self.at) {
            self.ring(lx, top, lw, h - top - FOOT);
        }
        if self.entries.is_empty() {
            let t = match (&self.at, &self.find) {
                (_, Some(Find { hunt: Some(x), .. })) => if x.over { "Nothing has that in its name." } else { "Searching..." },
                (Where::Trash, _) => "The Trash is empty.",
                (Where::Stored(_), _) => self.store_empty(),
                _ => "This folder is empty.",
            };
            for (i, l) in dtui::wrap(t, self.cols(lw - 28).max(8)).iter().enumerate() {
                ui.text(b, lx + 14, top + 12 + i as i32 * (ch + 4), pal::SHADE, pal::PAPER, l);
            }
        }
        // how much there is besides what is seen
        let (n, fits) = (self.entries.len() as i32, self.rows() as i32);
        if n > fits {
            let lh = h - top - FOOT - 6;
            let tall = (lh * fits / n).max(8);
            ui.fill(b, pal::SHADE, lx + lw - 6, top + 3 + (lh - tall) * self.top as i32 / (n - fits), 3, tall);
        }
        self.draw_foot();
        self.draw_dialog();
        let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
    }

    fn draw_foot(&self) {
        let (ui, b, w, h, ch) = (&self.ui, self.buf, self.w, self.h, self.ui.ch as i32);
        let y = h - FOOT + (FOOT - ch) / 2;
        if let Some(j) = &self.job {
            let asks = self.note.starts_with("Still");
            let part = if j.now.total > 0 { (j.now.done.min(j.now.total) * 100 / j.now.total) as i32 } else { 0 };
            ui.button(b, w - 76, h - FOOT + 2, 70, FOOT - 4, "Stop", false);
            let bw = 150;
            let x = w - 84 - bw;
            if j.now.total > 0 && !asks {
                ui.bevel(b, x, h - FOOT + 6, bw, FOOT - 12, false, pal::PAPER);
                ui.fill(b, ui.theme.title, x + 2, h - FOOT + 8, (bw - 4) * part / 100, FOOT - 16);
            }
            let t = if asks { self.note.clone() } else if j.now.total > 0 { format!("{} of {}  {}", human(j.now.done), human(j.now.total), j.now.name) } else { j.now.name.clone() };
            ui.text(b, 10, y, pal::BLACK, pal::FACE, &Ui::cut(&t, self.cols(if asks { w - 96 } else { x - 18 })));
            return;
        }
        let t = if !self.note.is_empty() {
            self.note.clone()
        } else {
            let v = self.chosen();
            let many = |n: usize| format!("{n} item{}", if n == 1 { "" } else { "s" });
            match &v[..] {
                [e] if self.spot().is_some() => self.store_note(e).unwrap_or_default(),
                [] if self.spot().is_some() && self.trouble.is_some() && self.shelf().is_some() => format!("As it was before. {}.", self.trouble.as_deref().unwrap_or_default()),
                [e] if e.item.is_some() => format!("Was in {}", e.item.as_ref().and_then(|i| i.from.parent()).map(short).unwrap_or_default()),
                [] | [_] => match self.find.as_ref().and_then(|f| f.hunt.as_ref()) {
                    Some(_) if self.entries.len() >= MOST => format!("The first {MOST}. Type more to find less."),
                    Some(x) => format!("{} found{}", self.entries.len(), if x.over { "" } else { ", still looking" }),
                    None if self.spot().is_some() && !self.room_text().is_empty() => format!("{}. You use {}.", many(self.entries.len()), self.room_text()),
                    None => many(self.entries.len()),
                },
                v => {
                    let size: u64 = v.iter().filter(|e| !e.dir).map(|e| e.size).sum();
                    format!("{} of {} chosen{}", v.len(), self.entries.len(), if size > 0 { format!(", {}", human(size)) } else { String::new() })
                }
            }
        };
        ui.text(b, 10, y, pal::BLACK, pal::FACE, &Ui::cut(&t, self.cols(w - 20)));
    }

    pub fn draw_menu(&self) {
        let Some(m) = &self.menu else { return };
        let (ui, d, ch) = (&self.ui, m.win, self.ui.ch as i32);
        ui.bevel(d, 0, 0, m.w, m.h, true, pal::FACE);
        let mut y = 4;
        for (i, (t, key, what)) in m.rows.iter().enumerate() {
            if *what == Do::Line {
                ui.fill(d, pal::SHADE, 8, y + 3, m.w - 16, 1);
                ui.fill(d, pal::LIGHT, 8, y + 4, m.w - 16, 1);
                y += 8;
                continue;
            }
            let on = m.hot == Some(i);
            let (fg, bg) = if on { (pal::WHITE, pal::TITLE) } else { (pal::BLACK, pal::FACE) };
            ui.fill(d, bg, 4, y, m.w - 8, MROW);
            ui.text(d, 14, y + (MROW - ch) / 2, fg, bg, &Ui::cut(t, self.cols(m.w - 30 - ui.text_w(key))));
            ui.text(d, m.w - 12 - ui.text_w(key), y + (MROW - ch) / 2, if on { fg } else { pal::SHADE }, bg, key);
            y += MROW;
        }
    }

    /// The box of a question: where it is, and how large.
    fn dialog_box(&self) -> (i32, i32, i32, i32, Vec<String>) {
        let Some(q) = &self.dialog else { return Default::default() };
        let w = (self.w - 40).min(460);
        let lines = dtui::wrap(&q.text(), self.cols(w - 32));
        let ch = self.ui.ch as i32;
        let tick = if matches!(q, Dialog::Clash(..)) { 26 } else { 0 };
        let h = 20 + lines.len() as i32 * (ch + 3) + tick + 48;
        ((self.w - w) / 2, ((self.h - h) / 2).max(4), w, h, lines)
    }
    /// Where its buttons are, and what is ticked for all.
    #[allow(clippy::type_complexity)]
    pub fn dialog_places(&self) -> (Vec<(i32, i32, i32, i32)>, Option<(i32, i32)>) {
        let Some(q) = &self.dialog else { return (vec![], None) };
        let (x, y, w, h, _) = self.dialog_box();
        let b = q.buttons();
        let bw = (w - 32 - 8 * (b.len() as i32 - 1)) / b.len() as i32;
        let bw = bw.min(120);
        ((0..b.len() as i32).map(|i| (x + 16 + i * (bw + 8), y + h - 40, bw, 28)).collect(), matches!(q, Dialog::Clash(..)).then_some((x + 16, y + h - 68)))
    }
    fn draw_dialog(&self) {
        if matches!(self.dialog, Some(Dialog::Share(_))) {
            return self.draw_share();
        }
        let Some(q) = &self.dialog else { return };
        let (ui, b, ch) = (&self.ui, self.buf, self.ui.ch as i32);
        let (x, y, w, h, lines) = self.dialog_box();
        ui.fill(b, pal::DARK, x + 4, y + 4, w, h);
        ui.bevel(b, x, y, w, h, true, pal::FACE);
        for (i, l) in lines.iter().enumerate() {
            ui.text(b, x + 16, y + 14 + i as i32 * (ch + 3), pal::BLACK, pal::FACE, l);
        }
        let (boxes, tick) = self.dialog_places();
        for (i, ((bx, by, bw, bh), t)) in boxes.into_iter().zip(q.buttons()).enumerate() {
            ui.button(b, bx, by, bw, bh, t, false);
            if i == q.hot() {
                ui.fill(b, pal::ACCENT, bx + 4, by + bh - 5, bw - 8, 2);
            }
        }
        if let (Some((tx, ty)), Dialog::Clash(_, _, all, _)) = (tick, q) {
            ui.bevel(b, tx, ty, 16, 16, false, pal::FIELD);
            if *all {
                ui.fill(b, pal::BLACK, tx + 4, ty + 4, 8, 8);
            }
            ui.text(b, tx + 24, ty + (16 - ch) / 2, pal::BLACK, pal::FACE, "The same for all that follow");
        }
    }
}
