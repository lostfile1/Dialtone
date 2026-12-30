//! Colours. Programs draw with the names in `pal`; what those look like is
//! up to the theme. Each name is a real colour (the one of the first theme)
//! with a mark in the top byte, which screens ignore, so that `Ui` can tell
//! it from a colour that is to stay as it is, such as in a picture.

use crate::{config_dir, setting};
use std::path::PathBuf;

pub mod pal {
    /// windows and buttons, their light and dark edges, and faint words
    pub const FACE: u32 = 0x01c3c0b8;
    pub const LIGHT: u32 = 0x02ffffff;
    pub const SHADE: u32 = 0x0385827a;
    pub const TITLE: u32 = 0x044b2a8c;
    pub const TITLE_OFF: u32 = 0x057d7a74;
    pub const ACCENT: u32 = 0x06f2c230;
    pub const HOT: u32 = 0x07e0408a;
    /// what is written on the three below; black on anything else
    pub const BLACK: u32 = 0x08000000;
    pub const PAPER: u32 = 0x09fbf8ee;
    /// a box to type in
    pub const FIELD: u32 = 0x0affffff;
    pub const TITLE2: u32 = 0x0b18a0a0;
    /// always the same
    pub const DARK: u32 = 0x1c1a18;
    pub const WHITE: u32 = 0xffffff;
}

/// The colours one can choose, in the order they are kept.
pub const PARTS: [(&str, &str); 9] = [
    ("desk", "Desktop"),
    ("title", "Title bar"),
    ("title2", "Title stripes"),
    ("accent", "Accent"),
    ("hot", "Alerts"),
    ("face", "Windows"),
    ("paper", "Lists and pages"),
    ("ink", "Text"),
    ("light", "Edges"),
];

type Built = (&'static str, &'static str, [u32; 8]);
/// desk, title, stripes, accent, alerts, windows, pages, text
/// where those for a season begin
pub const SEASONAL: usize = 18;
pub const THEMES: [Built; 26] = [
    ("teal", "Dialtone", [0x1f7a7a, 0x4b2a8c, 0x18a0a0, 0xf2c230, 0xe0408a, 0xc3c0b8, 0xfbf8ee, 0x000000]),
    ("sunset", "Sunset", [0x7a3b5c, 0xb8402c, 0xf09a2a, 0xffe08a, 0xd02868, 0xd4c2b4, 0xfff6ea, 0x2a1210]),
    ("slate", "Slate", [0x3a4658, 0x1d2f6f, 0x8a94a8, 0xe0a840, 0xc83870, 0xc2c7d0, 0xf5f7fb, 0x10141c]),
    ("mint", "Mint", [0x4f9a80, 0x1f5f4f, 0x9ad8b0, 0xff8a5c, 0xc83c60, 0xc2d2c6, 0xf4fbf4, 0x0c1c16]),
    ("grey", "Grey", [0x5a6a7a, 0x1a3a7a, 0x6a8ac0, 0xf0d060, 0xc03050, 0xc6c6c6, 0xffffff, 0x000000]),
    ("newsprint", "Newsprint", [0x8a8678, 0x2a2a28, 0x8a877c, 0xd8c890, 0xa83228, 0xdedacb, 0xfbf9f0, 0x1a1a18]),
    ("forest", "Forest", [0x2c4a30, 0x1f4a2a, 0x8a9a40, 0xe8b848, 0xb8482c, 0xccc8a8, 0xf6f3df, 0x1c2010]),
    ("ocean", "Ocean", [0x0f4a6a, 0x0a3a7a, 0x20b0c8, 0xffe27a, 0xd8483c, 0xbcd0d8, 0xf2fafc, 0x08202c]),
    ("cocoa", "Cocoa", [0x4a3026, 0x5c3420, 0xb07840, 0xf0c060, 0xb84028, 0xd0bca4, 0xfaf2e4, 0x2a1a10]),
    ("berry", "Berry", [0x4a1838, 0x8a1a50, 0xd06a90, 0xf8d068, 0xd02858, 0xdcc4cc, 0xfdf4f6, 0x301020]),
    ("candy", "Candy", [0xf0a0c0, 0xd03880, 0x60c8d8, 0xfff080, 0xd82060, 0xf4d8e4, 0xfff6fa, 0x402030]),
    ("vapor", "Vaporwave", [0x7a5ac8, 0xc83c98, 0x50d8e8, 0xfff0a0, 0xd8307c, 0xdcc8f0, 0xfbf4ff, 0x2a1850]),
    // dark ones
    ("midnight", "Midnight", [0x141428, 0x6a1fb0, 0xe0408a, 0x30e0d0, 0xff5fa0, 0x34324e, 0x1c1b30, 0xe8e4ff]),
    ("neon", "Neon", [0x120a2a, 0x4a1488, 0xff3ea5, 0xffd23f, 0x2de2e6, 0x34205a, 0x170e30, 0xf4e8ff]),
    ("charcoal", "Charcoal", [0x202428, 0x30506a, 0x5a8aa8, 0xe8b050, 0xf08078, 0x42474f, 0x24282d, 0xe6e8ea]),
    ("phosphor", "Green CRT", [0x04140a, 0x0f5a2a, 0x2fd060, 0xb8ff60, 0xffb030, 0x1a3a26, 0x08180e, 0x7dff9a]),
    ("amber", "Amber CRT", [0x1a0f04, 0x7a4208, 0xe08a18, 0xffd060, 0xff7a40, 0x40290f, 0x1a1006, 0xffc060]),
    ("contrast", "Contrast", [0x000000, 0x0030c0, 0x00c0ff, 0xffff00, 0xff70ff, 0x202020, 0x000000, 0xffffff]),
    // two for each season, a light one and in all but spring a dark one
    ("blossom", "Blossom", [0xd68aa8, 0xa03464, 0xf4b8cc, 0xfff0b0, 0xc02050, 0xf0d8e0, 0xfff8fa, 0x3a1626]),
    ("meadow", "Meadow", [0x5c9c50, 0x2a6636, 0xf0d850, 0xffe070, 0xb82c5c, 0xd4dec0, 0xfafcf0, 0x18260f]),
    ("beach", "Beach", [0x2a98b0, 0x0e6484, 0xf4d890, 0xffe48a, 0xc03c24, 0xeaddc0, 0xfffaee, 0x14282e]),
    ("firefly", "Firefly", [0x0c1c1a, 0x1c5040, 0xb8e040, 0xe8ff70, 0xffa040, 0x263c36, 0x10201c, 0xe4f4d8]),
    ("harvest", "Harvest", [0x8a5a28, 0x8a3a18, 0xe09a30, 0xffd060, 0xb0281c, 0xdcc8a0, 0xfdf6e4, 0x2c1a0a]),
    ("pumpkin", "Pumpkin", [0x160c1e, 0x8a3a08, 0xff8a20, 0xffc050, 0x9ae040, 0x38264a, 0x1a1024, 0xffe8d0]),
    ("snowfall", "Snowfall", [0x7ea4c4, 0x2a5a8a, 0xc8e4f4, 0xfff0b0, 0xb83048, 0xd8e2ea, 0xfbfdff, 0x122434]),
    ("evergreen", "Evergreen", [0x0e2418, 0x8a1c24, 0x2a8a48, 0xf0c850, 0xff8878, 0x243c2e, 0x12241a, 0xf4ecd8]),
];

pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let f = |s: u32| {
        let (x, y) = ((a >> s & 255) as f32, (b >> s & 255) as f32);
        ((x + (y - x) * t).round().clamp(0.0, 255.0) as u32) << s
    };
    f(16) | f(8) | f(0)
}
/// How bright a colour looks, from 0 to 1.
pub fn bright(c: u32) -> f32 {
    let f = |s: u32| {
        let v = (c >> s & 255) as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(16) + 0.7152 * f(8) + 0.0722 * f(0)
}
/// From 1, not to be told apart, to 21, black on white.
pub fn contrast(a: u32, b: u32) -> f32 {
    let (x, y) = (bright(a), bright(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}
/// `fg`, or as near to it as can be read on `bg`.
pub fn readable(fg: u32, bg: u32) -> u32 {
    const ENOUGH: f32 = 4.0;
    let to = if contrast(0xffffff, bg) > contrast(0, bg) { 0xffffff } else { 0 };
    (0..=10).map(|k| mix(fg, to, k as f32 / 10.0)).find(|c| contrast(*c, bg) >= ENOUGH).unwrap_or(to)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Bars {
    Stripes,
    Plain,
    Fade,
    Lines,
    Dots,
}
pub const BARS: [(&str, &str, Bars); 5] = [("stripes", "Stripes", Bars::Stripes), ("plain", "Plain", Bars::Plain), ("fade", "Fade", Bars::Fade), ("lines", "Lines", Bars::Lines), ("dots", "Dots", Bars::Dots)];

/// How the desktop looks, as chosen in Settings.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Theme {
    pub desk: u32,
    pub title: u32,
    pub title2: u32,
    pub accent: u32,
    pub hot: u32,
    pub face: u32,
    pub paper: u32,
    pub ink: u32,
    pub light: u32,
    pub shade: u32,
    pub field: u32,
    pub off: u32,
    pub clock24: bool,
    /// is the day shown beside the clock?
    pub date: bool,
    pub bars: Bars,
    /// title bar buttons on the left, and the panel at the top
    pub left: bool,
    pub top: bool,
}

impl Theme {
    /// The rest follows from the main colours.
    pub fn of(c: &[u32; 8]) -> Theme {
        let [desk, title, title2, accent, hot, face, paper, ink] = *c;
        let pale = bright(face) > 0.3;
        Theme {
            desk, title, title2, accent, hot, face, paper, ink,
            light: if pale { 0xffffff } else { mix(face, 0xffffff, 0.35) },
            shade: if pale { mix(face, 0, 0.33) } else { mix(face, 0, 0.55) },
            field: if bright(paper) > 0.3 { 0xffffff } else { mix(paper, 0, 0.3) },
            off: if pale { mix(face, 0, 0.37) } else { mix(face, 0xffffff, 0.16) },
            clock24: true, date: false, bars: Bars::Stripes, left: false, top: false,
        }
    }
    pub fn part(&self, i: usize) -> u32 {
        [self.desk, self.title, self.title2, self.accent, self.hot, self.face, self.paper, self.ink, self.light][i]
    }
    /// The same with one colour changed, of PARTS.
    pub fn with(&self, i: usize, c: u32) -> Theme {
        let mut v = [self.desk, self.title, self.title2, self.accent, self.hot, self.face, self.paper, self.ink];
        // edges somebody chose stay as chosen
        let own = (self.light != Theme::of(&v).light).then_some(self.light);
        if i < 8 {
            v[i] = c & 0xffffff;
        }
        let light = if i == 8 { Some(c & 0xffffff) } else { own };
        let t = Theme::of(&v);
        Theme { light: light.unwrap_or(t.light), ..t }.styled(self)
    }
    fn styled(self, o: &Theme) -> Theme {
        Theme { clock24: o.clock24, date: o.date, bars: o.bars, left: o.left, top: o.top, ..self }
    }
    /// The colours of a theme by its name in the settings file.
    pub fn named(id: &str) -> Option<Theme> {
        match id.strip_prefix("own:") {
            Some(n) => std::fs::read_to_string(own_file(n)?).ok().map(|s| Theme::read(&s)),
            None => THEMES.iter().find(|t| t.0 == id).map(|t| Theme::of(&t.2)),
        }
    }
    pub fn load() -> Theme {
        let t = Theme::named(&setting("theme").unwrap_or_default()).unwrap_or_else(|| Theme::of(&THEMES[0].2));
        let is = |k: &str, v: &str| setting(k).as_deref() == Some(v);
        let bars = setting("bars").unwrap_or_default();
        Theme { clock24: !is("clock", "12"), date: is("date", "on"), bars: BARS.iter().find(|b| b.0 == bars).map_or(Bars::Stripes, |b| b.2), left: is("buttons", "left"), top: is("panel", "top"), ..t }
    }
    /// From a file: `desk=#1f7a7a` and so on. What is missing or makes no
    /// sense is as in the first theme.
    pub fn read(text: &str) -> Theme {
        let mut t = Theme::of(&THEMES[0].2);
        for l in text.lines().take(100) {
            let Some((k, v)) = l.split_once('=') else { continue };
            if let (Some(i), Some(c)) = (PARTS.iter().position(|p| p.0 == k.trim()), colour(v)) {
                t = t.with(i, c);
            }
        }
        t
    }
    pub fn write(&self) -> String {
        let auto = self.light == self.auto_light();
        PARTS.iter().enumerate().filter(|(i, _)| *i < 8 || !auto).fold("# A Dialtone theme. Put it in ~/Dialtone/Themes to use it.\n".into(), |s, (i, p)| format!("{s}{}=#{:06x}\n", p.0, self.part(i)))
    }
    fn auto_light(&self) -> u32 {
        Theme::of(&[self.desk, self.title, self.title2, self.accent, self.hot, self.face, self.paper, self.ink]).light
    }

    /// What a colour is on the screen.
    pub fn show(&self, c: u32) -> u32 {
        match c >> 24 {
            1 => self.face,
            2 => self.light,
            3 => self.shade,
            4 => self.title,
            5 => self.off,
            6 => self.accent,
            7 => self.hot,
            8 => self.ink,
            9 => self.paper,
            10 => self.field,
            11 => self.title2,
            _ => c & 0xffffff,
        }
    }
    /// The colours for words on a ground.
    pub fn words(&self, fg: u32, bg: u32) -> (u32, u32) {
        let b = self.show(bg);
        let ours = matches!(bg >> 24, 1 | 9 | 10) || b == self.face || b == self.paper;
        let f = if fg >> 24 == 8 && !ours { 0 } else { self.show(fg) };
        (readable(f, b), b)
    }
    /// A terminal in these colours, or whichever there is.
    pub fn terminal(&self) -> String {
        let large = match crate::size_now() { 1 => String::new(), k => format!(" -fa Monospace -fs {}", 9 * k) };
        format!("xterm{large} -bg '#{:06x}' -fg '#{:06x}' -cr '#{:06x}' || x-terminal-emulator", self.paper, readable(self.ink, self.paper), readable(self.hot, self.paper))
    }
    /// The same, with a program in it.
    pub fn terminal_with(&self, command: &str) -> String {
        let (t, _) = self.terminal().split_once(" || ").map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
        format!("if command -v xterm >/dev/null; then {t} -title 'Dialtone update' -e {command}; else x-terminal-emulator -e {command}; fi")
    }
    /// Where windows can be: the first row below the panel, and how many.
    pub fn room(&self, sh: i32) -> (i32, i32) {
        (if self.top { crate::PANEL_H as i32 } else { 0 }, sh - crate::PANEL_H as i32)
    }
}

/// `#1f7a7a`, with or without the mark.
pub fn colour(s: &str) -> Option<u32> {
    let s = s.trim().trim_start_matches('#');
    (s.len() == 6 && s.is_ascii()).then(|| u32::from_str_radix(s, 16).ok()).flatten()
}

// ---- themes of one's own ----

pub fn own_dir() -> PathBuf {
    std::env::var("HOME").map_or_else(|_| config_dir(), PathBuf::from).join("Dialtone").join("Themes")
}
fn own_file(name: &str) -> Option<PathBuf> {
    good_name(name).then(|| own_dir().join(format!("{name}.theme")))
}
pub fn good_name(n: &str) -> bool {
    !n.trim().is_empty() && n.trim() == n && n.chars().count() <= 24 && !n.starts_with('.') && n.chars().all(|c| c.is_alphanumeric() || " -_".contains(c))
}
/// Their names, in order.
pub fn own_themes() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(own_dir()).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.strip_suffix(".theme").map(String::from)).filter(|n| good_name(n)).collect();
    v.sort_by_key(|n| n.to_lowercase());
    v.truncate(60);
    v
}
pub fn save_own(name: &str, t: &Theme) -> std::io::Result<()> {
    let p = own_file(name).ok_or_else(|| std::io::Error::other("choose another name"))?;
    std::fs::create_dir_all(own_dir())?;
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, t.write())?;
    std::fs::rename(tmp, p)
}
pub fn drop_own(name: &str) {
    if let Some(p) = own_file(name) {
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_theme_can_be_read() {
        for (id, _, c) in THEMES {
            let t = Theme::of(&c);
            for (fg, bg, least) in [(pal::BLACK, pal::FACE, 7.0), (pal::BLACK, pal::PAPER, 7.0), (pal::BLACK, pal::FIELD, 7.0), (pal::WHITE, pal::TITLE, 4.0), (pal::WHITE, pal::TITLE_OFF, 3.2), (pal::SHADE, pal::FACE, 3.2), (pal::SHADE, pal::PAPER, 3.2), (pal::HOT, pal::FACE, 3.2), (pal::HOT, pal::PAPER, 3.2), (pal::TITLE, pal::PAPER, 3.2), (pal::ACCENT, pal::TITLE, 3.2), (pal::BLACK, pal::ACCENT, 7.0), (pal::BLACK, pal::WHITE, 20.0)] {
                let (f, b) = t.words(fg, bg);
                assert!(contrast(f, b) >= least, "{id}: {f:06x} on {b:06x} is {}", contrast(f, b));
            }
            // edges can be told from what they are the edges of
            assert!(contrast(t.light, t.face) > 1.3 && contrast(t.shade, t.face) > 1.15, "{id}");
        }
    }
    #[test]
    fn the_first_theme_is_what_the_names_say() {
        let t = Theme::of(&THEMES[0].2);
        for c in [pal::FACE, pal::LIGHT, pal::TITLE, pal::TITLE2, pal::ACCENT, pal::HOT, pal::BLACK, pal::PAPER, pal::FIELD, pal::DARK, pal::WHITE] {
            assert_eq!(t.show(c), c & 0xffffff);
        }
    }
    #[test]
    fn files() {
        for (_, _, c) in THEMES {
            let t = Theme::of(&c);
            assert_eq!(Theme::read(&t.write()), t);
            assert!(!t.write().contains("light"));
        }
        let t = Theme::of(&THEMES[3].2).with(8, 0x123456).with(0, 0x654321);
        assert_eq!((t.light, t.desk), (0x123456, 0x654321));
        assert_eq!(Theme::read(&t.write()), t);
        // nonsense changes nothing
        assert_eq!(Theme::read("desk=\nink=#zzzzzz\n=\n\u{0}\nface=#12345\nrm -rf=/"), Theme::of(&THEMES[0].2));
        assert!(good_name("My theme 2") && good_name("Ünïcode") && !good_name("../x") && !good_name(".x") && !good_name("a/b") && !good_name(" x") && !good_name(""));
    }
}
