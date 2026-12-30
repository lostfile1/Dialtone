//! Making a theme of one's own, a colour at a time.

use crate::*;
use dtui::{colour, contrast, mix, PARTS};

#[derive(Default)]
pub struct Colours {
    /// which of PARTS is being changed
    pub part: usize,
    /// hue, how much of it, and how light, while a slider is held
    now: Option<(f32, f32, f32)>,
    /// a colour typed as digits, or a name for the theme
    hex: Option<String>,
    pub name: String,
    typing_name: bool,
}

const X2: i32 = M + 230;
const BAR_W: i32 = W - X2 - M;
const SWATCH: i32 = 30;

pub fn hsl(c: u32) -> (f32, f32, f32) {
    let f = |s: u32| (c >> s & 255) as f32 / 255.0;
    let (r, g, b) = (f(16), f(8), f(0));
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((hi + lo) / 2.0, hi - lo);
    if d < 0.001 {
        return (0.0, 0.0, l);
    }
    let h = if hi == r { ((g - b) / d).rem_euclid(6.0) } else if hi == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    (h / 6.0, (d / (1.0 - (2.0 * l - 1.0).abs()).max(0.001)).min(1.0), l)
}
pub fn rgb((h, s, l): (f32, f32, f32)) -> u32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = |n: f32| {
        let k = (n + h * 12.0).rem_euclid(12.0);
        let v = l - c / 2.0 * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        (v.clamp(0.0, 1.0) * 255.0).round() as u32
    };
    x(0.0) << 16 | x(8.0) << 8 | x(4.0)
}

/// A colour after one of its sliders was moved.
pub fn slid(mut c: (f32, f32, f32), i: usize, v: f32) -> (f32, f32, f32) {
    match i {
        0 => {
            c.0 = v.min(0.9999);
            // a grey has no colour to change
            if c.1 < 0.05 {
                c.1 = 0.5;
            }
        }
        1 => c.1 = v,
        _ => c.2 = v,
    }
    c
}

impl App {
    /// One of the three sliders, with its name above.
    pub fn slider(&self, x: i32, y: i32, w: i32, i: usize, c: (f32, f32, f32)) {
        let (ui, b) = (&self.ui, self.buf);
        self.words(x, y, ["Colour", "Strength", "Lightness"][i]);
        let by = y + 18;
        ui.bevel(b, x, by, w, 18, false, pal::FACE);
        let steps = 64;
        for k in 0..steps {
            let v = k as f32 / (steps - 1) as f32;
            let q = match i { 0 => (v, 0.9, 0.5), 1 => (c.0, v, c.2.clamp(0.25, 0.75)), _ => (c.0, c.1, v) };
            ui.fill(b, rgb(q), x + 2 + (w - 4) * k / steps, by + 2, (w - 4) / steps + 1, 14);
        }
        let at = x + 2 + ([c.0, c.1, c.2][i] * (w - 14) as f32) as i32;
        ui.bevel(b, at, by - 3, 10, 24, true, pal::FACE);
    }
    fn slider_y(i: usize) -> i32 {
        TOP + 64 + i as i32 * 46
    }
    fn hsl_now(&self) -> (f32, f32, f32) {
        self.colours.now.unwrap_or_else(|| hsl(self.ui.theme.part(self.colours.part)))
    }
    pub fn draw_colours(&self) {
        let (ui, b, t) = (&self.ui, self.buf, &self.ui.theme);
        self.words(M, TOP, "What to change");
        for (i, (_, n)) in PARTS.iter().enumerate() {
            let y = TOP + 22 + i as i32 * (SWATCH + 2);
            let on = i == self.colours.part;
            let face = if on { pal::PAPER } else { pal::FACE };
            ui.bevel(b, M, y, 206, SWATCH, !on, face);
            ui.fill(b, pal::DARK, M + 6, y + 5, 30, SWATCH - 10);
            ui.fill(b, t.part(i), M + 7, y + 6, 28, SWATCH - 12);
            ui.text(b, M + 46, y + (SWATCH - ui.ch as i32) / 2, pal::BLACK, face, n);
        }
        let c = self.hsl_now();
        let shown = rgb(c);
        self.words(X2, TOP, PARTS[self.colours.part].1);
        ui.fill(b, pal::DARK, X2, TOP + 20, 150, 30);
        ui.fill(b, shown, X2 + 1, TOP + 21, 148, 28);
        let hex = self.colours.hex.clone().unwrap_or_else(|| format!("{shown:06x}"));
        self.words(X2 + 164, TOP + 27, "#");
        if self.colours.typing_name {
            ui.bevel(b, X2 + 176, TOP + 22, 90, 26, false, pal::FIELD);
            ui.text(b, X2 + 184, TOP + 22 + (26 - ui.ch as i32) / 2, pal::BLACK, pal::FIELD, &hex);
        } else {
            self.field(X2 + 176, TOP + 22, 90, &hex);
        }
        for i in 0..3 {
            self.slider(X2, Self::slider_y(i), BAR_W, i, c);
        }
        // whether it can be read
        let y = Self::slider_y(3) + 2;
        let (light, words) = (contrast(t.ink, t.paper).min(contrast(t.ink, t.face)), contrast(0xffffff, t.title));
        let note = if light < 4.5 { "Text is hard to tell from what it is written on." } else if words < 3.0 { "White on this title bar is hard to read." } else { "Easy to read." };
        let mark = if light < 4.5 || words < 3.0 { pal::HOT } else { pal::SHADE };
        ui.text(b, X2, y, mark, pal::FACE, note);
        // a piece of a window
        let y = y + 24;
        ui.fill(b, t.desk, X2, y, BAR_W, 92);
        ui.bevel(b, X2 + 14, y + 8, BAR_W - 28, 76, true, pal::FACE);
        ui.fill(b, t.title, X2 + 18, y + 12, BAR_W - 36, 20);
        for k in 0..20 {
            ui.fill(b, t.title2, X2 + BAR_W - 140 + k * 6, y + 12, 1 + k / 4, 20);
        }
        ui.fill(b, t.accent, X2 + 18, y + 30, BAR_W - 36, 2);
        ui.text(b, X2 + 26, y + 14, pal::WHITE, t.title, "A window");
        ui.bevel(b, X2 + 20, y + 38, 190, 40, false, pal::PAPER);
        ui.text(b, X2 + 28, y + 41, pal::BLACK, pal::PAPER, "Words on a page");
        ui.text(b, X2 + 28, y + 41 + ui.ch as i32 + 2, pal::HOT, pal::PAPER, "and an alert");
        ui.button(b, X2 + 224, y + 44, 110, 26, "Button", false);
        // what it is called
        let y = H - 78;
        self.words(M, y, "Name");
        let own = self.theme.starts_with("own:");
        if own {
            if self.colours.typing_name {
                self.field(M + 50, y - 6, 240, &self.colours.name);
            } else {
                ui.bevel(b, M + 50, y - 6, 240, 26, false, pal::FIELD);
                ui.text(b, M + 58, y - 6 + (26 - ui.ch as i32) / 2, pal::BLACK, pal::FIELD, &self.colours.name);
            }
            ui.button(b, M + 300, y - 6, 120, 26, "Delete it", false);
        } else {
            self.faint(M + 50, y, "The first change makes a theme of your own from this one.", 1);
        }
    }
    /// Change one colour of the theme in use; one that came with the program
    /// becomes a copy of one's own first.
    fn set_part(&mut self, c: u32) {
        let t = self.ui.theme.with(self.colours.part, c);
        let name = match self.theme.strip_prefix("own:") {
            Some(n) => n.to_string(),
            None => {
                let base = dtui::THEMES.iter().find(|t| t.0 == self.theme).map_or("Theme", |t| t.1).replace('&', "and");
                std::iter::once(format!("My {base}")).chain((2..).map(|n| format!("My {base} {n}"))).map(|n| n.chars().take(24).collect::<String>()).find(|n| !self.own.contains(n)).unwrap()
            }
        };
        match dtui::save_own(&name, &t) {
            Ok(()) => {
                dtui::set_setting("theme", &format!("own:{name}"));
                self.done();
            }
            Err(e) => self.said = format!("It could not be kept: {e}."),
        }
    }
    pub fn click_colours(&mut self, x: i32, y: i32) {
        self.take_name();
        self.colours.hex = None;
        let i = (y - TOP - 22).div_euclid(SWATCH + 2);
        if (M..M + 206).contains(&x) && (0..PARTS.len() as i32).contains(&i) {
            self.colours.part = i as usize;
            self.colours.now = None;
            return;
        }
        if x >= X2 {
            for i in 0..3 {
                let by = Self::slider_y(i) + 18;
                if (by - 4..by + 24).contains(&y) {
                    self.held = Some(i);
                    return self.slide(x);
                }
            }
        }
        let ny = H - 84;
        if self.theme.starts_with("own:") && (ny..ny + 26).contains(&y) {
            if (M + 50..M + 290).contains(&x) {
                self.colours.typing_name = true;
            } else if (M + 300..M + 420).contains(&x) {
                dtui::drop_own(self.theme.trim_start_matches("own:"));
                dtui::set_setting("theme", dtui::THEMES[0].0);
                self.done();
                self.said = "That theme is gone. This is the first one.".into();
            }
        }
    }
    pub fn slide(&mut self, x: i32) {
        let Some(i) = self.held else { return };
        let v = ((x - X2 - 7) as f32 / (BAR_W - 14) as f32).clamp(0.0, 1.0);
        self.colours.now = Some(slid(self.hsl_now(), i, v));
    }
    pub fn let_go(&mut self) {
        if self.held.take().is_some() {
            if let Some(c) = self.colours.now {
                self.set_part(rgb(c));
                // so that a colour doesn't jump when it has become grey
                self.colours.now = Some(c);
            }
        }
    }
    /// Give the theme the name that was typed.
    fn take_name(&mut self) {
        if !std::mem::take(&mut self.colours.typing_name) {
            return;
        }
        let Some(old) = self.theme.strip_prefix("own:").map(String::from) else { return };
        let new = self.colours.name.trim().to_string();
        if new == old {
            return;
        }
        if !dtui::good_name(&new) || self.own.contains(&new) {
            self.said = if self.own.contains(&new) { format!("There is a {new} already.") } else { "A name is up to 24 letters, digits, spaces and dashes.".into() };
            self.colours.name = old;
            return;
        }
        if dtui::save_own(&new, &self.ui.theme).is_ok() {
            dtui::drop_own(&old);
            dtui::set_setting("theme", &format!("own:{new}"));
            self.done();
        }
    }
    pub fn key_colours(&mut self, k: Key) {
        if self.colours.typing_name {
            match k {
                Key::Char(c) if (c.is_alphanumeric() || " -_".contains(c)) && self.colours.name.chars().count() < 24 => self.colours.name.push(c),
                Key::Backspace => {
                    self.colours.name.pop();
                }
                Key::Enter => self.take_name(),
                Key::Escape => {
                    self.colours.typing_name = false;
                    self.colours.name = self.theme.trim_start_matches("own:").into();
                }
                _ => {}
            }
            return;
        }
        let was = format!("{:06x}", rgb(self.hsl_now()));
        match k {
            Key::Up => (self.colours.part, self.colours.now, self.colours.hex) = (self.colours.part.saturating_sub(1), None, None),
            Key::Down => (self.colours.part, self.colours.now, self.colours.hex) = ((self.colours.part + 1).min(PARTS.len() - 1), None, None),
            Key::Backspace => {
                self.colours.hex.get_or_insert(was).pop();
            }
            Key::Escape => self.colours.hex = None,
            Key::Char(c) if c.is_ascii_hexdigit() => {
                let h = self.colours.hex.get_or_insert_with(String::new);
                if h.len() < 6 {
                    h.push(c.to_ascii_lowercase());
                }
                if let Some(c) = colour(h) {
                    (self.colours.hex, self.colours.now) = (None, None);
                    self.set_part(mix(c, c, 0.0));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn there_and_back() {
        for (_, _, c) in dtui::THEMES {
            for c in c {
                let d = rgb(hsl(c));
                for s in [16, 8, 0] {
                    assert!((c >> s & 255).abs_diff(d >> s & 255) <= 2, "{c:06x} came back as {d:06x}");
                }
            }
        }
        assert_eq!([rgb((0.0, 1.0, 0.5)), rgb((1.0 / 3.0, 1.0, 0.5)), rgb((2.0 / 3.0, 1.0, 0.5))], [0xff0000, 0x00ff00, 0x0000ff]);
    }
}
