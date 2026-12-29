//! The first minutes: a welcome, a world of one's own, and a short guide
//! that ticks off what you try as you try it.

use super::*;
use dtnet::own;

/// What there is to try, in order. Each is a number in `done`.
pub const WALK: usize = 0;
pub const NOTE: usize = 1;
pub const TALK: usize = 2;
pub const DOOR: usize = 3;
pub const PLAY: usize = 4;
pub const BUILD: usize = 5;
pub const LOOK: usize = 6;
pub const INVITE: usize = 7;
const STEPS: [(&str, &str); 8] = [
    ("Walk about", "Use the arrow keys, or click where you want to go."),
    ("Read a note", "Step on the yellow note on the path. Anything on the ground tells you what it is when you stand on it."),
    ("Say something", "Press Enter, type, and press Enter again. Esc takes you back to walking."),
    ("Go indoors", "Follow the path to the door of the house and walk into it."),
    ("Try something", "Click the arcade cabinet, the checkers table or the jukebox. The calendar and filing cabinet are for sharing with others."),
    ("Make it yours", "Press U, choose a piece of furniture, and click where it should go. B lets you paint the ground too."),
    ("Dress up", "Press Tab and change how you look."),
    ("Have someone over", "Press F7. Nobody can come in until you say so there, and it gives you the address to send them."),
];

#[derive(Default)]
pub struct Tour {
    pub on: bool,
    done: [bool; STEPS.len()],
    steps: u32,
    /// the welcome's own line for a name
    pub name: String,
    pub said: String,
}

impl Tour {
    fn now(&self) -> Option<usize> {
        self.done.iter().position(|d| !d)
    }
    fn keep(&self) {
        let s: String = if self.on { self.done.iter().map(|d| if *d { '1' } else { '0' }).collect() } else { "done".into() };
        dtui::set_setting("tour", &s);
    }
    /// Take up the guide where it was left.
    pub fn resume(&mut self) {
        let s = dtui::setting("tour").unwrap_or_default();
        self.on = s.len() == STEPS.len() && s.bytes().all(|b| matches!(b, b'0' | b'1'));
        if self.on {
            for (d, c) in self.done.iter_mut().zip(s.bytes()) {
                *d = c == b'1';
            }
        }
    }
}

const MINE: [&str; 5] = ["Go in", "Who can come", "How they get here", "Copy its address, to send to someone", "Backups"];

impl App {
    /// Start from the beginning.
    pub fn welcome(&mut self) {
        self.tour = Tour { on: true, name: self.nick.clone(), ..Tour::default() };
        self.tour.keep();
        self.overlay = Overlay::Welcome;
    }

    pub fn welcome_key(&mut self, k: Key) {
        match k {
            Key::Char(c) if (c.is_ascii_alphanumeric() || c == '_' || c == '-') && self.tour.name.len() < 16 => self.tour.name.push(c),
            Key::Backspace => {
                self.tour.name.pop();
            }
            Key::Enter => self.begin(),
            Key::Escape => {
                self.name_me();
                self.end_tour();
                self.overlay = Overlay::None;
            }
            _ => {}
        }
    }
    fn name_me(&mut self) {
        if !self.tour.name.is_empty() {
            self.nick = self.tour.name.clone();
            let _ = dtnet::write_file(&config_dir().join("nick"), &self.nick);
        }
    }
    fn begin(&mut self) {
        self.name_me();
        if matches!(self.screen, Screen::World(_)) {
            self.overlay = Overlay::None;
            return;
        }
        self.tour.said = "Making a world for you...".into();
        self.draw();
        self.ui.flush();
        // go() starts our own world if nothing answers there
        self.go(own::ADDR, None);
        match self.screen {
            Screen::World(_) => self.tour.said.clear(),
            Screen::Menu => self.tour.said = std::mem::take(&mut self.msg),
        }
    }

    fn end_tour(&mut self) {
        self.tour.on = false;
        self.tour.keep();
    }

    /// Something from the guide was done, whenever that was.
    pub fn tried(&mut self, what: usize) {
        if !self.tour.on || self.tour.done[what] || matches!(self.screen, Screen::Menu) {
            return;
        }
        if what == WALK {
            self.tour.steps += 1;
            if self.tour.steps < 5 {
                return;
            }
        }
        self.tour.done[what] = true;
        self.tour.keep();
        self.sound_here(dtsound::Fx::Take, 0.4);
    }

    /// Steps that can't be done here: nothing to read, no door to take.
    fn missing(&self, s: &Session, i: usize) -> bool {
        match i {
            NOTE => !s.items.iter().any(|i| i.note.is_some()),
            DOOR => s.doors.is_empty(),
            PLAY => !s.furniture.iter().any(|f| matches!(f.kind.as_str(), "arcade" | "checkers" | "jukebox" | "calendar" | "cabinet")),
            BUILD => !s.can_build,
            _ => false,
        }
    }

    /// Notice what we only have to look for.
    pub fn mind_tour(&mut self) {
        if !self.tour.on {
            return;
        }
        let Screen::World(s) = &self.screen else { return };
        let at = s.players.get(&s.you).map(|p| (p.x, p.y));
        let reading = s.items.iter().any(|i| i.note.is_some() && Some((i.x, i.y)) == at);
        let indoors = s.room != "main";
        if reading {
            self.tried(NOTE);
        }
        if indoors {
            self.tried(DOOR);
        }
    }

    /// Left, top, width, height, what it says, its title, and whether it is
    /// the last. A strip along the bottom, clear of what it talks about.
    fn tour_box(&self) -> (i32, i32, i32, i32, Vec<String>, String, bool) {
        let ch = self.ui.ch as i32;
        let w = self.w - 12;
        let cols = ((w - 170) / self.ui.cw as i32).max(16) as usize;
        let (title, text, last) = match self.tour.now() {
            Some(i) => {
                let gone = matches!(&self.screen, Screen::World(s) if self.missing(s, i));
                (format!("{} ({} of {})", STEPS[i].0, i + 1, STEPS.len()), if gone { "There is nothing here to try this with. Skip it, or try it in your own world.".into() } else { STEPS[i].1.to_string() }, false)
            }
            None => ("That's the tour".into(), "The clock opens your calendar, Dial has all the programs, and /help in chat lists commands. \"Welcome Tour\" in the Dial menu starts this again.".into(), true),
        };
        let mut lines = dtui::wrap(&text, cols);
        lines.truncate(5);
        let h = ch + 20 + lines.len().max(2) as i32 * (ch + 2);
        (6, self.map_h() - h - 5, w, h, lines, title, last)
    }
    /// How much of the bottom of the world it covers just now, and how
    /// much is kept free for it.
    pub fn tour_h(&self) -> i32 {
        if self.overlay == Overlay::None { self.tour_room() } else { 0 }
    }
    pub fn tour_room(&self) -> i32 {
        if self.tour.on { self.tour_box().3 + 5 } else { 0 }
    }

    pub fn draw_tour(&self) {
        if self.tour_h() == 0 {
            return;
        }
        let (x, y, w, h, lines, title, last) = self.tour_box();
        let (ui, b, ch) = (&self.ui, self.buf, self.ui.ch as i32);
        ui.bevel(b, x, y, w, h, true, pal::PAPER);
        ui.fill(b, ui.theme.title, x + 3, y + 3, w - 6, ch + 6);
        ui.text(b, x + 10, y + 6, pal::WHITE, ui.theme.title, &title);
        for (i, d) in self.tour.done.iter().enumerate() {
            ui.fill(b, if *d { ui.theme.accent } else { ui.theme.title2 }, x + w - 12 - (STEPS.len() - i) as i32 * 12, y + 3 + (ch - 2) / 2, 8, 8);
        }
        for (i, l) in lines.iter().enumerate() {
            ui.text(b, x + 10, y + ch + 14 + i as i32 * (ch + 2), pal::BLACK, pal::PAPER, l);
        }
        let by = y + h - ch - 13;
        if !last {
            ui.button(b, x + w - 142, by, 62, ch + 6, "Skip", false);
        }
        ui.button(b, x + w - 74, by, 66, ch + 6, if last { "Close" } else { "End" }, false);
    }

    /// A click on the guide. True if it was one.
    pub fn click_tour(&mut self, x: i32, y: i32) -> bool {
        if self.tour_h() == 0 {
            return false;
        }
        let (bx, by, w, h, _, _, last) = self.tour_box();
        if x < bx || x >= bx + w || y < by || y >= by + h {
            return false;
        }
        if y >= by + h - self.ui.ch as i32 - 14 {
            if x >= bx + w - 76 {
                self.end_tour();
            } else if x >= bx + w - 144 && !last {
                if let Some(i) = self.tour.now() {
                    self.tour.done[i] = true;
                    self.tour.keep();
                }
            }
        }
        true
    }

    fn welcome_box(&self) -> (i32, i32, i32, i32, Vec<String>) {
        let ch = self.ui.ch as i32;
        let w = 500.min(self.w - 20);
        let cols = ((w - 40) / self.ui.cw as i32) as usize;
        let lines = dtui::wrap("Dialtone is a desktop and a set of small worlds that people run themselves. There is no company behind it and nothing to sign up for: who you are is a key that was just made on this computer.\n\nYou'll start in a world of your own. Only you can enter it until you decide otherwise.", cols);
        let h = ch + 24 + lines.len() as i32 * (ch + 2) + 3 * ch + 90;
        ((self.w - w) / 2, (self.h - h) / 2, w, h, lines)
    }
    pub fn draw_welcome(&self) {
        let (x, y, w, h, lines) = self.welcome_box();
        self.dialog(w, h, "Welcome to Dialtone");
        let (ui, b, ch) = (&self.ui, self.buf, self.ui.ch as i32);
        for (i, l) in lines.iter().enumerate() {
            ui.text(b, x + 20, y + ch + 22 + i as i32 * (ch + 2), pal::BLACK, pal::FACE, l);
        }
        let fy = y + ch + 32 + lines.len() as i32 * (ch + 2);
        ui.text(b, x + 20, fy + 6, pal::BLACK, pal::FACE, "Call me");
        let fx = x + 20 + 8 * ui.cw as i32;
        ui.bevel(b, fx, fy, 18 * ui.cw as i32 + 14, ch + 12, false, pal::WHITE);
        ui.text(b, fx + 7, fy + 6, pal::BLACK, pal::WHITE, &format!("{}_", self.tour.name));
        for (i, l) in dtui::wrap(&self.tour.said, ((w - 40) / ui.cw as i32) as usize).iter().take(2).enumerate() {
            ui.text(b, x + 20, fy + ch + 18 + i as i32 * (ch + 1), pal::HOT, pal::FACE, l);
        }
        ui.button(b, x + 20, y + h - 38, 160, 26, "Start (Enter)", false);
        ui.button(b, x + w - 220, y + h - 38, 200, 26, "Just look round (Esc)", false);
    }
    pub fn click_welcome(&mut self, x: i32, y: i32) {
        let (bx, by, w, h, _) = self.welcome_box();
        if (by + h - 38..by + h - 12).contains(&y) {
            if (bx + 20..bx + 180).contains(&x) {
                self.welcome_key(Key::Enter);
            } else if (bx + w - 220..bx + w - 20).contains(&x) {
                self.welcome_key(Key::Escape);
            }
        }
    }

    // ---- a world of one's own ----
    pub fn my_world(&mut self) {
        self.tried(INVITE);
        self.overlay = Overlay::Mine(0);
    }
    pub fn mine_list(&self, sel: usize) -> List {
        let (made, open) = (own::exists(), own::open());
        let (reach, through) = (own::reach(), own::through());
        let last = own::backups().first().map_or("none yet".to_string(), |b| format!("newest {}", dtnet::ago(b.1)));
        let right = [if own::running() { "running" } else if made { "asleep" } else { "not made yet" }, if open { "anyone with its address" } else { "only this computer" }, match (&reach, &through) {
            _ if !open => "",
            (own::Reach::Wait, Some(_)) => "calling the other world...",
            (own::Reach::Wait, None) => "asking your router...",
            (own::Reach::Yes(_), Some(_)) => "through another world",
            (own::Reach::Yes(_), None) => "straight, by your router",
            (own::Reach::No(_), _) => "only from your own network",
        }, if open { "" } else { "let others in first" }, &last];
        let rows = MINE.iter().zip(right).map(|(l, r)| Row { left: l.to_string(), right: r.to_string(), icon: Icon::None }).collect();
        let bans = "Those you don't want: /ban NAME. Who may build: /builder NAME.";
        let foot = if open && matches!(reach, own::Reach::No(_)) { vec![] } else if open { vec!["People can come while you use Dialtone. Send them the address.", bans] } else { vec!["It runs here while you use Dialtone, and nobody else can reach it.", "Enter: do it   Esc: close"] };
        List { title: "My world".into(), rows, sel, empty: "", foot }
    }
    pub fn mine_choose(&mut self, sel: usize) {
        match sel {
            0 => {
                self.overlay = Overlay::None;
                self.go(own::ADDR, None);
            }
            1 => {
                let yes = !own::open();
                // it has to start again to listen elsewhere
                let inside = self.addr == own::ADDR && own::running() && matches!(self.screen, Screen::World(_));
                match own::set_open(yes) {
                    Ok(()) if inside => {
                        self.go(own::ADDR, None);
                        self.overlay = Overlay::Mine(1);
                    }
                    Ok(()) => {}
                    Err(e) => self.say(pal::HOT, format!("Could not change that: {e}.")),
                }
            }
            2 => self.overlay = Overlay::Ways(0),
            4 => {
                self.sure = None;
                self.overlay = Overlay::Backups(0);
            }
            _ => match own::invite().filter(|_| own::open()) {
                Some(a) => {
                    self.lend(&a);
                    self.overlay = Overlay::None;
                    let far = match own::reach() {
                        own::Reach::Yes(_) => "",
                        own::Reach::Wait => " For now it only works on your own network; look again in a moment.",
                        own::Reach::No(_) => " It only works on your own network.",
                    };
                    self.say(pal::TITLE, format!("Copied: {a}  Send it to someone; they paste it at \"Go to address\".{far}"));
                }
                None => self.say(pal::HOT, "Nobody could use it yet: choose \"Who can come\" first.".into()),
            },
        }
    }

    /// Worlds that might pass calls on: those we have been to.
    fn ways(&self) -> Vec<(String, String)> {
        self.bookmarks.iter().filter(|(a, _)| a != own::ADDR && dtnet::split_addr(a).0.is_none()).cloned().collect()
    }
    pub fn ways_list(&self, sel: usize) -> List {
        let now = own::through();
        let mark = |on: bool| if on { "chosen" } else { "" }.to_string();
        let mut rows = vec![Row { left: "Straight here, by asking my router".into(), right: mark(now.is_none()), icon: Icon::None }];
        rows.extend(self.ways().into_iter().map(|(a, n)| Row { left: format!("Through {n}"), right: if now.as_deref() == Some(&a) { mark(true) } else { dtnet::short_addr(&a) }, icon: Icon::None }));
        List { title: "How people get to my world".into(), rows, sel, empty: "", foot: vec!["If your router won't do it, a dedicated world you have been to can pass visitors on, when its owner allows that. It can't read what is said.", "Enter: choose   Esc: back"] }
    }
    pub fn ways_choose(&mut self, sel: usize) {
        let to = if sel == 0 { None } else { self.ways().get(sel - 1).map(|w| w.0.clone()) };
        if sel > 0 && to.is_none() {
            return;
        }
        let inside = own::open() && self.addr == own::ADDR && own::running() && matches!(self.screen, Screen::World(_));
        if let Err(e) = own::set_through(to.as_deref()) {
            return self.say(pal::HOT, format!("Could not change that: {e}."));
        }
        if inside {
            self.go(own::ADDR, None);
        }
        self.overlay = Overlay::Mine(2);
    }

    pub fn backup_list(&self, sel: usize) -> List {
        let mut rows = vec![Row { left: "Make one now".into(), right: String::new(), icon: Icon::None }];
        rows.extend(own::backups().into_iter().map(|(_, t)| Row { left: format!("As it was {}", dtnet::ago(t)), right: String::new(), icon: Icon::Folder }));
        let foot = if self.sure == Some(sel) && sel > 0 { vec!["Enter again: put your whole world back to how it was then. Everyone in it is cut off for a moment. What there is now is set aside, not lost."] } else { vec!["One is made every day while your world runs.", "Enter: go back to that one   Esc: back"] };
        List { title: "Backups of my world".into(), rows, sel, empty: "", foot }
    }
    pub fn backup_choose(&mut self, sel: usize) {
        if sel == 0 {
            match own::backup() {
                Ok(()) => self.say(pal::TITLE, "Making a backup. It will be in this list in a moment.".into()),
                Err(e) => self.say(pal::HOT, format!("Could not make one: {e}.")),
            }
            return;
        }
        if self.sure.replace(sel) != Some(sel) {
            return;
        }
        self.sure = None;
        let Some((name, _)) = own::backups().get(sel - 1).cloned() else { return };
        let inside = self.addr == own::ADDR && matches!(self.screen, Screen::World(_));
        self.overlay = Overlay::None;
        match own::restore(&name) {
            Ok(t) => {
                if inside {
                    self.go(own::ADDR, None);
                }
                self.say(pal::TITLE, t);
            }
            Err(e) => self.say(pal::HOT, format!("Could not go back: {e}.")),
        }
    }

    // ---- the clipboard ----
    pub fn lend(&mut self, text: &str) {
        self.desk.clip = text.into();
        let _ = self.ui.conn.set_selection_owner(self.desk.win, self.ui.atom("CLIPBOARD"), x11rb::CURRENT_TIME);
    }
    /// Ask for what was copied, to go into the line being typed in `win`.
    pub fn ask_paste(&self, win: Window) {
        let _ = self.ui.conn.convert_selection(win, self.ui.atom("CLIPBOARD"), self.ui.atom("UTF8_STRING"), self.ui.atom("_DT_PASTE"), x11rb::CURRENT_TIME);
    }
    /// It came. True if it was for a line of typing.
    pub fn paste_line(&mut self, win: Window, property: Atom) -> bool {
        if win != self.win && win != self.chat.win {
            return false;
        }
        if property == x11rb::NONE {
            return true;
        }
        let Some(r) = self.ui.conn.get_property(true, win, property, AtomEnum::ANY, 0, 2048).ok().and_then(|c| c.reply().ok()) else { return true };
        let text: String = String::from_utf8_lossy(&r.value).trim().chars().map(|c| if c.is_control() { ' ' } else { c }).take(800).collect();
        if win == self.chat.win {
            self.chat.input.push_str(&text);
            self.chat.input = self.chat.input.chars().take(900).collect();
        } else if matches!(self.screen, Screen::Menu) {
            self.input = (std::mem::take(&mut self.input) + &text).chars().take(200).collect();
        }
        true
    }
}
