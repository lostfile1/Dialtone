//! dtdesk - the icons on the Dialtone desktop.
//!
//! Double-click opens, dragging moves, the right button has the rest.
//! Right-click the empty desktop to add more.

use dtwall::Wall;
use dtlaunch::{Picture, Shortcut, ICON_H, ICON_W};
use dtui::{pal, Res, Theme, Ui};
use std::collections::HashMap;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;

struct Icon {
    win: Window,
    pic: Picture,
    /// which entry of the shortcut list this is
    i: usize,
}

struct Menu {
    /// the row reached with the arrows
    hot: Option<usize>,
    win: Window,
    items: Vec<String>,
    /// the shortcut it is about, or None for the desktop itself
    about: Option<usize>,
}

struct Desk {
    ui: Ui,
    all: Vec<Shortcut>,
    icons: Vec<Icon>,
    /// pictures read so far, so that a new colour doesn't read them again
    pics: HashMap<String, Picture>,
    sel: Option<usize>,
    /// icon index, grab offset, whether it has moved
    drag: Option<(usize, i32, i32, bool)>,
    last: (u32, usize),
    menu: Option<Menu>,
    /// what the background was last made from
    wall: Option<(Wall, Option<std::time::SystemTime>, [u32; 8])>,
    /// kept for programs that show what is behind them
    behind: Pixmap,
    /// and its points, for what is drawn over it
    points: Vec<u32>,
}

const MENU_W: i32 = 220;

fn main() -> Res<()> {
    dtui::add_own_dir_to_path();
    let ui = Ui::new()?;
    let reload = ui.atom("_DT_RELOAD");
    let keys = ui.keymap()?;
    let close = ui.atom(dtui::CLOSE_MENUS);
    // another window manager may keep clicks on the desktop for itself
    let both = EventMask::PROPERTY_CHANGE | EventMask::BUTTON_PRESS;
    if ui.conn.change_window_attributes(ui.root, &ChangeWindowAttributesAux::new().event_mask(both))?.check().is_err() {
        ui.conn.change_window_attributes(ui.root, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;
    }
    let mut d = Desk { ui, all: vec![], icons: vec![], pics: HashMap::new(), sel: None, drag: None, last: (0, usize::MAX), menu: None, wall: None, behind: 0, points: vec![] };
    d.ui.watch_screens();
    let wm = d.ui.atom("_NET_SUPPORTING_WM_CHECK");
    d.hang();
    d.reload();
    loop {
        d.ui.flush();
        let ev = d.ui.conn.wait_for_event()?;
        if d.ui.screens_changed(&ev) {
            if d.ui.other_size() {
                dtui::begin_again(&[]);
            }
            d.wall = None;
            d.hang();
            d.reload();
        }
        match ev {
            Event::PropertyNotify(e) if e.atom == reload => {
                if d.ui.other_size() {
                    dtui::begin_again(&[]);
                }
                // most of what is announced is nothing to us: a menu that is
                // open or an icon being dragged stays as it is
                let t = Theme::load();
                let other = std::mem::replace(&mut d.ui.theme, t) != t;
                if d.hang() || other || dtlaunch::load() != d.all {
                    d.reload();
                }
            }
            // a window manager that comes after us may have painted over it
            Event::PropertyNotify(e) if e.atom == wm => {
                d.wall = None;
                d.hang();
            }
            Event::PropertyNotify(e) if e.atom == close => d.close_menu(),
            Event::Expose(e) if e.count == 0 => {
                if d.menu.as_ref().is_some_and(|m| m.win == e.window) {
                    d.draw_menu(None);
                } else if let Some(k) = d.icons.iter().position(|i| i.win == e.window) {
                    d.draw(k);
                }
            }
            Event::ButtonPress(e) => d.press(e),
            Event::KeyPress(e) => {
                let Some(m) = &mut d.menu else { continue };
                let n = m.items.len();
                match keys.lookup(e.detail, e.state.into()) {
                    dtui::Key::Escape => d.close_menu(),
                    dtui::Key::Down => m.hot = Some(m.hot.map_or(0, |i| (i + 1) % n)),
                    dtui::Key::Up => m.hot = Some(m.hot.map_or(n - 1, |i| (i + n - 1) % n)),
                    dtui::Key::Enter => {
                        if let (Some(r), about) = (m.hot, m.about) {
                            d.close_menu();
                            d.choose(about, r);
                        }
                    }
                    dtui::Key::Char('l' | 'L') if u16::from(e.state) & 0xc == 0xc => {
                        d.close_menu();
                        dtui::spawn("dtsaver --lock");
                    }
                    _ => {}
                }
                d.draw_menu(d.menu.as_ref().and_then(|m| m.hot));
            }
            Event::MotionNotify(e) => d.motion(e),
            Event::ButtonRelease(_) => d.release(),
            _ => {}
        }
    }
}

impl Desk {
    /// Put the background up, if it isn't the one that is there.
    /// True if it is another now.
    fn hang(&mut self) -> bool {
        let t = self.ui.theme;
        let wall = Wall::load();
        let made = match &wall {
            Wall::Picture(p, _) => std::fs::metadata(p).and_then(|m| m.modified()).ok(),
            _ => None,
        };
        let now = Some((wall.clone(), made, [t.desk, t.title, t.title2, t.accent, t.hot, 0, 0, 0]));
        if now == self.wall {
            return false;
        }
        self.wall = now;
        let (w, h) = (self.ui.sw as usize, self.ui.sh as usize);
        // each screen has all of it
        let k = self.ui.conn.size();
        let sharp = k > 1 && matches!(wall, Wall::Picture(..));
        let px: Result<Vec<u32>, String> = if self.ui.plain_pixels() {
            let mut all = vec![t.desk; w * h];
            self.ui.screens.iter().try_for_each(|a| {
                let part = wall.draw(a.w as usize, a.h as usize, &t)?;
                // as much of it as the desktop has room for
                let n = (w as i32 - a.x).clamp(0, a.w) as usize;
                for (row, line) in part.chunks_exact(a.w as usize).enumerate() {
                    let at = (a.y as usize + row) * w + a.x as usize;
                    if let Some(to) = all.get_mut(at..at + n) {
                        to.copy_from_slice(&line[..n]);
                    }
                }
                Ok(())
            }).map(|_| all)
        } else {
            Ok(vec![])
        };
        let c = &self.ui.conn;
        let old = self.behind;
        self.behind = 0;
        self.points = vec![];
        match px {
            Ok(px) if wall != Wall::Plain && !px.is_empty() => {
                let Ok(pix) = c.generate_id() else { return true };
                let _ = c.create_pixmap(self.ui.depth, pix, self.ui.root, w as u16, h as u16);
                self.ui.picture(pix, 0, 0, w, &px);
                if sharp {
                    // a photograph as fine as the screen can show it
                    for a in &self.ui.screens {
                        if let Ok(px) = wall.draw((a.w * k) as usize, (a.h * k) as usize, &t) {
                            self.ui.sharp_picture(pix, a.x, a.y, (a.w * k) as usize, &px);
                        }
                    }
                }
                let _ = c.change_window_attributes(self.ui.root, &ChangeWindowAttributesAux::new().background_pixmap(pix));
                self.behind = pix;
                self.points = px;
            }
            r => {
                let _ = c.change_window_attributes(self.ui.root, &ChangeWindowAttributesAux::new().background_pixel(t.desk));
                if let Err(e) = r {
                    self.ui.notify("Background", &format!("It could not be shown: {e}."), dtui::Go::Nowhere);
                }
            }
        }
        for n in ["_XROOTPMAP_ID", "ESETROOT_PMAP_ID"] {
            let _ = if self.behind != 0 { c.change_property32(PropMode::REPLACE, self.ui.root, self.ui.atom(n), AtomEnum::PIXMAP, &[self.behind]) } else { c.delete_property(self.ui.root, self.ui.atom(n)) };
        }
        let _ = c.clear_area(false, self.ui.root, 0, 0, 0, 0);
        if old != 0 {
            let _ = c.free_pixmap(old);
        }
        true
    }

    fn reload(&mut self) {
        self.close_menu();
        for i in self.icons.drain(..) {
            let _ = self.ui.conn.destroy_window(i.win);
        }
        self.drag = None;
        self.sel = None;
        self.all = dtlaunch::load();
        for (i, s) in self.all.iter().enumerate() {
            let Some(at) = s.at else { continue };
            let (x, y) = self.on_screen(at);
            let mask = EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::BUTTON1_MOTION;
            let Ok(win) = self.ui.window(x as i16, y as i16, ICON_W as u16, ICON_H as u16, self.ui.theme.desk, mask, true) else { continue };
            let c = &self.ui.conn;
            // what is behind shows through
            let _ = c.change_window_attributes(win, &ChangeWindowAttributesAux::new().background_pixmap(BackPixmap::PARENT_RELATIVE));
            let _ = c.configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::BELOW));
            let _ = c.map_window(win);
            self.icons.push(Icon { win, pic: self.pics.entry(s.icon.clone()).or_insert_with(|| Picture::of(s)).clone(), i });
        }
    }

    /// Where an icon is on the screen; reachable, if the screen got smaller.
    fn on_screen(&self, at: (i32, i32)) -> (i32, i32) {
        let a = self.ui.free(self.ui.main());
        a.hold(a.x + at.0, a.y + at.1, ICON_W, ICON_H)
    }

    fn draw(&self, k: usize) {
        let ui = &self.ui;
        let icon = &self.icons[k];
        let Some(s) = self.all.get(icon.i) else { return };
        let bg = ui.theme.desk;
        let _ = ui.conn.clear_area(false, icon.win, 0, 0, 0, 0);
        let (dx, dy) = ((ICON_W - 32) / 2, 4);
        let sw = ui.sw as i32;
        let (ix, iy) = self.on_screen(s.at.unwrap_or_default());
        icon.pic.draw_over(ui, icon.win, dx, dy, &|x, y| self.points.get(((iy + dy + y) * sw + ix + dx + x) as usize).copied().unwrap_or(bg), s);
        let cols = ((ICON_W - 4) / ui.cw as i32).max(4) as usize;
        let mut lines = dtui::wrap(&s.name, cols);
        if lines.len() > 2 {
            lines.truncate(2);
            let cut: String = lines[1].chars().take(cols - 2).collect();
            lines[1] = format!("{cut}..");
        }
        for (n, l) in lines.iter().enumerate() {
            let (x, y) = ((ICON_W - ui.text_w(l)) / 2, 41 + n as i32 * (ui.ch as i32 + 1));
            if self.sel == Some(icon.i) {
                ui.text(icon.win, x, y, pal::WHITE, ui.theme.title, l);
            } else {
                ui.label(icon.win, x, y, l);
            }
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
            Some(i) => vec!["Open".into(), "Change name or icon...".into(), if self.all[i].menu { "Take out of Dial menu" } else { "Also put in Dial menu" }.into(), "Remove from desktop".into()],
            None => vec!["Add a shortcut...".into(), "New sticky note".into(), "Widgets and pets...".into(), "Line up icons".into(), "Change background...".into(), "Look & Settings".into()],
        };
        let h = items.len() as i32 * self.row_h() + 8;
        let (x, y) = self.ui.free(self.ui.screen_at(x, y)).hold(x, y, MENU_W, h);
        let mask = EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::POINTER_MOTION | EventMask::KEY_PRESS;
        let Ok(win) = self.ui.window(x as i16, y as i16, MENU_W as u16, h as u16, pal::FACE, mask, true) else { return };
        let c = &self.ui.conn;
        let _ = c.map_window(win);
        // hold the mouse so a click anywhere else closes the menu
        let _ = c.grab_pointer(true, win, EventMask::BUTTON_PRESS | EventMask::POINTER_MOTION, GrabMode::ASYNC, GrabMode::ASYNC, x11rb::NONE, x11rb::NONE, x11rb::CURRENT_TIME);
        self.ui.hold_keys(win, true);
        self.menu = Some(Menu { win, items, about, hot: None });
    }

    fn close_menu(&mut self) {
        if let Some(m) = self.menu.take() {
            let _ = self.ui.conn.ungrab_pointer(x11rb::CURRENT_TIME);
            self.ui.hold_keys(m.win, false);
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
            (Some(i), 1) => dtui::spawn(&format!("dtapps --edit {}", dtlaunch::quote(&self.all[i].command))),
            (Some(i), 2) => {
                let s = self.all[i].clone();
                self.change(|v| v.iter_mut().filter(|o| o.command == s.command).for_each(|o| o.menu = !s.menu));
            }
            (Some(i), _) => {
                let c = self.all[i].command.clone();
                self.change(|v| {
                    v.iter_mut().filter(|s| s.command == c).for_each(|s| s.at = None);
                    v.retain(|s| s.at.is_some() || s.menu);
                });
            }
            (None, 0) => dtui::spawn("dtapps"),
            (None, 1) => dtui::spawn("dtwidgets --note"),
            (None, 2) => dtui::spawn("dtsettings --extras"),
            (None, 3) => {
                let m = self.ui.main();
                self.change(|v| {
                    let mut placed: Vec<Shortcut> = vec![];
                    for s in v.iter_mut().filter(|s| s.at.is_some()) {
                        s.at = Some(dtlaunch::free_spot(&placed, m.w, m.h));
                        placed.push(s.clone());
                    }
                });
            }
            (None, 4) => dtui::spawn("dtsettings --background"),
            (None, _) => dtui::spawn("dtsettings"),
        }
    }

    /// Save, and let the panel read it again. The icons here are made anew
    /// at once: each knows its shortcut by where it is in the list.
    fn change(&mut self, f: impl FnOnce(&mut Vec<Shortcut>)) {
        if let Err(e) = dtlaunch::edit(f) {
            self.ui.notify("Shortcuts", &format!("Could not save: {e}"), dtui::Go::Nowhere);
        }
        self.reload();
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
        let Some((ox, oy)) = self.all[i].at.map(|a| self.on_screen(a)) else { return };
        if !moved && (x - ox).abs() + (y - oy).abs() < 6 {
            return;
        }
        let a = self.ui.free(self.ui.main());
        let at = self.on_screen((x - a.x, y - a.y));
        self.all[i].at = Some((at.0 - a.x, at.1 - a.y));
        self.drag = Some((k, dx, dy, true));
        let _ = self.ui.conn.configure_window(self.icons[k].win, &ConfigureWindowAux::new().x(at.0).y(at.1));
        self.draw(k);
    }

    fn release(&mut self) {
        if let Some((k, _, _, true)) = self.drag.take() {
            self.last = (0, usize::MAX);
            let Some(s) = self.icons.get(k).and_then(|i| self.all.get(i.i)).cloned() else { return };
            if let Err(e) = dtlaunch::edit(|v| v.iter_mut().filter(|o| o.command == s.command && o.at.is_some()).for_each(|o| o.at = s.at)) {
                self.ui.notify("Shortcuts", &format!("Could not save: {e}"), dtui::Go::Nowhere);
            }
        }
    }
}
