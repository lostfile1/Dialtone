//! The ranks of a world: who has them, what they allow, and giving them.
//! Changing one is a command, so what can be done here can be typed too.

use super::*;
use crate::lists::{Icon, List, Row};
use proto::ranks::{View, COLORS, MAY, NAME_MAX, PREFIX_MAX};

/// Stands before a badge in the log. Nothing anyone sends can hold it.
const MARK: char = '\u{1}';

#[derive(Default)]
pub struct Ranks {
    list: Vec<View>,
    edit: bool,
    /// giving ranks to this person: their key and name
    who: Option<(String, String)>,
}

/// A line for the log with the badge first.
pub fn with_badge(b: Option<&proto::ranks::Badge>, line: String) -> String {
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

impl App {
    pub fn open_ranks(&mut self, who: Option<(String, String)>) {
        if matches!(&self.screen, Screen::World(s) if s.ver < 7) {
            return self.say(pal::HOT, "This world runs an older Dialtone, which has no ranks.".into());
        }
        self.ranks = Ranks { who, ..Ranks::default() };
        self.overlay = Overlay::Ranks(0);
        self.send(C2S::Ranks { on: true });
    }
    pub fn close_ranks(&mut self) {
        self.overlay = Overlay::None;
        self.send(C2S::Ranks { on: false });
    }
    pub fn ranks_msg(&mut self, mut ranks: Vec<View>, edit: bool) {
        ranks.truncate(64);
        for r in &mut ranks {
            r.name = clean_text(&r.name, NAME_MAX);
            r.badge.text = r.badge.plain();
            for p in &mut r.people {
                p.1 = dtnet::true_name(&p.1, &p.0);
            }
        }
        (self.ranks.list, self.ranks.edit) = (ranks, edit);
        match &self.overlay {
            // it was asked for by typing
            Overlay::None => self.overlay = Overlay::Ranks(0),
            Overlay::Rank(n, _) if !self.ranks.list.iter().any(|r| r.name == *n) => self.overlay = Overlay::Ranks(0),
            _ => {}
        }
    }

    fn rank_named(&self, name: &str) -> Option<&View> {
        self.ranks.list.iter().find(|r| r.name == name)
    }
    fn shown(r: &View) -> String {
        if r.badge.text.is_empty() { r.name.clone() } else { format!("{}  [{}]", r.name, r.badge.text) }
    }

    pub fn ranks_list(&self, sel: usize) -> List {
        let row = |left: String, right: String| Row { left, right, icon: Icon::None };
        if let Some((key, name)) = &self.ranks.who {
            let rows = self.ranks.list.iter().filter(|r| r.give).map(|r| row(format!("[{}] {}", if r.people.iter().any(|p| p.0 == *key) { "x" } else { " " }, Self::shown(r)), String::new())).collect();
            return List { title: format!("Ranks of {name}"), rows, sel, empty: "There is no rank you can give.", foot: vec!["Enter: give it or take it back   Esc: close"] };
        }
        let mut rows: Vec<Row> = self.ranks.list.iter().map(|r| row(Self::shown(r), match r.people.len() {
            0 => "nobody".into(),
            1 => r.people[0].1.clone(),
            n => format!("{n} people"),
        })).collect();
        if self.ranks.edit {
            rows.push(row("New rank...".into(), String::new()));
        }
        List { title: "Ranks in this world".into(), rows, sel, empty: "Asking...", foot: vec!["Enter: what it may do, and who has it   Esc: close", if self.ranks.edit { "+ and -: move it up or down   Higher ones stand above lower ones" } else { "Click a person to give them a rank, if yours allows that" }] }
    }
    /// The rows above what the rank may do.
    fn rank_top(&self, name: &str) -> usize {
        if self.ranks.edit { if name == "owner" { 2 } else { 3 } } else { 0 }
    }
    pub fn rank_list(&self, name: &str, sel: usize) -> List {
        let row = |left: String, right: String| Row { left, right, icon: Icon::None };
        let mut rows = vec![];
        if let Some(r) = self.rank_named(name) {
            if self.ranks.edit {
                rows.push(row("Prefix...".into(), if r.badge.text.is_empty() { "none".into() } else { format!("[{}]", r.badge.text) }));
                rows.push(row("Colour".into(), COLORS[r.badge.color as usize % COLORS.len()].0.into()));
                if name != "owner" {
                    rows.push(row("Delete this rank...".into(), String::new()));
                }
            }
            rows.extend(MAY.iter().map(|m| row(format!("[{}] {}", if r.may.iter().any(|x| x == m.0) { "x" } else { " " }, m.1), m.0.into())));
            rows.extend(r.people.iter().map(|p| row(p.1.clone(), "has it".into())));
        }
        List { title: format!("The rank {name}"), rows, sel, empty: "It is gone.", foot: vec![if self.ranks.edit { "Enter: change it   Esc: back" } else { "Esc: back" }] }
    }

    fn command(&mut self, text: String) {
        self.send(C2S::Chat { text });
    }
    /// Let them type the rest.
    fn ask_rest(&mut self, text: String) {
        self.close_ranks();
        self.chat.input = text;
        self.open_chat(true);
    }
    pub fn ranks_choose(&mut self, sel: usize) {
        if let Some((key, _)) = self.ranks.who.clone() {
            if let Some(r) = self.ranks.list.iter().filter(|r| r.give).nth(sel) {
                let give = !r.people.iter().any(|p| p.0 == key);
                let line = format!("/rank {} #{} {}", if give { "give" } else { "take" }, &key[..12.min(key.len())], r.name);
                self.command(line);
                self.send(C2S::Ranks { on: true });
            }
            return;
        }
        match self.ranks.list.get(sel) {
            Some(r) => self.overlay = Overlay::Rank(r.name.clone(), 0),
            None if self.ranks.edit => self.ask_rest("/rank new ".into()),
            None => {}
        }
    }
    pub fn rank_choose(&mut self, name: String, sel: usize) {
        let Some(r) = self.rank_named(&name).cloned().filter(|_| self.ranks.edit) else { return };
        let top = self.rank_top(&name);
        match sel {
            0 => self.ask_rest(format!("/rank prefix {name} ")),
            1 => {
                let next = COLORS[(r.badge.color as usize + 1) % COLORS.len()].0;
                self.command(format!("/rank color {name} {next}"));
            }
            2 if top == 3 => self.ask_rest(format!("/rank delete {name}")),
            _ => {
                let Some(m) = MAY.get(sel - top).filter(|_| name != "owner") else { return };
                let on = r.may.iter().any(|x| x == m.0);
                self.command(format!("/rank {} {name} {}", if on { "deny" } else { "allow" }, m.0));
            }
        }
    }
    pub fn ranks_char(&mut self, c: char, sel: usize) {
        let up = match c { '+' | '=' => true, '-' => false, 'p' => return self.close_ranks(), _ => return };
        if self.ranks.who.is_some() || !self.ranks.edit || sel == 0 || sel >= self.ranks.list.len() {
            return;
        }
        let name = self.ranks.list[sel].name.clone();
        self.command(format!("/rank {} {name}", if up { "up" } else { "down" }));
        let to = if up { sel - 1 } else { sel + 1 };
        self.overlay = Overlay::Ranks(to.clamp(1, self.ranks.list.len() - 1));
    }
}
const _: () = assert!(PREFIX_MAX < 20);
