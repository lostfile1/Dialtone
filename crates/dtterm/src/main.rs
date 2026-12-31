//! dtterm - a terminal with tabs, for the Dialtone desktop.
//!
//! dtterm [--title WORDS] [--in FOLDER] [-e COMMAND...]
//!
//! It looks as chosen in Look & Settings > Terminal, and changes with that.

mod keys;
mod letters;
mod tab;

use alacritty_terminal::event::Event as Said;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::search::RegexSearch;
use alacritty_terminal::term::{viewport_to_point, ClipboardType, TermMode};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Rgb};
use dtui::{mix, pal, readable, Clip, Key, Res, Term as Look, Ui, SIZES};
use keys::With;
use letters::Letters;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use tab::{Size, Tab};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const BAR: i32 = 28;
const FIND: i32 = 30;
const SIDE: i32 = 14;
/// between the letters and the edge
const PAD: i32 = 4;
const TABS_MAX: usize = 30;
const MENU_W: i32 = 236;
const ROW: i32 = 24;

#[derive(Clone, PartialEq)]
struct Cell {
    c: char,
    more: Vec<char>,
    fg: u32,
    bg: u32,
    how: Flags,
}

#[derive(Clone, Copy, PartialEq)]
enum Do {
    Open,
    Copy,
    Paste,
    All,
    Find,
    Clear,
    NewTab,
    NewWindow,
    Bigger,
    Smaller,
    CloseTab,
    Settings,
    Line,
}

/// What the mouse holds.
#[derive(Clone, Copy, PartialEq)]
enum Held {
    Nothing,
    Words,
    /// a button that the program in the terminal hears of
    Told(u8),
    Bar(i32),
}

struct App {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    look: Look,
    letters: Option<Letters>,
    tabs: Vec<Tab>,
    at: usize,
    next: u64,
    tell: Sender<(u64, Said)>,
    /// as each row was last drawn
    rows: Vec<Vec<Cell>>,
    /// draw all of it anew
    all: bool,
    held: Held,
    /// where the mouse was last, in cells
    cell: Option<(usize, usize)>,
    clicks: (u32, Option<(usize, usize)>, u32),
    menu: Option<(i32, i32, Vec<(&'static str, &'static str, Do)>, Option<usize>)>,
    link: Option<String>,
    find: Option<(String, bool)>,
    /// what would be lost, and whether all tabs are meant
    ask: Option<(String, bool)>,
    copied: Clip,
    picked: Clip,
    taker: dtui::drag::Taker,
    title: String,
    name: Option<String>,
    focused: bool,
    /// what is written just after this is only the answer to a new size
    calm: Instant,
    done: bool,
}

fn main() -> Res<()> {
    let mut args = std::env::args().skip(1).peekable();
    let (mut title, mut dir, mut command) = (None, None, None);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--title" => title = args.next(),
            "--in" => dir = args.next().map(PathBuf::from),
            "-e" if args.peek().is_some() => command = Some(args.by_ref().collect::<Vec<_>>()),
            _ => {
                eprintln!("usage: dtterm [--title WORDS] [--in FOLDER] [-e COMMAND...]");
                std::process::exit(2);
            }
        }
    }
    dtui::add_own_dir_to_path();
    let ui = Ui::new()?;
    let look = Look::load(&ui.theme);
    let letters = letters_for(&ui, &look);
    let (cw, ch) = cell_of(&ui, &letters);
    let on = ui.free(ui.screen_in_use());
    let (w, h) = ((84 * cw + 2 * PAD + SIDE).min(on.w - 20), (25 * ch + 2 * PAD).min(on.h - 40));
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION | EventMask::STRUCTURE_NOTIFY | EventMask::FOCUS_CHANGE;
    let win = ui.window(0, 0, w as u16, h as u16, look.ground, mask, false)?;
    let del = ui.setup_app(win, title.as_deref().unwrap_or("Terminal"));
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    let taker = dtui::drag::Taker::new(&ui, win);
    let map = ui.keymap()?;
    ui.watch_settings();
    let (tell, said) = channel();
    let mut a = App { ui, win, buf, w, h, look, letters, tabs: vec![], at: 0, next: 0, tell, rows: vec![], all: true, held: Held::Nothing, cell: None, clicks: (0, None, 0), menu: None, link: None, find: None, ask: None, copied: Clip::default(), picked: Clip::default(), taker, title: String::new(), name: title, focused: true, calm: Instant::now(), done: false };
    a.add(command, dir).map_err(|e| format!("no program could be started: {e}"))?;
    a.ui.conn.map_window(win)?;
    let mut lately = Instant::now();
    while !a.done {
        let mut dirty = a.hear(&said);
        // with the last tab gone there is nothing left to draw or to ask
        while !a.done {
            let Some(ev) = a.ui.conn.poll_for_event()? else { break };
            if a.ui.settings_changed(&ev) {
                a.new_look();
                dirty = true;
            }
            match ev {
                Event::KeyPress(e) => {
                    a.key(map.lookup(e.detail, e.state.into()), With::of(e.state.into()), e.time);
                    dirty = true;
                }
                Event::ButtonPress(e) => {
                    a.press(e.event_x as i32, e.event_y as i32, e.detail, With::of(e.state.into()), e.time);
                    dirty = true;
                }
                Event::ButtonRelease(e) => {
                    a.release(e.detail, With::of(e.state.into()), e.time);
                    dirty = true;
                }
                Event::MotionNotify(e) => dirty |= a.motion(e.event_x as i32, e.event_y as i32, With::of(e.state.into())),
                Event::ConfigureNotify(e) if (e.width as i32, e.height as i32) != (a.w, a.h) => {
                    (a.w, a.h) = (e.width as i32, e.height as i32);
                    let _ = a.ui.conn.free_pixmap(a.buf);
                    a.buf = a.ui.conn.generate_id()?;
                    a.ui.conn.create_pixmap(a.ui.depth, a.buf, a.win, e.width.max(1), e.height.max(1))?;
                    a.fit();
                    dirty = true;
                }
                Event::Expose(e) if e.count == 0 => {
                    a.all = true;
                    dirty = true;
                }
                Event::FocusIn(e) if e.mode == NotifyMode::NORMAL => a.focus(true),
                Event::FocusOut(e) if e.mode == NotifyMode::NORMAL => a.focus(false),
                Event::SelectionRequest(e) => if e.selection == u32::from(AtomEnum::PRIMARY) { a.picked.lend(&a.ui, &e) } else { a.copied.lend(&a.ui, &e) },
                Event::SelectionNotify(e) => {
                    if let Some((_, _, files)) = a.taker.landed(&a.ui, a.win, &e) {
                        let t: String = files.iter().map(|f| dtlaunch::quote(&f.to_string_lossy()) + " ").collect();
                        a.paste(&t);
                    } else if let Some(t) = Clip::answer(&a.ui, &e) {
                        a.paste(&t);
                    }
                }
                Event::ClientMessage(e) if e.type_ == a.ui.atom("WM_PROTOCOLS") && e.data.as_data32()[0] == del => {
                    a.close_all();
                    dirty = true;
                }
                Event::ClientMessage(e) => {
                    a.taker.message(&a.ui, a.win, &e, |_, _| true);
                }
                _ => {}
            }
        }
        if a.done {
            break;
        }
        if dirty {
            lately = Instant::now();
            a.draw();
            a.ui.flush();
        }
        std::thread::sleep(Duration::from_millis(if lately.elapsed() < Duration::from_secs(1) { 6 } else { 25 }));
    }
    Ok(())
}

/// None for the smallest size: that is the desktop's own.
fn letters_for(ui: &Ui, look: &Look) -> Option<Letters> {
    let k = ui.conn.size();
    let points = SIZES[look.size].2 * k;
    (points > 0 && ui.plain_pixels()).then(|| Letters::new(points, k as usize)).flatten()
}
/// In the desktop's own points.
fn cell_of(ui: &Ui, l: &Option<Letters>) -> (i32, i32) {
    let k = ui.conn.size();
    l.as_ref().map_or((ui.cw as i32, ui.ch as i32), |l| (l.w as i32 / k, l.h as i32 / k))
}

/// An address in a line, if that letter is part of one.
fn link_at(line: &[char], at: usize) -> Option<String> {
    let t: String = line.iter().collect();
    let begins = ["https://", "http://", "www."];
    for b in begins {
        for (i, _) in t.match_indices(b) {
            let from = t[..i].chars().count();
            let mut end = from + line[from..].iter().take_while(|c| !c.is_whitespace() && !"\"'<>`{}|\\^".contains(**c) && !c.is_control()).count();
            // a full stop after it, or a bracket around it, isn't in it
            while end > from && (".,;:!?".contains(line[end - 1]) || line[end - 1] == ')' && line[from..end].iter().filter(|c| **c == ')').count() > line[from..end].iter().filter(|c| **c == '(').count() || line[end - 1] == ']') {
                end -= 1;
            }
            if (from..end).contains(&at) && end > from + b.len() {
                let s: String = line[from..end].iter().collect();
                return Some(if b == "www." { format!("https://{s}") } else { s });
            }
        }
    }
    None
}
/// What was typed to look for, as the search wants it.
fn plain(s: &str) -> String {
    let small = !s.chars().any(|c| c.is_uppercase());
    s.chars().fold(if small { "(?i)".into() } else { String::new() }, |mut t: String, c| {
        if "\\.+*?()|[]{}^$#&-~/".contains(c) {
            t.push('\\');
        }
        t.push(c);
        t
    })
}

impl App {
    // ---- tabs ----

    fn size(&self) -> Size {
        let (cw, ch) = cell_of(&self.ui, &self.letters);
        let k = self.ui.conn.size();
        let (_, _, w, h) = self.area();
        Size { cols: ((w / cw).max(2) as usize).min(1000), rows: ((h / ch).max(1) as usize).min(500), cell: ((cw * k) as u16, (ch * k) as u16) }
    }
    /// Where the letters are.
    fn area(&self) -> (i32, i32, i32, i32) {
        let top = if self.tabs.len() > 1 { BAR } else { 0 };
        let low = if self.find.is_some() || self.ask.is_some() { FIND } else { 0 };
        (PAD, top + PAD, self.w - SIDE - 2 * PAD, self.h - top - low - 2 * PAD)
    }
    fn add(&mut self, command: Option<Vec<String>>, dir: Option<PathBuf>) -> std::io::Result<()> {
        self.next += 1;
        let t = Tab::new(self.next, self.size(), command, dir, self.win, self.tell.clone())?;
        self.tabs.push(t);
        self.at = self.tabs.len() - 1;
        self.fit();
        Ok(())
    }
    fn tab(&self) -> &Tab {
        &self.tabs[self.at]
    }
    fn new_tab(&mut self) {
        if self.tabs.len() < TABS_MAX {
            let dir = self.tab().dir();
            let _ = self.add(None, dir);
        }
    }
    fn go(&mut self, i: usize) {
        if i < self.tabs.len() {
            self.at = i;
            self.tabs[i].news = false;
            self.calm = Instant::now();
            self.all = true;
        }
    }
    fn drop_tab(&mut self, i: usize) {
        self.tabs.remove(i);
        if self.tabs.is_empty() {
            self.done = true;
            return;
        }
        if self.at > i || self.at >= self.tabs.len() {
            self.at -= 1;
        }
        self.fit();
    }
    fn close_tab(&mut self) {
        match self.tab().busy() {
            Some(b) => self.wonder(b, false),
            None => self.drop_tab(self.at),
        }
    }
    fn close_all(&mut self) {
        match self.tabs.iter().find_map(|t| t.busy()) {
            Some(b) => self.wonder(b, true),
            None => self.done = true,
        }
    }
    fn wonder(&mut self, what: String, all: bool) {
        self.ask = Some((what, all));
        self.find = None;
        self.fit();
    }
    /// The room for letters may have changed.
    fn fit(&mut self) {
        let s = self.size();
        for t in &mut self.tabs {
            t.resize(s);
        }
        self.calm = Instant::now();
        self.all = true;
    }
    fn new_look(&mut self) {
        let new = Look::load(&self.ui.theme);
        if new.size != self.look.size {
            self.look = new;
            self.letters = letters_for(&self.ui, &self.look);
            self.fit();
        }
        self.look = new;
        let _ = self.ui.conn.change_window_attributes(self.win, &ChangeWindowAttributesAux::new().background_pixel(new.ground));
        self.all = true;
    }
    fn focus(&mut self, on: bool) {
        self.focused = on;
        if self.tab().mode().contains(TermMode::FOCUS_IN_OUT) {
            self.tab().write(if on { b"\x1b[I".to_vec() } else { b"\x1b[O".to_vec() });
        }
        self.all = true;
    }

    fn colour(&self, n: usize) -> u32 {
        match n {
            0..=15 => self.look.sixteen()[n],
            16..=231 => {
                let v = |k: usize| if k == 0 { 0 } else { 55 + 40 * k as u32 };
                let n = n - 16;
                v(n / 36) << 16 | v(n / 6 % 6) << 8 | v(n % 6)
            }
            232..=255 => (8 + 10 * (n as u32 - 232)) * 0x010101,
            257 => self.look.ground,
            258 => self.look.cursor,
            _ => self.look.words,
        }
    }

    /// What the terminals have to say.
    fn hear(&mut self, said: &Receiver<(u64, Said)>) -> bool {
        let mut any = false;
        while let Ok((id, e)) = said.try_recv() {
            let Some(i) = self.tabs.iter().position(|t| t.id == id) else { continue };
            let front = i == self.at;
            match e {
                Said::Wakeup => {
                    let new = !front && self.calm.elapsed() > Duration::from_secs(1);
                    any |= front || new && !self.tabs[i].news;
                    self.tabs[i].news |= new;
                }
                Said::Bell => self.tabs[i].news |= !front,
                Said::Title(t) => {
                    self.tabs[i].title = Some(t).filter(|t| !t.trim().is_empty());
                    any = true;
                }
                Said::ResetTitle => self.tabs[i].title = None,
                Said::PtyWrite(t) => self.tabs[i].write(t.into_bytes()),
                Said::ClipboardStore(ClipboardType::Clipboard, t) if front && self.focused && t.len() < 1 << 20 => self.copied.copy(&self.ui, self.win, t, x11rb::CURRENT_TIME),
                Said::ColorRequest(n, f) => {
                    let c = self.colour(n);
                    let t = f(Rgb { r: (c >> 16) as u8, g: (c >> 8) as u8, b: c as u8 });
                    self.tabs[i].write(t.into_bytes());
                }
                Said::Exit | Said::ChildExit(_) => {
                    self.drop_tab(i);
                    any = true;
                    if self.done {
                        return false;
                    }
                }
                _ => {}
            }
        }
        any
    }

    // ---- keys ----

    fn key(&mut self, k: Key, w: With, time: u32) {
        if self.menu.is_some() {
            return self.menu_key(k, time);
        }
        if let Some((_, all)) = self.ask {
            match k {
                Key::Enter | Key::Char('y' | 'Y') if all => self.done = true,
                Key::Enter | Key::Char('y' | 'Y') => {
                    self.ask = None;
                    self.drop_tab(self.at);
                }
                Key::Escape | Key::Char('n' | 'N') => {
                    self.ask = None;
                    self.fit();
                }
                _ => {}
            }
            return;
        }
        if w.ctrl && w.shift && !w.alt {
            let act = match k {
                Key::Char(c) => match c.to_ascii_lowercase() {
                    'c' => Do::Copy,
                    'v' => Do::Paste,
                    't' => Do::NewTab,
                    'n' => Do::NewWindow,
                    'w' => Do::CloseTab,
                    'f' => Do::Find,
                    'a' => Do::All,
                    'k' => Do::Clear,
                    _ => Do::Line,
                },
                Key::Left | Key::Right => {
                    let n = self.tabs.len();
                    return self.go((self.at + if k == Key::Left { n - 1 } else { 1 }) % n);
                }
                _ => Do::Line,
            };
            if act != Do::Line {
                return self.act(act, time);
            }
        }
        if w.ctrl && !w.alt {
            match k {
                Key::Char('+' | '=') => return self.act(Do::Bigger, time),
                Key::Char('-') => return self.act(Do::Smaller, time),
                Key::PageUp | Key::PageDown if self.tabs.len() > 1 => {
                    let n = self.tabs.len();
                    return self.go((self.at + if k == Key::PageUp { n - 1 } else { 1 }) % n);
                }
                _ => {}
            }
        }
        if w.alt && !w.ctrl && self.tabs.len() > 1 {
            if let Key::Char(c @ '1'..='9') = k {
                return self.go(c as usize - '1' as usize);
            }
        }
        if let Some((t, wrong)) = &mut self.find {
            match k {
                Key::Escape => {
                    self.find = None;
                    self.fit();
                }
                Key::Enter | Key::Up => self.seek(!w.shift),
                Key::Down => self.seek(false),
                Key::Backspace => {
                    t.pop();
                    *wrong = false;
                }
                Key::Char(c) if !w.ctrl && t.chars().count() < 100 => {
                    t.push(c);
                    *wrong = false;
                }
                _ => {}
            }
            return;
        }
        if w.shift && !w.ctrl && !w.alt {
            let s = match k {
                Key::PageUp => Some(Scroll::PageUp),
                Key::PageDown => Some(Scroll::PageDown),
                Key::Home => Some(Scroll::Top),
                Key::End => Some(Scroll::Bottom),
                Key::Insert => return self.ask_for(AtomEnum::PRIMARY.into(), time),
                _ => None,
            };
            if let Some(s) = s {
                return self.tab().term.lock().scroll_display(s);
            }
        }
        let b = keys::bytes(k, w, self.tab().mode().contains(TermMode::APP_CURSOR));
        if !b.is_empty() {
            {
                let mut t = self.tab().term.lock();
                t.selection = None;
                t.scroll_display(Scroll::Bottom);
            }
            self.tab().write(b);
        }
    }
    fn ask_for(&self, which: Atom, time: u32) {
        let _ = self.ui.conn.convert_selection(self.win, which, self.ui.atom("UTF8_STRING"), self.ui.atom("_DT_PASTE"), time);
    }
    fn paste(&mut self, t: &str) {
        if let Some((f, wrong)) = &mut self.find {
            f.push_str(t.lines().next().unwrap_or(""));
            *wrong = false;
            return;
        }
        let m = self.tab().mode();
        self.tab().term.lock().scroll_display(Scroll::Bottom);
        self.tab().write(keys::pasted(t, m.contains(TermMode::BRACKETED_PASTE)));
    }
    fn picked_words(&self) -> Option<String> {
        self.tab().term.lock().selection_to_string().filter(|s| !s.is_empty())
    }

    fn act(&mut self, d: Do, time: u32) {
        match d {
            Do::Copy => {
                if let Some(s) = self.picked_words() {
                    self.copied.copy(&self.ui, self.win, s, time);
                }
            }
            Do::Paste => self.ask_for(self.ui.atom("CLIPBOARD"), time),
            Do::All => {
                let mut t = self.tab().term.lock();
                let mut s = Selection::new(SelectionType::Simple, Point::new(t.topmost_line(), Column(0)), Side::Left);
                s.update(Point::new(t.bottommost_line(), t.last_column()), Side::Right);
                t.selection = Some(s);
                drop(t);
                self.pick_done(time);
            }
            Do::Find => {
                let first = self.picked_words().filter(|s| s.lines().count() == 1).unwrap_or_default();
                self.find = Some((first, false));
                self.fit();
            }
            Do::Clear => {
                self.tab().term.lock().grid_mut().clear_history();
                // the shell draws its line anew
                self.tab().write(b"\x0c".to_vec());
            }
            Do::NewTab => self.new_tab(),
            Do::NewWindow => {
                let dir = self.tab().dir().map_or(String::new(), |d| format!(" --in {}", dtlaunch::quote(&d.to_string_lossy())));
                dtui::spawn(&format!("dtterm{dir}"));
            }
            Do::Bigger | Do::Smaller => {
                let i = self.look.size as i32 + if d == Do::Bigger { 1 } else { -1 };
                if let Some(s) = SIZES.get(i.max(0) as usize).filter(|_| i >= 0) {
                    dtui::set_setting("termsize", s.0);
                    self.ui.announce_settings();
                    self.new_look();
                }
            }
            Do::CloseTab => self.close_tab(),
            Do::Settings => dtui::spawn("dtsettings --terminal"),
            Do::Open => {
                if let Some(l) = self.link.take() {
                    dtui::spawn(&format!("dtopen {}", dtlaunch::quote(&l)));
                }
            }
            Do::Line => {}
        }
    }

    /// Look for what was typed, upwards or down.
    fn seek(&mut self, up: bool) {
        let Some((what, _)) = &self.find else { return };
        let Some(mut r) = (!what.is_empty()).then(|| RegexSearch::new(&plain(what)).ok()).flatten() else { return };
        let mut t = self.tabs[self.at].term.lock();
        let had = t.selection.as_ref().and_then(|s| s.to_range(&*t));
        let edge = Point::new(t.bottommost_line(), t.last_column());
        let (from, dir, side) = match (had, up) {
            (Some(s), true) => (if s.start == Point::new(t.topmost_line(), Column(0)) { edge } else { s.start.sub(&*t, alacritty_terminal::index::Boundary::None, 1) }, Direction::Left, Side::Right),
            (Some(s), false) => (s.end.add(&*t, alacritty_terminal::index::Boundary::None, 1), Direction::Right, Side::Left),
            (None, true) => (edge, Direction::Left, Side::Right),
            (None, false) => (Point::new(t.topmost_line(), Column(0)), Direction::Right, Side::Left),
        };
        let hit = t.search_next(&mut r, from, dir, side, None);
        if let Some(m) = &hit {
            let mut s = Selection::new(SelectionType::Simple, *m.start(), Side::Left);
            s.update(*m.end(), Side::Right);
            t.selection = Some(s);
            t.scroll_to_point(*m.start());
        }
        drop(t);
        if let Some(f) = &mut self.find {
            f.1 = hit.is_none();
        }
    }

    // ---- the mouse ----

    fn cell_at(&self, x: i32, y: i32) -> (usize, usize, Side) {
        let (cw, ch) = cell_of(&self.ui, &self.letters);
        let (ax, ay, ..) = self.area();
        let s = self.size();
        let col = ((x - ax).max(0) / cw) as usize;
        let side = if col >= s.cols || (x - ax).max(0) % cw >= cw / 2 { Side::Right } else { Side::Left };
        (col.min(s.cols - 1), (((y - ay).max(0) / ch) as usize).min(s.rows - 1), side)
    }
    fn point(&self, x: i32, y: i32) -> (Point, Side) {
        let (c, r, side) = self.cell_at(x, y);
        (viewport_to_point(self.tab().term.lock().grid().display_offset(), Point::new(r, Column(c))), side)
    }
    fn link_under(&self, x: i32, y: i32) -> Option<String> {
        let (p, _) = self.point(x, y);
        let t = self.tab().term.lock();
        if let Some(h) = t.grid()[p].hyperlink() {
            return Some(h.uri().to_string()).filter(|u| u.starts_with("http://") || u.starts_with("https://"));
        }
        // a long address goes on in the next line
        let (a, b) = (t.line_search_left(p), t.line_search_right(p));
        let mut line = vec![];
        let mut at = 0;
        for l in a.line.0..=b.line.0 {
            for c in 0..t.columns() {
                let q = Point::new(Line(l), Column(c));
                if q == p {
                    at = line.len();
                }
                line.push(t.grid()[q].c);
            }
        }
        link_at(&line, at)
    }
    /// Where the bar beside the letters is held: top and height.
    fn thumb(&self) -> (i32, i32) {
        let t = self.tab().term.lock();
        let (_, y, _, h) = self.area();
        let (y, h) = (y - PAD, h + 2 * PAD);
        let (all, seen, off) = (t.grid().total_lines() as i32, t.screen_lines() as i32, t.grid().display_offset() as i32);
        let th = (h * seen / all.max(1)).max(20).min(h);
        (y + (h - th) * (all - seen - off) / (all - seen).max(1), if all > seen { th } else { h })
    }

    /// Does the program in it want to hear of the mouse?
    fn wants_mouse(&self, w: With) -> bool {
        !w.shift && self.tab().mode().intersects(TermMode::MOUSE_MODE)
    }
    fn tell_mouse(&self, button: u8, w: With, down: bool, moving: bool) {
        if let Some((c, r)) = self.cell {
            self.tab().write(keys::mouse(button, c, r, w, down, moving, self.tab().mode().contains(TermMode::SGR_MOUSE)));
        }
    }

    fn press(&mut self, x: i32, y: i32, button: u8, w: With, time: u32) {
        if self.menu.is_some() {
            if let Some(d) = self.menu_at(x, y).and_then(|i| self.menu.as_ref().map(|m| m.2[i].2)) {
                if d == Do::Line {
                    return;
                }
                self.menu = None;
                self.all = true;
                return self.act(d, time);
            }
            self.menu = None;
            self.all = true;
            return;
        }
        if self.tabs.len() > 1 && y < BAR {
            return self.press_bar(x, button);
        }
        let (_, ay, _, ah) = self.area();
        if y >= ay + ah + PAD {
            return;
        }
        if x >= self.w - SIDE && matches!(button, 1) {
            let (ty, th) = self.thumb();
            if (ty..ty + th).contains(&y) {
                self.held = Held::Bar(y - ty);
            } else {
                self.tab().term.lock().scroll_display(if y < ty { Scroll::PageUp } else { Scroll::PageDown });
            }
            return;
        }
        let (c, r, _) = self.cell_at(x, y);
        self.cell = Some((c, r));
        if matches!(button, 4 | 5) {
            let m = self.tab().mode();
            if self.wants_mouse(w) {
                return self.tell_mouse(60 + button, w, true, false);
            }
            if m.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) && !w.shift {
                // a program that fills the window: arrows do what a wheel would
                let k = keys::bytes(if button == 4 { Key::Up } else { Key::Down }, With::default(), m.contains(TermMode::APP_CURSOR));
                return self.tab().write(k.repeat(3));
            }
            return self.tab().term.lock().scroll_display(Scroll::Delta(if button == 4 { 3 } else { -3 }));
        }
        if self.wants_mouse(w) && button <= 3 {
            self.held = Held::Told(button - 1);
            return self.tell_mouse(button - 1, w, true, false);
        }
        match button {
            1 if w.ctrl => {
                self.link = self.link_under(x, y);
                self.act(Do::Open, time);
            }
            1 => {
                // once for letters, twice for a word, three times for a line
                let n = if time.wrapping_sub(self.clicks.2) < 400 && self.clicks.1 == Some((c, r)) { self.clicks.0 % 3 + 1 } else { 1 };
                self.clicks = (n, Some((c, r)), time);
                let (p, side) = self.point(x, y);
                let mut t = self.tab().term.lock();
                if w.shift && t.selection.is_some() {
                    if let Some(s) = &mut t.selection {
                        s.update(p, side);
                    }
                } else {
                    let kind = match n { 1 if w.alt => SelectionType::Block, 1 => SelectionType::Simple, 2 => SelectionType::Semantic, _ => SelectionType::Lines };
                    t.selection = Some(Selection::new(kind, p, side));
                }
                drop(t);
                self.held = Held::Words;
            }
            2 => self.ask_for(AtomEnum::PRIMARY.into(), time),
            3 => {
                self.link = self.link_under(x, y);
                self.open_menu(x, y);
            }
            _ => {}
        }
    }
    fn motion(&mut self, x: i32, y: i32, w: With) -> bool {
        if self.menu.is_some() {
            let hot = self.menu_at(x, y).filter(|i| self.menu.as_ref().is_some_and(|m| m.2[*i].2 != Do::Line));
            let m = self.menu.as_mut().unwrap();
            return std::mem::replace(&mut m.3, hot) != hot;
        }
        let (c, r, _) = self.cell_at(x, y);
        let moved = self.cell.replace((c, r)) != Some((c, r));
        match self.held {
            Held::Words => {
                // past an edge it goes on by itself, as long as the mouse moves
                let (_, ay, _, ah) = self.area();
                if y < ay || y > ay + ah {
                    self.tab().term.lock().scroll_display(Scroll::Delta(if y < ay { 1 } else { -1 }));
                }
                let (p, side) = self.point(x, y);
                if let Some(s) = &mut self.tab().term.lock().selection {
                    s.update(p, side);
                }
                true
            }
            Held::Bar(off) => {
                let (_, th) = self.thumb();
                let (_, ay, _, ah) = self.area();
                let mut t = self.tab().term.lock();
                let hidden = t.grid().total_lines() as i32 - t.screen_lines() as i32;
                let room = (ah + 2 * PAD - th).max(1);
                let want = hidden - (y - off - ay + PAD).clamp(0, room) * hidden / room;
                let by = want - t.grid().display_offset() as i32;
                t.scroll_display(Scroll::Delta(by));
                true
            }
            Held::Told(b) if moved && self.tab().mode().intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) => {
                self.tell_mouse(b, w, true, true);
                false
            }
            Held::Nothing if moved && self.tab().mode().contains(TermMode::MOUSE_MOTION) => {
                self.tell_mouse(3, w, true, true);
                false
            }
            _ => false,
        }
    }
    fn release(&mut self, button: u8, w: With, time: u32) {
        if matches!(button, 4 | 5) {
            return;
        }
        match std::mem::replace(&mut self.held, Held::Nothing) {
            Held::Told(b) => self.tell_mouse(b, w, false, false),
            Held::Words => self.pick_done(time),
            _ => {}
        }
    }
    /// What is picked can be put in elsewhere with the middle button.
    fn pick_done(&mut self, time: u32) {
        match self.picked_words() {
            Some(s) => {
                self.picked.0 = s;
                let _ = self.ui.conn.set_selection_owner(self.win, AtomEnum::PRIMARY.into(), time);
            }
            None => self.tab().term.lock().selection = None,
        }
    }

    // ---- the bar of tabs, and the menu ----

    /// How wide a tab is; the last bit is for a new one.
    fn tab_w(&self) -> i32 {
        ((self.w - 34) / self.tabs.len().max(1) as i32).min(200)
    }
    fn press_bar(&mut self, x: i32, button: u8) {
        let tw = self.tab_w();
        let i = (x / tw) as usize;
        if i >= self.tabs.len() {
            return if button == 1 { self.new_tab() };
        }
        match button {
            1 if x % tw >= tw - 22 && tw > 60 => {
                self.go(i);
                self.close_tab();
            }
            1 => self.go(i),
            2 => {
                self.go(i);
                self.close_tab();
            }
            4 => self.go(self.at.saturating_sub(1)),
            5 => self.go(self.at + 1),
            _ => {}
        }
    }
    fn open_menu(&mut self, x: i32, y: i32) {
        let mut v = vec![];
        if self.link.is_some() {
            v.extend([("Open this address", "Ctrl+click", Do::Open), ("", "", Do::Line)]);
        }
        if self.picked_words().is_some() {
            v.push(("Copy", "Ctrl+Shift+C", Do::Copy));
        }
        v.extend([("Paste", "Ctrl+Shift+V", Do::Paste), ("Select all", "Ctrl+Shift+A", Do::All), ("Find...", "Ctrl+Shift+F", Do::Find), ("Clear", "Ctrl+Shift+K", Do::Clear), ("", "", Do::Line), ("New tab", "Ctrl+Shift+T", Do::NewTab), ("New window", "Ctrl+Shift+N", Do::NewWindow), ("Close tab", "Ctrl+Shift+W", Do::CloseTab), ("", "", Do::Line), ("Larger", "Ctrl +", Do::Bigger), ("Smaller", "Ctrl -", Do::Smaller), ("Colours and size...", "", Do::Settings)]);
        let h = Self::menu_h(&v);
        self.menu = Some((x.min(self.w - MENU_W).max(0), y.min(self.h - h).max(0), v, None));
    }
    fn menu_h(v: &[(&str, &str, Do)]) -> i32 {
        v.iter().map(|r| if r.2 == Do::Line { 8 } else { ROW }).sum::<i32>() + 8
    }
    fn menu_at(&self, x: i32, y: i32) -> Option<usize> {
        let (mx, my, v, _) = self.menu.as_ref()?;
        let mut top = my + 4;
        for (i, r) in v.iter().enumerate() {
            let h = if r.2 == Do::Line { 8 } else { ROW };
            if (*mx..mx + MENU_W).contains(&x) && (top..top + h).contains(&y) {
                return Some(i);
            }
            top += h;
        }
        None
    }
    fn menu_key(&mut self, k: Key, time: u32) {
        let Some((_, _, v, hot)) = &mut self.menu else { return };
        let n = v.len() as i32;
        match k {
            Key::Up | Key::Down => {
                let by = if k == Key::Up { -1 } else { 1 };
                let mut i = hot.map_or(if by > 0 { -1 } else { n }, |h| h as i32);
                loop {
                    i = (i + by).rem_euclid(n);
                    if v[i as usize].2 != Do::Line {
                        break;
                    }
                }
                *hot = Some(i as usize);
            }
            Key::Enter => {
                let d = hot.map(|h| v[h].2);
                self.menu = None;
                self.all = true;
                if let Some(d) = d {
                    self.act(d, time);
                }
            }
            Key::Escape => {
                self.menu = None;
                self.all = true;
            }
            _ => {}
        }
    }

    // ---- drawing ----

    /// All rows as they are to look now.
    fn look_at(&self) -> Vec<Vec<Cell>> {
        let t = self.tab().term.lock();
        let r = t.renderable_content();
        let sixteen = self.look.sixteen();
        let own = |n: usize| r.colors[n].map(|c| (c.r as u32) << 16 | (c.g as u32) << 8 | c.b as u32);
        let of = |c: Color, how: Flags, words: bool| match c {
            Color::Spec(c) => (c.r as u32) << 16 | (c.g as u32) << 8 | c.b as u32,
            Color::Indexed(n) => own(n as usize).unwrap_or_else(|| self.colour(n as usize)),
            Color::Named(n) => {
                let mut i = n as usize;
                // where there is one thickness, bold is brighter
                if words && i < 8 && how.contains(Flags::BOLD) && self.letters.is_none() {
                    i += 8;
                }
                own(i).unwrap_or(match n {
                    NamedColor::Foreground | NamedColor::BrightForeground | NamedColor::DimForeground => self.look.words,
                    NamedColor::Background => self.look.ground,
                    NamedColor::Cursor => self.look.cursor,
                    _ if i < 16 => sixteen[i],
                    _ if i >= NamedColor::DimBlack as usize => sixteen[(i - NamedColor::DimBlack as usize) % 8],
                    _ => self.look.words,
                })
            }
        };
        let (cols, lines) = (t.columns(), t.screen_lines());
        let blank = Cell { c: ' ', more: vec![], fg: self.look.words, bg: self.look.ground, how: Flags::empty() };
        let mut v = vec![vec![blank; cols]; lines];
        for c in r.display_iter {
            let row = c.point.line.0 + r.display_offset as i32;
            if !(0..lines as i32).contains(&row) {
                continue;
            }
            let how = c.flags;
            let (mut fg, mut bg) = (of(c.fg, how, true), of(c.bg, how, false));
            if how.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if how.contains(Flags::DIM) {
                fg = mix(fg, bg, 0.4);
            }
            if how.contains(Flags::HIDDEN) {
                fg = bg;
            }
            if r.selection.is_some_and(|s| s.contains(c.point)) {
                bg = mix(self.look.ground, self.look.cursor, 0.45);
                fg = readable(fg, bg);
            }
            let ch = if c.c.is_control() || how.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) { ' ' } else { c.c };
            v[row as usize][c.point.column.0] = Cell { c: ch, more: c.zerowidth().map(|z| z.to_vec()).unwrap_or_default(), fg, bg, how: how - Flags::WRAPLINE - Flags::INVERSE };
        }
        let at = r.cursor.point;
        let row = at.line.0 + r.display_offset as i32;
        if r.cursor.shape != CursorShape::Hidden && (0..lines as i32).contains(&row) {
            let c = &mut v[row as usize][at.column.0];
            let col = own(NamedColor::Cursor as usize).unwrap_or(self.look.cursor);
            match r.cursor.shape {
                CursorShape::Block if self.focused => (c.fg, c.bg) = (readable(self.look.ground, col), col),
                // the other kinds are lines over the letter
                s => {
                    c.how |= Flags::LEADING_WIDE_CHAR_SPACER;
                    c.more.push(match s { CursorShape::Underline => '\u{1}', CursorShape::Beam => '\u{2}', _ => '\u{3}' });
                }
            }
        }
        v
    }

    fn draw(&mut self) {
        let name = self.name.clone().unwrap_or_else(|| self.tab().name());
        if name != self.title {
            self.ui.set_title(self.win, &name);
            self.title = name;
        }
        let new = self.look_at();
        let (ax, ay, _, ah) = self.area();
        let (cw, ch) = cell_of(&self.ui, &self.letters);
        if self.all || new.len() != self.rows.len() {
            self.rows.clear();
            self.all = false;
            self.ui.fill(self.buf, self.look.ground, 0, ay - PAD, self.w - SIDE, ah + 2 * PAD);
        }
        for (i, row) in new.iter().enumerate() {
            if self.rows.get(i) != Some(row) {
                let y = ay + i as i32 * ch;
                if self.letters.is_some() {
                    self.draw_ours(row, ax, y);
                } else {
                    self.draw_small(row, ax, y, cw, ch);
                }
            }
        }
        self.rows = new;
        self.draw_side();
        if self.tabs.len() > 1 {
            self.draw_bar();
        }
        self.draw_foot();
        if self.menu.is_some() {
            // over the letters, so those have to be drawn again after it
            self.draw_menu();
        }
        let _ = self.ui.conn.copy_area(self.buf, self.win, self.ui.gc, 0, 0, 0, 0, self.w.max(1) as u16, self.h.max(1) as u16);
        if self.menu.is_some() {
            self.all = true;
        }
    }
    /// Lines over and under letters, and the kinds of cursor that are lines.
    fn strokes(&self, c: &Cell, w: i32, h: i32) -> Vec<(i32, i32, i32, i32, u32)> {
        let mut v = vec![];
        if c.how.intersects(Flags::ALL_UNDERLINES) {
            v.push((0, h - 2, w, 1, c.fg));
        }
        if c.how.contains(Flags::DOUBLE_UNDERLINE) {
            v.push((0, h - 4, w, 1, c.fg));
        }
        if c.how.contains(Flags::STRIKEOUT) {
            v.push((0, h / 2, w, 1, c.fg));
        }
        if c.how.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
            let col = self.look.cursor;
            match c.more.last() {
                Some('\u{1}') => v.push((0, h - 3, w, 3, col)),
                Some('\u{2}') => v.push((0, 0, 2, h, col)),
                Some('\u{3}') => v.extend([(0, 0, w, 1, col), (0, h - 1, w, 1, col), (0, 0, 1, h, col), (w - 1, 0, 1, h, col)]),
                _ => {}
            }
        }
        v
    }
    fn draw_small(&self, row: &[Cell], x0: i32, y: i32, cw: i32, ch: i32) {
        let ui = &self.ui;
        let mut i = 0;
        while i < row.len() {
            let (fg, bg) = (row[i].fg, row[i].bg);
            let n = row[i..].iter().take_while(|c| (c.fg, c.bg) == (fg, bg)).count();
            let s: String = row[i..i + n].iter().map(|c| if ui.has_letter(c.c) { c.c } else { ' ' }).collect();
            let x = x0 + i as i32 * cw;
            if s.trim().is_empty() || fg == bg {
                ui.fill(self.buf, bg, x, y, n as i32 * cw, ch);
            } else {
                for (k, part) in s.chars().collect::<Vec<_>>().chunks(200).enumerate() {
                    ui.text(self.buf, x + (k * 200) as i32 * cw, y, fg, bg, &part.iter().collect::<String>());
                }
            }
            i += n;
        }
        for (i, c) in row.iter().enumerate() {
            let x = x0 + i as i32 * cw;
            if c.c != ' ' && !ui.has_letter(c.c) {
                // a box for what the font lacks
                let w = if c.how.contains(Flags::WIDE_CHAR) { 2 * cw } else { cw };
                for (a, b, p, q) in [(1, 3, w - 3, 1), (1, ch - 4, w - 3, 1), (1, 3, 1, ch - 6), (w - 3, 3, 1, ch - 6)] {
                    ui.fill(self.buf, c.fg, x + a, y + b, p, q);
                }
            }
            for (a, b, p, q, col) in self.strokes(c, cw, ch) {
                ui.fill(self.buf, col, x + a, y + b, p, q);
            }
        }
    }
    fn draw_ours(&mut self, row: &[Cell], x: i32, y: i32) {
        let Some(l) = self.letters.as_mut() else { return };
        let (cw, ch) = (l.w, l.h);
        let w = row.len() * cw;
        let mut px = vec![0u32; w * ch];
        for (i, c) in row.iter().enumerate() {
            for r in 0..ch {
                px[r * w + i * cw..r * w + (i + 1) * cw].fill(c.bg);
            }
        }
        for (i, c) in row.iter().enumerate() {
            let wide = c.how.contains(Flags::WIDE_CHAR) && i + 1 < row.len();
            let gw = cw * (1 + wide as usize);
            for g in std::iter::once(c.c).chain(c.more.iter().copied()).filter(|g| *g > ' ') {
                let s = l.get(g, c.how.contains(Flags::BOLD), wide);
                for r in 0..ch {
                    for q in 0..gw {
                        let a = s[r * gw + q] as u32;
                        if a > 0 {
                            let p = &mut px[r * w + i * cw + q];
                            let f = |s: u32| ((c.fg >> s & 255) * a + (*p >> s & 255) * (255 - a)) / 255 << s;
                            *p = f(16) | f(8) | f(0);
                        }
                    }
                }
            }
        }
        for (i, c) in row.iter().enumerate() {
            for (a, b, p, q, col) in self.strokes(c, cw as i32, ch as i32) {
                for r in b..(b + q).min(ch as i32) {
                    let at = r as usize * w + i * cw + a as usize;
                    px[at..at + p as usize].fill(col);
                }
            }
        }
        self.ui.sharp_picture(self.buf, x, y, w, &px);
    }
    fn draw_side(&self) {
        let (ui, b) = (&self.ui, self.buf);
        let (_, ay, _, ah) = self.area();
        let x = self.w - SIDE;
        ui.fill(b, pal::SHADE, x, ay - PAD, SIDE, ah + 2 * PAD);
        let (ty, th) = self.thumb();
        ui.bevel(b, x, ty, SIDE, th, true, pal::FACE);
    }
    fn draw_bar(&self) {
        let (ui, b, tw) = (&self.ui, self.buf, self.tab_w());
        ui.fill(b, pal::FACE, 0, 0, self.w, BAR);
        for (i, t) in self.tabs.iter().enumerate() {
            let (x, on) = (i as i32 * tw, i == self.at);
            let face = if on { pal::PAPER } else { pal::FACE };
            ui.bevel(b, x, if on { 2 } else { 4 }, tw - 2, BAR - 2, true, face);
            if on {
                ui.fill(b, pal::ACCENT, x + 2, 4, tw - 6, 2);
            }
            let close = tw > 60;
            let room = (tw - 14 - if close { 18 } else { 0 }) / ui.cw as i32;
            ui.text(b, x + 7, (BAR - ui.ch as i32) / 2 + 2, if t.news { pal::HOT } else { pal::BLACK }, face, &Ui::cut(&t.name(), room.max(1) as usize));
            if close {
                for d in 0..7 {
                    ui.fill(b, pal::SHADE, x + tw - 18 + d, 12 + d, 2, 1);
                    ui.fill(b, pal::SHADE, x + tw - 12 - d, 12 + d, 2, 1);
                }
            }
        }
        let x = self.tabs.len() as i32 * tw + 4;
        ui.button(b, x, 4, 24, BAR - 7, "+", false);
    }
    fn draw_foot(&self) {
        let (ui, b, y) = (&self.ui, self.buf, self.h - FIND);
        let ty = y + (FIND - ui.ch as i32) / 2;
        let room = (self.w - 20) / ui.cw as i32;
        if let Some((what, all)) = &self.ask {
            ui.bevel(b, 0, y, self.w, FIND, true, pal::FACE);
            let t = format!("{what} is still running{}. Enter: close anyway   Esc: go back", if *all && self.tabs.len() > 1 { " in one of the tabs" } else { "" });
            ui.text(b, 10, ty, pal::HOT, pal::FACE, &Ui::cut(&t, room.max(1) as usize));
        } else if let Some((what, wrong)) = &self.find {
            ui.bevel(b, 0, y, self.w, FIND, true, pal::FACE);
            ui.text(b, 10, ty, pal::BLACK, pal::FACE, "Find");
            let fw = (self.w / 2 - 60).max(80);
            ui.bevel(b, 52, y + 3, fw, FIND - 6, false, pal::FIELD);
            let n = ((fw - 16) / ui.cw as i32) as usize;
            let t = format!("{what}_");
            let c = t.chars().count();
            ui.text(b, 60, ty, pal::BLACK, pal::FIELD, &t.chars().skip(c.saturating_sub(n)).collect::<String>());
            let help = if *wrong { "Not found" } else { "Enter: up  Shift+Enter: down" };
            ui.text(b, 62 + fw, ty, if *wrong { pal::HOT } else { pal::SHADE }, pal::FACE, &Ui::cut(help, ((self.w - fw - 72) / ui.cw as i32).max(1) as usize));
        }
    }
    fn draw_menu(&self) {
        let Some((x, y, v, hot)) = &self.menu else { return };
        let (ui, b) = (&self.ui, self.buf);
        ui.bevel(b, *x, *y, MENU_W, Self::menu_h(v), true, pal::FACE);
        let mut top = y + 4;
        for (i, (t, k, d)) in v.iter().enumerate() {
            if *d == Do::Line {
                ui.fill(b, pal::SHADE, x + 8, top + 3, MENU_W - 16, 1);
                ui.fill(b, pal::LIGHT, x + 8, top + 4, MENU_W - 16, 1);
                top += 8;
                continue;
            }
            let on = *hot == Some(i);
            let (fg, bg) = if on { (pal::WHITE, pal::TITLE) } else { (pal::BLACK, pal::FACE) };
            ui.fill(b, bg, x + 4, top, MENU_W - 8, ROW);
            let ty = top + (ROW - ui.ch as i32) / 2;
            ui.text(b, x + 12, ty, fg, bg, t);
            ui.text(b, x + MENU_W - 12 - ui.text_w(k), ty, if on { fg } else { pal::SHADE }, bg, k);
            top += ROW;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links() {
        let l: Vec<char> = "see (https://a.example/x_(y)?q=1). or www.b.example, http://".chars().collect();
        assert_eq!(link_at(&l, 8).as_deref(), Some("https://a.example/x_(y)?q=1"));
        assert_eq!(link_at(&l, 42).as_deref(), Some("https://www.b.example"));
        assert_eq!((link_at(&l, 2), link_at(&l, 55)), (None, None));
        let l: Vec<char> = "at https://a.example/b.".chars().collect();
        assert_eq!(link_at(&l, 5).as_deref(), Some("https://a.example/b"));
        assert_eq!(plain("a.b C"), "a\\.b C");
        assert!(RegexSearch::new(&plain("[x] $5 -> \\")).is_ok());
    }
}
