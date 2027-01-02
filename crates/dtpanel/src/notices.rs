//! Notices: small pop-ups above the panel, a count beside the clock, and a
//! list of recent ones.

use super::*;
use crate::apps::{self, Note};
use dtui::Go;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;

const TOAST_W: i32 = 320;
const LIST_W: i32 = 400;
const SHOWN_FOR: Duration = Duration::from_secs(7);
const KEPT: usize = 50;

/// What a click on a notice does.
#[derive(Clone, PartialEq, Debug)]
pub enum To {
    Go(Go),
    Folder(String),
    Run(String),
    /// of another program, which is told; and whether it minds a click
    App(u32, bool),
}

pub struct Notice {
    title: String,
    text: String,
    to: To,
    at: String,
}

struct Toast {
    win: Window,
    /// none for one that stays until it is seen
    until: Option<Instant>,
    title: String,
    lines: Vec<String>,
    to: To,
    h: i32,
    icon: Option<Picture>,
    buttons: Vec<(String, String)>,
}
impl Toast {
    /// Where its buttons are: from the left, how wide.
    fn places(&self, cw: i32) -> Vec<(i32, i32)> {
        let mut x = 10;
        self.buttons.iter().map(|b| {
            let w = b.1.chars().count() as i32 * cw + 18;
            x += w + 6;
            (x - w - 6, w)
        }).collect()
    }
}

pub struct Notices {
    all: Vec<Notice>,
    pub unseen: usize,
    toasts: Vec<Toast>,
    list: Window,
    pub list_open: bool,
    popups: bool,
    sounds: bool,
    last_sound: Option<Instant>,
    ask: Sender<apps::Ask>,
    told: Receiver<apps::Told>,
}

impl Notices {
    pub fn new(ui: &Ui) -> Res<Notices> {
        let list = ui.window(0, 0, LIST_W as u16, 100, pal::FACE, EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::KEY_PRESS, true)?;
        let (ask, told) = apps::start();
        let mut n = Notices { ask, told, all: vec![], unseen: 0, toasts: vec![], list, list_open: false, popups: true, sounds: true, last_sound: None };
        n.settings();
        Ok(n)
    }
    pub fn settings(&mut self) {
        self.popups = dtui::setting("popups").as_deref() != Some("off");
        self.sounds = dtui::setting("sounds").as_deref() != Some("off");
    }
}

impl Panel {
    /// Read and clear what programs have left for us.
    pub fn collect_notices(&mut self) {
        let Some(r) = self.ui.conn.get_property(true, self.ui.root, self.a_notices, AtomEnum::ANY, 0, 64 * 1024).ok().and_then(|c| c.reply().ok()) else { return };
        for line in String::from_utf8_lossy(&r.value).lines() {
            let mut f = line.splitn(3, '\t');
            let (Some(go), Some(title), Some(text)) = (f.next(), f.next(), f.next()) else { continue };
            let go = match go {
                "mail" => To::Go(Go::Mail),
                "calendar" => To::Go(Go::Calendar),
                "update" => To::Go(Go::Update),
                g if g.starts_with("chat=") => To::Run(format!("dtchat {}", dtlaunch::quote(&g[5..]))),
                g if g.starts_with("edit=") => To::Run(format!("dtpaint {}", dtlaunch::quote(&g[5..]))),
                g if g.starts_with("world=") => To::Run(format!("dtworld {}", dtlaunch::quote(&g[6..]))),
                g => match (g.strip_prefix("folder="), g.strip_prefix("shared=")) {
                    (Some(d), _) => To::Folder(d.into()),
                    (_, Some(a)) => To::Run(format!("dtfiles --storage {} --shared", dtlaunch::quote(a))),
                    _ => To::Go(g.parse().map(Go::Window).unwrap_or(Go::Nowhere)),
                },
            };
            self.notice(title.into(), text.into(), go);
        }
    }

    pub fn notice(&mut self, title: String, text: String, to: To) {
        self.tell(title, text, to, None);
    }

    /// See whether other programs have something to say.
    pub fn hear_apps(&mut self) -> bool {
        let mut any = false;
        while let Ok(t) = self.notices.told.try_recv() {
            any = true;
            match t {
                apps::Told::New(n) => {
                    // it takes the place of what the same one said before
                    self.drop_app(n.id);
                    let to = To::App(n.id, n.acts.iter().any(|a| a.0 == "default"));
                    self.tell(n.title.clone(), n.text.clone(), to, Some(n));
                }
                apps::Told::Close(id) => {
                    self.drop_app(id);
                    let _ = self.notices.ask.send(apps::Ask::Gone(id, 3));
                }
            }
        }
        any
    }
    fn drop_app(&mut self, id: u32) {
        let is = |t: &To| matches!(t, To::App(i, _) if *i == id);
        if let Some(i) = self.notices.toasts.iter().position(|t| is(&t.to)) {
            self.end_toast(i);
            self.stack_toasts();
        }
        let n = &mut self.notices;
        if let Some(i) = n.all.iter().position(|x| is(&x.to)) {
            n.all.remove(i);
            // the newest are those that have not been looked at
            if i < n.unseen {
                n.unseen -= 1;
            }
        }
    }
    /// Tell the program that one is gone for good.
    fn gone(&self, to: &To, why: u32) {
        if let To::App(id, _) = to {
            let _ = self.notices.ask.send(apps::Ask::Gone(*id, why));
        }
    }

    fn tell(&mut self, title: String, text: String, to: To, note: Option<Note>) {
        let passing = note.as_ref().is_some_and(|n| n.passing);
        if !passing {
            self.notices.all.insert(0, Notice { title: title.clone(), text: text.replace('\n', " "), to: to.clone(), at: self.clock.clone() });
            while self.notices.all.len() > KEPT {
                if let Some(n) = self.notices.all.pop() {
                    self.gone(&n.to, 1);
                }
            }
            if self.notices.list_open {
                self.show_list(true);
            } else {
                self.notices.unseen += 1;
            }
        }
        let quiet = note.as_ref().is_some_and(|n| n.quiet);
        let urgent = note.as_ref().is_some_and(|n| n.urgent);
        // a film or a game isn't disturbed, unless it is pressing
        let busy = self.full && !urgent;
        let n = &mut self.notices;
        if n.sounds && !quiet && !busy && n.last_sound.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            n.last_sound = Some(Instant::now());
            dtchime::play(if to == To::Go(Go::Mail) { dtchime::On::Mail } else { dtchime::On::Notice });
        }
        // what it says is not for whoever passes a locked screen; it is in the
        // list, though
        if n.popups && !busy && !n.list_open && !self.ui.saver_on() {
            self.toast(title, &text, to, note);
        } else if passing {
            self.gone(&to, 1);
        }
    }

    fn toast(&mut self, title: String, text: &str, to: To, note: Option<Note>) {
        // more from the same source replaces what it said before
        if let Some(i) = self.notices.toasts.iter().position(|t| t.title == title && !matches!(t.to, To::App(..))) {
            self.end_toast(i);
        }
        while self.notices.toasts.len() >= 3 {
            self.end_toast(0);
        }
        let ch = self.ui.ch as i32;
        let note = note.unwrap_or_default();
        let icon = match &note.image {
            Some((w, h, px)) => Some(Picture::of_points(*w, *h, px)),
            None => Some(note.icon.as_str()).filter(|i| !i.is_empty()).and_then(|i| Picture::named_in(i, "")),
        };
        let most = if note.urgent { 6 } else { 3 };
        let mut lines = if text.is_empty() { vec![] } else { dtui::wrap(text, ((TOAST_W - 28 - if icon.is_some() { 40 } else { 0 }) / self.ui.cw as i32) as usize) };
        if lines.len() > most {
            lines.truncate(most);
            lines[most - 1] += "..";
        }
        // as many buttons as there is room for
        let mut buttons: Vec<(String, String)> = vec![];
        let mut room = TOAST_W - 20;
        for a in note.acts.into_iter().filter(|a| a.0 != "default" && !a.1.trim().is_empty()) {
            room -= a.1.chars().count() as i32 * self.ui.cw as i32 + 24;
            if room >= 0 {
                buttons.push(a);
            }
        }
        let body = (lines.len() as i32 * (ch + 1)).max(if icon.is_some() { 34 } else { 0 });
        let h = ch + 14 + body + 10 + if buttons.is_empty() { 0 } else { ch + 14 };
        let until = (!note.urgent).then(|| Instant::now() + note.ms.map_or(SHOWN_FOR, Duration::from_millis));
        let Ok(win) = self.ui.window(0, 0, TOAST_W as u16, h as u16, pal::PAPER, EventMask::EXPOSURE | EventMask::BUTTON_PRESS, true) else { return };
        self.notices.toasts.push(Toast { win, until, title, lines, to, h, icon, buttons });
        self.stack_toasts();
        let _ = self.ui.conn.map_window(win);
    }

    fn end_toast(&mut self, i: usize) {
        let t = self.notices.toasts.remove(i);
        let _ = self.ui.conn.destroy_window(t.win);
    }

    /// What is open stays in front of them.
    pub fn stack_toasts(&self) {
        self.pile_toasts();
        if self.side.pop.is_some() {
            let _ = self.ui.conn.configure_window(self.side.pop_win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
        }
    }
    /// Newest lowest, older ones pushed up.
    fn pile_toasts(&self) {
        let on = self.ui.main();
        let x = on.right() - TOAST_W - 8;
        if self.ui.theme.top {
            // the other way up: newest first, below the panel
            let mut y = on.y + PANEL_H as i32 + 8;
            for t in self.notices.toasts.iter().rev() {
                let _ = self.ui.conn.configure_window(t.win, &ConfigureWindowAux::new().x(x).y(y).stack_mode(StackMode::ABOVE));
                y += t.h + 6;
            }
            return;
        }
        let mut y = on.bottom() - PANEL_H as i32 - 8;
        for t in self.notices.toasts.iter().rev() {
            y -= t.h;
            let _ = self.ui.conn.configure_window(t.win, &ConfigureWindowAux::new().x(x).y(y).stack_mode(StackMode::ABOVE));
            y -= 6;
        }
    }

    pub fn redraw_toasts(&self) {
        for t in &self.notices.toasts {
            self.draw_notices(t.win);
        }
    }

    /// Take down pop-ups that have had their time.
    pub fn tick_notices(&mut self) {
        let n = self.notices.toasts.len();
        while let Some(i) = self.notices.toasts.iter().position(|t| t.until.is_some_and(|u| u <= Instant::now())) {
            // it is in the list still, unless it was only passing
            let to = self.notices.toasts[i].to.clone();
            if !self.notices.all.iter().any(|n| n.to == to) {
                self.gone(&to, 1);
            }
            self.end_toast(i);
        }
        if self.notices.toasts.len() != n {
            self.stack_toasts();
        }
    }

    pub fn draw_notices(&self, win: Window) {
        let ui = &self.ui;
        let ch = ui.ch as i32;
        if let Some(t) = self.notices.toasts.iter().find(|t| t.win == win) {
            ui.bevel(win, 0, 0, TOAST_W, t.h, true, pal::PAPER);
            ui.fill(win, ui.theme.title, 3, 3, TOAST_W - 6, ch + 6);
            ui.fill(win, ui.theme.accent, 3, ch + 9, TOAST_W - 6, 2);
            let cols = ((TOAST_W - 24) / ui.cw as i32) as usize;
            ui.text(win, 10, 6, pal::WHITE, ui.theme.title, &dtui::Ui::cut(&t.title, cols));
            let x = if t.icon.is_some() { 52 } else { 12 };
            if let Some(p) = &t.icon {
                p.draw(ui, win, 10, ch + 16, pal::PAPER, &Shortcut { name: t.title.clone(), ..Shortcut::default() });
            }
            for ((x, w), b) in t.places(ui.cw as i32).into_iter().zip(&t.buttons) {
                ui.button(win, x, t.h - ch - 16, w, ch + 8, &b.1, false);
            }
            for (i, l) in t.lines.iter().enumerate() {
                ui.text(win, x, ch + 16 + i as i32 * (ch + 1), pal::BLACK, pal::PAPER, l);
            }
        } else if win == self.notices.list {
            let (h, row) = self.list_size();
            ui.bevel(win, 0, 0, LIST_W, h, true, pal::FACE);
            ui.text(win, 12, 8, pal::BLACK, pal::FACE, "Notices");
            ui.button(win, LIST_W - 84, 5, 76, ch + 8, "Clear", false);
            let cols = ((LIST_W - 28) / ui.cw as i32) as usize;
            if self.notices.all.is_empty() {
                ui.text(win, 12, ch + 22, pal::SHADE, pal::FACE, "Nothing new.");
            }
            for (i, n) in self.notices.all.iter().take(self.list_rows()).enumerate() {
                let y = ch + 18 + i as i32 * row;
                ui.bevel(win, 6, y, LIST_W - 12, row - 2, false, pal::PAPER);
                let room = cols.saturating_sub(n.at.len() + 2);
                ui.text(win, 13, y + 3, ui.theme.title, pal::PAPER, &dtui::Ui::cut(&n.title, room));
                ui.text(win, LIST_W - 14 - ui.text_w(&n.at), y + 3, pal::SHADE, pal::PAPER, &n.at);
                ui.text(win, 13, y + 4 + ch, pal::BLACK, pal::PAPER, &dtui::Ui::cut(&n.text, cols));
            }
        }
    }

    fn list_rows(&self) -> usize {
        let row = self.ui.ch as i32 * 2 + 10;
        self.notices.all.len().min(10).min(((self.ui.main().h - PANEL_H as i32 - 60) / row).max(1) as usize)
    }
    fn list_size(&self) -> (i32, i32) {
        let row = self.ui.ch as i32 * 2 + 10;
        (self.ui.ch as i32 + 24 + (self.list_rows().max(1)) as i32 * row, row)
    }

    pub fn show_list(&mut self, open: bool) {
        let list = self.notices.list;
        self.notices.list_open = open;
        if !open {
            self.ui.hold_keys(list, false);
            let _ = self.ui.conn.ungrab_pointer(x11rb::CURRENT_TIME);
            let _ = self.ui.conn.unmap_window(list);
            return;
        }
        self.notices.unseen = 0;
        while !self.notices.toasts.is_empty() {
            self.end_toast(0);
        }
        let (h, _) = self.list_size();
        let (c, on) = (&self.ui.conn, self.ui.main());
        let _ = c.configure_window(list, &ConfigureWindowAux::new().x((on.right() - LIST_W - 4).max(on.x)).y(if self.ui.theme.top { on.y + PANEL_H as i32 } else { on.bottom() - PANEL_H as i32 - h }).height(h as u32).stack_mode(StackMode::ABOVE));
        let _ = c.map_window(list);
        self.hold_mouse(list);
        self.ui.hold_keys(list, true);
        self.draw_notices(list);
    }

    /// The calendar, brought forward if it is open already.
    pub fn open_calendar(&mut self) {
        match self.tasks.iter().find(|t| t.title == "Calendar").map(|t| t.win) {
            Some(w) => self.activate(w),
            None => dtui::spawn("dtcal"),
        }
    }

    fn follow(&mut self, to: To) {
        let go = match to {
            To::Go(go) => go,
            To::Folder(d) => return dtui::spawn(&format!("dtfiles {}", dtlaunch::quote(&d))),
            To::Run(c) => return dtui::spawn(&c),
            To::App(id, minds) => {
                if minds {
                    let _ = self.notices.ask.send(apps::Ask::Act(id, "default".into()));
                }
                // looked at, so it need not be kept
                self.drop_app(id);
                let _ = self.notices.ask.send(apps::Ask::Gone(id, 2));
                return;
            }
        };
        match go {
            Go::Nowhere => {}
            Go::Update => dtui::spawn("dtupdate"),
            Go::Mail => {
                // a mail window that is already open comes forward
                match self.tasks.iter().find(|t| t.title == "Mail").map(|t| t.win) {
                    Some(w) => self.activate(w),
                    None => dtui::spawn("dtmail"),
                }
            }
            Go::Calendar => self.open_calendar(),
            Go::Window(w) => self.activate(w),
        }
    }

    /// Clicks on our windows. True if it was one of them.
    pub fn click_notices(&mut self, win: Window, x: i32, y: i32) -> bool {
        if let Some(i) = self.notices.toasts.iter().position(|t| t.win == win) {
            let t = &self.notices.toasts[i];
            let to = t.to.clone();
            let on = (y >= t.h - self.ui.ch as i32 - 16).then(|| t.places(self.ui.cw as i32).iter().position(|(bx, w)| (*bx..bx + w).contains(&x))).flatten();
            if let (Some(k), To::App(id, _)) = (on, &to) {
                let _ = self.notices.ask.send(apps::Ask::Act(*id, t.buttons[k].0.clone()));
                return { self.follow(To::App(*id, false)); true };
            }
            self.end_toast(i);
            self.stack_toasts();
            if !matches!(to, To::App(..)) {
                self.notices.unseen = self.notices.unseen.saturating_sub(1);
            }
            self.follow(to);
            return true;
        }
        if win != self.notices.list {
            return false;
        }
        let (h, row) = self.list_size();
        let ch = self.ui.ch as i32;
        if x < 0 || y < 0 || x >= LIST_W || y >= h {
            self.show_list(false);
        } else if y < ch + 16 {
            if x >= LIST_W - 84 {
                for n in std::mem::take(&mut self.notices.all) {
                    self.gone(&n.to, 2);
                }
                self.show_list(false);
            }
        } else {
            let i = ((y - ch - 18).max(0) / row) as usize;
            let to = self.notices.all.get(i).filter(|_| i < self.list_rows()).map(|n| n.to.clone());
            if let Some(to) = to {
                self.show_list(false);
                self.follow(to);
            }
        }
        true
    }
}
