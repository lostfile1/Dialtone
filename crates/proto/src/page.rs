//! The page of a home: a few marks make it look like one of the first pages
//! people had. It is plain text, so it can be written anywhere.

use serde::{Deserialize, Serialize};

pub const TEXT_MAX: usize = 6000;
pub const LINES_MAX: usize = 200;

/// (its name, the ground, words, headings, links)
pub const STYLES: [(&str, u32, u32, u32, u32); 8] = [
    ("paper", 0xfbf8ee, 0x1c1a18, 0x4b2a8c, 0x1848c0),
    ("night", 0x0c1030, 0xe8e8f8, 0xf2c230, 0x70c8ff),
    ("stars", 0x000008, 0xffffff, 0xff70b0, 0x60f0c0),
    ("mint", 0xd4f0e0, 0x10382c, 0x106848, 0x7a1c80),
    ("rose", 0xffe4ec, 0x40142a, 0xc02868, 0x3040b0),
    ("terminal", 0x04120a, 0x60f090, 0xc8ffd0, 0xf2c230),
    ("bricks", 0x8a4232, 0xffffff, 0xffe890, 0xc8f0ff),
    ("clouds", 0x9cc8f0, 0x102040, 0x1c3c8c, 0x4b2a8c),
];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct View {
    pub home: String,
    pub by: String,
    pub text: String,
    /// how many have looked at it; each person counts once a day
    pub visits: u64,
    /// when it was last written
    pub changed: u64,
    pub mine: bool,
    /// lines in the guestbook
    pub book: u32,
    /// the homes with a page before and after this one, going round
    pub prev: Option<String>,
    pub next: Option<String>,
    /// its pictures, by the number that `!photo` has, and their SHA-256
    #[serde(default)]
    pub photos: Vec<(u32, String)>,
}
/// on one page
pub const PHOTOS_MAX: usize = 6;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Act {
    Look,
    Set { text: String },
    /// Add a picture, as hex, at the end of the page.
    Photo { data: String },
    /// Send us the picture with this SHA-256.
    Get { id: String },
}

/// One piece of a page, as it is to be drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Head(String),
    Small(String),
    Text(String),
    Item(String),
    Quote(String),
    Rule,
    /// to another home of the same world, and what it says
    Link(String, String),
    Icons(Vec<String>),
    Photo(u32),
}

/// The style a page asks for, and what is on it.
pub fn read(text: &str) -> (usize, Vec<Block>) {
    let mut style = 0;
    let mut out = vec![];
    for l in text.lines().take(LINES_MAX) {
        let l = l.trim_end();
        let t = l.trim_start();
        if let Some(s) = t.strip_prefix("!style ") {
            style = STYLES.iter().position(|x| x.0 == s.trim().to_lowercase()).unwrap_or(style);
        } else if let Some(n) = t.strip_prefix("!photo ").and_then(|n| n.trim().parse().ok()) {
            out.push(Block::Photo(n));
        } else if let Some(h) = t.strip_prefix("## ") {
            out.push(Block::Small(h.trim().into()));
        } else if let Some(h) = t.strip_prefix("# ") {
            out.push(Block::Head(h.trim().into()));
        } else if let Some(i) = t.strip_prefix("* ").or_else(|| t.strip_prefix("- ")) {
            out.push(Block::Item(i.trim().into()));
        } else if let Some(q) = t.strip_prefix("> ") {
            out.push(Block::Quote(q.trim().into()));
        } else if t.len() >= 3 && t.bytes().all(|b| b == b'-') {
            out.push(Block::Rule);
        } else if let Some(k) = t.strip_prefix("->").map(str::trim).filter(|k| !k.is_empty()) {
            let (to, say) = k.split_once(' ').unwrap_or((k, k));
            out.push(Block::Link(crate::homes::slug(to), say.trim().into()));
        } else if let Some(i) = t.strip_prefix(':').and_then(|i| i.strip_suffix(':')).filter(|i| !i.is_empty()) {
            out.push(Block::Icons(i.split_whitespace().take(24).map(|s| s.to_lowercase()).collect()));
        } else {
            out.push(Block::Text(t.into()));
        }
    }
    (style, out)
}

/// What a page starts as, for its owner to change.
pub fn first(name: &str, by: &str) -> String {
    let by = by.split('#').next().unwrap_or("");
    format!("!style paper\n# Welcome to {name}\n:star star star:\nThis is the home page of {by}.\n\n## About me\nWrite something here.\n\n## Things I like\n* old computers\n* long walks to the edge of the map\n\n---\n> Under construction\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_page() {
        let (s, b) = read("!style Night\n# Hi\n## you\nwords\n\n* one\n- two\n---\n-> Mira's my friend\n->finn\n:star heart:\n> so\n!style nothing\n::\n->\n!photo 2\n!photo x");
        assert_eq!(STYLES[s].0, "night");
        let l = |a: &str, b: &str| Block::Link(a.into(), b.into());
        assert_eq!(b, [Block::Head("Hi".into()), Block::Small("you".into()), Block::Text("words".into()), Block::Text("".into()), Block::Item("one".into()), Block::Item("two".into()), Block::Rule, l("miras", "my friend"), l("finn", "finn"), Block::Icons(vec!["star".into(), "heart".into()]), Block::Quote("so".into()), Block::Text("::".into()), Block::Text("->".into()), Block::Photo(2), Block::Text("!photo x".into())]);
        assert!(first("mira", "mira#12345678").len() < TEXT_MAX && read(&first("a", "b")).1.len() > 8);
        assert_eq!(read(&"x\n".repeat(999)).1.len(), LINES_MAX);
    }
}
