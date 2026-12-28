//! dtdesk - the icons on the Dialtone desktop.
//!
//! Double-click opens, dragging moves, the right button has the rest.
//! Right-click the empty desktop to add more.

use dtlaunch::{Picture, Shortcut, ICON_H, ICON_W};
use dtui::{pal, Res, Theme, Ui};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

struct Icon {
    win: Window,
    pic: Picture,
    /// which entry of the shortcut list this is
    i: usize,
}

struct Menu {
    win: Window,
    items: Vec<String>,
    /// the shortcut it is about, or None for the desktop itself
    about: Option<usize>,
}

struct Desk {
    ui: Ui,
    all: Vec<Shortcut>,
    icons: Vec<Icon>,
    sel: Option<usize>,
    /// icon index, grab offset, whether it has moved
    drag: Option<(usize, i32, i32, bool)>,
    last: (u32, usize),
    menu: Option<Menu>,
}

const MENU_W: i32 = 220;

fn main() -> Res<()> {
    dtui::add_own_dir_to_path();
    let ui = Ui::new()?;
    let reload = ui.atom("_DT_RELOAD");
    // another window manager may keep clicks on the desktop for itself
    let both = EventMask::PROPERTY_CHANGE | EventMask::BUTTON_PRESS;
    if ui.conn.change_window_attributes(ui.root, &ChangeWindowAttributesAux::new().event_mask(both))?.check().is_err() {
        ui.conn.change_window_attributes(ui.root, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;
    }
    let mut d = Desk { ui, all: vec![], icons: vec![], sel: None, drag: None, last: (0, usize::MAX), menu: None };
    d.reload();
    loop {
        d.ui.flush();
        match d.ui.conn.wait_for_event()? {
            Event::PropertyNotify(e) if e.atom == reload => {
                d.ui.theme = Theme::load();
                d.reload();
            }
            Event::Expose(e) if e.count == 0 => {
                if d.menu.as_ref().is_some_and(|m| m.win == e.window) {
                    d.draw_menu(None);
                } else if let Some(k) = d.icons.iter().position(|i| i.win == e.window) {
                    d.draw(k);
                }
            }
            Event::ButtonPress(e) => d.press(e),
            Event::MotionNotify(e) => d.motion(e),
            Event::ButtonRelease(_) => d.release(),
            _ => {}
        }
    }
}

impl Desk {
    fn reload(&mut self) {
        self.close_menu();
        for i in self.icons.drain(..) {
            let _ = self.ui.conn.destroy_window(i.win);
        }
        self.drag = None;
        self.sel = None;
        self.all = dtlaunch::load();
        let (sw, sh) = (self.ui.sw as i32, self.ui.sh as i32 - dtui::PANEL_H as i32);
        for (i, s) in self.all.iter().enumerate() {
            let Some((x, y)) = s.at else { continue };
            // keep them reachable if the screen got smaller
            let (x, y) = (x.clamp(0, (sw - ICON_W).max(0)), y.clamp(0, (sh - ICON_H).max(0)));
            let mask = EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::BUTTON1_MOTION;
            let Ok(win) = self.ui.window(x as i16, y as i16, ICON_W as u16, ICON_H as u16, self.ui.theme.desk, mask, true) else { continue };
            let c = &self.ui.conn;
            let _ = c.configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::BELOW));
            let _ = c.map_window(win);
            self.icons.push(Icon { win, pic: Picture::of(s), i });
        }
    }

    fn draw(&self, k: usize) {
        let ui = &self.ui;
        let icon = &self.icons[k];
        let s = &self.all[icon.i];
        let bg = ui.theme.desk;
        ui.fill(icon.win, bg, 0, 0, ICON_W, ICON_H);
        icon.pic.draw(ui, icon.win, (ICON_W - 32) / 2, 4, bg, s);
        let cols = ((ICON_W - 4) / ui.cw as i32).max(4) as usize;
        let mut lines = dtui::wrap(&s.name, cols);
        if lines.len() > 2 {
            lines.truncate(2);
            let cut: String = lines[1].chars().take(cols - 2).collect();
            lines[1] = format!("{cut}..");
        }
        let (fg, tbg) = if self.sel == Some(icon.i) { (pal::WHITE, ui.theme.title) } else { (pal::WHITE, bg) };
        for (n, l) in lines.iter().enumerate() {
            ui.text(icon.win, (ICON_W - ui.text_w(l)) / 2, 41 + n as i32 * (ui.ch as i32 + 1), fg, tbg, l);
        }
    }

    fn select(&mut self, i: Option<usize>) {
        self.sel = i;
        for k in 0..self.icons.len() {
            self.draw(k);
        }
    }

    // ---- the right-button menu ----
    fn row_h(&self) -> i32 {
        self.ui.ch as i32 + 10
    }

    fn open_menu(&mut self, x: i32, y: i32, about: Option<usize>) {
        self.close_menu();
        let items: Vec<String> = match about {
            Some(i) => vec!["Open".into(), if self.all[i].menu { "Take out of Dial menu" } else { "Also put in Dial menu" }.into(), "Remove from desktop".into()],
            None => vec!["Add a shortcut...".into(), "Line up icons".into(), "Settings".into()],
        };
        let h = items.len() as i32 * self.row_h() + 8;
        let x = x.min(self.ui.sw as i32 - MENU_W).max(0);
        let y = y.min(self.ui.sh as i32 - h).max(0);
        let mask = EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::POINTER_MOTION;
        let Ok(win) = self.ui.window(x as i16, y as i16, MENU_W as u16, h as u16, pal::FACE, mask, true) else { return };
        let c = &self.ui.conn;
        let _ = c.map_window(win);
        // hold the mouse so a click anywhere else closes the menu
        let _ = c.grab_pointer(true, win, EventMask::BUTTON_PRESS | EventMask::POINTER_MOTION, GrabMode::ASYNC, GrabMode::ASYNC, x11rb::NONE, x11rb::NONE, x11rb::CURRENT_TIME);
        self.menu = Some(Menu { win, items, about });
    }

    fn close_menu(&mut self) {
        if let Some(m) = self.menu.take() {
            let _ = self.ui.conn.ungrab_pointer(x11rb::CURRENT_TIME);
            let _ = self.ui.conn.destroy_window(m.win);
        }
    }

    fn draw_menu(&self, hot: Option<usize>) {
        let Some(m) = &self.menu else { return };
        let ui = &self.ui;
        let rh = self.row_h();
        ui.bevel(m.win, 0, 0, MENU_W, m.items.len() as i32 * rh + 8, true, pal::FACE);
        for (i, t) in m.items.iter().enumerate() {
            let y = 4 + i as i32 * rh;
            let (fg, bg) = if hot == Some(i) { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::FACE) };
            ui.fill(m.win, bg, 3, y, MENU_W - 6, rh);
            ui.text(m.win, 14, y + 5, fg, bg, t);
        }
    }

    fn menu_row(&self, x: i32, y: i32) -> Option<usize> {
        let m = self.menu.as_ref()?;
        let i = (y - 4).div_euclid(self.row_h());
        ((0..MENU_W).contains(&x) && i >= 0 && (i as usize) < m.items.len()).then_some(i as usize)
    }

    fn choose(&mut self, about: Option<usize>, row: usize) {
        match (about, row) {
            (Some(i), 0) => dtui::spawn(&self.all[i].command),
            (Some(i), 1) => {
                self.all[i].menu = !self.all[i].menu;
                self.keep();
            }
            (Some(i), _) => {
                self.all[i].at = None;
                self.all.retain(|s| s.at.is_some() || s.menu);
                self.keep();
            }
            (None, 0) => dtui::spawn("dtapps"),
            (None, 1) => {
                let mut placed: Vec<Shortcut> = vec![];
                for s in self.all.iter_mut().filter(|s| s.at.is_some()) {
                    s.at = Some(dtlaunch::free_spot(&placed, self.ui.sw as i32, self.ui.sh as i32));
                    placed.push(s.clone());
                }
                self.keep();
            }
            (None, _) => dtui::spawn("dtsettings"),
        }
    }

    /// Save, and let the panel (and this program) read it again.
    fn keep(&self) {
        if let Err(e) = dtlaunch::save(&self.all) {
            self.ui.notify("Shortcuts", &format!("Could not save: {e}"), dtui::Go::Nowhere);
        }
        self.ui.announce_settings();
    }

    // ---- mouse ----
    fn press(&mut self, e: ButtonPressEvent) {
        if let Some(m) = &self.menu {
            let (win, about) = (m.win, m.about);
            let row = if e.event == win { self.menu_row(e.event_x as i32, e.event_y as i32) } else { None };
            self.close_menu();
            if let Some(r) = row {
                self.choose(about, r);
            }
            return;
        }
        let Some(k) = self.icons.iter().position(|i| i.win == e.event) else {
            // the desktop itself
            self.select(None);
            if e.event == self.ui.root && e.child == x11rb::NONE && e.detail == 3 {
                self.open_menu(e.root_x as i32, e.root_y as i32, None);
            }
            return;
        };
        let i = self.icons[k].i;
        self.select(Some(i));
        match e.detail {
            1 if self.last.1 == i && e.time.wrapping_sub(self.last.0) < 400 => {
                self.last = (0, usize::MAX);
                self.drag = None;
                dtui::spawn(&self.all[i].command);
            }
            1 => {
                self.last = (e.time, i);
                self.drag = Some((k, e.event_x as i32, e.event_y as i32, false));
            }
            3 => self.open_menu(e.root_x as i32, e.root_y as i32, Some(i)),
            _ => {}
        }
    }

    fn motion(&mut self, e: MotionNotifyEvent) {
        if self.menu.is_some() {
            let hot = self.menu_row(e.event_x as i32, e.event_y as i32);
            return self.draw_menu(hot);
        }
        let Some((k, dx, dy, moved)) = self.drag else { return };
        let (x, y) = (e.root_x as i32 - dx, e.root_y as i32 - dy);
        let i = self.icons[k].i;
        let Some((ox, oy)) = self.all[i].at else { return };
        if !moved && (x - ox).abs() + (y - oy).abs() < 6 {
            return;
        }
        let (sw, sh) = (self.ui.sw as i32, self.ui.sh as i32 - dtui::PANEL_H as i32);
        let at = (x.clamp(0, (sw - ICON_W).max(0)), y.clamp(0, (sh - ICON_H).max(0)));
        self.all[i].at = Some(at);
        self.drag = Some((k, dx, dy, true));
        let _ = self.ui.conn.configure_window(self.icons[k].win, &ConfigureWindowAux::new().x(at.0).y(at.1));
    }

    fn release(&mut self) {
        if let Some((_, _, _, true)) = self.drag.take() {
            self.last = (0, usize::MAX);
            if let Err(e) = dtlaunch::save(&self.all) {
                self.ui.notify("Shortcuts", &format!("Could not save: {e}"), dtui::Go::Nowhere);
            }
        }
    }
}
