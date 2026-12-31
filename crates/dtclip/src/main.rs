//! dtclip - what was copied lately, to paste again.
//!
//! dtclip --watch stays in the background and remembers; dtclip shows the
//! list. What password programs mark as secret is not kept, nothing goes on
//! the disk, and what was copied from a program that has closed can still
//! be pasted.

mod keep;

use dtui::{pal, Key, Res, Ui};
use keep::{line, Kept, What, ONE_MAX};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;

const HERE: &str = "_DT_CLIPS";
const W: i32 = 460;
const ROW: i32 = 40;
const ROWS: usize = 9;
const HEAD: i32 = 60;
const FOOT: i32 = 62;
const H: i32 = HEAD + ROW * ROWS as i32 + FOOT;
const PART: usize = 200_000;

/// What we asked the program for that has the clipboard.
#[derive(Clone, Copy, PartialEq)]
enum Asked {
    Nothing,
    Kinds,
    Words,
    Picture,
}
/// A long one on its way to a program, a part at a time.
struct Giving {
    to: Window,
    at: Atom,
    kind: Atom,
    data: Vec<u8>,
    sent: usize,
}

struct App {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    kept: Kept,
    on: bool,
    asked: Asked,
    /// when to ask, and when to give up
    ask_at: Option<Instant>,
    until: Instant,
    /// one that comes in parts
    parts: Option<Vec<u8>>,
    /// what we lend, and what the other program lends now
    ours: Option<u64>,
    theirs: Option<u64>,
    giving: Vec<Giving>,
    open: bool,
    sel: usize,
    top: usize,
    find: String,
    small: HashMap<u64, (usize, Vec<u32>)>,
}

fn main() -> Res<()> {
    let watch = match std::env::args().nth(1).as_deref() {
        Some("--watch") => true,
        None => false,
        _ => {
            eprintln!("usage: dtclip [--watch]");
            std::process::exit(2);
        }
    };
    let ui = Ui::new()?;
    let here = ui.atom(HERE);
    let owner = ui.conn.get_selection_owner(here)?.reply()?.owner;
    if owner != x11rb::NONE {
        if !watch {
            let ev = ClientMessageEvent::new(32, owner, here, [1, 0, 0, 0, 0]);
            ui.conn.send_event(false, owner, EventMask::NO_EVENT, ev)?;
            ui.conn.sync()?;
        }
        return Ok(());
    }
    let mask = EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::POINTER_MOTION | EventMask::KEY_PRESS | EventMask::PROPERTY_CHANGE;
    let win = ui.window(0, 0, W as u16, H as u16, pal::FACE, mask, true)?;
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, W as u16, H as u16)?;
    ui.conn.set_selection_owner(win, here, x11rb::CURRENT_TIME)?;
    let board = ui.atom("CLIPBOARD");
    ui.conn.xfixes_query_version(5, 0)?.reply()?;
    ui.conn.xfixes_select_selection_input(win, board, SelectionEventMask::SET_SELECTION_OWNER | SelectionEventMask::SELECTION_WINDOW_DESTROY | SelectionEventMask::SELECTION_CLIENT_CLOSE)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let on = dtui::setting("clips").as_deref() != Some("off");
    let mut a = App { ui, win, buf, kept: Kept::default(), on, asked: Asked::Nothing, ask_at: on.then(Instant::now), until: Instant::now(), parts: None, ours: None, theirs: None, giving: vec![], open: false, sel: 0, top: 0, find: String::new(), small: HashMap::new() };
    if !watch {
        a.show(true);
    }
    loop {
        // asleep until something happens, unless something is under way
        let ev = if a.ask_at.is_some() || a.asked != Asked::Nothing {
            std::thread::sleep(Duration::from_millis(15));
            a.ui.conn.poll_for_event()?
        } else {
            Some(a.ui.conn.wait_for_event()?)
        };
        let mut ev = ev;
        while let Some(e) = ev {
            a.event(e, &keys, board, here)?;
            ev = a.ui.conn.poll_for_event()?;
        }
        a.tick(board);
        a.ui.flush();
    }
}

impl App {
    fn event(&mut self, ev: Event, keys: &dtui::Keymap, board: Atom, here: Atom) -> Res<()> {
        if self.ui.settings_changed(&ev) {
            self.on = dtui::setting("clips").as_deref() != Some("off");
            if self.open {
                self.draw();
            }
        }
        match ev {
            Event::XfixesSelectionNotify(e) if e.selection == board => {
                if e.owner == self.win {
                    return Ok(());
                }
                if e.owner == x11rb::NONE {
                    // whoever had it has gone: it can still be had from us
                    if let Some(id) = self.theirs.take() {
                        self.lend(id, x11rb::CURRENT_TIME);
                    }
                    return Ok(());
                }
                (self.ours, self.theirs, self.parts, self.asked) = (None, None, None, Asked::Nothing);
                if self.on {
                    // some are not quite ready when they say so
                    self.ask_at = Some(Instant::now() + Duration::from_millis(60));
                }
            }
            Event::SelectionNotify(e) if e.selection == board => self.answer(e),
            Event::PropertyNotify(e) if e.window == self.win && e.state == Property::NEW_VALUE && self.parts.is_some() && e.atom == self.ui.atom("_DT_CLIP") => self.part(),
            Event::PropertyNotify(e) if e.state == Property::DELETE => self.go_on(e.window, e.atom),
            // another one began at the same moment, and it goes on
            Event::SelectionClear(e) if e.selection == here => std::process::exit(0),
            Event::SelectionRequest(e) => self.give(e),
            Event::ClientMessage(e) if e.type_ == here => self.show(!self.open),
            Event::Expose(e) if e.window == self.win && self.open => self.draw(),
            Event::KeyPress(e) if self.open => self.key(keys.lookup(e.detail, e.state.into()), u16::from(e.state) & 4 != 0, e.time),
            Event::ButtonPress(e) if self.open => self.click(e.event_x as i32, e.event_y as i32, e.detail, e.time),
            Event::MotionNotify(e) if self.open => {
                if let Some(i) = self.row_at(e.event_x as i32, e.event_y as i32).filter(|i| *i != self.sel) {
                    self.sel = i;
                    self.draw();
                }
            }
            _ => {}
        }
        Ok(())
    }

    // ---- hearing what is copied ----

    fn want(&mut self, kind: &str, a: Asked) {
        let c = &self.ui.conn;
        let p = self.ui.atom("_DT_CLIP");
        let _ = c.delete_property(self.win, p);
        let _ = c.convert_selection(self.win, self.ui.atom("CLIPBOARD"), self.ui.atom(kind), p, x11rb::CURRENT_TIME);
        (self.asked, self.until) = (a, Instant::now() + Duration::from_secs(4));
    }
    fn tick(&mut self, _board: Atom) {
        if self.ask_at.is_some_and(|t| t <= Instant::now()) {
            self.ask_at = None;
            self.want("TARGETS", Asked::Kinds);
        }
        if self.asked != Asked::Nothing && Instant::now() > self.until {
            (self.asked, self.parts) = (Asked::Nothing, None);
        }
    }
    fn answer(&mut self, e: SelectionNotifyEvent) {
        let asked = self.asked;
        if e.property == x11rb::NONE || asked == Asked::Nothing || e.requestor != self.win {
            self.asked = Asked::Nothing;
            return;
        }
        if asked == Asked::Kinds {
            let Some(v) = self.ui.conn.get_property(true, self.win, e.property, AtomEnum::ANY, 0, 1024).ok().and_then(|r| r.reply().ok()).and_then(|r| r.value32().map(|v| v.collect::<Vec<u32>>())) else {
                self.asked = Asked::Nothing;
                return;
            };
            let has = |n: &str| v.contains(&self.ui.atom(n));
            // passwords, and files, which are more than their names
            if has("x-kde-passwordManagerHint") || has("text/uri-list") || has("x-special/gnome-copied-files") {
                self.asked = Asked::Nothing;
            } else if has("UTF8_STRING") {
                self.want("UTF8_STRING", Asked::Words);
            } else if has("text/plain;charset=utf-8") {
                self.want("text/plain;charset=utf-8", Asked::Words);
            } else if has("image/png") {
                self.want("image/png", Asked::Picture);
            } else {
                self.asked = Asked::Nothing;
            }
            return;
        }
        let Some(r) = self.ui.conn.get_property(true, self.win, e.property, AtomEnum::ANY, 0, (ONE_MAX / 4) as u32).ok().and_then(|r| r.reply().ok()) else {
            self.asked = Asked::Nothing;
            return;
        };
        if r.type_ == self.ui.atom("INCR") {
            self.parts = Some(vec![]);
            self.until = Instant::now() + Duration::from_secs(10);
        } else {
            self.take(if r.format == 8 && r.bytes_after == 0 { r.value } else { vec![] });
        }
    }
    fn part(&mut self) {
        let Some(r) = self.ui.conn.get_property(true, self.win, self.ui.atom("_DT_CLIP"), AtomEnum::ANY, 0, (ONE_MAX / 4) as u32).ok().and_then(|r| r.reply().ok()) else { return };
        let Some(v) = &mut self.parts else { return };
        if r.value.is_empty() {
            let v = self.parts.take().unwrap();
            return self.take(v);
        }
        // one that is too long is read to its end, but not kept
        if v.len() <= ONE_MAX {
            v.extend(r.value);
        }
        self.until = Instant::now() + Duration::from_secs(10);
    }
    fn take(&mut self, v: Vec<u8>) {
        let what = match std::mem::replace(&mut self.asked, Asked::Nothing) {
            Asked::Words => String::from_utf8(v).ok().map(|s| What::Words(s.trim_end_matches('\0').into())),
            Asked::Picture => v.starts_with(b"\x89PNG").then_some(What::Picture(v)),
            _ => None,
        };
        self.theirs = what.and_then(|w| self.kept.add(w));
        if self.open {
            self.draw();
        }
    }

    // ---- lending it ----

    fn lend(&mut self, id: u64, time: u32) {
        self.ours = Some(id);
        let _ = self.ui.conn.set_selection_owner(self.win, self.ui.atom("CLIPBOARD"), time);
    }
    fn give(&mut self, e: SelectionRequestEvent) {
        let ui = &self.ui;
        let c = &ui.conn;
        let to = if e.property == x11rb::NONE { e.target } else { e.property };
        let (targets, utf8, png) = (ui.atom("TARGETS"), ui.atom("UTF8_STRING"), ui.atom("image/png"));
        let words = [utf8, ui.atom("text/plain;charset=utf-8"), ui.atom("text/plain"), u32::from(AtomEnum::STRING)];
        let what = self.ours.and_then(|i| self.kept.get(i)).map(|t| t.what.clone());
        let data = match &what {
            None => None,
            Some(w) if e.target == targets => {
                let v: Vec<u32> = std::iter::once(targets).chain(if matches!(w, What::Words(_)) { words.to_vec() } else { vec![png] }).collect();
                let _ = c.change_property32(PropMode::REPLACE, e.requestor, to, AtomEnum::ATOM, &v);
                Some(None)
            }
            Some(What::Words(s)) if e.target == u32::from(AtomEnum::STRING) => Some(Some(s.chars().map(|c| u8::try_from(c as u32).unwrap_or(b'?')).collect())),
            Some(What::Words(s)) if words.contains(&e.target) => Some(Some(s.clone().into_bytes())),
            Some(What::Picture(p)) if e.target == png => Some(Some(p.clone())),
            _ => None,
        };
        let ok = data.is_some();
        if let Some(Some(data)) = data {
            let data: Vec<u8> = data;
            if data.len() > PART {
                let _ = c.change_window_attributes(e.requestor, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE));
                let _ = c.change_property32(PropMode::REPLACE, e.requestor, to, ui.atom("INCR"), &[data.len() as u32]);
                self.giving.retain(|g| (g.to, g.at) != (e.requestor, to));
                if self.giving.len() > 8 {
                    self.giving.remove(0);
                }
                self.giving.push(Giving { to: e.requestor, at: to, kind: e.target, data, sent: 0 });
            } else {
                let _ = c.change_property8(PropMode::REPLACE, e.requestor, to, e.target, &data);
            }
        }
        let ev = SelectionNotifyEvent { response_type: SELECTION_NOTIFY_EVENT, sequence: 0, time: e.time, requestor: e.requestor, selection: e.selection, target: e.target, property: if ok { to } else { x11rb::NONE } };
        let _ = self.ui.conn.send_event(false, e.requestor, EventMask::NO_EVENT, ev);
    }
    /// They have taken a part: here is the next, and nothing at the end.
    fn go_on(&mut self, win: Window, at: Atom) {
        let Some(i) = self.giving.iter().position(|g| (g.to, g.at) == (win, at)) else { return };
        let g = &mut self.giving[i];
        let n = PART.min(g.data.len() - g.sent);
        let _ = self.ui.conn.change_property8(PropMode::REPLACE, g.to, g.at, g.kind, &g.data[g.sent..g.sent + n]);
        g.sent += n;
        if n == 0 {
            self.giving.remove(i);
        }
    }

    // ---- the list ----

    fn show(&mut self, on: bool) {
        if on == self.open {
            return;
        }
        self.open = on;
        let c = &self.ui.conn;
        if !on {
            self.ui.hold_keys(self.win, false);
            let _ = c.ungrab_pointer(x11rb::CURRENT_TIME);
            let _ = c.unmap_window(self.win);
            return;
        }
        self.ui.close_menus();
        self.ui.look_at_screens();
        let s = self.ui.screen_in_use();
        (self.sel, self.top) = (0, 0);
        self.find.clear();
        let _ = self.ui.conn.configure_window(self.win, &ConfigureWindowAux::new().x(s.x + (s.w - W) / 2).y(s.y + ((s.h - H) / 3).max(0)).stack_mode(StackMode::ABOVE));
        let _ = self.ui.conn.map_window(self.win);
        let _ = self.ui.conn.grab_pointer(true, self.win, EventMask::BUTTON_PRESS | EventMask::POINTER_MOTION, GrabMode::ASYNC, GrabMode::ASYNC, x11rb::NONE, x11rb::NONE, x11rb::CURRENT_TIME);
        self.ui.hold_keys(self.win, true);
        self.draw();
    }
    fn ids(&self) -> Vec<u64> {
        self.kept.found(&self.find).iter().map(|t| t.id).collect()
    }
    fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        let i = (y - HEAD).div_euclid(ROW);
        ((8..W - 8).contains(&x) && (0..ROWS as i32).contains(&i)).then(|| self.top + i as usize).filter(|i| *i < self.ids().len())
    }
    fn pick(&mut self, i: usize, time: u32) {
        if let Some(id) = self.ids().get(i).copied() {
            let what = self.kept.get(id).map(|t| t.what.clone());
            // it is the newest again
            if let Some(w) = what {
                self.kept.add(w);
            }
            self.theirs = None;
            self.lend(id, time);
            self.show(false);
        }
    }
    fn key(&mut self, k: Key, ctrl: bool, time: u32) {
        let n = self.ids().len();
        match k {
            Key::Escape if self.find.is_empty() => return self.show(false),
            Key::Escape => self.find.clear(),
            Key::Enter => return self.pick(self.sel, time),
            Key::Down => self.sel = (self.sel + 1).min(n.saturating_sub(1)),
            Key::Up => self.sel = self.sel.saturating_sub(1),
            Key::PageDown => self.sel = (self.sel + ROWS).min(n.saturating_sub(1)),
            Key::PageUp => self.sel = self.sel.saturating_sub(ROWS),
            Key::Delete => {
                if let Some(id) = self.ids().get(self.sel).copied() {
                    self.drop_one(id);
                }
            }
            Key::Tab => self.pin(self.sel),
            Key::Char(c @ '1'..='9') if ctrl => return self.pick(self.top + c as usize - '1' as usize, time),
            Key::Backspace => {
                self.find.pop();
            }
            Key::Char(c) if !ctrl && self.find.chars().count() < 40 => {
                self.find.push(c);
                self.sel = 0;
            }
            _ => {}
        }
        self.sel = self.sel.min(self.ids().len().saturating_sub(1));
        self.top = self.top.clamp((self.sel + 1).saturating_sub(ROWS), self.sel);
        self.draw();
    }
    fn drop_one(&mut self, id: u64) {
        self.kept.v.retain(|t| t.id != id);
        self.small.remove(&id);
        // it isn't to be had any more, so not from us either
        if self.ours == Some(id) {
            self.ours = None;
            let _ = self.ui.conn.set_selection_owner(x11rb::NONE, self.ui.atom("CLIPBOARD"), x11rb::CURRENT_TIME);
        }
        if self.theirs == Some(id) {
            self.theirs = None;
        }
    }
    fn pin(&mut self, i: usize) {
        if let Some(id) = self.ids().get(i).copied() {
            if let Some(t) = self.kept.v.iter_mut().find(|t| t.id == id) {
                t.pinned = !t.pinned;
            }
        }
    }
    fn click(&mut self, x: i32, y: i32, button: u8, time: u32) {
        if !(0..W).contains(&x) || !(0..H).contains(&y) {
            return self.show(false);
        }
        match button {
            4 => self.top = self.top.saturating_sub(1),
            5 => self.top = (self.top + 1).min(self.ids().len().saturating_sub(ROWS)),
            _ => {
                if let Some(i) = self.row_at(x, y) {
                    if button == 3 || x >= W - 44 {
                        self.pin(i);
                    } else {
                        return self.pick(i, time);
                    }
                }
                let fy = H - 34;
                if (fy..fy + 26).contains(&y) {
                    if (12..142).contains(&x) {
                        for t in self.kept.v.iter().filter(|t| !t.pinned).map(|t| t.id).collect::<Vec<_>>() {
                            self.drop_one(t);
                        }
                        (self.sel, self.top) = (0, 0);
                    } else if (150..330).contains(&x) {
                        self.on = !self.on;
                        dtui::set_setting("clips", if self.on { "on" } else { "off" });
                    }
                }
            }
        }
        self.draw();
    }

    fn draw(&mut self) {
        // small pictures, made the first time
        let new: Vec<(u64, Vec<u8>)> = self.kept.v.iter().filter_map(|t| match &t.what { What::Picture(p) if !self.small.contains_key(&t.id) => Some((t.id, p.clone())), _ => None }).collect();
        for (id, p) in new {
            let v = dtwall::png(&p).map_or((0, vec![]), |i| (i.w, dtwall::place(&i, 56, 34, dtwall::Fit::Whole, self.ui.theme.show(pal::PAPER))));
            self.small.insert(id, v);
        }
        self.small.retain(|id, _| self.kept.v.iter().any(|t| t.id == *id));
        let (ui, b) = (&self.ui, self.buf);
        let (ch, cw) = (ui.ch as i32, ui.cw as i32);
        ui.bevel(b, 0, 0, W, H, true, pal::FACE);
        ui.fill(b, pal::TITLE, 4, 4, W - 8, 24);
        ui.fill(b, pal::ACCENT, 4, 28, W - 8, 2);
        ui.text(b, 12, 4 + (24 - ch) / 2, pal::WHITE, pal::TITLE, "Copied lately");
        let t = if self.find.is_empty() { "Type to search".to_string() } else { format!("With \"{}\"", self.find) };
        ui.text(b, 12, 38, if self.find.is_empty() { pal::SHADE } else { pal::BLACK }, pal::FACE, &t);
        ui.bevel(b, 6, HEAD - 2, W - 12, ROW * ROWS as i32 + 4, false, pal::PAPER);
        let v = self.kept.found(&self.find);
        if v.is_empty() {
            let t = if !self.on { "Nothing is remembered: that is turned off." } else if self.find.is_empty() { "Nothing yet. What you copy comes here." } else { "Nothing has that in it." };
            ui.text(b, 20, HEAD + 12, pal::SHADE, pal::PAPER, t);
        }
        for (i, t) in v.iter().enumerate().skip(self.top).take(ROWS) {
            let y = HEAD + (i - self.top) as i32 * ROW;
            let on = i == self.sel;
            let (fg, bg) = if on { (pal::WHITE, pal::TITLE) } else { (pal::BLACK, pal::PAPER) };
            ui.fill(b, bg, 8, y, W - 16, ROW - 1);
            let ty = y + (ROW - ch) / 2;
            match &t.what {
                What::Words(s) => {
                    let n = s.trim_end().lines().count();
                    let more = if n > 1 { format!("{n} lines") } else { String::new() };
                    let room = (W - 74) / cw - if n > 1 { more.len() as i32 + 1 } else { 0 };
                    ui.text(b, 18, ty, fg, bg, &Ui::cut(&line(s), room as usize));
                    ui.text(b, W - 48 - ui.text_w(&more), ty, if on { fg } else { pal::SHADE }, bg, &more);
                }
                What::Picture(p) => {
                    if let Some((_, px)) = self.small.get(&t.id).filter(|s| !s.1.is_empty()) {
                        ui.picture(b, 18, y + 3, 56, px);
                    }
                    ui.text(b, 86, ty, fg, bg, &format!("A picture, {} KB", p.len().div_ceil(1024)));
                }
            }
            // a pin: solid for one that stays
            let (px, py) = (W - 32, y + ROW / 2 - 6);
            let c = if t.pinned { pal::HOT } else { pal::SHADE };
            if t.pinned || on {
                ui.fill(b, c, px, py, 8, 6);
                ui.fill(b, c, px - 2, py + 6, 12, 2);
                ui.fill(b, c, px + 3, py + 8, 2, 5);
            }
        }
        ui.text(b, 12, H - FOOT + 8, pal::SHADE, pal::FACE, "Enter: copy it again   Tab: pin   Delete: forget");
        ui.button(b, 12, H - 34, 130, 26, "Forget all", false);
        ui.button(b, 150, H - 34, 180, 26, if self.on { "Remembering: on" } else { "Remembering: off" }, self.on);
        let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, W as u16, H as u16);
    }
}
