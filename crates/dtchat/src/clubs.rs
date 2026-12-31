//! The clubs of the world in front: which there are, joining one, and who
//! is in it. All that is done here goes to the world as words typed.

use super::*;
use proto::clubs::{Card, LEADER, MEMBER, NONE, OFFICER, PEOPLE_MAX};

#[derive(Default)]
pub struct View {
    /// the one chosen, and the person in it
    club: Option<String>,
    who: Option<String>,
    top: usize,
    people_top: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Do {
    New,
    Join,
    Leave,
    Channel,
    Files,
    Home,
    Invite,
    Open,
    Close,
    Officer,
    Hand,
    Remove,
    Accept,
    Refuse,
}

/// Nothing of it can look like something else.
pub fn honest(list: Vec<Card>) -> Vec<Card> {
    list.into_iter().take(300).map(|c| Card {
        name: clean_text(&c.name, 16),
        about: clean_text(&c.about, 160),
        leader: clean_text(&c.leader, 30),
        home: c.home.map(|h| clean_text(&h, 40)),
        shelf: c.shelf.filter(|s| proto::store::shelf_ok(s)),
        people: c.people.into_iter().take(PEOPLE_MAX).map(|p| (clean_text(&p.0, 30), p.1, p.2)).collect(),
        wants: c.wants.iter().take(60).map(|n| clean_text(n, 30)).collect(),
        ..c
    }).collect()
}

/// Where the parts are.
struct Lay {
    list: i32,
    rows: usize,
    row: i32,
    /// what is about the chosen one
    card: i32,
    buttons: i32,
    people: i32,
    people_rows: usize,
    /// the line typed
    line: i32,
}

impl App {
    pub fn show_clubs(&mut self) {
        self.pick = None;
        if self.club.take().is_none() {
            self.club = Some(View::default());
            self.open_clubs();
        }
    }
    /// Ask the world; from then on it says what changes.
    pub fn open_clubs(&mut self) {
        if let Some(t) = self.tabs.get_mut(self.at) {
            t.answer.clear();
            t.send(&mut self.browsers, C2S::Clubs);
        }
        self.club = Some(View::default());
    }
    fn cards(&self) -> &[Card] {
        self.tabs.get(self.at).and_then(|t| t.clubs.as_ref()).map_or(&[], |c| &c.0)
    }
    fn card(&self) -> Option<&Card> {
        let v = self.club.as_ref()?;
        self.cards().iter().find(|c| Some(&c.name) == v.club.as_ref())
    }
    /// Those who ask to join first, with nothing before their names.
    fn club_people(&self) -> Vec<(String, u8, bool)> {
        self.card().map_or(vec![], |c| c.wants.iter().map(|n| (n.clone(), NONE, true)).chain(c.people.iter().cloned()).collect())
    }
    fn lay(&self) -> Lay {
        let ch = self.ui.ch as i32;
        let row = ch + 6;
        let list = self.below() + 8;
        let line = self.h - ch - 16;
        let room = line - list - 8 - (ch + 4);
        let rows = if self.card().is_some() { (room / 3 / row).max(2) } else { (room - 34) / row };
        let card = list + rows.max(1) * row + 10;
        let buttons = if self.card().is_some() { card + 2 * (ch + 3) } else { card };
        let people = self.club_buttons(0).last().map_or(buttons, |b| buttons + b.1 + 30) + 6;
        Lay { list, rows: rows.max(1) as usize, row, card, buttons, people, people_rows: ((line - (ch + 10) - people) / row).max(0) as usize, line }
    }
    /// x, y, width, words.
    fn club_buttons(&self, top: i32) -> Vec<(i32, i32, i32, &'static str, Do)> {
        let mut v: Vec<(&'static str, Do)> = vec![];
        let mut second: Vec<(&'static str, Do)> = vec![];
        let Some(c) = self.card() else {
            let may = self.tabs.get(self.at).and_then(|t| t.clubs.as_ref()).is_some_and(|c| c.1);
            return if may { vec![(8, top, self.ui.text_w("Start a club...") + 20, "Start a club...", Do::New)] } else { vec![] };
        };
        if c.mine == NONE {
            v.push(if c.invited { ("Say yes", Do::Join) } else if c.asked { ("Don't ask any more", Do::Leave) } else if c.open { ("Join", Do::Join) } else { ("Ask to join", Do::Join) });
            if c.invited {
                v.push(("No, thanks", Do::Leave));
            }
            if c.home.is_some() {
                v.push(("Home", Do::Home));
            }
        } else {
            v.extend([("Channel", Do::Channel), ("Files", Do::Files)]);
            if c.home.is_some() || c.mine >= OFFICER {
                v.push((if c.home.is_some() { "Home" } else { "Make its home" }, Do::Home));
            }
            if c.mine >= OFFICER {
                v.push(("Invite...", Do::Invite));
            }
            if c.mine == LEADER {
                v.push((if c.open { "Only by asking" } else { "Open to everyone" }, Do::Open));
            }
            v.push(if c.mine == LEADER { ("Close...", Do::Close) } else { ("Leave", Do::Leave) });
        }
        let who = self.club.as_ref().and_then(|v| v.who.as_ref()).and_then(|w| self.club_people().into_iter().find(|p| p.0 == *w));
        if let Some(p) = who.filter(|p| p.1 < c.mine) {
            if p.1 == NONE {
                second.extend([("Let in", Do::Accept), ("Refuse", Do::Refuse)]);
            } else {
                if c.mine == LEADER {
                    second.extend([(if p.1 == MEMBER { "Make officer" } else { "Make member" }, Do::Officer), ("Hand the club over", Do::Hand)]);
                }
                second.push(("Put out", Do::Remove));
            }
        }
        let mut out = vec![];
        let mut y = 0;
        for v in [v, second].into_iter().filter(|v| !v.is_empty()) {
            let mut x = 8;
            for (t, d) in v {
                let w = self.ui.text_w(t) + 14;
                if x > 8 && x + w > self.w - 6 {
                    (x, y) = (8, y + 30);
                }
                out.push((x, top + y, w, t, d));
                x += w + 4;
            }
            y += 30;
        }
        out
    }

    fn club_do(&mut self, d: Do) {
        let c = self.card().cloned().unwrap_or_default();
        let n = c.name.clone();
        let who = self.club.as_ref().and_then(|v| v.who.clone()).unwrap_or_default();
        let peer = self.club_people().iter().find(|p| p.0 == who).map_or(NONE, |p| p.1);
        let mut kept = None;
        let line = match d {
            Do::New => return self.club_type("/club new "),
            Do::Invite => return self.club_type(&format!("/club invite {n} ")),
            Do::Channel => {
                self.club = None;
                if let Some(t) = self.tabs.get_mut(self.at) {
                    t.chan = Some(n);
                    t.look(&mut self.browsers);
                }
                return;
            }
            Do::Files => {
                if let (Some(t), Some(s)) = (self.tabs.get(self.at), &c.shelf) {
                    dtui::drag::errand(&["--storage", &t.addr, "--shelf", s, &format!("club {n}")], &[]);
                }
                return;
            }
            Do::Close => {
                // the world says what goes with it; Enter then does it
                kept = Some(format!("/club close {n} yes"));
                format!("/club close {n}")
            }
            Do::Hand => return self.club_type(&format!("/club leader {n} {who}")),
            Do::Join => format!("/club join {n}"),
            Do::Leave => format!("/club leave {n}"),
            Do::Home => format!("/club home {n}"),
            Do::Open => format!("/club {} {n}", if c.open { "closed" } else { "open" }),
            Do::Officer => format!("/club {} {n} {who}", if peer == MEMBER { "officer" } else { "member" }),
            Do::Remove => format!("/club remove {n} {who}"),
            Do::Accept => format!("/club accept {n} {who}"),
            Do::Refuse => format!("/club refuse {n} {who}"),
        };
        if let Some(t) = self.tabs.get_mut(self.at) {
            let was = std::mem::replace(&mut t.typed, line);
            self.enter();
            self.tabs[self.at].typed = kept.unwrap_or(was);
        }
    }
    fn club_type(&mut self, s: &str) {
        if let Some(t) = self.tabs.get_mut(self.at) {
            t.typed = s.into();
        }
    }
    pub fn club_wheel(&mut self, down: bool) {
        let (n, people, l) = (self.cards().len(), self.club_people().len(), self.lay());
        let Some(v) = &mut self.club else { return };
        let (at, most) = if v.club.is_some() && people > l.people_rows { (&mut v.people_top, people - l.people_rows) } else { (&mut v.top, n.saturating_sub(l.rows)) };
        *at = if down { (*at + 2).min(most) } else { at.saturating_sub(2) };
    }
    /// True if the key was for here.
    pub fn club_key(&mut self, k: &Key, ctrl: bool) -> bool {
        if ctrl {
            return false;
        }
        let names: Vec<String> = self.cards().iter().map(|c| c.name.clone()).collect();
        let rows = self.lay().rows;
        let typed = self.tabs.get(self.at).is_some_and(|t| !t.typed.is_empty());
        let Some(v) = &mut self.club else { return false };
        let at = v.club.as_ref().and_then(|c| names.iter().position(|n| n == c));
        match k {
            Key::Escape if typed => self.tabs[self.at].typed.clear(),
            Key::Escape if v.club.is_some() => (v.club, v.who) = (None, None),
            Key::Escape => self.club = None,
            Key::Up | Key::Down => {
                let i = match (at, k) { (None, _) => 0, (Some(i), Key::Up) => i.saturating_sub(1), (Some(i), _) => (i + 1).min(names.len().saturating_sub(1)) };
                (v.club, v.who, v.people_top) = (names.get(i).cloned(), None, 0);
                v.top = v.top.clamp((i + 1).saturating_sub(rows), i);
            }
            _ => return false,
        }
        true
    }
    pub fn club_press(&mut self, x: i32, y: i32) {
        if let Some(b) = self.club_buttons(self.lay().buttons).into_iter().find(|b| (b.0..b.0 + b.2).contains(&x) && (b.1..b.1 + 26).contains(&y)) {
            return self.club_do(b.4);
        }
        let l = self.lay();
        let names: Vec<String> = self.cards().iter().map(|c| c.name.clone()).collect();
        let people = self.club_people();
        let Some(v) = &mut self.club else { return };
        let i = (y - l.list).div_euclid(l.row);
        if (0..l.rows as i32).contains(&i) {
            v.club = names.get(v.top + i as usize).cloned();
            (v.who, v.people_top) = (None, 0);
        } else if v.club.is_some() && (0..l.people_rows as i32).contains(&(y - l.people).div_euclid(l.row)) {
            v.who = people.get(v.people_top + ((y - l.people) / l.row) as usize).map(|p| p.0.clone());
        }
        let top = self.lay().rows;
        if let Some(v) = &mut self.club {
            // the chosen one stays in sight when the list gets shorter
            if let Some(i) = v.club.as_ref().and_then(|c| names.iter().position(|n| n == c)) {
                v.top = v.top.clamp((i + 1).saturating_sub(top), i);
            }
        }
    }

    pub fn draw_clubs(&mut self) {
        self.faces.clear();
        let (ui, b, w) = (&self.ui, self.buf, self.w);
        let (ch, cw) = (ui.ch as i32, ui.cw as i32);
        let (l, chips) = (self.lay(), self.chips());
        let Some(t) = self.tabs.get(self.at) else { return };
        for (i, (x, y, cw)) in chips.iter().enumerate() {
            let (name, new) = if i == 0 { ("Nearby".to_string(), false) } else { (format!("#{}", t.chans[i - 1].is.name), t.unread(&t.chans[i - 1])) };
            ui.bevel(b, *x, *y, *cw, ch + 6, true, pal::FACE);
            ui.text(b, x + 6, y + 3, if new { pal::HOT } else { pal::BLACK }, pal::FACE, &name);
        }
        let v = self.club.as_ref().unwrap();
        let per = ((w - 28) / cw).max(8) as usize;
        ui.bevel(b, 6, l.list - 3, w - 12, l.rows as i32 * l.row + 6, false, pal::PAPER);
        let none = match &t.clubs {
            None => Some("Asking the world..."),
            Some((c, _)) if c.is_empty() => Some("There are no clubs here yet."),
            _ => None,
        };
        if let Some(s) = none {
            ui.text(b, 14, l.list + 3, pal::SHADE, pal::PAPER, &Ui::cut(s, per));
        }
        for (i, c) in self.cards().iter().skip(v.top).take(l.rows).enumerate() {
            let y = l.list + i as i32 * l.row;
            let on = v.club.as_ref() == Some(&c.name);
            let (bg, fg, faint) = if on { (pal::TITLE, pal::WHITE, pal::WHITE) } else { (pal::PAPER, pal::BLACK, pal::SHADE) };
            ui.fill(b, bg, 9, y, w - 18, l.row);
            let state = if c.invited { "invited".into() } else if c.asked { "asked".into() } else if c.mine > NONE { if c.wants.is_empty() { proto::clubs::standing(c.mine).to_string() } else { format!("{} asking", c.wants.len()) } } else { format!("{} in it", c.size) };
            ui.text(b, 14, y + 3, fg, bg, &c.name);
            ui.text(b, w - 16 - ui.text_w(&state), y + 3, if !on && (c.invited || !c.wants.is_empty()) { pal::HOT } else { faint }, bg, &state);
            let x = 14 + 17 * cw;
            let room = (w - 30 - ui.text_w(&state) - x) / cw;
            if room > 5 {
                ui.text(b, x, y + 3, faint, bg, &Ui::cut(&c.about, room as usize));
            }
        }
        if let Some(c) = self.card() {
            let about = if c.about.is_empty() { format!("The club {}", c.name) } else { c.about.clone() };
            ui.text(b, 10, l.card, pal::BLACK, pal::FACE, &Ui::cut(&about, per));
            let say = format!("{} in it, led by {}. {}", c.size, c.leader, if c.open { "Open to all." } else { "By asking." });
            ui.text(b, 10, l.card + ch + 3, pal::SHADE, pal::FACE, &Ui::cut(&say, per));
            let people = self.club_people();
            if !people.is_empty() && l.people_rows > 0 {
                ui.bevel(b, 6, l.people - 3, w - 12, l.people_rows as i32 * l.row + 6, false, pal::PAPER);
                for (i, (n, r, here)) in people.iter().skip(v.people_top).take(l.people_rows).enumerate() {
                    let y = l.people + i as i32 * l.row;
                    let on = v.who.as_ref() == Some(n);
                    let (bg, fg) = if on { (pal::TITLE, pal::WHITE) } else { (pal::PAPER, pal::BLACK) };
                    ui.fill(b, bg, 9, y, w - 18, l.row);
                    // a light for who is here
                    ui.fill(b, if *r == NONE { pal::HOT } else if *here { 0x2a9a50 } else { pal::FACE }, 14, y + l.row / 2 - 4, 8, 8);
                    ui.text(b, 28, y + 3, if *here || on { fg } else { pal::SHADE }, bg, n);
                    let s = if *r == NONE { "asks to join" } else if *r == MEMBER { "" } else { proto::clubs::standing(*r) };
                    ui.text(b, w - 16 - ui.text_w(s), y + 3, if on { fg } else if *r == NONE { pal::HOT } else { pal::SHADE }, bg, s);
                }
            }
        }
        for (x, y, bw, s, _) in self.club_buttons(l.buttons) {
            ui.button(b, x, y, bw, 26, s, false);
        }
        let say = if !t.answer.is_empty() { &t.answer } else if self.card().is_some_and(|c| c.mine >= OFFICER) { "Click somebody for what you can do." } else if self.card().is_some() { "Esc goes back to the list." } else { "Choose a club. Esc goes back to the chat." };
        // a long answer goes over the people, or its end would be lost
        let v = dtui::wrap(say, per);
        let y = l.line - 6 - v.len() as i32 * (ch + 2);
        ui.fill(b, pal::FACE, 0, y - 2, w, l.line - y);
        for (i, s) in v.iter().enumerate() {
            ui.text(b, 10, y + i as i32 * (ch + 2), if t.answer.is_empty() { pal::SHADE } else { pal::TITLE }, pal::FACE, s);
        }
        ui.bevel(b, 6, l.line, w - 12, ch + 10, false, pal::FIELD);
        let typed: Vec<char> = format!("{}_", t.typed).chars().collect();
        ui.text(b, 14, l.line + 5, pal::BLACK, pal::FIELD, &typed[typed.len().saturating_sub(per)..].iter().collect::<String>());
    }
}
