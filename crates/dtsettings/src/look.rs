//! Themes, backgrounds, pointers and windows.

use crate::*;
use dtui::{BARS, THEMES};
use dtwall::cursor::{self, Which};
use dtwall::{Fit, Wall, FITS};

/// tiles: six across
const TW: i32 = 118;
const TH: i32 = 88;
const STEP_X: i32 = TW + 5;
const STEP_Y: i32 = TH + 6;
const PIC: (i32, i32) = (TW - 8, TH - 24);
/// pointers: five across
const CW: i32 = 143;
const CH: i32 = 70;
const OWN_Y: i32 = TOP + 20 + 3 * STEP_Y + 34;
const WALL_Y: i32 = TOP + 20 + 3 * STEP_Y + 12;

/// a title bar to choose, and the rows of buttons below
const BAR_H: i32 = 33;
const OPTS: i32 = TOP + 20 + 5 * BAR_H + 8;
const OPT_H: i32 = 58;
const X_OPT: i32 = M + 320;

fn at(i: usize, y0: i32) -> (i32, i32) {
    (M + i as i32 % 6 * STEP_X, y0 + i as i32 / 6 * STEP_Y)
}
fn which(x: i32, y: i32, y0: i32, n: usize) -> Option<usize> {
    let (a, b) = ((x - M).div_euclid(STEP_X), (y - y0).div_euclid(STEP_Y));
    let i = b * 6 + a;
    (x >= M && y >= y0 && a < 6 && (x - M) % STEP_X < TW && (y - y0) % STEP_Y < TH && (i as usize) < n).then_some(i as usize)
}
/// The two buttons over the tiles.
const GW: i32 = 100;
fn group_at(x: i32, y: i32) -> Option<bool> {
    ((TOP - 8..TOP + 16).contains(&y) && (W - M - 2 * GW..W - M).contains(&x)).then_some(x >= W - M - GW)
}
fn cursors() -> PathBuf {
    dtui::home().join("Dialtone").join("Cursors")
}
/// Where those of one's own point, by the name of the file.
fn points() -> HashMap<String, (usize, usize)> {
    std::fs::read_to_string(cursors().join(".points")).unwrap_or_default().lines().filter_map(|l| {
        let (p, n) = l.split_once(' ')?;
        let (x, y) = p.split_once(',')?;
        Some((n.to_string(), (x.parse().ok()?, y.parse().ok()?)))
    }).collect()
}
fn own_cursors() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(cursors()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) && cursor::is_cursor(p)).collect();
    v.sort();
    v.truncate(100);
    v
}
fn name(p: &std::path::Path) -> String {
    p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

impl App {
    // ---- themes ----

    /// A small desktop in the colours of a theme.
    fn mini(&self, x: i32, y: i32, w: i32, h: i32, t: &Theme) {
        let (ui, b) = (&self.ui, self.buf);
        ui.fill(b, pal::DARK, x, y, w, h);
        let (x, y, w, h) = (x + 1, y + 1, w - 2, h - 2);
        ui.fill(b, t.desk, x, y, w, h);
        let (px, py, pw, ph) = (x + w / 6, y + 5, w * 2 / 3, h - 18);
        ui.fill(b, t.shade, px + 1, py + 1, pw, ph);
        ui.fill(b, t.light, px - 1, py - 1, pw, ph);
        ui.fill(b, t.face, px, py, pw, ph);
        ui.fill(b, t.title, px + 1, py + 1, pw - 2, 6);
        for k in 0..4 {
            ui.fill(b, t.title2, px + pw - 14 + k * 3, py + 1, 1 + k / 2, 6);
        }
        ui.fill(b, t.accent, px + 1, py + 7, pw - 2, 1);
        ui.fill(b, t.paper, px + 3, py + 10, pw - 6, ph - 13);
        for (k, l) in [pw - 22, pw - 14, pw - 30].iter().enumerate() {
            if 12 + k as i32 * 4 < ph - 5 {
                ui.fill(b, t.ink, px + 6, py + 13 + k as i32 * 4, *l, 1);
            }
        }
        ui.fill(b, t.hot, px + pw - 9, py + 13, 3, 3);
        ui.fill(b, t.face, x, y + h - 7, w, 7);
        ui.fill(b, t.light, x, y + h - 7, w, 1);
        ui.fill(b, t.title2, x + 3, y + h - 5, 4, 3);
        ui.fill(b, t.ink, x + w - 14, y + h - 4, 9, 1);
    }
    /// Which group of tiles is shown: what was clicked, or where the one in
    /// use is.
    fn themes_for_a_season(&self) -> bool {
        self.season.0.unwrap_or_else(|| THEMES[dtui::SEASONAL..].iter().any(|t| t.0 == self.theme))
    }
    fn group(&self) -> &'static [(&'static str, &'static str, [u32; 8])] {
        if self.themes_for_a_season() { &THEMES[dtui::SEASONAL..] } else { &THEMES[..dtui::SEASONAL] }
    }
    fn walls(&self) -> Vec<(Wall, &'static str)> {
        let s = self.season.1.unwrap_or_else(|| Wall::load().seasonal());
        Wall::all().into_iter().filter(|w| w.0.seasonal() == s).collect()
    }
    fn groups(&self, season: bool) {
        for (i, n) in ["All year", "Seasons"].iter().enumerate() {
            self.ui.button(self.buf, W - M - (2 - i as i32) * GW, TOP - 8, GW - 4, 24, n, (i == 1) == season);
        }
    }
    pub fn draw_themes(&self) {
        self.words(M, TOP, "Themes");
        self.groups(self.themes_for_a_season());
        for (i, (id, n, c)) in self.group().iter().enumerate() {
            let (x, y) = at(i, TOP + 20);
            self.tile(x, y, TW, TH, n, *id == self.theme);
            self.mini(x + 4, y + 4, PIC.0, PIC.1, &Theme::of(c));
        }
        self.words(M, OWN_Y - 20, "Your own");
        self.ui.button(self.buf, W - M - 222, OWN_Y - 28, 222, 24, "Change these colours...", false);
        let first = self.first(self.own.len());
        for (k, n) in self.own.iter().skip(first).take(6).enumerate() {
            let (x, y) = at(k, OWN_Y);
            let id = format!("own:{n}");
            self.tile(x, y, TW, TH, n, id == self.theme);
            if let Some(t) = Theme::named(&id) {
                self.mini(x + 4, y + 4, PIC.0, PIC.1, &t);
            }
        }
        let t = if self.own.is_empty() { "None yet. \"Change these colours\" starts one from the theme you have now. Themes others send you go in Dialtone/Themes in your home folder." } else if self.own.len() > 6 { "They are in Dialtone/Themes, one file each, to give to others. The wheel shows more." } else { "They are in Dialtone/Themes, one file each, to give to others." };
        self.faint(M, OWN_Y + if self.own.is_empty() { 4 } else { STEP_Y + 2 }, t, 3);
    }
    /// The first to show of `n`, six at a time.
    fn first(&self, n: usize) -> usize {
        self.top.min(n.div_ceil(6).saturating_sub(1)) * 6
    }
    pub fn click_themes(&mut self, x: i32, y: i32) {
        if let Some(s) = group_at(x, y) {
            self.season.0 = Some(s);
            return;
        }
        if (OWN_Y - 28..OWN_Y - 4).contains(&y) && x >= W - M - 222 {
            self.page = Page::Colours;
            return;
        }
        let id = if let Some(i) = which(x, y, TOP + 20, self.group().len()) {
            self.group()[i].0.to_string()
        } else if let Some(n) = which(x, y, OWN_Y, 6).and_then(|i| self.own.get(self.first(self.own.len()) + i)) {
            format!("own:{n}")
        } else {
            return;
        };
        dtui::set_setting("theme", &id);
        self.done();
    }
    pub fn key_themes(&mut self, k: Key) {
        let all: Vec<String> = THEMES.iter().map(|t| t.0.to_string()).chain(self.own.iter().map(|n| format!("own:{n}"))).collect();
        let i = all.iter().position(|t| *t == self.theme).unwrap_or(0) as i32;
        let to = i + match k { Key::Left => -1, Key::Right => 1, Key::Up => -6, Key::Down => 6, _ => return };
        if let Some(t) = all.get(to.max(0) as usize) {
            dtui::set_setting("theme", t);
            self.season.0 = None;
            self.top = (to.max(0) as usize).saturating_sub(THEMES.len()) / 6;
            self.done();
        }
    }

    // ---- background ----

    /// Pictures of the backgrounds, made once for each set of colours.
    pub fn make_thumbs(&mut self) {
        if self.page != Page::Background || self.choose.is_some() {
            return;
        }
        let (w, h) = (PIC.0 as usize, PIC.1 as usize);
        for (wall, n) in Wall::all() {
            if !self.thumbs.contains_key(n) {
                let px = wall.draw(w, h, &self.ui.theme).unwrap_or_default();
                self.thumbs.insert(n.into(), px);
            }
        }
        if let Some((p, fit)) = self.picture() {
            // one at a time is kept, since they can be big
            let k = format!("file {} {fit:?} {}", p.display(), self.ui.theme.desk);
            if !self.thumbs.contains_key(&k) {
                self.thumbs.retain(|k, _| !k.starts_with("file "));
                let (sw, sh) = (self.ui.main().w as usize, self.ui.main().h as usize);
                let px = match Wall::Picture(p, fit).draw(sw, sh, &self.ui.theme) {
                    Ok(px) => dtwall::place(&dtwall::Image { w: sw, h: sh, px }, 160, 100, Fit::Whole, self.ui.theme.show(pal::DARK)),
                    Err(e) => {
                        self.said = format!("Not shown: {e}.");
                        vec![]
                    }
                };
                self.thumbs.insert(k, px);
            }
        }
    }
    /// The picture last used, whether or not it is up now.
    fn picture(&self) -> Option<(PathBuf, Fit)> {
        let fit = dtui::setting("wallfit").unwrap_or_default();
        dtui::setting("wallfile").filter(|f| !f.is_empty()).map(|f| (f.into(), FITS.iter().find(|x| x.0 == fit).map_or(Fit::Fill, |x| x.2)))
    }
    pub fn draw_walls(&self) {
        let (ui, b) = (&self.ui, self.buf);
        let now = Wall::load();
        let all = self.walls();
        let season = all.first().is_some_and(|w| w.0.seasonal());
        self.words(M, TOP, if season { "For a time of the year" } else { "Drawn in the colours of your theme" });
        self.groups(season);
        for (i, (wall, n)) in all.iter().enumerate() {
            let (x, y) = at(i, TOP + 20);
            self.tile(x, y, TW, TH, n, *wall == now);
            if let Some(px) = self.thumbs.get(*n) {
                ui.fill(b, pal::DARK, x + 3, y + 3, PIC.0 + 2, PIC.1 + 2);
                ui.picture(b, x + 4, y + 4, PIC.0 as usize, px);
            }
        }
        let y = WALL_Y;
        self.words(M, y, "A picture of your own");
        let on = matches!(now, Wall::Picture(..));
        ui.bevel(b, M, y + 20, 168, 108, !on, if on { pal::PAPER } else { pal::FACE });
        let pic = self.picture();
        let x = M + 184;
        match self.thumbs.iter().find(|(k, px)| k.starts_with("file ") && !px.is_empty()) {
            Some((_, px)) => ui.picture(b, M + 4, y + 24, 160, px),
            None => ui.text(b, M + 40, y + 66, pal::SHADE, if on { pal::PAPER } else { pal::FACE }, "None yet"),
        }
        ui.button(b, x, y + 20, 190, 28, "Choose a picture...", false);
        if let Some((p, fit)) = pic {
            ui.button(b, x + 196, y + 20, 130, 28, if on { "In use" } else { "Use this one" }, on);
            let room = ((W - x - M) / ui.cw as i32) as usize;
            ui.text(b, x, y + 58, pal::BLACK, pal::FACE, &dtui::Ui::cut(&name(&p), room));
            let i = FITS.iter().position(|f| f.2 == fit).unwrap_or(0);
            self.row(x, y + 80, 84, &FITS.map(|f| f.1), i);
        }
        self.faint(x, y + if self.picture().is_some() { 114 } else { 60 }, if self.picture().is_some() { "In Files: right-click a picture." } else { "PNG, JPEG or WebP. In Files, right-click a picture." }, 2);
    }
    pub fn click_walls(&mut self, x: i32, y: i32) {
        if let Some(s) = group_at(x, y) {
            self.season.1 = Some(s);
            return;
        }
        if let Some(i) = which(x, y, TOP + 20, self.walls().len()) {
            self.walls()[i].0.keep();
            return self.done();
        }
        let (px, py) = (M + 184, WALL_Y);
        if (py + 20..py + 48).contains(&y) && (px..px + 190).contains(&x) {
            self.choose = Some(Choose::new("Choose a picture for the background", dtwall::is_picture, "Pictures", AREA));
            return;
        }
        let Some((p, fit)) = self.picture() else { return };
        if let Some(i) = self.hit(x, y, px, py + 80, 84, FITS.len()) {
            Wall::Picture(p, FITS[i].2).keep();
            self.done();
        } else if (py + 20..py + 48).contains(&y) && (px + 196..px + 326).contains(&x) || (M..M + 168).contains(&x) && (py + 20..py + 128).contains(&y) {
            self.take_picture_as(p, fit);
        }
    }
    pub fn take_picture(&mut self, p: PathBuf) {
        let fit = self.picture().map_or(Fit::Fill, |p| p.1);
        self.take_picture_as(p, fit);
    }
    fn take_picture_as(&mut self, p: PathBuf, fit: Fit) {
        match dtwall::open(&p) {
            Ok(_) => {
                Wall::Picture(p, fit).keep();
                self.done();
            }
            Err(e) => self.said = format!("Not used: {e}."),
        }
    }

    // ---- pointer ----

    fn all_cursors(&self) -> Vec<(Which, String)> {
        let pts = points();
        let mut v: Vec<(Which, String)> = cursor::OURS.iter().enumerate().map(|(i, o)| (Which::Ours(i), o.1.to_string())).collect();
        v.extend(own_cursors().into_iter().map(|p| {
            let hot = p.file_name().and_then(|n| pts.get(&*n.to_string_lossy())).copied();
            let n = name(&p);
            (Which::Own(p, hot), n)
        }));
        v
    }
    /// A pointer as it is at this moment. Those that were read are kept, so
    /// that ones that move needn't be read for every step.
    fn look_of(&self, w: &Which) -> Option<cursor::Cursor> {
        let mut had = self.pointers.borrow_mut();
        if !had.iter().any(|(k, _)| k == w) {
            had.push((w.clone(), w.open(&self.ui.theme).ok()));
        }
        let c = had.iter().find(|(k, _)| k == w)?.1.as_ref()?;
        if c.moves() {
            self.moving.set(true);
        }
        Some(c.at(self.began.elapsed().as_millis() as u64))
    }
    fn same(a: &Which, b: &Which) -> bool {
        match (a, b) {
            (Which::Own(p, _), Which::Own(q, _)) => p == q,
            _ => a == b,
        }
    }
    /// The row of pointers shown first; three fit.
    fn cur_top(&self, n: usize) -> usize {
        self.top.min(n.div_ceil(5).saturating_sub(3))
    }
    pub fn draw_cursors(&self) {
        let (ui, b) = (&self.ui, self.buf);
        let (now, size) = cursor::chosen();
        let all = self.all_cursors();
        self.words(M, TOP, "The pointer, on the whole desktop");
        let first = self.cur_top(all.len()) * 5;
        for (k, (c, n)) in all.iter().skip(first).take(15).enumerate() {
            let (x, y) = (M + k as i32 % 5 * (CW + 5), TOP + 20 + k as i32 / 5 * (CH + 6));
            self.tile(x, y, CW, CH, n, Self::same(c, &now));
            ui.fill(b, ui.theme.desk, x + 4, y + 4, CW - 8, CH - 24);
            if let Some(c) = self.look_of(c) {
                let c = if c.h <= 24 { c.bigger(2) } else { c };
                let i = c.on(ui.theme.desk);
                // the biggest are cut off at the edge
                let (w, h) = (i.w.min(CW as usize - 8), i.h.min(CH as usize - 24));
                let px: Vec<u32> = (0..w * h).map(|p| i.px[p / w * i.w + p % w]).collect();
                ui.picture(b, x + (CW - w as i32) / 2, y + 4 + (CH - 24 - h as i32) / 2, w, &px);
            }
        }
        let y = TOP + 20 + 3 * (CH + 6) + 8;
        self.words(M, y, "Size");
        self.row(M, y + 20, 90, &["Normal", "Large", "Huge"], size - 1);
        ui.button(b, W - M - 210, y + 20, 210, 26, "Add your own...", false);
        if let Which::Own(..) = &now {
            if let Some(c) = self.look_of(&now) {
                let (x0, y0, k) = self.big(&c);
                let side = (c.w * k) as i32;
                ui.bevel(b, x0 - 3, y0 - 3, side + 6, (c.h * k) as i32 + 6, false, pal::PAPER);
                let i = Cursor2::grown(&c, k, ui.theme.show(pal::PAPER));
                ui.picture(b, x0, y0, c.w * k, &i);
                let (hx, hy) = (x0 + (c.hot.0 * k + k / 2) as i32, y0 + (c.hot.1 * k + k / 2) as i32);
                for (dx, dy, w, h) in [(-9, 0, 7, 1), (3, 0, 7, 1), (0, -9, 1, 7), (0, 3, 1, 7)] {
                    ui.fill(b, pal::HOT, hx + dx, hy + dy, w, h);
                }
                let tx = x0 + 150;
                self.words(tx, y0, "Click it where it should point.");
                ui.button(b, tx, y0 + 28, 200, 26, "Take it off the list", false);
                self.faint(tx, y0 + 62, "It is kept in Dialtone/Cursors in your home folder.", 2);
            }
        } else {
            self.faint(M, y + 60, "Your own can be a PNG picture with a clear background, a .cur or .ani file from Windows, or a cursor file from Linux (try System, a theme, cursors). They are kept in Dialtone/Cursors in your home folder. Some programs bring a pointer of their own.", 4);
        }
        if all.len() > 15 {
            ui.text(b, W - M - ui.text_w("The wheel shows more"), TOP, pal::SHADE, pal::FACE, "The wheel shows more");
        }
    }
    /// Where the big picture of our own pointer is, and how big a point.
    fn big(&self, c: &cursor::Cursor) -> (i32, i32, usize) {
        (M + 3, TOP + 20 + 3 * (CH + 6) + 68, (128 / c.w.max(c.h)).max(1))
    }
    pub fn click_cursors(&mut self, x: i32, y: i32) {
        let (now, size) = cursor::chosen();
        let all = self.all_cursors();
        let (a, r) = ((x - M).div_euclid(CW + 5), (y - TOP - 20).div_euclid(CH + 6));
        if (0..5).contains(&a) && (0..3).contains(&r) {
            if let Some((c, _)) = all.get(self.cur_top(all.len()) * 5 + (r * 5 + a) as usize) {
                match c.open(&self.ui.theme) {
                    Ok(_) => {
                        cursor::keep(c, size);
                        self.done();
                    }
                    Err(e) => self.said = format!("Not used: {e}."),
                }
            }
            return;
        }
        let y0 = TOP + 20 + 3 * (CH + 6) + 8;
        if let Some(i) = self.hit(x, y, M, y0 + 20, 90, 3) {
            cursor::keep(&now, i + 1);
            return self.done();
        }
        if (y0 + 20..y0 + 46).contains(&y) && x >= W - M - 210 {
            self.choose = Some(Choose::new("Choose a PNG, .cur, .ani or Linux cursor file", cursor::is_cursor, "Downloads", AREA));
            return;
        }
        let Which::Own(p, _) = &now else { return };
        let Ok(c) = now.open(&self.ui.theme) else { return };
        let (bx, by, k) = self.big(&c);
        let (hx, hy) = ((x - bx).div_euclid(k as i32), (y - by).div_euclid(k as i32));
        if (0..c.w as i32).contains(&hx) && (0..c.h as i32).contains(&hy) {
            let hot = (hx as usize, hy as usize);
            let mut pts = points();
            pts.insert(p.file_name().unwrap_or_default().to_string_lossy().into_owned(), hot);
            let t: String = pts.iter().map(|(n, h)| format!("{},{} {n}\n", h.0, h.1)).collect();
            let _ = std::fs::write(cursors().join(".points"), t);
            cursor::keep(&Which::Own(p.clone(), Some(hot)), size);
            self.done();
        } else if (bx + 150..bx + 350).contains(&x) && (by + 28..by + 54).contains(&y) {
            // only what is in our own folder is ours to remove
            if p.starts_with(cursors()) {
                let _ = std::fs::remove_file(p);
            }
            cursor::keep(&Which::Ours(0), size);
            self.done();
        }
    }
    /// Keep a copy with the others, and use it.
    pub fn take_cursor(&mut self, p: PathBuf) {
        let c = match cursor::read(&p) {
            Ok(c) => c,
            Err(e) => {
                self.said = format!("Not used: {e}.");
                return;
            }
        };
        let dir = cursors();
        let file = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let to = dir.join(&file);
        if p != to {
            if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(&p, &to)) {
                self.said = format!("It could not be kept: {e}.");
                return;
            }
        }
        let hot = points().get(&file).copied().or(Some(c.hot));
        cursor::keep(&Which::Own(to, hot), cursor::chosen().1);
        self.top = usize::MAX / 2;
        self.done();
        let n = self.all_cursors().len();
        self.top = self.cur_top(n);
    }

    // ---- windows ----

    pub fn draw_windows(&self) {
        let (ui, b) = (&self.ui, self.buf);
        let t = &ui.theme;
        self.words(M, TOP, "Title bars");
        for (i, (_, n, style)) in BARS.iter().enumerate() {
            let y = TOP + 20 + i as i32 * BAR_H;
            let on = *style == t.bars;
            let face = if on { pal::PAPER } else { pal::FACE };
            ui.bevel(b, M, y, W - 2 * M, BAR_H - 3, !on, face);
            ui.text(b, M + 14, y + (BAR_H - 3 - ui.ch as i32) / 2, pal::BLACK, face, n);
            let (x, w) = (M + 110, W - 2 * M - 124);
            ui.fill(b, t.title, x, y + 4, w, 22);
            let (from, end) = (x + 130, x + w);
            match style {
                dtui::Bars::Plain => {}
                dtui::Bars::Stripes => (0..26).for_each(|k| ui.fill(b, t.title2, end - 156 + k * 6, y + 4, 1 + k / 4, 22)),
                dtui::Bars::Fade => (0..24).for_each(|k| ui.fill(b, dtui::mix(t.title, t.title2, (k + 1) as f32 / 24.0), from + (end - from) * k / 24, y + 4, (end - from) / 24 + 1, 22)),
                dtui::Bars::Lines => (0..5).for_each(|k| ui.fill(b, t.title2, from, y + 8 + k * 3, end - from - 4, 1)),
                dtui::Bars::Dots => (0..40).for_each(|k| (0..5).filter(|q| (k * 7 + q * 5) % 9 < 1 + k * 9 / 40).for_each(|q| ui.fill(b, t.title2, end - 162 + k * 4, y + 6 + q * 4, 2, 2))),
            }
            ui.text(b, x + 8, y + 4 + (22 - ui.ch as i32) / 2, pal::WHITE, t.title, "A window");
        }
        let y = OPTS;
        self.words(M, y, "Close, maximise and minimise");
        self.row(M, y + 18, 130, &["On the right", "On the left"], t.left as usize);
        self.words(X_OPT, y, "The panel");
        self.row(X_OPT, y + 18, 130, &["At the bottom", "At the top"], t.top as usize);
        let y = y + OPT_H;
        self.words(M, y, "Clock");
        self.row(M, y + 18, 130, &["24 hour", "12 hour"], !t.clock24 as usize);
        self.words(X_OPT, y, "The day beside it");
        self.row(X_OPT, y + 18, 130, &["Not shown", "Shown"], t.date as usize);
        let y = y + OPT_H;
        self.words(M, y, "Desktops");
        self.row(M, y + 18, 38, &["1", "2", "3", "4", "6", "9"], desks());
        self.words(X_OPT, y, "Dragged to an edge, a window");
        self.row(X_OPT, y + 18, 130, &["Fills a part", "Only moves"], (dtui::setting("snap").as_deref() == Some("off")) as usize);
        let y = y + OPT_H;
        self.words(M, y, "Size of everything");
        self.row(M, y + 18, 130, &["Automatic", "Normal", "Double", "Triple"], size());
        self.faint(M, y + 50, "Size is for screens with very small points. Programs that are open change when they are opened again. The rest needs the Dialtone desktop.", 2);
    }
    pub fn click_windows(&mut self, x: i32, y: i32) {
        if let Some(i) = self.hit(x, y, M, OPTS + 3 * OPT_H + 18, 130, 4) {
            dtui::set_setting("size", ["auto", "1", "2", "3"][i]);
            self.ui.announce_settings();
            if self.ui.other_size() {
                dtui::begin_again(&["--windows"]);
            }
            return;
        }
        if let Some(i) = self.hit(x, y, M, OPTS + 2 * OPT_H + 18, 38, DESKS.len()) {
            dtui::set_setting("desks", &DESKS[i].to_string());
            return self.done();
        }
        let i = (y - TOP - 20).div_euclid(BAR_H);
        if (0..5).contains(&i) {
            dtui::set_setting("bars", BARS[i as usize].0);
            return self.done();
        }
        let y1 = OPTS;
        for (key, px, py, vals) in [("buttons", M, y1 + 18, ["right", "left"]), ("panel", X_OPT, y1 + 18, ["bottom", "top"]), ("clock", M, y1 + OPT_H + 18, ["24", "12"]), ("date", X_OPT, y1 + OPT_H + 18, ["off", "on"]), ("snap", X_OPT, y1 + 2 * OPT_H + 18, ["on", "off"])] {
            if let Some(i) = self.hit(x, y, px, py, 130, 2) {
                dtui::set_setting(key, vals[i]);
                return self.done();
            }
        }
    }
}

const DESKS: [usize; 6] = [1, 2, 3, 4, 6, 9];
/// Which of these is in.
fn desks() -> usize {
    let n = dtui::setting("desks").and_then(|s| s.parse().ok()).unwrap_or(4);
    DESKS.iter().position(|d| *d == n).unwrap_or(9)
}
/// Which of the buttons for the size is in.
fn size() -> usize {
    dtui::setting("size").and_then(|s| s.parse().ok()).filter(|k| (1..=3).contains(k)).unwrap_or(0)
}

struct Cursor2;
impl Cursor2 {
    /// Each point as a square, over a ground of one colour.
    fn grown(c: &cursor::Cursor, k: usize, back: u32) -> Vec<u32> {
        let i = c.on(back);
        (0..c.w * k * c.h * k).map(|p| i.px[p / (c.w * k) / k * c.w + p % (c.w * k) / k]).collect()
    }
}
