//! dtcal - the calendar: your own, and those you share in worlds, on one
//! page. It only reads and writes files; `dtsync` carries them to others
//! and gives the reminders, so all of it works away from any world.

mod form;

use dtdates::jiff::civil::Date;
use dtdates::jiff::{ToSpan, Zoned};
use dtdates::{calendars, clock, day_name, weekday, Book, Calendar, Event, Occurrence, When, MONTHS};
use dtnet::shared;
use dtui::{pal, Key, Res, Ui};
use form::Form;
use proto::clean_text;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::protocol::Event as XEvent;

const BAR: i32 = 38;
const SIDE: i32 = 290;
const COLOURS: [u32; 8] = [0x4b2a8c, 0x1f8a8a, 0xc0392b, 0x2e7d32, 0xd35400, 0x2c5fb3, 0xb0307a, 0x7a6a1f];
/// Whoever owns this selection is the calendar that is open.
const OPEN: &str = "_DIALTONE_CALENDAR";

/// One thing on one day: which calendar, which of its events, and when.
#[derive(Clone)]
struct Item {
    cal: usize,
    event: usize,
    at: Occurrence,
}

struct App {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    cals: Vec<Calendar>,
    books: HashMap<String, Book>,
    /// calendars not shown, and those that don't remind
    hidden: HashSet<String>,
    quiet: HashSet<String>,
    today: Date,
    sel: Date,
    /// which of the day's events is marked
    mark: usize,
    sunday: bool,
    items: Vec<Item>,
    form: Option<Form>,
    /// where new events go
    into: String,
    status: String,
    last_click: Option<(Instant, Date)>,
}

fn set_of(key: &str) -> HashSet<String> {
    dtui::setting(key).unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(String::from).collect()
}

fn keep_set(key: &str, s: &HashSet<String>) {
    let mut v: Vec<&str> = s.iter().map(String::as_str).collect();
    v.sort();
    dtui::set_setting(key, &v.join(","));
}

/// Weeks start on Sunday in some places and on Monday in others.
fn sunday_first() -> bool {
    match dtui::setting("week").as_deref() {
        Some("sunday") => true,
        Some("monday") => false,
        _ => {
            let l = ["LC_ALL", "LC_TIME", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty())).unwrap_or_default();
            ["_US", "_CA", "_MX", "_BR", "_JP", "_KR", "_IL", "_IN", "_PH", "_ZA", "_AU"].iter().any(|c| l.contains(c)) || !l.contains('_')
        }
    }
}

fn main() -> Res<()> {
    let mut show = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--show" => show = args.next(),
            _ => {
                eprintln!("usage: dtcal [--show CALENDAR]");
                std::process::exit(2);
            }
        }
    }
    let ui = Ui::new()?;
    // one calendar is enough: bring the open one forward instead
    let open = ui.atom(OPEN);
    let other = ui.conn.get_selection_owner(open)?.reply()?.owner;
    if other != 0 {
        if let Some(id) = &show {
            ui.conn.change_property8(PropMode::REPLACE, other, open, AtomEnum::STRING, id.as_bytes())?;
        }
        let m = ClientMessageEvent::new(32, other, ui.atom("_NET_ACTIVE_WINDOW"), [1, 0, 0, 0, 0]);
        ui.conn.send_event(false, ui.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, m)?;
        ui.conn.sync()?;
        return Ok(());
    }
    let (w, h) = (900.min(ui.sw as i32 - 24), 590.min(ui.sh as i32 - 80));
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY | EventMask::PROPERTY_CHANGE;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Calendar");
    ui.conn.set_selection_owner(win, open, x11rb::CURRENT_TIME)?;
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let today = Zoned::now().date();
    let mut a = App {
        ui, win, buf, w, h, cals: vec![], books: HashMap::new(), hidden: set_of("hidden"), quiet: set_of("quiet"), today, sel: today, mark: 0, sunday: sunday_first(), items: vec![], form: None, into: "me".into(), status: String::new(), last_click: None,
    };
    a.reload();
    if let Some(id) = show {
        a.show(&id);
    }
    let mut dirty = true;
    let mut looked = Instant::now();
    loop {
        while let Some(ev) = a.ui.conn.poll_for_event()? {
            dirty = true;
            a.ui.settings_changed(&ev);
            match ev {
                XEvent::KeyPress(e) => {
                    let st = u16::from(e.state);
                    a.key(keys.lookup(e.detail, st), st & 1 != 0, st & 4 != 0);
                }
                XEvent::ButtonPress(e) => match e.detail {
                    1 => a.click(e.event_x as i32, e.event_y as i32),
                    4 if a.form.is_none() => a.month(-1),
                    5 if a.form.is_none() => a.month(1),
                    _ => {}
                },
                XEvent::PropertyNotify(e) if e.atom == open && e.state == Property::NEW_VALUE => {
                    let said = a.ui.conn.get_property(true, a.win, open, AtomEnum::ANY, 0, 64)?.reply().map(|r| String::from_utf8_lossy(&r.value).into_owned());
                    if let Some(id) = said.ok().filter(|s| !s.is_empty()) {
                        a.reload();
                        a.show(&id);
                    }
                }
                XEvent::ConfigureNotify(e) => {
                    let (nw, nh) = (e.width as i32, e.height as i32);
                    if (nw, nh) != (a.w, a.h) {
                        (a.w, a.h) = (nw, nh);
                        let _ = a.ui.conn.free_pixmap(a.buf);
                        a.buf = a.ui.conn.generate_id()?;
                        a.ui.conn.create_pixmap(a.ui.depth, a.buf, a.win, nw.max(1) as u16, nh.max(1) as u16)?;
                    }
                }
                XEvent::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
                _ => {}
            }
        }
        if looked.elapsed() > Duration::from_secs(1) {
            looked = Instant::now();
            dirty |= a.reload();
        }
        if dirty {
            a.draw();
            dirty = false;
        }
        a.ui.flush();
        std::thread::sleep(Duration::from_millis(25));
    }
}

impl App {
    /// See what has changed on disk. True if anything has.
    fn reload(&mut self) -> bool {
        let cals = calendars();
        let mut any = cals != self.cals;
        for c in &cals {
            any |= self.books.entry(c.id.clone()).or_default().refresh(&c.dir);
        }
        self.cals = cals;
        let today = Zoned::now().date();
        if today != self.today {
            if self.sel == self.today {
                self.sel = today;
            }
            self.today = today;
            any = true;
        }
        if any {
            self.lay_out();
        }
        any
    }

    /// Show one calendar, and put new events in it.
    fn show(&mut self, id: &str) {
        if self.cals.iter().any(|c| c.id == id) {
            self.into = id.into();
            if self.hidden.remove(id) {
                keep_set("hidden", &self.hidden);
            }
            self.lay_out();
        }
    }

    fn first_shown(&self) -> Date {
        let one = self.sel.first_of_month();
        let back = if self.sunday { one.weekday().to_sunday_zero_offset() } else { one.weekday().to_monday_zero_offset() };
        one.saturating_sub((back as i64).days())
    }

    /// Work out what happens on the page we show.
    fn lay_out(&mut self) {
        let (from, tz) = (self.first_shown(), Zoned::now().time_zone().clone());
        let to = from.saturating_add(41.days());
        self.items.clear();
        for (cal, c) in self.cals.iter().enumerate().filter(|c| !self.hidden.contains(&c.1.id)) {
            for (event, e) in self.books[&c.id].events.iter().enumerate() {
                self.items.extend(e.between(from, to, &tz).into_iter().map(|at| Item { cal, event, at }));
            }
        }
        self.items.sort_by(|a, b| (!a.at.all_day, &a.at.start, a.cal, a.event).cmp(&(!b.at.all_day, &b.at.start, b.cal, b.event)));
        self.mark = self.mark.min(self.day(self.sel).len().saturating_sub(1));
    }
    fn day(&self, d: Date) -> Vec<Item> {
        self.items.iter().filter(|i| i.at.on(d)).cloned().collect()
    }
    fn event(&self, i: &Item) -> &Event {
        &self.books[&self.cals[i.cal].id].events[i.event]
    }

    fn go(&mut self, d: Date) {
        // keep to years that calendars know
        if !(1900..3000).contains(&d.year()) {
            return;
        }
        self.sel = d;
        self.mark = 0;
        self.status.clear();
        self.lay_out();
    }
    fn month(&mut self, by: i64) {
        self.go(self.sel.saturating_add(by.months()));
    }

    // ---- events ----
    fn new_event(&mut self) {
        let into = if self.cals.iter().any(|c| c.id == self.into) { self.into.clone() } else { "me".into() };
        self.form = Some(Form::new(self.sel, &into, self.ui.theme.clock24));
        self.status.clear();
    }
    fn open(&mut self, i: &Item) {
        let e = self.event(i).clone();
        let day = i.at.start.date();
        self.form = Some(Form::edit(e, &self.cals[i.cal].id, day, self.ui.theme.clock24));
        self.status.clear();
    }

    fn save(&mut self) {
        let Some(f) = &mut self.form else { return };
        let mut e = match f.read() {
            Ok(e) => e,
            Err((field, why)) => {
                (f.at, f.said) = (field, why);
                return;
            }
        };
        let Some(c) = self.cals.iter().find(|c| c.id == f.cal) else {
            f.said = "That calendar isn't on this computer any more.".into();
            return;
        };
        // it may have come in changed while we were typing
        if let Some(was) = &f.was {
            let there = std::fs::read_to_string(&was.path).ok().and_then(|t| dtdates::parse(&t, Zoned::now().time_zone()).into_iter().next()).map(|e| Event { path: was.path.clone(), ..e });
            if there.as_ref() != Some(was) && !f.warned {
                f.warned = true;
                f.said = if there.is_some() { "Someone changed it while you were typing. Save again to have it your way." } else { "Someone removed it while you were typing. Save again to put it back." }.into();
                return;
            }
        }
        match dtdates::save(&c.dir, &mut e) {
            Ok(()) => {
                self.into = c.id.clone();
                let d = match &e.when {
                    When::Day(d) => *d,
                    When::At(z) => z.with_time_zone(Zoned::now().time_zone().clone()).date(),
                };
                let to = if c.world.is_empty() { String::new() } else { format!(" for everyone in {}", c.name) };
                let new = f.was.is_none();
                self.form = None;
                self.reload();
                if new {
                    self.go(d);
                }
                self.status = format!("Saved{to}.");
            }
            Err(e) => f.said = format!("Could not save it: {e}"),
        }
    }

    fn delete(&mut self) {
        let Some(f) = &mut self.form else { return };
        let Some(was) = &f.was else { return };
        if !f.sure {
            f.sure = true;
            f.said = if was.repeat.is_some() { "Delete it and all its repeats? Press Delete again." } else { "Delete it? Press Delete again." }.into();
            return;
        }
        match std::fs::remove_file(&was.path) {
            Ok(()) => {
                self.form = None;
                self.reload();
                self.status = "Deleted.".into();
            }
            Err(e) => f.said = format!("Could not delete it: {e}"),
        }
    }

    /// Leave out the one day it was opened on.
    fn skip(&mut self) {
        let Some(f) = &mut self.form else { return };
        let Some(mut e) = f.was.clone() else { return };
        // that day as its own time zone has it
        let tz = Zoned::now().time_zone().clone();
        let d = match (&e.when, e.between(f.day, f.day, &tz).into_iter().find(|o| o.start.date() == f.day)) {
            (When::At(z), Some(o)) => o.start.with_time_zone(z.time_zone().clone()).date(),
            _ => f.day,
        };
        e.skip.push(d);
        let dir = e.path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        match dtdates::save(&dir, &mut e) {
            Ok(()) => {
                self.form = None;
                self.reload();
                self.status = "Left out that one day. The others stay.".into();
            }
            Err(e) => f.said = format!("Could not save it: {e}"),
        }
    }

    // ---- input ----
    fn key(&mut self, k: Key, shift: bool, ctrl: bool) {
        if let Some(f) = &mut self.form {
            match k {
                Key::Escape => self.form = None,
                Key::Enter => self.save(),
                Key::Tab if shift => f.next(-1),
                Key::Up => f.next(-1),
                Key::Tab | Key::Down => f.next(1),
                k => {
                    let cals: Vec<String> = self.cals.iter().map(|c| c.id.clone()).collect();
                    f.key(k, ctrl, &cals);
                }
            }
            return;
        }
        let day = |n: i64| self.sel.saturating_add(n.days());
        match k {
            Key::Left => self.go(day(-1)),
            Key::Right => self.go(day(1)),
            Key::Up => self.go(day(-7)),
            Key::Down => self.go(day(7)),
            Key::PageUp => self.month(-1),
            Key::PageDown => self.month(1),
            Key::Home | Key::Char('t') => self.go(self.today),
            Key::Char('n') => self.new_event(),
            Key::Tab => self.mark = (self.mark + 1) % self.day(self.sel).len().max(1),
            Key::Enter => match self.day(self.sel).get(self.mark).cloned() {
                Some(i) => self.open(&i),
                None => self.new_event(),
            },
            _ => {}
        }
    }

    fn buttons(&self) -> [(&'static str, i32, i32); 4] {
        [("<", 8, 30), ("Today", 42, 64), (">", 110, 30), ("New event", self.w - SIDE + 4, SIDE - 12)]
    }
    /// The month's grid: left, top, and the size of a day.
    fn grid(&self) -> (i32, i32, i32, i32) {
        let top = BAR + self.ui.ch as i32 + 8;
        (8, top, (self.w - SIDE - 12) / 7, (self.h - top - 8) / 6)
    }
    /// Rows of the day's events, and of the calendars below them.
    fn side(&self) -> (i32, i32, usize, i32) {
        let ch = self.ui.ch as i32;
        let row = ch * 2 + 10;
        let cals = self.h - 30 - ch - self.cals.len().min(8) as i32 * (ch + 8);
        let top = BAR + ch + 14;
        (top, row, ((cals - 14 - ch - top) / row).max(1) as usize, cals)
    }

    fn click(&mut self, x: i32, y: i32) {
        if self.form.is_some() {
            return self.click_form(x, y);
        }
        if y < BAR {
            match self.buttons().iter().position(|b| x >= b.1 && x < b.1 + b.2) {
                Some(0) => self.month(-1),
                Some(1) => self.go(self.today),
                Some(2) => self.month(1),
                Some(3) => self.new_event(),
                _ => {}
            }
            return;
        }
        let ch = self.ui.ch as i32;
        if x >= self.w - SIDE {
            let (top, row, rows, cals) = self.side();
            if y >= cals {
                let i = ((y - cals) / (ch + 8)) as usize;
                if let Some(id) = self.cals.get(i).filter(|_| i < 8).map(|c| c.id.clone()) {
                    let (set, key) = if x >= self.w - 100 { (&mut self.quiet, "quiet") } else { (&mut self.hidden, "hidden") };
                    if !set.remove(&id) {
                        set.insert(id);
                    }
                    keep_set(key, set);
                    self.lay_out();
                }
            } else if y >= top {
                let i = ((y - top) / row) as usize;
                if let Some(it) = self.day(self.sel).get(i).filter(|_| i < rows).cloned() {
                    self.mark = i;
                    self.open(&it);
                }
            }
            return;
        }
        let (gx, gy, cw, rh) = self.grid();
        if y < gy {
            self.sunday = !self.sunday;
            dtui::set_setting("week", if self.sunday { "sunday" } else { "monday" });
            return self.lay_out();
        }
        let (c, r) = ((x - gx).div_euclid(cw), (y - gy) / rh);
        if (0..7).contains(&c) && r < 6 {
            let d = self.first_shown().saturating_add(((r * 7 + c) as i64).days());
            let twice = self.last_click.is_some_and(|(t, l)| l == d && t.elapsed() < Duration::from_millis(450));
            self.go(d);
            self.last_click = Some((Instant::now(), d));
            if twice {
                self.last_click = None;
                self.new_event();
            }
        }
    }

    // ---- drawing ----
    fn draw(&self) {
        let (ui, b, w, h) = (&self.ui, self.buf, self.w, self.h);
        let (cw, ch) = (ui.cw as i32, ui.ch as i32);
        ui.fill(b, pal::FACE, 0, 0, w, h);
        for (label, x, bw) in self.buttons() {
            ui.button(b, x, 6, bw, BAR - 12, label, false);
        }
        ui.text(b, 154, 6 + (BAR - 12 - ch) / 2, pal::BLACK, pal::FACE, &format!("{} {}", MONTHS[self.sel.month() as usize - 1], self.sel.year()));
        // the month
        let (gx, gy, dw, dh) = self.grid();
        let from = self.first_shown();
        for c in 0..7 {
            let name = weekday(from.saturating_add((c as i64).days()));
            ui.text(b, gx + c * dw + 5, BAR + 2, pal::SHADE, pal::FACE, &name[..3]);
        }
        let lines = ((dh - ch - 6) / (ch + 1)).max(0) as usize;
        for i in 0..42 {
            let d = from.saturating_add((i as i64).days());
            let (x, y) = (gx + i % 7 * dw, gy + i / 7 * dh);
            let (inside, on) = (d.month() == self.sel.month(), d == self.sel);
            let face = if on { pal::FIELD } else if inside { pal::PAPER } else { pal::FACE };
            ui.bevel(b, x, y, dw - 1, dh - 1, !inside && !on, face);
            if on {
                for (fx, fy, fw, fh) in [(x, y, dw - 1, 2), (x, y + dh - 3, dw - 1, 2), (x, y, 2, dh - 1), (x + dw - 3, y, 2, dh - 1)] {
                    ui.fill(b, ui.theme.title, fx, fy, fw, fh);
                }
            }
            let n = d.day().to_string();
            if d == self.today {
                ui.fill(b, ui.theme.accent, x + 4, y + 3, ui.text_w(&n) + 6, ch);
                ui.text(b, x + 7, y + 3, pal::BLACK, ui.theme.accent, &n);
            } else {
                ui.text(b, x + 7, y + 3, if inside { pal::BLACK } else { pal::SHADE }, face, &n);
            }
            let items = self.day(d);
            let cols = ((dw - 16) / cw).max(1) as usize;
            for (k, it) in items.iter().take(lines).enumerate() {
                let ly = y + ch + 4 + k as i32 * (ch + 1);
                if k + 1 == lines && items.len() > lines {
                    ui.text(b, x + 11, ly, pal::SHADE, face, &format!("{} more", items.len() - k));
                    break;
                }
                ui.fill(b, COLOURS[it.cal % 8], x + 4, ly + 1, 4, ch - 2);
                let e = self.event(it);
                ui.text(b, x + 11, ly, if inside { pal::BLACK } else { pal::SHADE }, face, &clean_text(&e.title, 60).chars().take(cols).collect::<String>());
            }
        }
        // the day
        let sx = w - SIDE + 4;
        let (top, row, rows, cals) = self.side();
        let h24 = ui.theme.clock24;
        let name = day_name(self.sel, self.today);
        ui.text(b, sx, BAR + 4, pal::BLACK, pal::FACE, &format!("{}{}", name[..1].to_uppercase(), &name[1..]));
        ui.bevel(b, sx, top - 4, SIDE - 12, cals - top - ch - 8, false, pal::PAPER);
        let day = self.day(self.sel);
        if day.is_empty() {
            ui.text(b, sx + 10, top + 4, pal::SHADE, pal::PAPER, "Nothing. N adds an event.");
        }
        let cols = ((SIDE - 40) / cw) as usize;
        for (i, it) in day.iter().take(rows).enumerate() {
            let (e, y) = (self.event(it), top + i as i32 * row);
            let on = i == self.mark;
            let (fg, bg) = if on { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::PAPER) };
            if on {
                ui.fill(b, bg, sx + 3, y, SIDE - 18, row - 2);
            }
            ui.fill(b, COLOURS[it.cal % 8], sx + 6, y + 3, 5, row - 8);
            ui.text(b, sx + 17, y + 3, fg, bg, &clean_text(&e.title, 80).chars().take(cols).collect::<String>());
            let when = if it.at.all_day {
                "all day".to_string()
            } else if it.at.end > it.at.start {
                let far = if it.at.end.date() != it.at.start.date() { format!(" {}", day_name(it.at.end.date(), self.today)) } else { String::new() };
                format!("{} - {}{far}", clock(&it.at.start, h24), clock(&it.at.end, h24))
            } else {
                clock(&it.at.start, h24)
            };
            let more = [if e.repeat.is_some() { "repeats" } else { "" }, &clean_text(&e.place, 40)].iter().filter(|s| !s.is_empty()).map(|s| format!(", {s}")).collect::<String>();
            ui.text(b, sx + 17, y + 4 + ch, if on { ui.theme.accent } else { pal::SHADE }, bg, &format!("{when}{more}").chars().take(cols).collect::<String>());
        }
        if day.len() > rows {
            let t = format!("{} more", day.len() - rows);
            ui.text(b, w - 14 - ui.text_w(&t), BAR + 4, pal::SHADE, pal::FACE, &t);
        }
        // the calendars
        ui.text(b, sx, cals - ch - 6, pal::BLACK, pal::FACE, "Calendars");
        ui.text(b, w - 96, cals - ch - 6, pal::SHADE, pal::FACE, "Reminders");
        for (i, c) in self.cals.iter().take(8).enumerate() {
            let y = cals + i as i32 * (ch + 8);
            let off = self.hidden.contains(&c.id);
            ui.bevel(b, sx, y + 1, ch, ch, false, if off { pal::FACE } else { COLOURS[i % 8] });
            let n = if c.world.is_empty() { c.name.clone() } else { format!("{}, {}", c.name, c.world) };
            ui.text(b, sx + ch + 6, y + 2, if off { pal::SHADE } else { pal::BLACK }, pal::FACE, &n.chars().take(((SIDE - 124 - ch) / cw) as usize).collect::<String>());
            ui.button(b, w - 96, y - 1, 84, ch + 5, if self.quiet.contains(&c.id) { "off" } else { "on" }, !self.quiet.contains(&c.id));
        }
        // how things are
        let trouble = self.cals.iter().filter(|c| !c.world.is_empty()).find_map(|c| shared::status(&c.id).filter(|s| !s.ok).map(|s| format!("{}: {}", c.name, s.text)));
        let bad: usize = self.cals.iter().map(|c| self.books[&c.id].bad).sum();
        let s = if !self.status.is_empty() { self.status.clone() } else if let Some(t) = trouble { t } else if bad > 0 { format!("{bad} files can't be read") } else { String::new() };
        ui.text(b, sx, h - ch - 6, pal::SHADE, pal::FACE, &s.chars().take(((SIDE - 12) / cw) as usize).collect::<String>());
        if self.form.is_some() {
            self.draw_form();
        }
        let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
    }
}
