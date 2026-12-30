//! Boards that do something, the door of a home with its bell and book, and
//! what the world tells us about them.

use super::lists::{Icon, List, Row};
use super::*;
use dtdates::jiff::{tz::TimeZone, Timestamp, ToSpan, Zoned};
use proto::homes::Who;
use proto::pins::{Act, Ask, Kind, Line, Porch, View, TEXT_MAX};

#[derive(Default)]
pub struct Boards {
    view: Option<View>,
    porch: Option<Porch>,
    /// what is being typed, on a board or in a book
    input: String,
    /// for something that is to be on: days from today, and the quarter of
    /// the day
    day: i32,
    slot: i32,
    /// who rings: home, key, name, and when
    bell: Option<(String, String, String, Instant)>,
}

#[derive(Clone, PartialEq)]
enum What {
    Page,
    Type,
    Day,
    Time,
    Line(u32),
    Go,
    Ring,
    Letter,
    Plan,
    Nothing,
}

fn local(t: u64) -> Zoned {
    Timestamp::from_second(t.min(i64::MAX as u64) as i64).unwrap_or_default().to_zoned(TimeZone::system())
}
fn day_and_time(t: u64, h24: bool) -> String {
    let z = local(t);
    format!("{}, {}", dtdates::day_name(z.date(), Zoned::now().date()), dtdates::clock(&z, h24))
}
fn short(name: &str) -> &str {
    name.split('#').next().unwrap_or("")
}
fn tidy(l: &mut Line) {
    l.text = clean_text(&l.text, TEXT_MAX);
    l.by = clean_text(&l.by, 40);
    l.who.truncate(12);
    l.who.iter_mut().for_each(|w| *w = clean_text(w, 40));
}

impl App {
    /// True if it was for us.
    pub fn boards_msg(&mut self, m: S2C) {
        match m {
            S2C::Pin { mut view } => {
                // one we have closed again
                if !matches!(self.overlay, Overlay::Pin(_)) {
                    return;
                }
                view.title = clean_text(&view.title, TEXT_MAX);
                view.lines.truncate(200);
                view.lines.iter_mut().for_each(tidy);
                if view.kind == Kind::Events {
                    self.keep_dates(&view);
                }
                let first = self.boards.view.as_ref().is_none_or(|v| v.piece != view.piece);
                self.boards.view = Some(view);
                if first {
                    self.overlay = Overlay::Pin(0);
                }
            }
            S2C::Porch { mut porch } => {
                porch.name = clean_text(&porch.name, 24);
                porch.about = clean_text(&porch.about, 80);
                // one put there to look at is nobody's
                porch.by = if porch.by.contains('#') { dtnet::true_name(&porch.by, &porch.key) } else { String::new() };
                porch.book.truncate(200);
                porch.book.iter_mut().for_each(tidy);
                let same = self.boards.porch.as_ref().is_some_and(|p| p.name == porch.name) && matches!(self.overlay, Overlay::House(_));
                self.boards.porch = Some(porch);
                if !same {
                    self.boards.input.clear();
                    // past the line about it
                    let at = self.porch_rows().iter().position(|r| r.0 != What::Nothing).unwrap_or(0);
                    self.overlay = Overlay::House(at);
                    // it may have been asked for in the chat
                    self.activate(self.win);
                }
            }
            S2C::Ring { home, key, name } => {
                if self.voice.ignores(&key) {
                    return;
                }
                let name = dtnet::true_name(&name, &key);
                let home = clean_text(&home, 24);
                self.sound_here(dtsound::Fx::Bell, 0.9);
                self.alerts.push((format!("{} is at your door", short(&name)), format!("{name} rings the bell of {home}. Click to answer."), dtui::Go::Window(self.win)));
                self.say(pal::HOT, format!("{name} is at the door of {home}. /letin {} opens it.", short(&name)));
                self.boards.bell = Some((home, key, name, Instant::now()));
                // not over something being done
                if self.overlay == Overlay::None {
                    self.overlay = Overlay::Bell(0);
                }
            }
            S2C::Missed { news } => {
                let h24 = self.ui.theme.clock24;
                let news: Vec<(u64, String)> = news.into_iter().take(30).map(|(t, n)| (t, clean_text(&n, 160))).collect();
                self.say(pal::TITLE, "While you were out:".into());
                for (t, n) in &news {
                    self.say(pal::BLACK, format!("  {}: {n}", day_and_time(*t, h24)));
                }
                if let Some((_, n)) = news.last() {
                    let more = if news.len() > 1 { format!(" And {} more, in the chat.", news.len() - 1) } else { String::new() };
                    self.alerts.push(("While you were out".into(), format!("{n}{more}"), dtui::Go::Window(self.win)));
                }
            }
            S2C::Soon { text, when, room } => {
                let text = clean_text(&text, TEXT_MAX);
                let at = if room.is_empty() { String::new() } else { format!(", in {}", clean_text(&room, 44)) };
                let mins = when.saturating_sub(now()).div_ceil(60);
                let t = if mins == 0 { format!("{text} begins now{at}.") } else { format!("{text} begins in {mins} minute{}{at}.", if mins == 1 { "" } else { "s" }) };
                self.sound_here(dtsound::Fx::Bell, 0.4);
                self.say(pal::HOT, t.clone());
                self.alerts.push(("What's on".into(), t, dtui::Go::Window(self.win)));
            }
            _ => {}
        }
    }

    /// What we said we would come to goes into our own calendar, which
    /// reminds us wherever we are; and out again when we change our mind.
    fn keep_dates(&mut self, v: &View) {
        let Screen::World(s) = &self.screen else { return };
        let Some(dir) = dtdates::calendars().into_iter().next().map(|c| c.dir) else { return };
        for l in &v.lines {
            // known by what it is, since a board can be moved
            let id = sha256_hex(format!("{}|{}|{}", s.world_key, l.when, l.text).as_bytes());
            let path = dir.join(format!("dialtone-{}.ics", &id[..16]));
            if l.me && l.when > now() && !path.exists() {
                let mut e = dtdates::Event::new(dtdates::When::At(local(l.when)));
                (e.path, e.uid, e.title, e.place, e.remind) = (path, format!("{}@dialtone", &id[..24]), l.text.clone(), s.name.clone(), Some(-10));
                e.notes = format!("In Dialtone, at {}/{}", self.addr, s.world_key);
                let _ = dtdates::save(&dir, &mut e);
            } else if !l.me && path.exists() {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    // ---- opening ----

    pub fn open_board(&mut self, piece: u32) {
        self.tried(tour::PLAY);
        self.boards.input.clear();
        self.boards.view = None;
        // the next whole hour, to begin with
        (self.boards.day, self.boards.slot) = match Zoned::now().hour() as i32 + 1 {
            h if h < 24 => (0, h * 4),
            _ => (1, 0),
        };
        self.overlay = Overlay::Pin(0);
        self.send(C2S::Pin { piece, act: Act::Look });
    }
    pub fn close_board(&mut self) {
        if let Some(v) = self.boards.view.take() {
            self.send(C2S::Pin { piece: v.piece, act: Act::Leave });
        }
        self.overlay = Overlay::None;
    }
    pub fn look_at_home(&mut self, home: &str) {
        self.boards.porch = None;
        self.send(C2S::Door { home: home.into(), ask: Ask::Look });
    }
    /// The board, or the guestbook, that stands at a place in this room.
    pub fn board_at(&self, x: i32, y: i32) -> Option<(u32, String)> {
        let Screen::World(s) = &self.screen else { return None };
        s.furniture.iter().filter(|f| Kind::of(&f.kind).is_some() || f.kind == "guestbook").find(|f| {
            let d = furniture::builtin(&f.kind).unwrap();
            x >= f.x && x < f.x + d.w && y >= f.y - d.up && y < f.y + d.h
        }).map(|f| (f.id, f.kind.clone()))
    }
    pub fn use_board(&mut self, piece: u32, kind: &str) {
        if kind != "guestbook" {
            return self.open_board(piece);
        }
        let Screen::World(s) = &self.screen else { return };
        let home = s.room.split('/').next().unwrap_or("").to_string();
        self.look_at_home(&home);
    }

    // ---- what is shown ----

    fn when(&self) -> Option<Zoned> {
        let d = Zoned::now().date().checked_add(self.boards.day.days()).ok()?;
        d.at((self.boards.slot / 4) as i8, (self.boards.slot % 4 * 15) as i8, 0, 0).to_zoned(TimeZone::system()).ok()
    }
    /// A line on as many rows as it needs.
    fn rows_of(&self, id: u32, text: &str, right: String, out: &mut Vec<(What, Row)>) {
        let cols = ((540.min(self.w - 16) - 48) / self.ui.cw as i32).max(20) as usize;
        let first = cols.saturating_sub(right.chars().count() + 2).max(12);
        let mut rest = text.to_string();
        let mut n = 0;
        loop {
            let l = dtui::wrap(&rest, if n == 0 { first } else { cols - 2 }).into_iter().next().unwrap_or_default();
            rest = rest.trim_start().chars().skip(l.chars().count()).collect::<String>().trim_start().to_string();
            out.push((What::Line(id), Row { left: if n == 0 { l } else { format!("  {l}") }, right: if n == 0 { right.clone() } else { String::new() }, icon: Icon::None }));
            n += 1;
            if rest.is_empty() || n > 12 {
                return;
            }
        }
    }
    fn typing(&self, what: &str) -> Row {
        let room = ((540.min(self.w - 16) - 60) / self.ui.cw as i32 - what.chars().count() as i32).max(10) as usize;
        let n = self.boards.input.chars().count();
        Row { left: format!("{what}{}_", self.boards.input.chars().skip(n.saturating_sub(room)).collect::<String>()), right: String::new(), icon: Icon::None }
    }
    fn board_rows(&self) -> Vec<(What, Row)> {
        let mut out = vec![];
        let Some(v) = &self.boards.view else { return out };
        let h24 = self.ui.theme.clock24;
        if v.can {
            out.push((What::Type, self.typing(match v.kind { Kind::Todo => "To do: ", Kind::Poll => "Add an answer: ", Kind::Notices => "Put up: ", Kind::Events => "What: " })));
            if v.kind == Kind::Events {
                let z = self.when();
                let day = z.as_ref().map_or(String::new(), |z| dtdates::day_name(z.date(), Zoned::now().date()));
                out.push((What::Day, Row { left: format!("Day:  < {day} >"), right: String::new(), icon: Icon::None }));
                out.push((What::Time, Row { left: format!("Time: < {} >", z.map_or(String::new(), |z| dtdates::clock(&z, h24))), right: String::new(), icon: Icon::None }));
            }
        }
        let most = v.lines.iter().map(|l| l.n).max().unwrap_or(0).max(1);
        for l in &v.lines {
            match v.kind {
                Kind::Todo => {
                    let by = if l.done { l.who.first().map_or(String::new(), |w| format!("done, {}", short(w))) } else { short(&l.by).to_string() };
                    self.rows_of(l.id, &format!("[{}] {}", if l.done { "x" } else { " " }, l.text), by, &mut out)
                }
                Kind::Poll => self.rows_of(l.id, &format!("({}) {}", if l.me { "*" } else { " " }, l.text), format!("{} {}", "=".repeat((l.n * 12 / most) as usize), l.n), &mut out),
                Kind::Notices => self.rows_of(l.id, &l.text, format!("{}, {}", short(&l.by), dtdates::day_name(local(l.at).date(), Zoned::now().date())), &mut out),
                Kind::Events => self.rows_of(l.id, &format!("{}: {}", day_and_time(l.when, h24), l.text), match (l.n, l.me) { (0, _) => String::new(), (1, true) => "you come".into(), (n, true) => format!("you and {} come", n - 1), (n, _) => format!("{n} come{}", if n == 1 { "s" } else { "" }) }, &mut out),
            }
        }
        out
    }
    pub fn board_list(&self, sel: usize) -> List {
        let rows: Vec<Row> = self.board_rows().into_iter().map(|r| r.1).collect();
        let Some(v) = &self.boards.view else {
            return List { title: "Looking...".into(), rows, sel, empty: "", foot: vec!["Esc: close"] };
        };
        let name = match v.kind { Kind::Todo => "To do", Kind::Poll => "Poll", Kind::Notices => "Notices", Kind::Events => "What's on" };
        let mut foot = vec![match v.kind {
            Kind::Todo => "Type and Enter: add   Enter or click: tick off   Esc: close",
            Kind::Poll => "Enter or click: vote, or take it back   Esc: close",
            Kind::Notices if v.can => "Type and Enter: put it up   Esc: close",
            Kind::Events if v.can => "Type, choose when, Enter: put it on   On a line, Enter: I'll come   Esc: close",
            Kind::Events => "Enter or click: I'll come, or not   Esc: close",
            _ => "Esc: close",
        }];
        if v.lines.iter().any(|l| l.mine) {
            foot.push(if v.runs { "Delete: take a line away   F3: what you typed is the title" } else { "Delete: take away a line of yours" });
        } else if v.runs {
            foot.push("F3: what you typed is the title");
        }
        if v.runs {
            foot.push(match (v.kind, v.open) {
                (Kind::Todo, true) => "F2: only who builds here may write   F4: clear what is done",
                (Kind::Todo, false) => "F2: let everyone write   F4: clear what is done",
                (Kind::Poll, true) => "F2: only who builds here may add answers   F4: start again from nothing",
                (Kind::Poll, false) => "F2: let everyone add answers   F4: start again from nothing",
                (_, true) => "F2: only who builds here may write",
                (_, false) => "F2: let everyone write",
            });
        }
        List { title: if v.title.is_empty() { name.into() } else { v.title.clone() }, rows, sel, empty: match v.kind { Kind::Events => "Nothing is on yet.", Kind::Poll => "Nothing to vote for yet.", _ => "Nothing here yet." }, foot }
    }

    fn porch_rows(&self) -> Vec<(What, Row)> {
        let mut out = vec![];
        let Some(p) = &self.boards.porch else { return out };
        let row = |l: &str, r: &str| Row { left: l.into(), right: r.into(), icon: Icon::None };
        if !p.about.is_empty() {
            out.push((What::Nothing, row(&p.about, "")));
        }
        if p.open {
            out.push((What::Go, row("Go in", "")));
        } else {
            out.push((What::Ring, row("Ring the bell", if p.answers { "someone is about" } else { "nobody is in" })));
        }
        if p.mine {
            out.push((What::Plan, row("Change this home", "")));
        } else if p.key.len() == 64 && p.by.contains('#') {
            out.push((What::Letter, row(&format!("Leave {} a letter", short(&p.by)), "")));
        }
        out.push((What::Page, row("Read its page", "F4")));
        out.push((What::Type, self.typing("Guestbook: ")));
        for l in &p.book {
            self.rows_of(l.id, &l.text, format!("{}, {}", short(&l.by), dtdates::day_name(local(l.at).date(), Zoned::now().date())), &mut out);
        }
        out
    }
    pub fn porch_list(&self, sel: usize) -> List {
        let rows: Vec<Row> = self.porch_rows().into_iter().map(|r| r.1).collect();
        let Some(p) = &self.boards.porch else { return List { title: String::new(), rows, sel, empty: "", foot: vec![] } };
        let who = match p.who { Who::Friends => ", for friends", _ => "" };
        let by = if p.mine { "your home".to_string() } else if p.by.is_empty() { "a sample home".into() } else { format!("the home of {}", short(&p.by)) };
        let mut foot = vec!["Type and Enter: write in the guestbook   Enter or click: do it   Esc: close"];
        if p.book.iter().any(|l| l.mine) {
            foot.push("Delete: take a line out of the book");
        }
        if !p.reads {
            foot.push("Its owner and those who may go in read the book.");
        }
        List { title: format!("{}, {by}{who}", p.name), rows, sel, empty: "", foot }
    }
    pub fn bell_list(&self, sel: usize) -> List {
        let row = |l: &str| Row { left: l.into(), right: String::new(), icon: Icon::None };
        let title = self.boards.bell.as_ref().map_or(String::new(), |b| format!("{} is at the door of {}", b.2, b.0));
        List { title, rows: vec![row("Let them in"), row("Not now")], sel, empty: "", foot: vec!["Enter or click: do it   Esc: they wait"] }
    }

    // ---- what is done ----

    fn type_into(&mut self, k: Key) -> bool {
        match k {
            Key::Char(c) if self.boards.input.chars().count() < TEXT_MAX => self.boards.input.push(c),
            Key::Char(_) => {}
            Key::Backspace => {
                self.boards.input.pop();
            }
            _ => return false,
        }
        true
    }
    /// True if the key was for the board.
    pub fn board_key(&mut self, k: Key, sel: usize) -> bool {
        let Some(v) = &self.boards.view else { return false };
        let (piece, kind, can, runs, open) = (v.piece, v.kind, v.can, v.runs, v.open);
        let rows = self.board_rows();
        let what = rows.get(sel).map_or(What::Nothing, |r| r.0.clone());
        let typed = self.boards.input.trim().to_string();
        let act = match k {
            Key::Escape => {
                self.close_board();
                return true;
            }
            Key::Left | Key::Right if matches!(what, What::Day | What::Time) => {
                let d = if k == Key::Left { -1 } else { 1 };
                if what == What::Day {
                    self.boards.day = (self.boards.day + d).clamp(0, 365);
                } else {
                    self.boards.slot = (self.boards.slot + d).rem_euclid(96);
                }
                return true;
            }
            Key::Enter if !typed.is_empty() && can => {
                let when = if kind == Kind::Events { self.when().map_or(0, |z| z.timestamp().as_second().max(0) as u64) } else { 0 };
                if kind == Kind::Events && when < now() {
                    self.say(pal::HOT, "That time has gone by. Choose a day and time still to come.".into());
                    return true;
                }
                self.boards.input.clear();
                Act::Add { text: typed, when }
            }
            Key::Enter => match what {
                What::Line(id) => Act::Mark { id },
                _ => return true,
            },
            Key::Delete => match what {
                What::Line(id) => Act::Remove { id },
                _ => return true,
            },
            Key::F(2) if runs => Act::Open { on: !open },
            Key::F(3) if runs => {
                self.boards.input.clear();
                Act::Title { text: typed }
            }
            Key::F(4) if runs => Act::Clear,
            k if can || runs => {
                let t = self.type_into(k);
                if t {
                    self.overlay = Overlay::Pin(0);
                }
                return t;
            }
            _ => return false,
        };
        self.send(C2S::Pin { piece, act });
        true
    }
    pub fn board_choose(&mut self, sel: usize) {
        if let Some((What::Line(id), _)) = self.board_rows().get(sel) {
            let (id, piece) = (*id, self.boards.view.as_ref().unwrap().piece);
            self.send(C2S::Pin { piece, act: Act::Mark { id } });
        } else if matches!(self.board_rows().get(sel), Some((What::Day | What::Time, _))) {
            self.board_key(Key::Right, sel);
        }
    }
    pub fn porch_key(&mut self, k: Key, sel: usize) -> bool {
        let Some(home) = self.boards.porch.as_ref().map(|p| p.name.clone()) else { return false };
        let typed = self.boards.input.trim().to_string();
        match k {
            Key::Enter if !typed.is_empty() => {
                self.boards.input.clear();
                self.send(C2S::Door { home, ask: Ask::Sign { text: typed } });
            }
            Key::Enter => self.porch_choose(sel),
            Key::F(4) => {
                self.overlay = Overlay::None;
                self.look_at_page(&home);
            }
            Key::Delete => {
                if let Some((What::Line(id), _)) = self.porch_rows().get(sel) {
                    let id = *id;
                    self.send(C2S::Door { home, ask: Ask::Remove { id } });
                }
            }
            k => {
                let t = self.type_into(k);
                if t {
                    let at = self.porch_rows().iter().position(|r| r.0 == What::Type).unwrap_or(0);
                    self.overlay = Overlay::House(at);
                }
                return t;
            }
        }
        true
    }
    pub fn porch_choose(&mut self, sel: usize) {
        let Some(p) = self.boards.porch.clone() else { return };
        match self.porch_rows().get(sel).map(|r| r.0.clone()) {
            Some(What::Go) => {
                self.overlay = Overlay::None;
                self.send(C2S::Visit { place: p.name });
            }
            Some(What::Page) => {
                self.overlay = Overlay::None;
                self.look_at_page(&p.name);
            }
            Some(What::Ring) => {
                self.overlay = Overlay::None;
                self.sound_here(dtsound::Fx::Bell, 0.4);
                self.send(C2S::Door { home: p.name, ask: Ask::Ring });
            }
            Some(What::Letter) if p.key.bytes().all(|b| b.is_ascii_hexdigit()) => {
                self.overlay = Overlay::None;
                dtui::spawn(&format!("dtmail --to {}", p.key));
            }
            Some(What::Plan) => {
                self.overlay = Overlay::None;
                self.send(C2S::Chat { text: "/home".into() });
            }
            _ => {}
        }
    }
    pub fn bell_choose(&mut self, sel: usize) {
        self.overlay = Overlay::None;
        let Some((home, key, ..)) = self.boards.bell.take() else { return };
        self.send(C2S::Door { home, ask: Ask::Answer { key, yes: sel == 0 } });
    }
    /// Somewhere else, or out of the world.
    pub fn boards_moved_on(&mut self) {
        self.boards.view = None;
        if matches!(self.overlay, Overlay::Pin(_) | Overlay::House(_)) {
            self.overlay = Overlay::None;
        }
        if self.boards.bell.as_ref().is_some_and(|b| b.3.elapsed() > Duration::from_secs(300)) {
            self.boards.bell = None;
        }
    }
}
