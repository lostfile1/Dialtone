//! How a terminal looks. It is as the desktop is, or keeps colours of its own
//! whatever theme the desktop has.

use crate::theme::{bright, colour, mix, readable, Theme};
use crate::{set_setting, setting};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::wrapper::ConnectionExt as _;

/// name in the settings, name, ground, words, cursor
pub const TERMS: [(&str, &str, [u32; 3]); 10] = [
    ("night", "Night", [0x101418, 0xd8dee4, 0xf0b43c]),
    ("black", "Black", [0x000000, 0xd0d0d0, 0xffffff]),
    ("paper", "Paper", [0xfbf8ee, 0x1a1816, 0xb8307c]),
    ("white", "White", [0xffffff, 0x101010, 0x2050c0]),
    ("green", "Green CRT", [0x04140a, 0x7dff9a, 0xd0ffb0]),
    ("amber", "Amber CRT", [0x1a1006, 0xffc060, 0xffe8a0]),
    ("blue", "Old computer", [0x2c2a90, 0xb8b4ff, 0xf0f0ff]),
    ("violet", "Violet", [0x1c1030, 0xf0e4ff, 0xff5fc0]),
    ("deep", "Deep sea", [0x08283a, 0xc8e8f0, 0xffd060]),
    ("wood", "Wood", [0x2c1e16, 0xf0dcc0, 0xf0a040]),
];
/// how large the words are, and the size of the font; none is the small one
/// that every terminal has
pub const SIZES: [(&str, &str, i32); 4] = [("small", "Small", 0), ("medium", "Medium", 11), ("large", "Large", 14), ("huge", "Huge", 18)];

/// black, red, green, yellow, blue, magenta, cyan, grey, and brighter ones
const SIXTEEN: [u32; 16] = [
    0x1c1c20, 0xd04848, 0x4caf50, 0xc8a030, 0x4a80d8, 0xb060c0, 0x30a8a8, 0xc8c8c4, 0x787880, 0xf07070, 0x78d878, 0xf0d060, 0x78a8ff, 0xe088e8, 0x60d8d8, 0xf8f8f4,
];
/// Lines that are ours among the settings all programs on a screen share.
const OURS: &str = "_DIALTONE_RESOURCES";

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Term {
    pub ground: u32,
    pub words: u32,
    pub cursor: u32,
    /// of SIZES
    pub size: usize,
}

impl Term {
    fn of(c: [u32; 3]) -> Term {
        Term { ground: c[0], words: readable(c[1], c[0]), cursor: readable(c[2], c[0]), size: 0 }
    }
    /// One of TERMS, `own`, or as the desktop is.
    pub fn named(id: &str, desk: &Theme) -> Term {
        if id == "own" {
            let t = setting("termown").unwrap_or_default();
            let v: Vec<u32> = t.split(',').filter_map(colour).collect();
            if let [a, b, c] = v[..] {
                return Term { ground: a, words: b, cursor: c, size: 0 };
            }
        }
        Term::of(TERMS.iter().find(|t| t.0 == id).map_or([desk.paper, desk.ink, desk.hot], |t| t.2))
    }
    pub fn load(desk: &Theme) -> Term {
        let size = setting("termsize").and_then(|s| SIZES.iter().position(|x| x.0 == s)).unwrap_or(0);
        Term { size, ..Term::named(&setting("term").unwrap_or_default(), desk) }
    }
    pub fn part(&self, i: usize) -> u32 {
        [self.ground, self.words, self.cursor][i]
    }
    /// Keep these as one's own, and use them.
    pub fn keep_own(&self) {
        set_setting("termown", &format!("#{:06x},#{:06x},#{:06x}", self.ground, self.words, self.cursor));
        set_setting("term", "own");
    }
    /// The sixteen colours programs ask for, so that each can be read.
    pub fn sixteen(&self) -> [u32; 16] {
        let mut v = SIXTEEN;
        for (i, c) in v.iter_mut().enumerate().skip(1) {
            *c = readable(*c, self.ground);
            // the plain ones and the bright ones stay apart
            if i >= 9 && bright(self.ground) < 0.3 {
                *c = mix(*c, 0xffffff, 0.12);
            }
        }
        v
    }

    fn resources(&self) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = [("background", self.ground), ("foreground", self.words), ("cursorColor", self.cursor)].iter().map(|(k, c)| (format!("*VT100.{k}"), format!("#{c:06x}"))).collect();
        v.extend(self.sixteen().iter().enumerate().map(|(i, c)| (format!("*VT100.color{i}"), format!("#{c:06x}"))));
        let k = crate::size_now();
        let points = match SIZES[self.size].2 * k { 0 if k > 1 => 9 * k, n => n };
        if points > 0 {
            v.push(("*VT100.faceName".into(), "Monospace".into()));
            v.push(("*VT100.faceSize".into(), points.to_string()));
        }
        v
    }
    /// How to start one.
    pub fn command(&self) -> String {
        self.resources().iter().fold("xterm".into(), |s, (k, v)| format!("{s} -xrm '{k}: {v}'"))
    }
    /// What tells a terminal that is open to change its colours.
    fn say(&self) -> String {
        let all: String = self.sixteen().iter().enumerate().map(|(i, c)| format!(";{i};#{c:06x}")).collect();
        format!("\x1b]10;#{:06x}\x07\x1b]11;#{:06x}\x07\x1b]12;#{:06x}\x07\x1b]4{all}\x07", self.words, self.ground, self.cursor)
    }
}

impl crate::Ui {
    /// Let terminals that other things start look the same: a program from
    /// the list that runs in one, or a plain `xterm`. Whoever has chosen
    /// colours for them in a file of their own keeps those.
    pub fn share_terminal(&self) {
        let c = &self.conn;
        let get = |a: Atom| c.get_property(false, self.root, a, AtomEnum::STRING, 0, 1 << 18).ok().and_then(|r| r.reply().ok()).map(|r| String::from_utf8_lossy(&r.value).into_owned()).unwrap_or_default();
        let (shared, mine) = (Atom::from(AtomEnum::RESOURCE_MANAGER), self.atom(OURS));
        let ours = get(mine);
        let rest: Vec<String> = get(shared).lines().filter(|l| !ours.lines().any(|o| o == *l)).map(String::from).collect();
        let theirs = rest.iter().any(|l| {
            let k = l.split(':').next().unwrap_or("").to_lowercase();
            (k.contains("xterm") || k.contains("vt100")) && k.ends_with("background")
        });
        let new: Vec<String> = if theirs { vec![] } else { Term::load(&self.theme).resources().iter().map(|(k, v)| format!("{k}:\t{v}")).collect() };
        let text = |v: &[String]| v.iter().map(|l| format!("{l}\n")).collect::<String>();
        let _ = c.change_property8(PropMode::REPLACE, self.root, mine, AtomEnum::STRING, text(&new).as_bytes());
        let _ = c.change_property8(PropMode::REPLACE, self.root, shared, AtomEnum::STRING, (text(&rest) + &text(&new)).as_bytes());
        let _ = c.flush();
    }
}

/// Have the terminals change that were started from the desktop and are open
/// on this screen.
pub fn change_open_terminals(t: &Term) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let Ok(display) = std::env::var("DISPLAY") else { return };
    let procs: Vec<u32> = std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect();
    let ours: Vec<u32> = procs.iter().copied().filter(|p| {
        let has = |f: &str, part: &[u8]| std::fs::read(format!("/proc/{p}/{f}")).is_ok_and(|b| b.split(|c| *c == 0).any(|a| a.starts_with(part)));
        has("cmdline", b"*VT100.background:") && std::fs::read(format!("/proc/{p}/environ")).is_ok_and(|b| b.split(|c| *c == 0).any(|a| a == format!("DISPLAY={display}").as_bytes()))
    }).collect();
    if ours.is_empty() {
        return;
    }
    let mut lines = std::collections::BTreeSet::new();
    for p in procs {
        // name in brackets, then state, parent, group, session, terminal
        let Ok(s) = std::fs::read_to_string(format!("/proc/{p}/stat")) else { continue };
        let f: Vec<&str> = s.rsplit_once(')').map_or(vec![], |s| s.1.split_whitespace().collect());
        let (Some(parent), Some(tty)) = (f.get(1).and_then(|n| n.parse::<u32>().ok()), f.get(4).and_then(|n| n.parse::<u32>().ok())) else { continue };
        let major = tty >> 8 & 0xfff;
        if ours.contains(&parent) && (136..144).contains(&major) {
            lines.insert((major - 136) * 256 + (tty & 0xff | tty >> 12 & 0xfff00));
        }
    }
    const NO_WAIT_NO_TTY: i32 = 0o4000 | 0o400;
    for n in lines {
        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).custom_flags(NO_WAIT_NO_TTY).open(format!("/dev/pts/{n}")) {
            let _ = f.write_all(t.say().as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{contrast, THEMES};
    #[test]
    fn all_can_be_read() {
        let desks = THEMES.iter().map(|t| Term::named("", &Theme::of(&t.2)));
        for t in TERMS.iter().map(|t| Term::of(t.2)).chain(desks) {
            assert!(contrast(t.words, t.ground) >= 4.0 && contrast(t.cursor, t.ground) >= 4.0, "{t:?}");
            for c in &t.sixteen()[1..] {
                assert!(contrast(*c, t.ground) >= 3.9, "{c:06x} on {:06x}", t.ground);
            }
        }
        assert!(TERMS.iter().all(|t| !["", "own", "desktop"].contains(&t.0)));
    }
}
