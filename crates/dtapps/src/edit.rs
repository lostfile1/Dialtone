//! One shortcut's name, icon, command, and where it shows.

use crate::*;
use dtui::{Choose, Said};

pub struct Edit {
    /// the command it had before, if it isn't new
    was: Option<String>,
    s: Shortcut,
    pic: Picture,
    desktop: bool,
    menu: bool,
    /// the command is being typed, not the name
    second: bool,
    note: String,
    choose: Option<Choose>,
    /// the icon that the program itself brings
    own: Option<String>,
}

const LABEL: i32 = 76;
const GRID_Y: i32 = 118;
const CELL: i32 = 42;
const ACROSS: i32 = 16;

/// How many icons are beside each other, and where what is below them
/// begins: the buttons, and where it shows.
fn lay(w: i32) -> (i32, i32, i32) {
    let across = ((w - 28) / CELL).clamp(1, ACROSS);
    let by = GRID_Y + (dtui::ICONS.len() as i32 + across - 1) / across * CELL + 10;
    (across, by, by + 72)
}

impl Edit {
    pub fn new(mut s: Shortcut, was: Option<String>, all: &[Shortcut]) -> Edit {
        let own = all.iter().find(|a| a.command == s.command && !a.icon.is_empty()).map(|a| a.icon.clone());
        if was.is_none() {
            // one typed by hand starts as something better than a letter
            if s.icon.is_empty() {
                s.icon = "@terminal".into();
            }
        }
        Edit { pic: Picture::of(&s), desktop: s.at.is_some() || was.is_none(), menu: s.menu, s, was, second: false, note: String::new(), choose: None, own }
    }
    fn set(&mut self, icon: String) {
        self.s.icon = icon;
        self.pic = Picture::of(&self.s);
        self.note.clear();
    }
    pub fn wheel(&mut self, down: bool) {
        if let Some(c) = &mut self.choose {
            c.scroll(if down { 3 } else { -3 });
        }
    }
    fn chose(&mut self, s: Said) {
        match s {
            Said::Nothing => return,
            Said::Closed => {}
            Said::Took(p) => match dtlaunch::keep_icon(&p) {
                Ok(p) => self.set(p.display().to_string()),
                Err(e) => self.note = format!("Not used: {e}."),
            },
        }
        self.choose = None;
    }
    /// True once it is saved.
    fn save(&mut self, ui: &Ui) -> bool {
        let mut s = self.s.clone();
        s.name = s.name.trim().into();
        s.command = s.command.trim().into();
        if s.name.is_empty() || s.command.is_empty() {
            self.note = "It needs a name and something to run.".into();
            return false;
        }
        s.at = self.desktop.then(|| s.at.unwrap_or_else(|| dtlaunch::free_spot(&dtlaunch::load(), ui.main().w, ui.main().h)));
        s.menu = self.menu;
        let was = self.was.clone().unwrap_or_else(|| s.command.clone());
        match dtlaunch::change(&was, s) {
            Ok(()) => {
                ui.announce_settings();
                true
            }
            Err(e) => {
                self.note = format!("Could not save: {e}");
                false
            }
        }
    }

    pub fn draw(&self, ui: &Ui, b: Pixmap, w: i32, h: i32) {
        if let Some(c) = &self.choose {
            return c.draw(ui, b);
        }
        let ch = ui.ch as i32;
        let (across, by, show) = lay(w);
        for (i, (l, t)) in [("Name", &self.s.name), ("Runs", &self.s.command)].iter().enumerate() {
            let (y, on) = (12 + i as i32 * 36, self.second == (i == 1));
            let fw = w - LABEL - 110;
            ui.text(b, 14, y + 6, pal::BLACK, pal::FACE, l);
            ui.bevel(b, LABEL, y, fw, 28, false, pal::FIELD);
            let room = ((fw - 16) / ui.cw as i32).max(4) as usize;
            let t = format!("{t}{}", if on { "_" } else { "" });
            let n = t.chars().count();
            // the end while it is typed, the start otherwise
            ui.text(b, LABEL + 8, y + 6, pal::BLACK, pal::FIELD, &t.chars().skip(if on { n.saturating_sub(room) } else { 0 }).take(room).collect::<String>());
        }
        // as it will look
        ui.bevel(b, w - 96, 12, 82, 64, false, ui.theme.desk);
        self.pic.draw(ui, b, w - 71, 28, ui.theme.desk, &self.s);
        ui.text(b, 14, GRID_Y - 22, pal::BLACK, pal::FACE, "Icon");
        for (i, (n, _)) in dtui::ICONS.iter().enumerate() {
            let (x, y) = (14 + i as i32 % across * CELL, GRID_Y + i as i32 / across * CELL);
            let on = self.s.icon.strip_prefix('@') == Some(n);
            let face = if on { pal::PAPER } else { pal::FACE };
            ui.bevel(b, x, y, CELL - 2, CELL - 2, !on, face);
            let s = Shortcut { icon: format!("@{n}"), ..Default::default() };
            Picture::named(&s.icon).draw(ui, b, x + 4, y + 4, face, &s);
        }
        let y = by;
        ui.button(b, 14, y, 194, 28, "Choose a picture...", false);
        if let Some(o) = &self.own {
            ui.button(b, 216, y, 180, 28, "The program's own", *o == self.s.icon);
        }
        ui.text(b, 14, y + 36, pal::SHADE, pal::FACE, "PNG, SVG, ICO, XPM or JPEG. It is kept in Dialtone/Icons.");
        ui.text(b, 14, show + 6, pal::BLACK, pal::FACE, "Show");
        let tick = |on: bool, t: &str| format!("[{}] {t}", if on { 'x' } else { ' ' });
        ui.button(b, LABEL, show, 196, 28, &tick(self.desktop, "On the desktop"), self.desktop);
        ui.button(b, LABEL + 204, show, 196, 28, &tick(self.menu, "In the Dial menu"), self.menu);
        if !self.desktop && !self.menu {
            ui.text(b, LABEL, show + 34, pal::HOT, pal::FACE, "Nowhere: saving takes it away.");
        }
        ui.button(b, w - 114, h - 40, 100, 28, "Save", false);
        ui.button(b, w - 220, h - 40, 100, 28, "Cancel", false);
        let foot = if self.note.is_empty() { "Tab: name or command" } else { &self.note };
        ui.text(b, 14, h - 26 - ch / 2, if self.note.is_empty() { pal::SHADE } else { pal::HOT }, pal::FACE, &dtui::Ui::cut(&foot, ((w - 244) / ui.cw as i32).max(4) as usize));
    }

    /// True when it is finished with.
    pub fn click(&mut self, ui: &Ui, x: i32, y: i32, time: u32, w: i32, h: i32) -> bool {
        if let Some(c) = &mut self.choose {
            let s = c.click(x, y, time);
            self.chose(s);
            return false;
        }
        let (across, by, show) = lay(w);
        if y < 84 {
            self.second = y >= 44;
        } else if (GRID_Y..by - 10).contains(&y) && (14..14 + across * CELL).contains(&x) {
            if let Some((n, _)) = dtui::ICONS.get(((y - GRID_Y) / CELL * across + (x - 14) / CELL) as usize) {
                self.set(format!("@{n}"));
            }
        } else if (by..by + 28).contains(&y) && (14..208).contains(&x) {
            self.choose = Some(Choose::new("Choose a picture for the icon", dtlaunch::is_icon, "Pictures", (14, 12, w - 28, h - 24)));
        } else if (by..by + 28).contains(&y) && (216..396).contains(&x) {
            if let Some(o) = self.own.clone() {
                self.set(o);
            }
        } else if (show..show + 28).contains(&y) && (LABEL..LABEL + 400).contains(&x) {
            if x < LABEL + 200 { self.desktop = !self.desktop } else { self.menu = !self.menu }
        } else if (h - 40..h - 12).contains(&y) && x >= w - 220 {
            return if x < w - 117 { true } else { self.save(ui) };
        }
        false
    }

    pub fn key(&mut self, ui: &Ui, k: Key) -> bool {
        if let Some(c) = &mut self.choose {
            let s = c.key(k);
            self.chose(s);
            return false;
        }
        let t = if self.second { &mut self.s.command } else { &mut self.s.name };
        match k {
            Key::Escape => return true,
            Key::Enter => return self.save(ui),
            Key::Tab | Key::Up | Key::Down => self.second = !self.second,
            Key::Backspace => {
                t.pop();
            }
            Key::Char(c) if t.len() < if self.second { 1000 } else { 60 } => t.push(c),
            _ => {}
        }
        false
    }
}
