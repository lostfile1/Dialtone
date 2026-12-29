//! dtapps - pick an application to put on the desktop or in the Dial menu.
//!
//! Lists what is installed on this computer. Typing narrows it down; what
//! you type can also be used as a command of its own.
//!
//! dtapps --edit COMMAND   changes the shortcut that runs it

mod edit;

use dtlaunch::{Picture, Shortcut};
use dtui::{pal, Key, Res, Ui};
use std::collections::HashMap;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const ROW: i32 = 40;
const TOP: i32 = 46;
const FOOT: i32 = 64;
const BUTTONS: [&str; 4] = ["Put on desktop", "Put in Dial menu", "Name & icon...", "Open now"];

struct Apps {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    all: Vec<Shortcut>,
    pics: HashMap<String, Picture>,
    find: String,
    sel: usize,
    note: String,
    edit: Option<edit::Edit>,
}

fn main() -> Res<()> {
    dtui::add_own_dir_to_path();
    let ui = Ui::new()?;
    let (w, h) = (596, 470);
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let all = dtlaunch::installed();
    let arg: Vec<String> = std::env::args().skip(1).collect();
    let only = arg.first().is_some_and(|a| a == "--edit");
    let edit = arg.get(1).filter(|_| only).and_then(|c| dtlaunch::load().into_iter().find(|s| s.command == *c)).map(|s| edit::Edit::new(s.clone(), Some(s.command), &all));
    if only && edit.is_none() {
        eprintln!("usage: dtapps [--edit COMMAND]\nThere is no shortcut that runs that.");
        std::process::exit(2);
    }
    let del = ui.setup_app(win, if only { "Change a Shortcut" } else { "Add a Shortcut" });
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let mut a = Apps { ui, win, buf, w, h, all, pics: HashMap::new(), find: String::new(), sel: 0, note: String::new(), edit };
    loop {
        a.draw();
        a.ui.flush();
        let mut next = Some(a.ui.conn.wait_for_event()?);
        while let Some(ev) = next {
            a.ui.settings_changed(&ev);
            match ev {
                Event::KeyPress(e) => {
                    let st = u16::from(e.state);
                    if let Some(ed) = &mut a.edit {
                        if ed.key(&a.ui, keys.lookup(e.detail, st)) {
                            if only {
                                return Ok(());
                            }
                            a.edit = None;
                        }
                    } else if !a.key(keys.lookup(e.detail, st), st & 4 != 0) {
                        return Ok(());
                    }
                }
                Event::ButtonPress(e) if a.edit.is_some() => {
                    let (w, h) = (a.w, a.h);
                    if let Some(ed) = &mut a.edit {
                        match e.detail {
                            1 if ed.click(&a.ui, e.event_x as i32, e.event_y as i32, e.time, w, h) => {
                                if only {
                                    return Ok(());
                                }
                                a.edit = None;
                            }
                            4 | 5 => ed.wheel(e.detail == 5),
                            _ => {}
                        }
                    }
                }
                Event::ButtonPress(e) => a.click(e),
                Event::ConfigureNotify(e) if (e.width as i32, e.height as i32) != (a.w, a.h) => {
                    (a.w, a.h) = (e.width as i32, e.height as i32);
                    let _ = a.ui.conn.free_pixmap(a.buf);
                    a.buf = a.ui.conn.generate_id()?;
                    a.ui.conn.create_pixmap(a.ui.depth, a.buf, a.win, e.width.max(1), e.height.max(1))?;
                }
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
                _ => {}
            }
            next = a.ui.conn.poll_for_event()?;
        }
    }
}

impl Apps {
    /// What matches what was typed; names that start with it come first.
    fn hits(&self) -> Vec<Shortcut> {
        let q = self.find.trim().to_lowercase();
        let mut v: Vec<Shortcut> = self.all.iter().filter(|s| s.name.to_lowercase().contains(&q) || s.command.to_lowercase().contains(&q)).cloned().collect();
        v.sort_by_key(|s| !s.name.to_lowercase().starts_with(&q));
        if !q.is_empty() {
            let command = self.find.trim().to_string();
            let name = command.split_whitespace().next().and_then(|w| w.rsplit('/').next()).unwrap_or("Command").to_string();
            v.push(Shortcut { name, command, ..Shortcut::default() });
        }
        v
    }

    fn rows(&self) -> usize {
        ((self.h - TOP - FOOT - 8) / ROW).max(1) as usize
    }

    fn act(&mut self, what: usize) {
        let Some(mut s) = self.hits().get(self.sel).cloned() else { return };
        if what == 2 {
            // one that is there already is changed, not added again
            let had = dtlaunch::load().into_iter().find(|o| o.command == s.command);
            self.edit = Some(match had {
                Some(o) => edit::Edit::new(o, Some(s.command), &self.all),
                None => edit::Edit::new(s, None, &self.all),
            });
            return;
        }
        if what == 3 {
            dtui::spawn(&s.command);
            self.note = format!("Opening {}.", s.name);
            return;
        }
        if what == 0 {
            s.at = Some(dtlaunch::free_spot(&dtlaunch::load(), self.ui.sw as i32, self.ui.sh as i32));
        } else {
            s.menu = true;
        }
        let name = s.name.clone();
        self.note = match dtlaunch::add(s) {
            Ok(()) => format!("{name} is {}.", if what == 0 { "on the desktop" } else { "in the Dial menu" }),
            Err(e) => format!("Could not save: {e}"),
        };
        self.ui.announce_settings();
    }

    /// False when the window should close.
    fn key(&mut self, k: Key, ctrl: bool) -> bool {
        let n = self.hits().len();
        match k {
            Key::Escape => return false,
            Key::Up => self.sel = self.sel.saturating_sub(1),
            Key::Down => self.sel = (self.sel + 1).min(n.saturating_sub(1)),
            Key::PageUp => self.sel = self.sel.saturating_sub(self.rows()),
            Key::PageDown => self.sel = (self.sel + self.rows()).min(n.saturating_sub(1)),
            Key::Enter => self.act(if ctrl { 1 } else { 0 }),
            Key::Backspace => {
                self.find.pop();
                self.sel = 0;
            }
            Key::Char(c) if !ctrl && self.find.len() < 300 => {
                self.find.push(c);
                self.sel = 0;
            }
            _ => {}
        }
        true
    }

    fn button_x(&self, i: usize) -> (i32, i32) {
        let w = |i: usize| self.ui.text_w(BUTTONS[i]) + 20;
        (10 + (0..i).map(|j| w(j) + 6).sum::<i32>(), w(i))
    }

    fn click(&mut self, e: ButtonPressEvent) {
        let (x, y) = (e.event_x as i32, e.event_y as i32);
        let n = self.hits().len();
        let top = (self.sel + 1).saturating_sub(self.rows());
        match e.detail {
            4 => self.sel = self.sel.saturating_sub(1),
            5 => self.sel = (self.sel + 1).min(n.saturating_sub(1)),
            1 if y >= self.h - FOOT => {
                let hit = (0..BUTTONS.len()).find(|i| { let (bx, bw) = self.button_x(*i); x >= bx && x < bx + bw });
                if let Some(i) = hit {
                    self.act(i);
                }
            }
            1 if y >= TOP => {
                let i = top + ((y - TOP - 4).max(0) / ROW) as usize;
                if i < n {
                    self.sel = i;
                }
            }
            _ => {}
        }
    }

    fn draw(&mut self) {
        let hits = self.hits();
        self.sel = self.sel.min(hits.len().saturating_sub(1));
        let vis = self.rows();
        let top = (self.sel + 1).saturating_sub(vis);
        // icons are read from disk only when they come into view
        for s in hits.iter().skip(top).take(vis) {
            self.pics.entry(s.icon.clone()).or_insert_with(|| Picture::of(s));
        }
        let (ui, b, w, h) = (&self.ui, self.buf, self.w, self.h);
        let ch = ui.ch as i32;
        ui.fill(b, pal::FACE, 0, 0, w, h);
        if let Some(e) = &self.edit {
            e.draw(ui, b, w, h);
            let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
            return;
        }
        ui.text(b, 12, 16, pal::BLACK, pal::FACE, "Find:");
        let fx = 12 + 6 * ui.cw as i32;
        ui.bevel(b, fx, 9, w - fx - 10, ch + 14, false, pal::FIELD);
        let room = ((w - fx - 40) / ui.cw as i32).max(4) as usize;
        let skip = self.find.chars().count().saturating_sub(room);
        ui.text(b, fx + 8, 16, pal::BLACK, pal::FIELD, &format!("{}_", self.find.chars().skip(skip).collect::<String>()));
        ui.bevel(b, 10, TOP, w - 20, h - TOP - FOOT, false, pal::PAPER);
        if hits.is_empty() {
            ui.text(b, 24, TOP + 12, pal::SHADE, pal::PAPER, "No applications found. Type a command to add it.");
        }
        let cols = ((w - 90) / ui.cw as i32).max(8) as usize;
        let last_is_typed = !self.find.trim().is_empty();
        for (row, (i, s)) in hits.iter().enumerate().skip(top).take(vis).enumerate() {
            let y = TOP + 4 + row as i32 * ROW;
            let (fg, bg) = if i == self.sel { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::PAPER) };
            ui.fill(b, bg, 12, y, w - 24, ROW);
            if let Some(p) = self.pics.get(&s.icon) {
                p.draw(ui, b, 18, y + 4, bg, s);
            }
            let name = if last_is_typed && i + 1 == hits.len() { format!("Use \"{}\" as a command", s.command) } else { s.name.clone() };
            ui.text(b, 60, y + 4, fg, bg, &name.chars().take(cols).collect::<String>());
            ui.text(b, 60, y + 5 + ch, if i == self.sel { ui.theme.accent } else { pal::SHADE }, bg, &s.command.chars().take(cols).collect::<String>());
        }
        for (i, l) in BUTTONS.iter().enumerate() {
            let (x, bw) = self.button_x(i);
            ui.button(b, x, h - FOOT + 8, bw, 26, l, false);
        }
        let foot = if self.note.is_empty() { "Enter: desktop   Ctrl+Enter: Dial menu   Esc: close" } else { &self.note };
        ui.text(b, 12, h - ch - 8, pal::BLACK, pal::FACE, foot);
        let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
    }
}
