//! dtsettings - how the desktop looks and behaves: themes, background,
//! one's own colours, the pointer, windows, and the rest, with backing up
//! or restoring who you are.
//! Changes are written to ~/.config/dialtone/ and take effect at once.
//!
//! dtsettings [--themes | --background | --colours | --cursor | --windows |
//!             --terminal | --sounds | --screen | --seeing | --apps | --extras | --general]

mod apps;
mod colours;
mod extras;
mod general;
mod look;
mod seeing;
mod keys;
mod term;

use dtui::{pal, Choose, Said, Key, Res, Theme, Ui};
use dtwall::cursor::{Cursor, Which};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

pub const W: i32 = 768;
pub const H: i32 = 540;
const TAB_H: i32 = 34;
/// where the pages begin, and their margin
pub const TOP: i32 = TAB_H + 14;
pub const M: i32 = 16;
/// where files are chosen
pub const AREA: (i32, i32, i32, i32) = (M, TOP, W - 2 * M, H - 22 - TOP);

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Themes,
    Background,
    Colours,
    Cursor,
    Windows,
    Terminal,
    Sounds,
    Screen,
    Seeing,
    Keys,
    Apps,
    Extras,
    General,
}
/// Seeing and Keyboard are sides of Screen, not tabs of their own.
fn side(p: Page) -> bool {
    matches!(p, Page::Seeing | Page::Keys)
}
const PAGES: [(Page, &str, &str); 13] = [(Page::Themes, "Themes", "--themes"), (Page::Background, "Background", "--background"), (Page::Colours, "Colours", "--colours"), (Page::Cursor, "Cursor", "--cursor"), (Page::Windows, "Windows", "--windows"), (Page::Terminal, "Terminal", "--terminal"), (Page::Sounds, "Sounds", "--sounds"), (Page::Screen, "Screen", "--screen"), (Page::Seeing, "Seeing", "--seeing"), (Page::Keys, "Keyboard", "--keyboard"), (Page::Apps, "Apps", "--apps"), (Page::Extras, "Extras", "--extras"), (Page::General, "General", "--general")];

pub struct App {
    pub ui: Ui,
    pub win: Window,
    pub buf: Pixmap,
    pub page: Page,
    /// the last try to set the keyboard layout went well
    pub keys_work: bool,
    /// the theme in use, by its name in the settings file
    pub theme: String,
    pub own: Vec<String>,
    /// first row of what may not all fit
    pub top: usize,
    /// what went wrong, or right
    pub said: String,
    /// which tiles are shown, for themes and for backgrounds: those for a
    /// season, or the rest
    pub season: (Option<bool>, Option<bool>),
    pub thumbs: HashMap<String, Vec<u32>>,
    pub choose: Option<Choose>,
    pub colours: colours::Colours,
    pub terms: term::Terms,
    pub general: general::General,
    pub extras: extras::Extras,
    pub apps: apps::Apps,
    /// pointers that were read
    pub pointers: RefCell<Vec<(Which, Option<Cursor>)>>,
    /// something on the page moves, and since when
    pub moving: Cell<bool>,
    pub began: std::time::Instant,
    /// a slider that is held
    pub held: Option<usize>,
}

fn main() -> Res<()> {
    let mut page = Page::Themes;
    if let Some(a) = std::env::args().nth(1) {
        // at login: the layout of the keyboard that was chosen
        if a == "--keys" {
            dtui::keys::apply();
            return Ok(());
        }
        match PAGES.iter().find(|p| p.2 == a) {
            Some(p) => page = p.0,
            None => {
                eprintln!("usage: dtsettings [{}]", PAGES.map(|p| p.2).join(" | "));
                std::process::exit(2)
            }
        }
    }
    dtui::add_own_dir_to_path();
    let ui = Ui::new()?;
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::BUTTON1_MOTION;
    let win = ui.window(0, 0, W as u16, H as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Look & Settings");
    ui.one_size(win, W, H);
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, W as u16, H as u16)?;
    ui.conn.map_window(win)?;
    ui.watch_settings();
    let keys = ui.keymap()?;
    let mut a = App { ui, win, buf, page, keys_work: true, theme: String::new(), own: vec![], top: 0, said: String::new(), season: (None, None), thumbs: HashMap::new(), choose: None, colours: Default::default(), terms: Default::default(), general: general::General::new(), extras: Default::default(), apps: Default::default(), pointers: Default::default(), moving: Cell::new(false), began: std::time::Instant::now(), held: None };
    a.read();
    loop {
        a.moving.set(false);
        a.draw();
        let _ = a.ui.conn.copy_area(a.buf, a.win, a.ui.gc, 0, 0, 0, 0, W as u16, H as u16);
        a.ui.flush();
        let mut next = if a.moving.get() {
            std::thread::sleep(std::time::Duration::from_millis(40));
            a.ui.conn.poll_for_event()?
        } else {
            Some(a.ui.conn.wait_for_event()?)
        };
        while let Some(ev) = next {
            if a.ui.settings_changed(&ev) {
                a.read();
            }
            match ev {
                Event::ButtonPress(e) => match e.detail {
                    1 => a.click(e.event_x as i32, e.event_y as i32, e.time),
                    4 | 5 => a.wheel(e.detail == 5),
                    _ => {}
                },
                Event::MotionNotify(e) if a.page == Page::Terminal => a.slide_term(e.event_x as i32),
                Event::MotionNotify(e) => a.slide(e.event_x as i32),
                Event::ButtonRelease(e) if e.detail == 1 && a.page == Page::Terminal => a.let_go_term(),
                Event::ButtonRelease(e) if e.detail == 1 => a.let_go(),
                Event::KeyPress(e) => a.key(keys.lookup(e.detail, u16::from(e.state))),
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
                _ => {}
            }
            next = a.ui.conn.poll_for_event()?;
        }
    }
}

impl App {
    /// Look again at what is chosen.
    pub fn read(&mut self) {
        let was = std::mem::replace(&mut self.theme, dtui::setting("theme").filter(|t| Theme::named(t).is_some()).unwrap_or_else(|| dtui::THEMES[0].0.into()));
        self.ui.theme = Theme::load();
        self.own = dtui::own_themes();
        if was != self.theme {
            self.colours.name = self.theme.strip_prefix("own:").unwrap_or("").into();
        }
        self.thumbs.retain(|k, _| k.starts_with("file "));
        self.pointers.borrow_mut().clear();
    }
    /// Something was changed: have everyone take it in.
    pub fn done(&mut self) {
        self.read();
        self.ui.announce_settings();
    }

    // ---- shared pieces ----

    pub fn words(&self, x: i32, y: i32, t: &str) {
        self.ui.text(self.buf, x, y, pal::BLACK, pal::FACE, t);
    }
    pub fn faint(&self, x: i32, y: i32, t: &str, lines: usize) {
        self.faint_in(x, y, W - x - M, t, lines);
    }
    pub fn faint_in(&self, x: i32, y: i32, w: i32, t: &str, lines: usize) {
        for (i, l) in dtui::wrap(t, (w / self.ui.cw as i32) as usize).iter().take(lines).enumerate() {
            self.ui.text(self.buf, x, y + i as i32 * (self.ui.ch as i32 + 2), pal::SHADE, pal::FACE, l);
        }
    }
    /// A row of buttons of which one is pressed in.
    pub fn row(&self, x: i32, y: i32, w: i32, names: &[&str], on: usize) {
        for (i, n) in names.iter().enumerate() {
            self.ui.button(self.buf, x + i as i32 * (w + 6), y, w, 26, n, i == on);
        }
    }
    pub fn hit(&self, px: i32, py: i32, x: i32, y: i32, w: i32, n: usize) -> Option<usize> {
        let i = (px - x).div_euclid(w + 6);
        ((y..y + 26).contains(&py) && i >= 0 && (i as usize) < n && (px - x).rem_euclid(w + 6) < w).then_some(i as usize)
    }
    pub fn field(&self, x: i32, y: i32, w: i32, t: &str) {
        let ui = &self.ui;
        ui.bevel(self.buf, x, y, w, 26, false, pal::FIELD);
        let room = ((w - 16) / ui.cw as i32) as usize;
        let t = format!("{t}_");
        let n = t.chars().count();
        ui.text(self.buf, x + 8, y + (26 - ui.ch as i32) / 2, pal::BLACK, pal::FIELD, &t.chars().skip(n.saturating_sub(room)).collect::<String>());
    }
    /// A small picture in a frame, with its name below; pressed in if it is
    /// the one in use.
    pub fn tile(&self, x: i32, y: i32, w: i32, h: i32, name: &str, on: bool) {
        let ui = &self.ui;
        let face = if on { pal::PAPER } else { pal::FACE };
        ui.bevel(self.buf, x, y, w, h, !on, face);
        let room = ((w - 6) / ui.cw as i32) as usize;
        let n = dtui::Ui::cut(&name, room);
        ui.text(self.buf, x + (w - ui.text_w(&n)) / 2, y + h - ui.ch as i32 - 4, pal::BLACK, face, &n);
        if on {
            ui.fill(self.buf, pal::ACCENT, x + 4, y + h - 3, w - 8, 2);
        }
    }

    // ---- the window ----

    /// Where a tab is, and how wide; each has the same room beside its name.
    fn tab(&self, i: usize) -> (i32, i32) {
        // Seeing is a side of Screen, not a tab
        let shown = |p: &&(Page, &str, &str)| !side(p.0);
        let all: i32 = PAGES.iter().filter(shown).map(|p| self.ui.text_w(p.1)).sum();
        let pad = (W - 12 - all) / PAGES.iter().filter(shown).count() as i32;
        let w = if side(PAGES[i].0) { 0 } else { self.ui.text_w(PAGES[i].1) + pad };
        (6 + PAGES[..i].iter().filter(shown).map(|p| self.ui.text_w(p.1) + pad).sum::<i32>(), w)
    }
    fn draw(&mut self) {
        self.make_thumbs();
        let (ui, b) = (&self.ui, self.buf);
        ui.fill(b, pal::FACE, 0, 0, W, H);
        ui.bevel(b, 6, TAB_H, W - 12, H - TAB_H - 6, true, pal::FACE);
        for (i, (p, n, _)) in PAGES.iter().enumerate().filter(|p| !side(p.1.0)) {
            let ((x, tw), on) = (self.tab(i), *p == self.page || *p == Page::Screen && side(self.page));
            let y = if on { 4 } else { 8 };
            ui.bevel(b, x, y, tw - 2, TAB_H - y + 2, true, pal::FACE);
            if on {
                // it runs on into its page
                ui.fill(b, pal::FACE, x + 2, TAB_H, tw - 6, 3);
                ui.fill(b, pal::ACCENT, x + 3, y + 2, tw - 8, 3);
            }
            ui.text(b, x + (tw - ui.text_w(n)) / 2, y + (TAB_H - y - ui.ch as i32) / 2 + 2, if on { pal::BLACK } else { pal::SHADE }, pal::FACE, n);
        }
        if let Some(c) = &self.choose {
            return c.draw(ui, b);
        }
        match self.page {
            Page::Themes => self.draw_themes(),
            Page::Background => self.draw_walls(),
            Page::Colours => self.draw_colours(),
            Page::Cursor => self.draw_cursors(),
            Page::Windows => self.draw_windows(),
            Page::Terminal => self.draw_terms(),
            Page::Sounds => self.draw_sounds(),
            Page::Screen => self.draw_screen(),
            Page::Seeing => self.draw_seeing(),
            Page::Keys => self.draw_keys(),
            Page::Apps => self.draw_apps(),
            Page::Extras => self.draw_extras(),
            Page::General => self.draw_general(),
        }
        if !self.said.is_empty() && self.page != Page::General {
            self.ui.text(self.buf, M, H - 28, pal::HOT, pal::FACE, &dtui::Ui::cut(&self.said, ((W - 2 * M) / self.ui.cw as i32) as usize));
        }
    }
    fn turn_to(&mut self, i: usize) {
        self.page = PAGES[i % PAGES.len()].0;
        self.leave_apps();
        (self.terms, self.held) = (Default::default(), None);
        self.choose = None;
        self.top = 0;
        self.said.clear();
    }
    fn click(&mut self, x: i32, y: i32, time: u32) {
        if y < TAB_H {
            if let Some(i) = (0..PAGES.len()).find(|i| { let (a, w) = self.tab(*i); (a..a + w).contains(&x) }) {
                self.turn_to(i);
            }
            return;
        }
        if self.choose.is_some() {
            let s = self.choose.as_mut().map(|c| c.click(x, y, time));
            return self.chose(s);
        }
        self.said.clear();
        match self.page {
            Page::Themes => self.click_themes(x, y),
            Page::Background => self.click_walls(x, y),
            Page::Colours => self.click_colours(x, y),
            Page::Cursor => self.click_cursors(x, y),
            Page::Windows => self.click_windows(x, y),
            Page::Terminal => self.click_terms(x, y),
            Page::Sounds => self.click_sounds(x, y),
            Page::Screen => self.click_screen(x, y),
            Page::Seeing => self.click_seeing(x, y),
            Page::Keys => self.click_keys(x, y),
            Page::Apps => self.click_apps(x, y),
            Page::Extras => self.click_extras(x, y),
            Page::General => self.click_general(x, y),
        }
    }
    fn wheel(&mut self, down: bool) {
        if self.page == Page::Apps {
            return self.top = if down { self.top + 3 } else { self.top.saturating_sub(3) };
        }
        if let Some(c) = &mut self.choose {
            return c.scroll(if down { 3 } else { -3 });
        }
        self.top = if down { self.top + 1 } else { self.top.saturating_sub(1) };
    }
    fn key(&mut self, k: Key) {
        if self.choose.is_some() {
            let s = self.choose.as_mut().map(|c| c.key(k));
            return self.chose(s);
        }
        if k == Key::Tab {
            let i = PAGES.iter().position(|p| p.0 == self.page).unwrap_or(0);
            return self.turn_to(i + 1);
        }
        match self.page {
            Page::General => self.key_general(k),
            Page::Colours => self.key_colours(k),
            Page::Terminal => self.key_terms(k),
            Page::Screen => self.key_screen(k),
            Page::Themes => self.key_themes(k),
            _ => {}
        }
    }
    /// A file was chosen, for the page we are on.
    fn chose(&mut self, s: Option<Said>) {
        let p = match s {
            Some(Said::Took(p)) => p,
            Some(Said::Closed) => return self.choose = None,
            _ => return,
        };
        self.choose = None;
        match self.page {
            Page::Background => self.take_picture(p),
            Page::Cursor => self.take_cursor(p),
            _ => {}
        }
    }
}
