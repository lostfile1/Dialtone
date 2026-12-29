//! dtpanel - the Dialtone panel: Dial menu, window buttons, notices and a
//! clock.
//! The session lasts as long as the panel does; "Log Out" simply exits.

mod notices;

use dtlaunch::{Picture, Shortcut};
use dtui::{pal, Res, Ui, PANEL_H};
use std::collections::HashMap;
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const BEFORE: [(&str, &str); 9] = [
    ("World Browser", "dtworld"),
    ("Mail", "dtmail"),
    ("Calendar", "dtcal"),
    ("Files", "dtfiles"),
    ("Notepad", "dtnote"),
    ("Paint", "dtpaint"),
    ("Furniture Maker", "dtfurn"),
    ("Terminal", "!terminal"),
    ("", ""),
];
const AFTER: [(&str, &str); 6] = [("Add a Shortcut...", "dtapps"), ("", ""), ("Look & Settings", "dtsettings"), ("Welcome Tour", "dtworld --tour"), ("", ""), ("Log Out", "!quit")];

fn icon_of(command: &str) -> String {
    match command {
        "dtworld --tour" => "@book".into(),
        "!terminal" => "@terminal".into(),
        "!quit" => "@key".into(),
        _ => dtui::OURS.iter().find(|o| o.0 == command).map_or(String::new(), |o| format!("@{}", o.1)),
    }
}

/// The Dial menu: our own programs, then the user's shortcuts, as many as
/// fit on the screen.
fn menu_items(sh: i32) -> Vec<Shortcut> {
    let own = |v: &[(&str, &str)]| v.iter().map(|(a, b)| Shortcut { name: a.to_string(), command: b.to_string(), icon: icon_of(b), ..Shortcut::default() }).collect::<Vec<_>>();
    let mut m = own(&BEFORE);
    let room = ((sh - PANEL_H as i32 - 8 - 3 * 8) / ITEM_H - 10).max(0) as usize;
    m.extend(dtlaunch::load().into_iter().filter(|s| s.menu).take(room));
    m.extend(own(&AFTER));
    m
}

fn menu_h(m: &[Shortcut]) -> i32 {
    m.iter().map(|m| if m.name.is_empty() { 8 } else { ITEM_H }).sum::<i32>() + 8
}
/// The menu opens away from the edge that the panel is at.
fn menu_y(ui: &Ui, mh: i32) -> i32 {
    if ui.theme.top { PANEL_H as i32 } else { ui.sh as i32 - PANEL_H as i32 - mh }
}
const DIAL_W: i32 = 78;
const CLOCK_W: i32 = 70;
/// with the day beside it
const DATE_W: i32 = 150;
const ITEM_H: i32 = 26;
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
    items: Vec<Shortcut>,
    /// pictures read so far
    pics: HashMap<String, Picture>,
    notices: notices::Notices,
    a_notices: Atom,
    tasks: Vec<Task>,
    active: Window,
    hidden: Vec<Window>,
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
    let (sw, sh) = (ui.sw, ui.sh);
    let mask = EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::VISIBILITY_CHANGE;
    let win = ui.window(0, if ui.theme.top { 0 } else { (sh - PANEL_H) as i16 }, sw, PANEL_H, pal::FACE, mask, true)?;
    let items = menu_items(sh as i32);
    let mh = menu_h(&items);
    let menu = ui.window(0, menu_y(&ui, mh) as i16, MENU_W as u16, mh as u16, pal::FACE, EventMask::EXPOSURE | EventMask::BUTTON_PRESS, true)?;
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
        a_minimize: ui.atom("_DT_MINIMIZE"),
        a_minimized: ui.atom("_DT_MINIMIZED"),
        a_reload: ui.atom("_DT_RELOAD"),
        a_notices: ui.atom(dtui::NOTICE_PROPERTY),
        notices: notices::Notices::new(&ui)?,
        pics: HashMap::new(),
        items,
        ui,
        win,
        menu,
        menu_open: false,
        tasks: vec![],
        active: 0,
        hidden: vec![],
        clock: String::new(),
    };
    p.refresh();
    p.draw();
    dtchime::play(dtchime::On::Login);
    p.ui.flush();
    loop {
        let mut dirty = false;
        while let Some(ev) = p.ui.conn.poll_for_event()? {
            match ev {
                Event::Expose(e) if e.count == 0 => {
                    if e.window == p.menu {
                        p.draw_menu()
                    } else if e.window == p.win {
                        dirty = true
                    } else {
                        p.draw_notices(e.window)
                    }
                }
                Event::PropertyNotify(e) if e.atom == p.a_reload => {
                    p.ui.theme = dtui::Theme::load();
                    p.notices.settings();
                    p.items = menu_items(p.ui.sh as i32);
                    let mh = menu_h(&p.items);
                    let _ = p.ui.conn.configure_window(p.menu, &ConfigureWindowAux::new().y(menu_y(&p.ui, mh)).height(mh as u32));
                    let _ = p.ui.conn.configure_window(p.win, &ConfigureWindowAux::new().y(if p.ui.theme.top { 0 } else { p.ui.sh as i32 - PANEL_H as i32 }));
                    p.stack_toasts();
                    p.redraw_toasts();
                    p.draw_menu();
                    dirty = true;
                }
                Event::PropertyNotify(e) if e.atom == p.a_notices && e.state == Property::NEW_VALUE => {
                    p.collect_notices();
                    dirty = true;
                }
                Event::PropertyNotify(e) if e.atom == p.a_list || e.atom == p.a_active || e.atom == p.a_minimized => {
                    p.refresh();
                    dirty = true;
                }
                Event::VisibilityNotify(e) if e.window == p.win && e.state != Visibility::UNOBSCURED && !p.ui.saver_on() => {
                    let _ = p.ui.conn.configure_window(p.win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
                }
                Event::ButtonPress(e) => {
                    if !p.click(e) {
                        return Ok(());
                    }
                    dirty = true;
                }
                _ => {}
            }
        }
        p.tick_notices();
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
    fn prop32(&self, win: Window, atom: Atom) -> Vec<u32> {
        self.ui.conn.get_property(false, win, atom, AtomEnum::WINDOW, 0, 1024).ok().and_then(|c| c.reply().ok()).and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default()
    }

    fn refresh(&mut self) {
        let get = |win: Window, prop: Atom, ty: Atom| {
            self.ui.conn.get_property(false, win, prop, ty, 0, 256).ok().and_then(|c| c.reply().ok()).map(|r| r.value).filter(|v| !v.is_empty())
        };
        let mut old = std::mem::take(&mut self.tasks);
        self.tasks = self
            .prop32(self.ui.root, self.a_list)
            .into_iter()
            .map(|win| {
                let raw = get(win, self.a_net_name, self.a_utf8).or_else(|| get(win, AtomEnum::WM_NAME.into(), AtomEnum::ANY.into())).unwrap_or_default();
                let had = old.iter_mut().find(|t| t.win == win).and_then(|t| t.icon.take());
                Task { win, title: String::from_utf8_lossy(&raw).into_owned(), icon: had.or_else(|| Picture::of_window(&self.ui, win)) }
            })
            .collect();
        self.active = self.prop32(self.ui.root, self.a_active).first().copied().unwrap_or(0);
        self.hidden = self.prop32(self.ui.root, self.a_minimized);
    }

    fn clock_w(&self) -> i32 {
        if self.ui.theme.date { DATE_W } else { CLOCK_W }
    }
    fn task_w(&self) -> i32 {
        let room = self.ui.sw as i32 - DIAL_W - self.clock_w() - BELL_W - 28;
        (room / self.tasks.len().max(1) as i32).min(190)
    }

    fn draw(&self) {
        let ui = &self.ui;
        let (w, h) = (ui.sw as i32, PANEL_H as i32);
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
        // window buttons
        let tw = self.task_w();
        for (i, t) in self.tasks.iter().enumerate() {
            let x = DIAL_W + 12 + i as i32 * tw;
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
            let s: String = t.title.chars().take(n).collect();
            let fg = if self.hidden.contains(&t.win) { pal::SHADE } else { pal::BLACK };
            ui.text(self.win, x + dx, (h - ui.ch as i32) / 2, fg, face, &s);
        }
        // a bell, and how many notices have not been looked at
        let bx = w - self.clock_w() - BELL_W - 8;
        let n = self.notices.unseen;
        let face = if n > 0 { ui.theme.accent } else { pal::FACE };
        ui.bevel(self.win, bx, 3, BELL_W, h - 6, !self.notices.list_open, face);
        let ink = if n > 0 { pal::BLACK } else { pal::SHADE };
        for (dx, dy, bw, bh) in [(5, 0, 2, 2), (3, 2, 6, 2), (2, 4, 8, 5), (0, 9, 12, 2), (5, 11, 2, 2)] {
            ui.fill(self.win, ink, bx + 7 + dx, 9 + dy, bw, bh);
        }
        if n > 0 {
            ui.text(self.win, bx + 23, (h - ui.ch as i32) / 2, pal::BLACK, face, &if n > 9 { "9+".to_string() } else { n.to_string() });
        }
        // clock
        ui.bevel(self.win, w - self.clock_w() - 4, 3, self.clock_w(), h - 6, false, pal::FACE);
        ui.text(self.win, w - self.clock_w() - 4 + (self.clock_w() - ui.text_w(&self.clock)) / 2, (h - ui.ch as i32) / 2, pal::BLACK, pal::FACE, &self.clock);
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
        for s in &self.items {
            let label = &s.name;
            if label.is_empty() {
                ui.fill(self.menu, pal::SHADE, 32, y + 3, MENU_W - 38, 1);
                ui.fill(self.menu, pal::LIGHT, 32, y + 4, MENU_W - 38, 1);
                y += 8;
            } else {
                if let Some(p) = self.pics.get(&s.icon) {
                    p.draw_small(ui, self.menu, 34, y + (ITEM_H - 16) / 2, pal::FACE, s);
                }
                ui.text(self.menu, 58, y + (ITEM_H - ui.ch as i32) / 2, pal::BLACK, pal::FACE, &label.chars().take(cols).collect::<String>());
                y += ITEM_H;
            }
        }
    }

    fn set_menu(&mut self, open: bool) {
        self.menu_open = open;
        if open {
            let _ = self.ui.conn.map_window(self.menu);
            let _ = self.ui.conn.configure_window(self.menu, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
            self.hold_mouse(self.menu);
        } else {
            let _ = self.ui.conn.ungrab_pointer(x11rb::CURRENT_TIME);
            let _ = self.ui.conn.unmap_window(self.menu);
        }
    }

    /// While a pop-up is open, clicks anywhere else come to it too, so it
    /// can close.
    fn hold_mouse(&self, win: Window) {
        let _ = self.ui.conn.grab_pointer(true, win, EventMask::BUTTON_PRESS, GrabMode::ASYNC, GrabMode::ASYNC, x11rb::NONE, x11rb::NONE, x11rb::CURRENT_TIME);
    }

    fn activate(&self, win: Window) {
        self.ask_wm(win, self.a_active, x11rb::CURRENT_TIME);
    }

    fn ask_wm(&self, win: Window, kind: Atom, time: u32) {
        let ev = ClientMessageEvent::new(32, win, kind, [2, time, 0, 0, 0]);
        let _ = self.ui.conn.send_event(false, self.ui.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
    }

    /// Returns false when the session should end.
    fn click(&mut self, e: ButtonPressEvent) -> bool {
        let (x, y) = (e.event_x as i32, e.event_y as i32);
        if self.click_notices(e.event, x, y) {
            return true;
        }
        if e.event == self.menu {
            if x < 0 || y < 0 || x >= MENU_W || y >= menu_h(&self.items) {
                self.set_menu(false);
                return true;
            }
            let mut top = 4;
            for s in self.items.clone() {
                let (label, cmd) = (s.name, s.command);
                let hgt = if label.is_empty() { 8 } else { ITEM_H };
                if y >= top && y < top + hgt && !label.is_empty() {
                    self.set_menu(false);
                    // the right button changes a shortcut of one's own
                    if e.detail == 3 && s.menu {
                        dtui::spawn(&format!("dtapps --edit {}", dtlaunch::quote(&cmd)));
                        break;
                    }
                    if cmd == "!quit" {
                        dtchime::play(dtchime::On::Logout);
                        return false;
                    }
                    dtui::spawn(&if cmd == "!terminal" { self.ui.theme.terminal() } else { cmd });
                    break;
                }
                top += hgt;
            }
            return true;
        }
        if x < DIAL_W + 8 {
            self.set_menu(!self.menu_open);
            return true;
        }
        self.set_menu(false);
        let bx = self.ui.sw as i32 - self.clock_w() - BELL_W - 8;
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
        let i = (x - DIAL_W - 12) / tw;
        if x >= DIAL_W + 12 && (i as usize) < self.tasks.len() {
            // clicking the window you're already in tucks it away
            let win = self.tasks[i as usize].win;
            let kind = if win == self.active && !self.hidden.contains(&win) { self.a_minimize } else { self.a_active };
            self.ask_wm(win, kind, e.time);
        }
        true
    }
}
