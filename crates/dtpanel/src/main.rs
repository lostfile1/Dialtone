//! dtpanel - the Dialtone panel: Dial menu, window buttons and a clock.
//! The session lasts as long as the panel does; "Log Out" simply exits.

use dtui::{pal, Res, Ui, PANEL_H};
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const MENU: [(&str, &str); 4] = [
    ("World Browser", "dtworld"),
    ("Terminal", "xterm -bg '#fbf8ee' -fg black || x-terminal-emulator"),
    ("", ""),
    ("Log Out", "!quit"),
];
const DIAL_W: i32 = 78;
const CLOCK_W: i32 = 70;
const ITEM_H: i32 = 26;
const MENU_W: i32 = 190;

struct Task {
    win: Window,
    title: String,
}

struct Panel {
    ui: Ui,
    win: Window,
    menu: Window,
    menu_open: bool,
    tasks: Vec<Task>,
    active: Window,
    clock: String,
    a_list: Atom,
    a_active: Atom,
    a_net_name: Atom,
    a_utf8: Atom,
}

fn clock() -> String {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
    }
}

fn spawn(cmd: &str) {
    let _ = std::process::Command::new("sh").arg("-c").arg(format!("({cmd}) >/dev/null 2>&1 &")).status();
}

fn main() -> Res<()> {
    // let menu entries find the other Dialtone programs next to this one
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        let path = std::env::var("PATH").unwrap_or_default();
        std::env::set_var("PATH", format!("{}:{path}", dir.display()));
    }
    let ui = Ui::new()?;
    let (sw, sh) = (ui.sw, ui.sh);
    let mask = EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::VISIBILITY_CHANGE;
    let win = ui.window(0, (sh - PANEL_H) as i16, sw, PANEL_H, pal::FACE, mask, true)?;
    let mh = MENU.iter().map(|m| if m.0.is_empty() { 8 } else { ITEM_H }).sum::<i32>() + 8;
    let menu = ui.window(0, (sh as i32 - PANEL_H as i32 - mh) as i16, MENU_W as u16, mh as u16, pal::FACE, EventMask::EXPOSURE | EventMask::BUTTON_PRESS, true)?;
    ui.conn.change_window_attributes(ui.root, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;
    ui.conn.map_window(win)?;
    let mut p = Panel {
        a_list: ui.atom("_NET_CLIENT_LIST"),
        a_active: ui.atom("_NET_ACTIVE_WINDOW"),
        a_net_name: ui.atom("_NET_WM_NAME"),
        a_utf8: ui.atom("UTF8_STRING"),
        ui,
        win,
        menu,
        menu_open: false,
        tasks: vec![],
        active: 0,
        clock: clock(),
    };
    p.refresh();
    p.draw();
    p.ui.flush();
    loop {
        let mut dirty = false;
        while let Some(ev) = p.ui.conn.poll_for_event()? {
            match ev {
                Event::Expose(e) if e.count == 0 => {
                    if e.window == p.menu { p.draw_menu() } else { dirty = true }
                }
                Event::PropertyNotify(e) if e.atom == p.a_list || e.atom == p.a_active => {
                    p.refresh();
                    dirty = true;
                }
                Event::VisibilityNotify(e) if e.window == p.win && e.state != Visibility::UNOBSCURED => {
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
        let now = clock();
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
        self.tasks = self
            .prop32(self.ui.root, self.a_list)
            .into_iter()
            .map(|win| {
                let raw = get(win, self.a_net_name, self.a_utf8).or_else(|| get(win, AtomEnum::WM_NAME.into(), AtomEnum::ANY.into())).unwrap_or_default();
                Task { win, title: String::from_utf8_lossy(&raw).into_owned() }
            })
            .collect();
        self.active = self.prop32(self.ui.root, self.a_active).first().copied().unwrap_or(0);
    }

    fn task_w(&self) -> i32 {
        let room = self.ui.sw as i32 - DIAL_W - CLOCK_W - 24;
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
                let col = [pal::TITLE, pal::TITLE2, pal::HOT][((r + c) % 3) as usize];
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
            let n = ((tw - 16) / ui.cw as i32).max(0) as usize;
            let s: String = t.title.chars().take(n).collect();
            ui.text(self.win, x + 6, (h - ui.ch as i32) / 2, pal::BLACK, face, &s);
        }
        // clock
        ui.bevel(self.win, w - CLOCK_W - 4, 3, CLOCK_W, h - 6, false, pal::FACE);
        ui.text(self.win, w - CLOCK_W - 4 + (CLOCK_W - ui.text_w(&self.clock)) / 2, (h - ui.ch as i32) / 2, pal::BLACK, pal::FACE, &self.clock);
    }

    fn draw_menu(&self) {
        let ui = &self.ui;
        let mh = MENU.iter().map(|m| if m.0.is_empty() { 8 } else { ITEM_H }).sum::<i32>() + 8;
        ui.bevel(self.menu, 0, 0, MENU_W, mh, true, pal::FACE);
        // side stripe
        ui.fill(self.menu, pal::TITLE, 4, 4, 22, mh - 8);
        ui.fill(self.menu, pal::TITLE2, 4, mh - 30, 22, 8);
        ui.fill(self.menu, pal::ACCENT, 4, mh - 18, 22, 6);
        ui.fill(self.menu, pal::HOT, 4, mh - 10, 22, 6);
        let mut y = 4;
        for (label, _) in MENU {
            if label.is_empty() {
                ui.fill(self.menu, pal::SHADE, 32, y + 3, MENU_W - 38, 1);
                ui.fill(self.menu, pal::LIGHT, 32, y + 4, MENU_W - 38, 1);
                y += 8;
            } else {
                ui.text(self.menu, 36, y + (ITEM_H - ui.ch as i32) / 2, pal::BLACK, pal::FACE, label);
                y += ITEM_H;
            }
        }
    }

    fn set_menu(&mut self, open: bool) {
        self.menu_open = open;
        if open {
            let _ = self.ui.conn.map_window(self.menu);
            let _ = self.ui.conn.configure_window(self.menu, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
        } else {
            let _ = self.ui.conn.unmap_window(self.menu);
        }
    }

    /// Returns false when the session should end.
    fn click(&mut self, e: ButtonPressEvent) -> bool {
        let (x, y) = (e.event_x as i32, e.event_y as i32);
        if e.event == self.menu {
            let mut top = 4;
            for (label, cmd) in MENU {
                let hgt = if label.is_empty() { 8 } else { ITEM_H };
                if y >= top && y < top + hgt && !label.is_empty() {
                    self.set_menu(false);
                    if cmd == "!quit" {
                        return false;
                    }
                    spawn(cmd);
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
        let tw = self.task_w();
        let i = (x - DIAL_W - 12) / tw;
        if x >= DIAL_W + 12 && (i as usize) < self.tasks.len() {
            let ev = ClientMessageEvent::new(32, self.tasks[i as usize].win, self.a_active, [2, e.time, 0, 0, 0]);
            let _ = self.ui.conn.send_event(false, self.ui.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
        }
        true
    }
}
