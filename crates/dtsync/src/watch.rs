//! Looks in at the worlds in our list now and then, as one looks in a
//! letterbox, and says what is there for us: letters, gifts, what happened
//! at our home, events, and somebody calling our name in a channel. Where
//! we are inside already, the world browser and the chat say so.

use dtnet::{talk, Me, Peek};
use proto::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(150);
const TOLD_MAX: usize = 200;

pub enum Go {
    Mail,
    Shared(String),
    Chat(String),
    World(String),
}
pub struct Notice {
    pub title: String,
    pub text: String,
    pub go: Go,
}

/// What we have told already, for each world by its key.
#[derive(Serialize, Deserialize, Default)]
struct Told {
    #[serde(default)]
    word: u64,
    #[serde(default)]
    marks: Vec<String>,
}
impl Told {
    fn first(&mut self, what: String) -> bool {
        let m = sha256_hex(what.as_bytes())[..16].to_string();
        if self.marks.contains(&m) {
            return false;
        }
        self.marks.push(m);
        if self.marks.len() > TOLD_MAX {
            self.marks.remove(0);
        }
        true
    }
}

fn path() -> PathBuf {
    dtnet::home().join(".cache/dialtone/told.json")
}

/// "ann, tom and 2 more"
fn some(v: &[String]) -> String {
    let short: Vec<String> = v.iter().map(|n| clean_text(n.split('#').next().unwrap_or(""), 16)).collect();
    match &short[..] {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, r @ ..] => format!("{a}, {b} and {} more", r.len()),
    }
}

/// One world. `Err` if it can't be reached.
fn look(addr: &str, id: &Identity, told: &mut BTreeMap<String, Told>, ignored: &BTreeMap<String, String>, out: &mut Vec<Notice>) -> Result<(), String> {
    let mut w = dtnet::dial(addr, None, Duration::from_secs(4))?;
    let me = Me { nick: dtnet::nick(), ..Me::default() };
    let Peek { name, mut new_mail, .. } = dtnet::peek(&mut w, addr, id, &me)?;
    new_mail.retain(|n| !ignored.values().any(|i| i == n));
    if !new_mail.is_empty() {
        new_mail.dedup();
        out.push(Notice { title: format!("Letter in {name}"), text: format!("{} wrote to you.", some(&new_mail)), go: Go::Mail });
    }
    let t = told.entry(w.world_key.clone()).or_default();
    w.send(&C2S::News { since: 0 })?;
    // an older world knows nothing of this
    let Ok(S2C::News { inside, given, missed, soon, named }) = w.recv() else { return Ok(()) };
    let read = talk::read_marks(&w.world_key);
    let last = named.iter().map(|n| n.1.n).max().unwrap_or(0);
    if !inside {
        for (channel, l) in named.iter().filter(|(c, l)| l.n > t.word.max(read.get(c).copied().unwrap_or(0)) && !ignored.contains_key(&l.key)) {
            out.push(Notice { title: format!("{} mentioned you in {name}", clean_text(l.from.split('#').next().unwrap_or(""), 16)), text: format!("#{}: {}", clean_text(channel, 16), clean_text(&l.text, 200)), go: Go::Chat(addr.into()) });
        }
        if !given.is_empty() && t.first(format!("given {given:?}")) {
            out.push(Notice { title: format!("Files in {name}"), text: format!("{} shared something with you.", some(&given)), go: Go::Shared(addr.into()) });
        }
        let new: Vec<String> = missed.iter().filter(|(at, text)| t.first(format!("missed {at} {text}"))).map(|m| clean_text(&m.1, 120)).collect();
        if let Some(last) = new.last() {
            out.push(Notice { title: format!("At your home in {name}"), text: if new.len() > 1 { format!("{last} And {} more.", new.len() - 1) } else { last.clone() }, go: Go::World(addr.into()) });
        }
    }
    for (when, text) in &soon {
        if t.first(format!("soon {when} {text}")) && !inside {
            let in_ = when.saturating_sub(now()).div_ceil(60);
            out.push(Notice { title: if in_ > 0 { format!("In {in_} min in {name}") } else { format!("It begins in {name}") }, text: clean_text(text, 200), go: Go::World(addr.into()) });
        }
    }
    t.word = t.word.max(last);
    Ok(())
}

pub fn run(tell: Sender<Notice>) {
    let Ok(id) = dtnet::identity() else { return };
    // those that didn't answer are asked less and less often
    let mut later: BTreeMap<String, (Instant, u32)> = BTreeMap::new();
    let wait: Duration = std::env::var("DIALTONE_WATCH").ok().and_then(|s| s.parse().ok()).map_or(EVERY, Duration::from_secs);
    std::thread::sleep(wait.min(Duration::from_secs(20)));
    loop {
        if dtui::setting("watch").as_deref() != Some("off") {
            let mut told: BTreeMap<String, Told> = std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
            let ignored = talk::ignored();
            let mut out = vec![];
            for (addr, _) in dtnet::bookmarks().into_iter().take(50) {
                if later.get(&addr).is_some_and(|l| l.0 > Instant::now()) {
                    continue;
                }
                match look(&addr, &id, &mut told, &ignored, &mut out) {
                    Ok(()) => {
                        later.remove(&addr);
                    }
                    Err(_) => {
                        let n = later.get(&addr).map_or(1, |l| (l.1 * 2).min(16));
                        later.insert(addr, (Instant::now() + wait * n, n));
                    }
                }
            }
            let _ = std::fs::create_dir_all(path().parent().unwrap());
            let _ = dtnet::write_file(&path(), &serde_json::to_string(&told).unwrap_or_default());
            // never a flood
            let more = out.len().saturating_sub(6);
            for n in out.into_iter().take(6) {
                if tell.send(n).is_err() {
                    return;
                }
            }
            if more > 0 {
                let _ = tell.send(Notice { title: "And more".into(), text: format!("{more} more things wait for you in your worlds."), go: Go::Mail });
            }
        }
        std::thread::sleep(wait);
    }
}
