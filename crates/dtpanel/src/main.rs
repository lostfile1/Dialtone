//! dtpanel - the Dialtone panel: Dial menu, window buttons, notices and a
//! clock.
//! The session lasts as long as the panel does; "Log Out" simply exits.

mod apps;
mod items;
mod notices;
mod side;
mod sound;
mod system;

use notices::To;

use dtlaunch::{Picture, Shortcut};
use dtui::{pal, Res, Ui, PANEL_H};
use std::collections::HashMap;
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const BEFORE: [(&str, &str); 19] = [
    ("World Browser", "dtworld"),
    ("Chat", "dtchat"),
    ("Mail", "dtmail"),
    ("Contacts", "dtpeople"),
    ("Calendar", "dtcal"),
    ("Files", "dtfiles"),
    ("Storage", "dtfiles --storage"),
    ("Notepad", "dtnote"),
    ("Paint", "dtpaint"),
    ("Music", "dttunes"),
    ("Furniture Maker", "dtfurn"),
    ("Terminal", "!terminal"),
    ("Calculator", "dtcalc"),
    ("System Monitor", "dttop"),
    ("Clipboard", "dtclip"),
    ("Screen Recorder", "dtrec"),
    ("Sound Recorder", "dtmemo"),
    ("Clock", "dtclock"),
    ("", ""),
];
const AFTER: [(&str, &str); 8] = [("Add Shortcut...", "dtapps"), ("", ""), ("Look & Settings", "dtsettings"), ("Welcome Tour", "dtworld --tour"), ("Update...", "dtupdate"), ("", ""), ("Log Out", "!quit"), ("Shut Down...", "!leave")];

fn icon_of(command: &str) -> String {
    match command {
        "dtworld --tour" => "@book".into(),
        "!terminal" => "@terminal".into(),
        "!quit" => "@key".into(),
        "!leave" => "@power".into(),
        _ => dtui::OURS.iter().find(|o| o.0 == command).map_or(String::new(), |o| format!("@{}", o.1)),
    }
}

/// The Dial menu: our own programs, then the user's shortcuts, as many as
/// fit on the screen. On a low screen some of ours give way too: the search
/// on the Windows key still finds them.
fn menu_items(sh: i32) -> Vec<Shortcut> {
    let own = |v: &[(&str, &str)]| v.iter().map(|(a, b)| Shortcut { name: a.to_string(), command: b.to_string(), icon: icon_of(b), ..Shortcut::default() }).collect::<Vec<_>>();
    let mut m = own(&BEFORE);
    let after = if system::in_a_window() { &AFTER[..7] } else { &AFTER[..] };
    let ours = BEFORE.iter().chain(after).filter(|x| !x.0.is_empty()).count() as i32;
    let rows = (sh - PANEL_H as i32 - 8 - 3 * 8) / ITEM_H;
    for out in ["dtclip", "dtfurn", "dtmemo", "dttop", "dtcalc"].iter().take((ours - rows).max(0) as usize) {
        m.retain(|s| s.command != *out);
    }
    let room = (rows - ours).max(0) as usize;
    m.extend(dtlaunch::load().into_iter().filter(|s| s.menu).take(room));
    m.extend(own(after));
    m
}

fn menu_h(m: &[Shortcut]) -> i32 {
    m.iter().map(|m| if m.name.is_empty() { 8 } else { ITEM_H }).sum::<i32>() + 8
}
/// The menu opens away from the edge that the panel is at.
fn menu_y(ui: &Ui, mh: i32) -> i32 {
    let m = ui.main();
    if ui.theme.top { m.y + PANEL_H as i32 } else { m.bottom() - PANEL_H as i32 - mh }
}
fn panel_y(ui: &Ui) -> i32 {
    if ui.theme.top { ui.main().y } else { ui.main().bottom() - PANEL_H as i32 }
}
const DIAL_W: i32 = 78;
const CLOCK_W: i32 = 70;
/// one of the little screens that stand for desktops
const DESK_W: i32 = 22;
/// with the day beside it
const DATE_W: i32 = 150;
const ITEM_H: i32 = 24;
const MENU_W: i32 = 224;
/// the notice counter, beside the clock
const BELL_W: i32 = 44;

struct Task {
    win: Window,
    title: String,
    icon: Option<Picture>,
}

struct Panel {
    ui: Ui,
    win: Window,
    menu: Window,
    menu_open: bool,
    /// the row under the mouse, or reached with the arrows
    hot: Option<usize>,
    items: Vec<Shortcut>,
    /// pictures read so far
    pics: HashMap<String, Picture>,
    notices: notices::Notices,
    side: side::Side,
    /// something has the whole of our screen
    full: bool,
    a_notices: Atom,
    tasks: Vec<Task>,
    active: Window,
    hidden: Vec<Window>,
    /// how many desktops, which one is up, and those that have windows
    desks: usize,
    desk: usize,
    busy: Vec<usize>,
    a_desks: Atom,
    a_desk: Atom,
    a_wm_desk: Atom,
    clock: String,
    a_minimize: Atom,
    a_minimized: Atom,
    a_reload: Atom,
    a_list: Atom,
    a_active: Atom,
    a_net_name: Atom,
    a_utf8: Atom,
}

fn clock(h24: bool, date: bool) -> String {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        let time = if h24 {
            format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
        } else {
            format!("{}:{:02} {}", (tm.tm_hour + 11) % 12 + 1, tm.tm_min, if tm.tm_hour < 12 { "am" } else { "pm" })
        };
        if date {
            let day = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][tm.tm_wday.clamp(0, 6) as usize];
            format!("{day} {}  {time}", tm.tm_mday)
        } else {
            time
        }
    }
}

fn main() -> Res<()> {
    dtui::add_own_dir_to_path();
    let ui = Ui::new()?;
    let on = ui.main();
    ui.watch_screens();
    let mask = EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::VISIBILITY_CHANGE;
    let win = ui.window(on.x as i16, panel_y(&ui) as i16, on.w as u16, PANEL_H, pal::FACE, mask, true)?;
    let items = menu_items(on.h);
    let mh = menu_h(&items);
    let menu = ui.window(on.x as i16, menu_y(&ui, mh) as i16, MENU_W as u16, mh as u16, pal::FACE, EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::POINTER_MOTION | EventMask::KEY_PRESS, true)?;
    let keys = ui.keymap()?;
    let again = dtui::began_again();
    let close = ui.atom(dtui::CLOSE_MENUS);
    ui.conn.change_window_attributes(ui.root, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;
    ui.conn.map_window(win)?;
    // this is how programs know there is someone to take notices
    ui.conn.set_selection_owner(win, ui.atom(dtui::PANEL_SELECTION), x11rb::CURRENT_TIME)?;
    let _ = ui.conn.delete_property(ui.root, ui.atom(dtui::NOTICE_PROPERTY));
    let mut p = Panel {
        a_list: ui.atom("_NET_CLIENT_LIST"),
        a_active: ui.atom("_NET_ACTIVE_WINDOW"),
        a_net_name: ui.atom("_NET_WM_NAME"),
        a_utf8: ui.atom("UTF8_STRING"),
        a_desks: ui.atom("_NET_NUMBER_OF_DESKTOPS"),
        a_desk: ui.atom("_NET_CURRENT_DESKTOP"),
        a_wm_desk: ui.atom("_NET_WM_DESKTOP"),
        desks: 1,
        desk: 0,
        busy: vec![],
        a_minimize: ui.atom("_DT_MINIMIZE"),
        a_minimized: ui.atom("_DT_MINIMIZED"),
        a_reload: ui.atom("_DT_RELOAD"),
        a_notices: ui.atom(dtui::NOTICE_PROPERTY),
        notices: notices::Notices::new(&ui)?,
        side: side::Side::new(&ui, again, &keys)?,
        full: ui.full_on(),
        pics: HashMap::new(),
        items,
        ui,
        win,
        menu,
        menu_open: false,
        hot: None,
        tasks: vec![],
        active: 0,
        hidden: vec![],
        clock: String::new(),
    };
    let a_full = p.ui.atom(dtui::FULL_ON);
    p.refresh();
    p.draw();
    if !again {
        dtchime::play(dtchime::On::Login);
    }
    p.ui.flush();
    loop {
        let mut dirty = false;
        while let Some(ev) = p.ui.conn.poll_for_event()? {
            if p.ui.screens_changed(&ev) {
                p.settle();
                dirty = true;
            }
            match ev {
                Event::Expose(e) if e.count == 0 => {
                    if e.window == p.menu {
                        p.draw_menu()
                    } else if e.window == p.side.pop_win {
                        p.draw_pop()
                    } else if p.draw_level(e.window) {
                        // done
                    } else if e.window == p.win {
                        dirty = true
                    } else {
                        p.draw_notices(e.window)
                    }
                }
                Event::PropertyNotify(e) if e.atom == p.a_reload => {
                    p.ui.theme = dtui::Theme::load();
                    p.notices.settings();
                    p.settle();
                    dirty = true;
                }
                Event::PropertyNotify(e) if e.atom == close => {
                    p.set_menu(false);
                    p.show_list(false);
                    p.close_pop();
                    dirty = true;
                }
                Event::PropertyNotify(e) if e.atom == a_full => {
                    p.full = p.ui.full_on();
                    if !p.full && !p.ui.saver_on() {
                        let _ = p.ui.conn.configure_window(p.win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
                    }
                }
                Event::ClientMessage(e) if e.window == p.win => dirty |= p.dock(&e),
                Event::PropertyNotify(e) if e.window != p.ui.root => dirty |= p.look_docked(e.window, e.atom),
                Event::DestroyNotify(e) => dirty |= p.undock(e.window),
                Event::ReparentNotify(e) if e.parent != p.win => dirty |= p.undock(e.window),
                Event::ConfigureNotify(e) => p.hold_size(&e),
                Event::PropertyNotify(e) if e.atom == p.a_notices && e.state == Property::NEW_VALUE => {
                    p.collect_notices();
                    dirty = true;
                }
                Event::PropertyNotify(e) if e.atom == p.a_list || e.atom == p.a_active || e.atom == p.a_minimized || e.atom == p.a_desk || e.atom == p.a_desks => {
                    p.refresh();
                    dirty = true;
                }
                Event::VisibilityNotify(e) if e.window == p.win && e.state != Visibility::UNOBSCURED && !p.full && !p.ui.saver_on() => {
                    let _ = p.ui.conn.configure_window(p.win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
                }
                Event::ButtonPress(e) => {
                    if !p.click(e) {
                        return Ok(());
                    }
                    dirty = true;
                }
                Event::MotionNotify(e) if e.event == p.menu => {
                    let row = p.row_at(e.event_x as i32, e.event_y as i32);
                    p.point_at(row);
                }
                Event::MotionNotify(e) if e.event == p.side.pop_win => p.move_pop(e.event_x as i32, e.event_y as i32, u16::from(e.state) & 0x100 != 0),
                Event::ButtonRelease(_) => p.let_go(),
                Event::KeyPress(e) if p.special_key(e.detail) => dirty = true,
                // a menu that is open can be in the picture
                Event::KeyPress(e) if Some(e.detail) == p.side.print => dtui::spawn("dtshot"),
                Event::KeyPress(e) if p.side.pop.is_some() => p.pop_key(keys.lookup(e.detail, e.state.into())),
                Event::KeyPress(e) => {
                    match keys.lookup(e.detail, e.state.into()) {
                        dtui::Key::Escape if p.menu_open => p.set_menu(false),
                        dtui::Key::Escape if p.notices.list_open => p.show_list(false),
                        dtui::Key::Down if p.menu_open => p.point_at(p.step(1)),
                        dtui::Key::Up if p.menu_open => p.point_at(p.step(-1)),
                        dtui::Key::Enter if p.menu_open => {
                            if let Some(i) = p.hot {
                                if !p.pick(i, false) {
                                    return Ok(());
                                }
                            }
                        }
                        // the window manager doesn't hear keys while a menu has them
                        dtui::Key::Char('l' | 'L') if u16::from(e.state) & 0xc == 0xc => {
                            p.set_menu(false);
                            p.show_list(false);
                            dtui::spawn("dtsaver --lock");
                        }
                        _ => {}
                    }
                    dirty = true;
                }
                _ => {}
            }
        }
        p.tick_notices();
        dirty |= p.tick_side() | p.hear_apps();
        let now = clock(p.ui.theme.clock24, p.ui.theme.date);
        if now != p.clock {
            p.clock = now;
            dirty = true;
        }
        if dirty {
            p.draw();
        }
        p.ui.flush();
        std::thread::sleep(Duration::from_millis(60));
    }
}

impl Panel {
    /// The settings or the screens changed: go where we belong.
    fn settle(&mut self) {
        if self.ui.other_size() {
            dtui::begin_again(&[]);
        }
        let on = self.ui.main();
        self.items = menu_items(on.h);
        let mh = menu_h(&self.items);
        let _ = self.ui.conn.configure_window(self.menu, &ConfigureWindowAux::new().x(on.x).y(menu_y(&self.ui, mh)).height(mh as u32));
        let _ = self.ui.conn.configure_window(self.win, &ConfigureWindowAux::new().x(on.x).y(panel_y(&self.ui)).width(on.w as u32));
        // icons that have a window show our colour behind them
        let _ = self.ui.conn.change_window_attributes(self.win, &ChangeWindowAttributesAux::new().background_pixel(self.ui.theme.show(pal::FACE)));
        for w in &self.side.docked {
            let _ = self.ui.conn.clear_area(true, *w, 0, 0, 0, 0);
        }
        self.stack_toasts();
        self.redraw_toasts();
        self.draw_menu();
    }

    fn prop32(&self, win: Window, atom: Atom) -> Vec<u32> {
        self.ui.conn.get_property(false, win, atom, AtomEnum::ANY, 0, 1024).ok().and_then(|c| c.reply().ok()).and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default()
    }

    fn refresh(&mut self) {
        let get = |win: Window, prop: Atom, ty: Atom| {
            self.ui.conn.get_property(false, win, prop, ty, 0, 256).ok().and_then(|c| c.reply().ok()).map(|r| r.value).filter(|v| !v.is_empty())
        };
        let one = |a: Atom| self.prop32(self.ui.root, a).first().copied().unwrap_or(0) as usize;
        (self.desks, self.desk) = (one(self.a_desks).clamp(1, 9), one(self.a_desk));
        let mut busy = vec![];
        let mut old = std::mem::take(&mut self.tasks);
        self.tasks = self
            .prop32(self.ui.root, self.a_list)
            .into_iter()
            .filter(|win| match self.prop32(*win, self.a_wm_desk).first() {
                Some(&d) if d != u32::MAX => {
                    busy.push(d as usize);
                    d as usize == self.desk
                }
                _ => true,
            })
            .map(|win| {
                let raw = get(win, self.a_net_name, self.a_utf8).or_else(|| get(win, AtomEnum::WM_NAME.into(), AtomEnum::ANY.into())).unwrap_or_default();
                let title = String::from_utf8_lossy(&raw).into_owned();
                // a new window can get the number of one that has gone
                let had = old.iter_mut().find(|t| t.win == win && t.title == title).and_then(|t| t.icon.take());
                Task { win, title, icon: had.or_else(|| Picture::of_window(&self.ui, win)) }
            })
            .collect();
        self.busy = busy;
        self.active = self.prop32(self.ui.root, self.a_active).first().copied().unwrap_or(0);
        self.hidden = self.prop32(self.ui.root, self.a_minimized);
    }

    fn clock_w(&self) -> i32 {
        if self.ui.theme.date { DATE_W } else { CLOCK_W }
    }
    /// Where the window buttons begin: after the little screens, if there
    /// is room for those.
    fn tasks_x(&self) -> i32 {
        DIAL_W + 12 + if self.shows_desks() { self.desks as i32 * DESK_W + 8 } else { 0 }
    }
    fn shows_desks(&self) -> bool {
        self.desks > 1 && self.ui.main().w >= 760
    }
    fn draw_desks(&self) {
        let (ui, h) = (&self.ui, PANEL_H as i32);
        for d in 0..self.desks {
            let x = DIAL_W + 10 + d as i32 * DESK_W;
            let on = d == self.desk;
            let face = if on { ui.theme.title } else { pal::FACE };
            ui.bevel(self.win, x, 5, DESK_W - 2, h - 10, !on, face);
            let n = (d + 1).to_string();
            ui.text(self.win, x + (DESK_W - 2 - ui.text_w(&n)) / 2, (h - ui.ch as i32) / 2, if on { pal::WHITE } else if self.busy.contains(&d) { pal::BLACK } else { pal::SHADE }, face, &n);
            if self.busy.contains(&d) {
                ui.fill(self.win, if on { ui.theme.accent } else { ui.theme.title2 }, x + 4, h - 9, DESK_W - 10, 2);
            }
        }
    }
    fn task_w(&self) -> i32 {
        let room = self.parts().last().map_or(0, |p| p.1) - self.tasks_x() - 6;
        (room / self.tasks.len().max(1) as i32).min(190)
    }

    fn draw(&self) {
        let ui = &self.ui;
        let (w, h) = (ui.main().w, PANEL_H as i32);
        ui.bevel(self.win, 0, 0, w, h, true, pal::FACE);
        // Dial button with a little keypad icon
        ui.bevel(self.win, 4, 3, DIAL_W, h - 6, !self.menu_open, pal::FACE);
        for r in 0..3 {
            for c in 0..3 {
                let col = [ui.theme.title, ui.theme.title2, pal::HOT][((r + c) % 3) as usize];
                ui.fill(self.win, col, 11 + c * 5, 8 + r * 5, 4, 4);
            }
        }
        ui.text(self.win, 32, (h - ui.ch as i32) / 2, pal::BLACK, pal::FACE, "Dial");
        if self.shows_desks() {
            self.draw_desks();
        }
        // window buttons
        let tw = self.task_w();
        for (i, t) in self.tasks.iter().enumerate() {
            let x = self.tasks_x() + i as i32 * tw;
            let on = t.win == self.active;
            let face = if on { pal::PAPER } else { pal::FACE };
            ui.bevel(self.win, x, 3, tw - 4, h - 6, !on, face);
            // a picture first, while there is room for a few letters too
            let pic = t.icon.as_ref().filter(|_| tw > 60);
            if let Some(p) = pic {
                p.draw_small(ui, self.win, x + 6, (h - 16) / 2, face, &Shortcut::default());
            }
            let dx = if pic.is_some() { 27 } else { 6 };
            let n = ((tw - 10 - dx) / ui.cw as i32).max(0) as usize;
            let s = Ui::cut(&t.title, n);
            let fg = if self.hidden.contains(&t.win) { pal::SHADE } else { pal::BLACK };
            ui.text(self.win, x + dx, (h - ui.ch as i32) / 2, fg, face, &s);
        }
        self.draw_parts();
        // a bell, and how many notices have not been looked at
        let bx = w - self.clock_w() - BELL_W - 8;
        let n = self.notices.unseen;
        let face = if n > 0 { ui.theme.accent } else { pal::FACE };
        ui.bevel(self.win, bx, 3, BELL_W, h - 6, !self.notices.list_open, face);
        let ink = ui.theme.words(if n > 0 { pal::BLACK } else { pal::SHADE }, face).0;
        for (dx, dy, bw, bh) in [(5, 0, 2, 2), (3, 2, 6, 2), (2, 4, 8, 5), (0, 9, 12, 2), (5, 11, 2, 2)] {
            ui.fill(self.win, ink, bx + if n > 0 { 7 } else { (BELL_W - 12) / 2 } + dx, 9 + dy, bw, bh);
        }
        if n > 0 {
            ui.text(self.win, bx + 23, (h - ui.ch as i32) / 2, pal::BLACK, face, &if n > 9 { "9+".to_string() } else { n.to_string() });
        }
        // clock
        ui.bevel(self.win, w - self.clock_w() - 4, 3, self.clock_w(), h - 6, false, pal::FACE);
        ui.text(self.win, w - self.clock_w() - 4 + (self.clock_w() - ui.text_w(&self.clock)) / 2, (h - ui.ch as i32) / 2, pal::BLACK, pal::FACE, &self.clock);
    }

    /// The row of the menu at some height.
    fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        let mut top = 4;
        for (i, s) in self.items.iter().enumerate() {
            let h = if s.name.is_empty() { 8 } else { ITEM_H };
            if (0..MENU_W).contains(&x) && y >= top && y < top + h {
                return (!s.name.is_empty()).then_some(i);
            }
            top += h;
        }
        None
    }
    fn point_at(&mut self, row: Option<usize>) {
        if self.menu_open && row != self.hot {
            self.hot = row;
            self.draw_menu();
        }
    }
    /// The next row that is not a line between two groups.
    fn step(&self, by: isize) -> Option<usize> {
        let n = self.items.len() as isize;
        let mut i = self.hot.map_or(if by > 0 { -1 } else { n }, |i| i as isize);
        for _ in 0..n {
            i = (i + by).rem_euclid(n);
            if !self.items[i as usize].name.is_empty() {
                return Some(i as usize);
            }
        }
        None
    }

    fn draw_menu(&mut self) {
        // read from disk the first time the menu is looked at
        for s in &self.items {
            self.pics.entry(s.icon.clone()).or_insert_with(|| Picture::of(s));
        }
        let ui = &self.ui;
        let mh = menu_h(&self.items);
        let cols = ((MENU_W - 66) / ui.cw as i32) as usize;
        ui.bevel(self.menu, 0, 0, MENU_W, mh, true, pal::FACE);
        // side stripe
        ui.fill(self.menu, ui.theme.title, 4, 4, 22, mh - 8);
        ui.fill(self.menu, ui.theme.title2, 4, mh - 30, 22, 8);
        ui.fill(self.menu, ui.theme.accent, 4, mh - 18, 22, 6);
        ui.fill(self.menu, pal::HOT, 4, mh - 10, 22, 6);
        let mut y = 4;
        for (i, s) in self.items.iter().enumerate() {
            let label = &s.name;
            if label.is_empty() {
                ui.fill(self.menu, pal::SHADE, 32, y + 3, MENU_W - 38, 1);
                ui.fill(self.menu, pal::LIGHT, 32, y + 4, MENU_W - 38, 1);
                y += 8;
            } else {
                let (fg, bg) = if self.hot == Some(i) { (pal::WHITE, pal::TITLE) } else { (pal::BLACK, pal::FACE) };
                ui.fill(self.menu, bg, 28, y, MENU_W - 31, ITEM_H);
                if let Some(p) = self.pics.get(&s.icon) {
                    p.draw_small(ui, self.menu, 34, y + (ITEM_H - 16) / 2, bg, s);
                }
                ui.text(self.menu, 58, y + (ITEM_H - ui.ch as i32) / 2, fg, bg, &Ui::cut(label, cols));
                y += ITEM_H;
            }
        }
    }

    fn set_menu(&mut self, open: bool) {
        self.menu_open = open;
        self.hot = None;
        if open {
            let _ = self.ui.conn.map_window(self.menu);
            let _ = self.ui.conn.configure_window(self.menu, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
            self.hold_mouse(self.menu);
            self.ui.hold_keys(self.menu, true);
        } else {
            self.ui.hold_keys(self.menu, false);
            let _ = self.ui.conn.ungrab_pointer(x11rb::CURRENT_TIME);
            let _ = self.ui.conn.unmap_window(self.menu);
        }
    }

    /// While a pop-up is open, clicks anywhere else come to it too, so it
    /// can close.
    fn hold_mouse(&self, win: Window) {
        let _ = self.ui.conn.grab_pointer(true, win, EventMask::BUTTON_PRESS | EventMask::POINTER_MOTION, GrabMode::ASYNC, GrabMode::ASYNC, x11rb::NONE, x11rb::NONE, x11rb::CURRENT_TIME);
    }

    fn activate(&self, win: Window) {
        self.ask_wm(win, self.a_active, x11rb::CURRENT_TIME);
    }

    fn ask_desk(&self, to: usize) {
        let ev = ClientMessageEvent::new(32, self.ui.root, self.a_desk, [to as u32, x11rb::CURRENT_TIME, 0, 0, 0]);
        let _ = self.ui.conn.send_event(false, self.ui.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
    }
    fn ask_wm(&self, win: Window, kind: Atom, time: u32) {
        let ev = ClientMessageEvent::new(32, win, kind, [2, time, 0, 0, 0]);
        let _ = self.ui.conn.send_event(false, self.ui.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
    }

    /// Do what a row of the menu says. False when the session should end.
    fn pick(&mut self, i: usize, right: bool) -> bool {
        self.set_menu(false);
        let s = &self.items[i];
        // the right button changes a shortcut of one's own
        if right && s.menu {
            dtui::spawn(&format!("dtapps --edit {}", dtlaunch::quote(&s.command)));
        } else if s.command == "!leave" {
            self.show_pop(side::Pop::Leave);
        } else if s.command == "!quit" {
            dtchime::play(dtchime::On::Logout);
            return false;
        } else {
            dtui::spawn(&if s.command == "!terminal" { self.ui.theme.terminal() } else { s.command.clone() });
        }
        true
    }

    /// Returns false when the session should end.
    fn click(&mut self, e: ButtonPressEvent) -> bool {
        let (x, y) = (e.event_x as i32, e.event_y as i32);
        if self.click_notices(e.event, x, y) {
            return true;
        }
        if e.event == self.side.pop_win {
            self.click_pop(x, y, e.detail);
            return true;
        }
        if e.event == self.menu {
            if x < 0 || y < 0 || x >= MENU_W || y >= menu_h(&self.items) {
                self.set_menu(false);
                return true;
            }
            if let Some(i) = self.row_at(x, y) {
                return self.pick(i, e.detail == 3);
            }
            return true;
        }
        if self.press_part(&e) {
            return true;
        }
        if self.shows_desks() && (DIAL_W + 8..self.tasks_x() - 4).contains(&x) {
            let to = match e.detail {
                4 => (self.desk + self.desks - 1) % self.desks,
                5 => (self.desk + 1) % self.desks,
                _ => ((x - DIAL_W - 10).max(0) / DESK_W) as usize,
            };
            self.set_menu(false);
            self.ask_desk(to.min(self.desks - 1));
            return true;
        }
        if matches!(e.detail, 4 | 5) {
            return true;
        }
        if x < DIAL_W + 8 {
            self.set_menu(!self.menu_open);
            return true;
        }
        self.set_menu(false);
        let bx = self.ui.main().w - self.clock_w() - BELL_W - 8;
        if x >= bx {
            if x < bx + BELL_W || self.notices.list_open {
                self.show_list(!self.notices.list_open);
            } else {
                self.open_calendar();
            }
            return true;
        }
        if self.notices.list_open {
            self.show_list(false);
        }
        let tw = self.task_w();
        let i = (x - self.tasks_x()) / tw;
        if x >= self.tasks_x() && (i as usize) < self.tasks.len() {
            // clicking the window you're already in tucks it away
            let win = self.tasks[i as usize].win;
            let kind = if win == self.active && !self.hidden.contains(&win) { self.a_minimize } else { self.a_active };
            self.ask_wm(win, kind, e.time);
        }
        true
    }
}
