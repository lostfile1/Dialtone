//! What the chat program and the world browser say to each other, on this
//! computer, and what they show the same way.

use proto::ranks::{Badge, COLORS};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

/// From the world browser to the chat.
#[derive(Serialize, Deserialize, Debug)]
pub enum ToChat {
    /// We are in this world now; `win` is our window.
    World {
        name: String,
        key: String,
        addr: String,
        win: u32,
        /// what the world speaks; see `proto::PROTO`
        #[serde(default)]
        ver: u32,
    },
    /// We have left it.
    Gone,
    /// and their keys, in the same order
    People {
        names: Vec<String>,
        #[serde(default)]
        keys: Vec<String>,
    },
    /// Colour and text of new lines.
    Lines { lines: Vec<(u32, String)> },
    /// Something about channels, as the world said it.
    Passed { m: proto::S2C },
    /// Come to the front, with this on the line to type on if there is any.
    Raise { typed: Option<String> },
}
/// And back.
#[derive(Serialize, Deserialize, Debug)]
pub enum FromChat {
    Here { win: u32 },
    Line { text: String },
    Passed { m: proto::C2S },
}

/// Where the chat listens. Each screen has its own.
pub fn socket() -> PathBuf {
    let screen: String = std::env::var("DISPLAY").unwrap_or_default().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    crate::home().join(".cache/dialtone").join(format!("chat{screen}"))
}

pub fn send<T: Serialize>(to: &mut UnixStream, m: &T) -> std::io::Result<()> {
    let mut t = serde_json::to_string(m)?;
    t.push('\n');
    to.write_all(t.as_bytes())
}

/// Stands before a badge in a log. Nothing anyone sends can hold it.
const MARK: char = '\u{1}';

/// A line for the log with the badge first.
pub fn with_badge(b: Option<&Badge>, line: String) -> String {
    match b.map(|b| (b.color as usize % COLORS.len(), b.plain())).filter(|b| !b.1.is_empty()) {
        Some((c, t)) => format!("{MARK}{}[{t}] {line}", (b'a' + c as u8) as char),
        None => line,
    }
}
/// A line of the log as it is shown, and how many letters of it in which
/// colour.
pub fn split_badge(line: &str) -> (&str, Option<(usize, u32)>) {
    let Some(rest) = line.strip_prefix(MARK) else { return (line, None) };
    let c = rest.as_bytes().first().map_or(0, |b| b.wrapping_sub(b'a')) as usize % COLORS.len();
    let rest = rest.get(1..).unwrap_or("");
    let n = rest.find(']').map_or(0, |i| rest[..=i].chars().count());
    (rest, Some((n, COLORS[c].1)))
}

/// Stands before what was said before we came, so that a chat that was there
/// already can leave it out.
pub const EARLIER: char = '\u{3}';
/// Who said something, by their key, and whether as a bot or from a phone.
pub fn said_by(from: &str, key: &str) -> String {
    let how = [" (bot)", " (phone)"].into_iter().find(|h| from.ends_with(h)).unwrap_or("");
    format!("{}{how}", crate::true_name(from, key))
}
/// A line of a channel, for the log.
pub fn word(l: &proto::Word) -> String {
    let badge = l.badge.as_ref().map(|b| Badge { text: b.plain(), color: b.color });
    let old = if proto::now().saturating_sub(l.time) > 600 { format!("  ({})", crate::ago(l.time)) } else { String::new() };
    with_badge(badge.as_ref(), format!("<{}> {}{old}", said_by(&l.from, &l.key), proto::clean_text(&l.text, 400)))
}

fn read_path() -> PathBuf {
    proto::config_dir().join("read")
}
/// How far we have read the channels of a world.
pub fn read_marks(world: &str) -> BTreeMap<String, u64> {
    std::fs::read_to_string(read_path()).unwrap_or_default().lines().filter_map(|l| {
        let mut p = l.split('\t');
        (p.next()? == world).then_some(())?;
        Some((p.next()?.to_string(), p.next()?.parse().ok()?))
    }).collect()
}
pub fn mark_read(world: &str, channel: &str, n: u64) {
    let _turn = dtkeep::lock();
    let old = std::fs::read_to_string(read_path()).unwrap_or_default();
    let mine = format!("{world}\t{channel}\t");
    let text: String = old.lines().filter(|l| !l.starts_with(&mine)).map(|l| format!("{l}\n")).collect();
    let _ = crate::write_file(&read_path(), &format!("{text}{mine}{n}\n"));
}

/// A line said before we came.
pub fn earlier(l: &proto::Said) -> String {
    let badge = l.badge.as_ref().map(|b| Badge { text: b.plain(), color: b.color });
    let line = format!("<{}> {}  ({})", said_by(&l.from, &l.key), proto::clean_text(&l.text, 200), crate::ago(l.time));
    format!("{EARLIER}{}", with_badge(badge.as_ref(), line))
}

/// Someone shares something with us: what to say of it, and whether we want
/// to hear of them at all.
pub fn given(me: &proto::Identity, by: &str, name: &str, id: &str, meta: &str) -> Option<(String, String)> {
    if by.is_empty() {
        let who: Vec<String> = name.split(", ").take(5).map(|n| proto::clean_text(n.split('#').next().unwrap_or(""), 16)).collect();
        return Some(("While you were out".into(), format!("{} shared something with you.", who.join(", "))));
    }
    if ignored().contains_key(by) || by == me.public_hex() {
        return None;
    }
    let what = proto::store::Meta::open(me, by, id, meta).map_or("something".into(), |m| format!("\"{}\"", proto::clean_text(crate::store::last(&m.name), 60)));
    Some((format!("From {}", crate::true_name(name, by)), format!("{} shares {what} with you.", proto::clean_text(name.split('#').next().unwrap_or(""), 16))))
}

/// Is somebody saying this name?
pub fn names(text: &str, nick: &str) -> bool {
    let nick = nick.to_lowercase();
    text.to_lowercase().split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-')).any(|w| w == nick)
}

fn ignored_path() -> PathBuf {
    proto::config_dir().join("ignored")
}
/// Whom we don't want to see or hear: their key, and a name to know them by.
pub fn ignored() -> BTreeMap<String, String> {
    std::fs::read_to_string(ignored_path()).unwrap_or_default().lines().filter_map(|l| l.split_once('\t')).map(|(k, n)| (k.to_string(), n.to_string())).collect()
}
/// Ignore them, or no more. True if they are ignored now, and all who are.
pub fn ignore(key: &str, name: &str) -> (bool, BTreeMap<String, String>) {
    let all = crate::change(ignored, save_ignored, |i| if i.remove(key).is_none() {
        i.insert(key.into(), name.into());
    }).unwrap_or_else(|_| ignored());
    (all.contains_key(key), all)
}
fn save_ignored(i: &BTreeMap<String, String>) -> std::io::Result<()> {
    let text: String = i.iter().map(|(k, n)| format!("{k}\t{n}\n")).collect();
    crate::write_file(&ignored_path(), &text)
}

/// A player as the world describes them, but named by their key.
pub fn honest(mut p: proto::Player) -> proto::Player {
    p.name = match p.bot {
        // people can't have brackets in their names, so this can't be faked
        0 if p.phone => format!("{} (phone)", crate::true_name(&p.name, &p.key)),
        0 => crate::true_name(&p.name, &p.key),
        2 => proto::clean_text(&p.name, 30),
        _ => format!("{} (bot)", crate::true_name(&p.name, &p.key)),
    };
    p.badge = p.badge.filter(|_| p.bot != 2).map(|b| Badge { text: b.plain(), color: b.color }).filter(|b| !b.text.is_empty());
    p.sprite = p.sprite.filter(|s| proto::sprite_ok(s));
    p
}
/// Those here, for the line above the chat.
/// The second is their key, or empty for one without.
pub fn here<'a>(players: impl Iterator<Item = &'a proto::Player>) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = players.map(|p| (format!("{}{}", p.name.split('#').next().unwrap_or(""), if p.phone { " (phone)" } else if p.away { " (chat)" } else { "" }), if p.bot == 0 { p.key.clone() } else { String::new() })).collect();
    v.sort();
    v
}
