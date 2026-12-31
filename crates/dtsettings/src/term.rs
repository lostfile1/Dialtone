//! How a terminal looks: like the desktop, or in colours that stay whatever
//! theme the desktop has.

use crate::colours::{hsl, rgb};
use crate::*;
use dtui::{contrast, Term, SIZES, TERMS};

#[derive(Default)]
pub struct Terms {
    /// ground, words or cursor
    part: usize,
    /// while a slider is held
    now: Option<(f32, f32, f32)>,
    /// was a slider of this page held?
    hex: Option<String>,
}

const TW: i32 = 118;
const TH: i32 = 82;
const STEP_X: i32 = TW + 5;
const STEP_Y: i32 = TH + 5;
const LOW: i32 = TOP + 20 + 2 * STEP_Y + 8;
const X2: i32 = M + 330;
const BAR_W: i32 = W - X2 - M;
const PARTS: [&str; 3] = ["Ground", "Words", "Cursor"];

/// Like the desktop first, one's own last.
fn all() -> Vec<(&'static str, &'static str)> {
    std::iter::once(("desktop", "Like desktop")).chain(TERMS.iter().map(|t| (t.0, t.1))).chain([("own", "Your own")]).collect()
}
fn chosen() -> String {
    dtui::setting("term").filter(|t| all().iter().any(|a| a.0 == t)).unwrap_or_else(|| "desktop".into())
}
fn slider_y(i: usize) -> i32 {
    LOW + 64 + i as i32 * 42
}

impl App {
    fn term_now(&self) -> Term {
        let t = Term::load(&self.ui.theme);
        match self.terms.now {
            Some(c) => self.with_part(t, rgb(c)),
            None => t,
        }
    }
    fn with_part(&self, mut t: Term, c: u32) -> Term {
        *[&mut t.ground, &mut t.words, &mut t.cursor][self.terms.part] = c;
        t
    }
    /// A few lines as they would look.
    fn screenful(&self, x: i32, y: i32, w: i32, h: i32, t: &Term) {
        let (ui, b, ch, cw) = (&self.ui, self.buf, self.ui.ch as i32, self.ui.cw as i32);
        let c = t.sixteen();
        ui.fill(b, pal::DARK, x, y, w, h);
        ui.fill(b, t.ground, x + 1, y + 1, w - 2, h - 2);
        let lines: [&[(u32, &str)]; 4] = [
            &[(c[10], "me@home"), (t.words, ":"), (c[12], "~"), (t.words, "$ ls")],
            &[(c[12], "Pictures  "), (c[10], "run.sh  "), (c[9], "old.zip  "), (t.words, "notes")],
            &[(c[1], "red "), (c[2], "green "), (c[3], "yellow "), (c[4], "blue "), (c[5], "pink "), (c[6], "cyan")],
            &[(c[10], "me@home"), (t.words, ":"), (c[12], "~"), (t.words, "$ ")],
        ];
        let (mut px, mut py) = (x + 8, y + 7);
        for l in lines {
            px = x + 8;
            for (col, s) in l {
                ui.text(b, px, py, *col, t.ground, s);
                px += ui.text_w(s);
            }
            py += ch + 3;
        }
        ui.fill(b, t.cursor, px, py - ch - 3, cw, ch);
    }
    pub fn draw_terms(&self) {
        let (ui, b) = (&self.ui, self.buf);
        self.words(M, TOP, "Terminals");
        let now = chosen();
        for (i, (id, n)) in all().iter().enumerate() {
            let (x, y) = (M + i as i32 % 6 * STEP_X, TOP + 20 + i as i32 / 6 * STEP_Y);
            self.tile(x, y, TW, TH, n, *id == now);
            let t = Term::named(id, &ui.theme);
            let c = t.sixteen();
            ui.fill(b, pal::DARK, x + 4, y + 4, TW - 8, TH - 26);
            ui.fill(b, t.ground, x + 5, y + 5, TW - 10, TH - 28);
            for (k, l) in [&[(c[10], 22), (t.words, 30)][..], &[(c[12], 26), (c[9], 14), (c[11], 20)], &[(t.words, 58)], &[(c[14], 18), (c[13], 24)], &[(c[10], 22)]].iter().enumerate() {
                let (mut lx, ly) = (x + 11, y + 11 + k as i32 * 9);
                for (col, w) in l.iter() {
                    ui.fill(b, *col, lx, ly, *w, 3);
                    lx += w + 4;
                }
                if k == 4 {
                    ui.fill(b, t.cursor, lx, ly - 2, 5, 7);
                }
            }
        }
        let t = self.term_now();
        self.screenful(M, LOW, 312, 4 * (ui.ch as i32 + 3) + 14, &t);
        let y = LOW + 4 * (ui.ch as i32 + 3) + 24;
        self.words(M, y, "Size of the words");
        self.row(M, y + 20, 73, &SIZES.map(|s| s.1), t.size);
        self.faint_in(M, y + 54, 312, "Dialtone's own terminal changes at once. An xterm that is open changes its colours, and its size when you open the next.", 4);
        self.row(X2, LOW, 82, &PARTS, self.terms.part);
        let c = self.terms.now.unwrap_or_else(|| hsl(t.part(self.terms.part)));
        ui.fill(b, pal::DARK, X2, LOW + 34, 82, 22);
        ui.fill(b, rgb(c), X2 + 1, LOW + 35, 80, 20);
        let hex = self.terms.hex.as_ref().map_or_else(|| format!("#{:06x}", rgb(c)), |h| format!("#{h}_"));
        self.words(X2 + 92, LOW + 38, &hex);
        if contrast(t.words, t.ground) < 4.0 {
            let s = "Hard to read";
            ui.text(b, W - M - ui.text_w(s), LOW + 38, pal::HOT, pal::FACE, s);
        }
        for i in 0..3 {
            self.slider(X2, slider_y(i), BAR_W, i, c);
        }
        self.faint(X2, slider_y(3), "Changing a colour makes it your own. Digits set one too.", 2);
    }
    fn set_term(&mut self, c: u32) {
        let t = self.with_part(Term::load(&self.ui.theme), c);
        t.keep_own();
        self.done();
    }
    pub fn click_terms(&mut self, x: i32, y: i32) {
        self.terms.hex = None;
        let (a, r) = ((x - M).div_euclid(STEP_X), (y - TOP - 20).div_euclid(STEP_Y));
        if y < LOW - 6 {
            if let Some((id, _)) = all().get((r * 6 + a).max(0) as usize).filter(|_| (0..6).contains(&a) && (0..2).contains(&r)) {
                // one's own begins as a copy of what is in use
                if *id == "own" && dtui::setting("termown").is_none() {
                    Term::load(&self.ui.theme).keep_own();
                }
                dtui::set_setting("term", id);
                self.terms.now = None;
                self.done();
            }
            return;
        }
        let sy = LOW + 4 * (self.ui.ch as i32 + 3) + 44;
        if let Some(i) = self.hit(x, y, M, sy, 73, SIZES.len()) {
            dtui::set_setting("termsize", SIZES[i].0);
            return self.done();
        }
        if let Some(i) = self.hit(x, y, X2, LOW, 82, 3) {
            (self.terms.part, self.terms.now) = (i, None);
            return;
        }
        if x >= X2 {
            if let Some(i) = (0..3).find(|i| (slider_y(*i) + 14..slider_y(*i) + 42).contains(&y)) {
                self.held = Some(i);
                self.slide_term(x);
            }
        }
    }
    pub fn slide_term(&mut self, x: i32) {
        let Some(i) = self.held else { return };
        let c = self.terms.now.unwrap_or_else(|| hsl(self.term_now().part(self.terms.part)));
        self.terms.now = Some(colours::slid(c, i, ((x - X2 - 7) as f32 / (BAR_W - 14) as f32).clamp(0.0, 1.0)));
    }
    pub fn let_go_term(&mut self) {
        if self.held.take().is_some() {
            if let Some(c) = self.terms.now {
                self.set_term(rgb(c));
                self.terms.now = Some(c);
            }
        }
    }
    pub fn key_terms(&mut self, k: Key) {
        match k {
            Key::Left | Key::Right => {
                let v = all();
                let i = v.iter().position(|a| a.0 == chosen()).unwrap_or(0);
                // one's own only once there is one
                let n = v.len() - dtui::setting("termown").is_none() as usize;
                let to = if k == Key::Left { i.saturating_sub(1) } else { (i + 1).min(n - 1) };
                dtui::set_setting("term", v[to].0);
                self.terms.now = None;
                self.done();
            }
            Key::Up | Key::Down => {
                let i = self.terms.part as i32 + if k == Key::Up { -1 } else { 1 };
                (self.terms.part, self.terms.now, self.terms.hex) = (i.clamp(0, 2) as usize, None, None);
            }
            Key::Escape => self.terms.hex = None,
            Key::Backspace => {
                if let Some(h) = &mut self.terms.hex {
                    h.pop();
                }
            }
            Key::Char(c) if c.is_ascii_hexdigit() => {
                let h = self.terms.hex.get_or_insert_with(String::new);
                h.push(c.to_ascii_lowercase());
                if h.len() >= 6 {
                    let c = dtui::colour(h);
                    (self.terms.hex, self.terms.now) = (None, None);
                    if let Some(c) = c {
                        self.set_term(c);
                    }
                }
            }
            _ => {}
        }
    }
}
