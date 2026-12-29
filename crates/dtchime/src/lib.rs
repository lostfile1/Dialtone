//! The sounds of the desktop itself: arriving and leaving, notices, windows,
//! and a modem that dials when you go to a world. Ours are worked out here;
//! somebody's own are files in ~/Dialtone/Sounds/NAME.

use dtui::{home, setting};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum On {
    Login,
    Logout,
    Notice,
    Mail,
    Open,
    Close,
    Join,
}
/// each with the name its file has in a theme of one's own
pub const ALL: [(On, &str); 7] = [(On::Login, "login"), (On::Logout, "logout"), (On::Notice, "notice"), (On::Mail, "mail"), (On::Open, "open"), (On::Close, "close"), (On::Join, "join")];
pub const THEMES: [(&str, &str); 5] = [("dialtone", "Dialtone"), ("arcade", "Arcade"), ("wood", "Wood"), ("glass", "Glass"), ("space", "Space")];
const ENDINGS: [&str; 5] = ["wav", "ogg", "flac", "mp3", "oga"];
const RATE: f32 = 22050.0;
/// goes up when any of ours changes, so that kept files are made anew
const EDITION: u32 = 1;

pub fn own_dir() -> PathBuf {
    home().join("Dialtone").join("Sounds")
}
/// The folders in there that have a sound we would play.
pub fn own_themes() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(own_dir()).into_iter().flatten().flatten().filter(|e| ALL.iter().any(|a| own_file(&e.path(), a.1).is_some())).filter_map(|e| e.file_name().into_string().ok()).collect();
    v.sort();
    v.truncate(40);
    v
}
fn own_file(dir: &Path, name: &str) -> Option<PathBuf> {
    ENDINGS.iter().map(|x| dir.join(format!("{name}.{x}"))).find(|p| p.is_file())
}
/// Which is chosen, as the settings have it.
pub fn chosen() -> String {
    setting("soundtheme").filter(|t| THEMES.iter().any(|x| x.0 == t) || t.starts_with("own:")).unwrap_or_else(|| THEMES[0].0.into())
}

/// Play one, unless its kind is turned off.
pub fn play(on: On) {
    let off = |k: &str, unless: bool| setting(k).map_or(!unless, |v| v == "off");
    let quiet = match on {
        On::Notice | On::Mail => off("sounds", true),
        On::Open | On::Close => off("windowsounds", false),
        On::Join => off("joinsound", true),
        On::Login | On::Logout => off("loginsound", true),
    };
    if !quiet {
        try_out(&chosen(), on);
    }
}
/// Play one of a theme whatever the settings say.
pub fn try_out(theme: &str, on: On) {
    let Some(f) = file(theme, on) else { return };
    let q = format!("'{}'", f.display().to_string().replace('\'', "'\\''"));
    // whichever player this computer has; the last ones for its own files
    let more = if f.extension().is_some_and(|x| x == "wav") { "" } else { &format!(" || ffplay -nodisp -autoexit -loglevel quiet {q} || mpv --no-video --really-quiet {q}") };
    dtui::spawn(&format!("paplay {q} || pw-play {q} || aplay -q {q}{more}"));
}
fn file(theme: &str, on: On) -> Option<PathBuf> {
    let name = ALL.iter().find(|a| a.0 == on)?.1;
    if let Some(n) = theme.strip_prefix("own:") {
        // what a theme leaves out stays silent
        return own_file(&own_dir().join(n), name).filter(|_| !n.contains('/') && !n.starts_with('.'));
    }
    let dir = home().join(".cache/dialtone/sounds");
    let f = dir.join(format!("{theme}-{name}-{EDITION}.wav"));
    if !f.exists() {
        std::fs::create_dir_all(&dir).ok()?;
        let tmp = dir.join(format!(".{theme}-{name}-{}", std::process::id()));
        std::fs::write(&tmp, wav(&render(theme, on))).and_then(|_| std::fs::rename(&tmp, &f)).ok()?;
    }
    Some(f)
}

fn wav(pcm: &[f32]) -> Vec<u8> {
    let bytes = pcm.len() as u32 * 2;
    let mut w = Vec::with_capacity(44 + bytes as usize);
    w.extend(b"RIFF");
    w.extend((36 + bytes).to_le_bytes());
    w.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    w.extend((RATE as u32).to_le_bytes());
    w.extend((RATE as u32 * 2).to_le_bytes());
    w.extend(b"\x02\0\x10\0data");
    w.extend(bytes.to_le_bytes());
    w.extend(pcm.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes()));
    w
}

// ---- how they are made ----

struct Tape(Vec<f32>);

fn noise(i: usize) -> f32 {
    let mut h = (i as u32).wrapping_add(77).wrapping_mul(0x9e37_79b1);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca77);
    h ^= h >> 13;
    h as f32 / u32::MAX as f32 * 2.0 - 1.0
}

impl Tape {
    /// Add `f(time since its start, how far through)` from `at` for `len`.
    fn add(&mut self, at: f32, len: f32, gain: f32, mut f: impl FnMut(f32, f32, usize) -> f32) {
        let (a, n) = ((at * RATE) as usize, (len * RATE) as usize);
        if self.0.len() < a + n {
            self.0.resize(a + n, 0.0);
        }
        for i in 0..n {
            let t = i as f32 / RATE;
            // in and out over a few thousandths, so that nothing clicks
            let edge = (i.min(n - i) as f32 / (0.004 * RATE)).min(1.0);
            self.0[a + i] += f(t, t / len, i) * gain * edge;
        }
    }
    fn pair(&mut self, at: f32, len: f32, a: f32, b: f32) {
        self.add(at, len, 0.16, |t, _, _| sine(a * t) + sine(b * t));
    }
    /// A square wave with a tail, as from an arcade.
    fn blip(&mut self, at: f32, len: f32, f: f32) {
        self.add(at, len, 0.13, |t, x, _| (((f * t).fract() - 0.5).signum() * 0.7 + (sine(f * t)) * 0.4) * (1.0 - x));
    }
    /// A knock on wood.
    fn knock(&mut self, at: f32, f: f32) {
        self.add(at, 0.14, 0.5, |t, _, i| (sine(f * t) * 0.8 + sine(f * 2.7 * t) * 0.3 + noise(i) * 0.25 * (-t * 220.0).exp()) * (-t * 34.0).exp());
    }
    /// A struck glass.
    fn ting(&mut self, at: f32, f: f32, gain: f32) {
        self.add(at, 1.1, gain, |t, _, _| (sine(f * t) + sine(f * 2.76 * t) * 0.35 * (-t * 7.0).exp() + sine(f * 5.4 * t) * 0.15 * (-t * 14.0).exp()) * (-t * 4.2).exp());
    }
    /// A note that slides from one pitch to another, with a slow waver.
    fn slide(&mut self, at: f32, len: f32, a: f32, b: f32) {
        let mut turn = 0.0f32;
        self.add(at, len, 0.2, |t, x, _| {
            turn += (a + (b - a) * x) * (1.0 + 0.02 * sine(6.0 * t)) / RATE;
            (sine(turn) + sine(turn * 2.01) * 0.3) * (x * std::f32::consts::PI).sin()
        });
    }
}
fn sine(turns: f32) -> f32 {
    (turns * std::f32::consts::TAU).sin()
}

/// The pairs of tones behind the keys of a telephone.
fn keypad(d: u8) -> (f32, f32) {
    let (r, c) = match d { b'0' => (3, 1), d => ((d - b'1') / 3, (d - b'1') % 3) };
    ([697.0, 770.0, 852.0, 941.0][r as usize], [1209.0, 1336.0, 1477.0][c as usize])
}

pub fn render(theme: &str, on: On) -> Vec<f32> {
    let mut t = Tape(vec![]);
    let s = &mut t;
    match (theme, on) {
        ("arcade", On::Login) => [262.0, 330.0, 392.0, 523.0, 659.0, 784.0].iter().enumerate().for_each(|(i, f)| s.blip(i as f32 * 0.08, if i == 5 { 0.4 } else { 0.11 }, *f)),
        ("arcade", On::Logout) => [784.0, 659.0, 523.0, 392.0, 262.0].iter().enumerate().for_each(|(i, f)| s.blip(i as f32 * 0.09, if i == 4 { 0.4 } else { 0.12 }, *f)),
        ("arcade", On::Notice) => { s.blip(0.0, 0.08, 988.0); s.blip(0.08, 0.3, 1319.0) }
        ("arcade", On::Mail) => [523.0, 659.0, 784.0, 1047.0].iter().enumerate().for_each(|(i, f)| s.blip(i as f32 * 0.07, 0.16, *f)),
        ("arcade", On::Open) => { s.blip(0.0, 0.05, 440.0); s.blip(0.05, 0.08, 660.0) }
        ("arcade", On::Close) => { s.blip(0.0, 0.05, 440.0); s.blip(0.05, 0.08, 293.0) }
        ("arcade", On::Join) => (0..14).for_each(|i| s.blip(i as f32 * 0.05, 0.07, 220.0 * 1.12f32.powi(i))),
        ("wood", On::Login) => [(0.0, 392.0), (0.16, 523.0), (0.32, 659.0), (0.55, 784.0)].iter().for_each(|(a, f)| s.knock(*a, *f)),
        ("wood", On::Logout) => [(0.0, 659.0), (0.18, 523.0), (0.36, 392.0)].iter().for_each(|(a, f)| s.knock(*a, *f)),
        ("wood", On::Notice) => { s.knock(0.0, 620.0); s.knock(0.13, 620.0) }
        ("wood", On::Mail) => { s.knock(0.0, 520.0); s.knock(0.11, 660.0); s.knock(0.22, 830.0) }
        ("wood", On::Open) => s.knock(0.0, 760.0),
        ("wood", On::Close) => s.knock(0.0, 430.0),
        ("wood", On::Join) => (0..9).for_each(|i| s.knock(i as f32 * (0.16 - i as f32 * 0.008), 360.0 + i as f32 * 60.0)),
        ("glass", On::Login) => [(0.0, 659.0), (0.14, 880.0), (0.28, 1319.0)].iter().for_each(|(a, f)| s.ting(*a, *f, 0.2)),
        ("glass", On::Logout) => [(0.0, 1319.0), (0.16, 880.0), (0.32, 659.0)].iter().for_each(|(a, f)| s.ting(*a, *f, 0.2)),
        ("glass", On::Notice) => s.ting(0.0, 1175.0, 0.26),
        ("glass", On::Mail) => { s.ting(0.0, 988.0, 0.2); s.ting(0.13, 1480.0, 0.2) }
        ("glass", On::Open) => s.ting(0.0, 1760.0, 0.1),
        ("glass", On::Close) => s.ting(0.0, 1047.0, 0.1),
        ("glass", On::Join) => (0..8).for_each(|i| s.ting(i as f32 * 0.09, [523.0, 659.0, 784.0, 988.0][i % 4] * if i > 3 { 2.0 } else { 1.0 }, 0.13)),
        ("space", On::Login) => { s.slide(0.0, 1.3, 110.0, 440.0); s.slide(0.3, 1.2, 220.0, 660.0) }
        ("space", On::Logout) => { s.slide(0.0, 1.2, 440.0, 110.0); s.slide(0.1, 1.2, 660.0, 165.0) }
        ("space", On::Notice) => s.slide(0.0, 0.32, 600.0, 1200.0),
        ("space", On::Mail) => { s.slide(0.0, 0.26, 500.0, 1000.0); s.slide(0.22, 0.4, 700.0, 1400.0) }
        ("space", On::Open) => s.slide(0.0, 0.14, 300.0, 700.0),
        ("space", On::Close) => s.slide(0.0, 0.14, 700.0, 300.0),
        ("space", On::Join) => { s.slide(0.0, 1.6, 80.0, 1600.0); s.add(0.0, 1.7, 0.12, |_, x, i| noise(i) * (x * std::f32::consts::PI).sin()) }
        // the telephone: 350 and 440 Hz make the tone it waits with
        (_, On::Login) => { s.pair(0.0, 0.5, 350.0, 440.0); s.pair(0.55, 0.14, 440.0, 554.0); s.pair(0.72, 0.3, 554.0, 659.0) }
        (_, On::Logout) => (0..3).for_each(|i| s.pair(i as f32 * 0.4, 0.22, 480.0, 620.0)),
        (_, On::Notice) => { s.pair(0.0, 0.11, 350.0, 440.0); s.pair(0.16, 0.16, 350.0, 440.0) }
        (_, On::Mail) => { s.pair(0.0, 0.12, 350.0, 440.0); s.pair(0.17, 0.12, 440.0, 554.0); s.pair(0.34, 0.2, 554.0, 659.0) }
        (_, On::Open) => { let (a, b) = keypad(b'6'); s.pair(0.0, 0.07, a, b) }
        (_, On::Close) => { let (a, b) = keypad(b'1'); s.pair(0.0, 0.07, a, b) }
        (_, On::Join) => modem(s),
    }
    t.0
}

/// Off the hook, a number, the answer, and two machines agreeing on terms.
fn modem(s: &mut Tape) {
    s.pair(0.0, 0.45, 350.0, 440.0);
    for (i, d) in b"4040199".iter().enumerate() {
        let (a, b) = keypad(*d);
        s.pair(0.5 + i as f32 * 0.085, 0.06, a, b);
    }
    // it is answered: a high note, then both talk at once
    s.add(1.25, 0.5, 0.16, |t, _, _| sine(2100.0 * t));
    s.add(1.75, 0.45, 0.14, |t, _, _| sine(1650.0 * t) + sine(if (t * 60.0) as i32 % 3 == 0 { 1180.0 } else { 980.0 } * t));
    s.add(2.2, 0.28, 0.2, |t, _, _| sine(1200.0 * t) * sine(75.0 * t) + sine(2400.0 * t) * 0.4);
    let mut low = 0.0;
    s.add(2.45, 1.0, 0.3, |t, x, i| {
        low += (noise(i) - low) * 0.55;
        (low + sine(1800.0 * t) * 0.18 * sine(3.0 * t).abs()) * (1.0 - x * 0.7)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_are_heard_and_none_hurts() {
        for (t, _) in THEMES {
            for (on, n) in ALL {
                let p = render(t, on);
                let peak = p.iter().fold(0.0f32, |a, b| a.max(b.abs()));
                assert!((0.07..0.95).contains(&peak), "{t} {n}: {peak}");
                let secs = p.len() as f32 / RATE;
                assert!(secs < if on == On::Join { 3.6 } else { 1.8 }, "{t} {n}: {secs}");
                assert!(p.iter().all(|v| v.is_finite()));
            }
        }
        let w = wav(&[0.0; 10]);
        assert_eq!((w.len(), &w[36..40]), (64, &b"data"[..]));
        // no two themes are the same
        assert!(render("wood", On::Mail) != render("glass", On::Mail));
    }
    #[test]
    fn keys_of_a_telephone() {
        assert_eq!([keypad(b'1'), keypad(b'5'), keypad(b'9'), keypad(b'0')], [(697.0, 1209.0), (770.0, 1336.0), (852.0, 1477.0), (941.0, 1336.0)]);
    }
}
