//! dtwm - the Dialtone window manager.
//!
//! A small reparenting X11 window manager: every window gets a bevelled
//! frame with a title bar, maximise and close buttons, drag-to-move and a
//! resize grip. It publishes the window list for the panel.
//!
//! Shortcuts: Alt+Tab next window, Alt+F4 close, Alt+F9 minimise,
//! Alt+F10 maximise, Ctrl+Alt+T terminal, Ctrl+Alt+W world browser,
//! Ctrl+Alt+F files, Ctrl+Alt+M mail,
//! Ctrl+Alt+A add a shortcut, Ctrl+Alt+D show the desktop.

use dtui::{pal, Res, Theme, Ui, PANEL_H};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;

const B: i32 = 4; // frame border
const T: i32 = 24; // title bar height
const BTN: i32 = 18;

struct Client {
    win: Window,
    frame: Window,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    title: String,
    saved: Option<(i32, i32, i32, i32)>,
    hidden: bool,
}

enum Drag {
    None,
    Move { frame: Window, dx: i32, dy: i32 },
    Resize { frame: Window, sx: i32, sy: i32, w: i32, h: i32 },
}

struct Wm {
    ui: Ui,
    clients: Vec<Client>,
    active: Option<Window>,
    drag: Drag,
    cascade: i32,
    a_delete: Atom,
    a_protocols: Atom,
    a_net_name: Atom,
    a_utf8: Atom,
    a_client_list: Atom,
    a_active: Atom,
    a_minimize: Atom,
    a_minimized: Atom,
    a_reload: Atom,
    /// (keycode, needs ctrl, action)
    keys: Vec<(u8, bool, Action)>,
}

#[derive(Clone, Copy)]
enum Action {
    Next,
    ShowDesktop,
    Close,
    Minimize,
    Maximize,
    Run(&'static str),
}

pub const TERMINAL: &str = "xterm -bg '#fbf8ee' -fg black || x-terminal-emulator";

fn main() -> Res<()> {
    let ui = Ui::new()?;
    dtui::add_own_dir_to_path();
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY | EventMask::PROPERTY_CHANGE;
    if ui.conn.change_window_attributes(ui.root, &ChangeWindowAttributesAux::new().event_mask(mask).background_pixel(ui.theme.desk))?.check().is_err() {
        return Err("another window manager is already running".into());
    }
    // classic arrow pointer
    let cf = ui.conn.generate_id()?;
    ui.conn.open_font(cf, b"cursor")?;
    let cur = ui.conn.generate_id()?;
    ui.conn.create_glyph_cursor(cur, cf, cf, 68, 69, 0, 0, 0, 0xffff, 0xffff, 0xffff)?;
    ui.conn.change_window_attributes(ui.root, &ChangeWindowAttributesAux::new().cursor(cur))?;
    ui.conn.clear_area(false, ui.root, 0, 0, 0, 0)?;

    // keyboard shortcuts: grabbed on the root so they work everywhere
    let km = ui.keymap()?;
    let mut keys = vec![];
    for (sym, ctrl, action) in [
        (0xff09, false, Action::Next),
        (0xffc1, false, Action::Close),
        (0xffc6, false, Action::Minimize),
        (0xffc7, false, Action::Maximize),
        (0x74, true, Action::Run(TERMINAL)),
        (0x77, true, Action::Run("dtworld")),
        (0x66, true, Action::Run("dtfiles")),
        (0x6d, true, Action::Run("dtmail")),
        (0x61, true, Action::Run("dtapps")),
        (0x64, true, Action::ShowDesktop),
    ] {
        let Some(code) = km.keycode_for(sym) else { continue };
        let base = if ctrl { ModMask::M1 | ModMask::CONTROL } else { ModMask::M1 };
        // also with Caps Lock / Num Lock on
        for extra in [ModMask::from(0u16), ModMask::LOCK, ModMask::M2, ModMask::LOCK | ModMask::M2] {
            ui.conn.grab_key(true, ui.root, base | extra, code, GrabMode::ASYNC, GrabMode::ASYNC)?;
        }
        keys.push((code, ctrl, action));
    }

    let mut wm = Wm {
        a_minimize: ui.atom("_DT_MINIMIZE"),
        a_minimized: ui.atom("_DT_MINIMIZED"),
        a_reload: ui.atom("_DT_RELOAD"),
        keys,
        a_delete: ui.atom("WM_DELETE_WINDOW"),
        a_protocols: ui.atom("WM_PROTOCOLS"),
        a_net_name: ui.atom("_NET_WM_NAME"),
        a_utf8: ui.atom("UTF8_STRING"),
        a_client_list: ui.atom("_NET_CLIENT_LIST"),
        a_active: ui.atom("_NET_ACTIVE_WINDOW"),
        ui,
        clients: vec![],
        active: None,
        drag: Drag::None,
        cascade: 0,
    };
    wm.publish();
    wm.ui.flush();
    loop {
        let ev = wm.ui.conn.wait_for_event()?;
        wm.handle(ev);
        while let Some(ev) = wm.ui.conn.poll_for_event()? {
            wm.handle(ev);
        }
        wm.ui.flush();
    }
}

impl Wm {
    fn by_win(&self, w: Window) -> Option<usize> {
        self.clients.iter().position(|c| c.win == w)
    }
    fn by_frame(&self, w: Window) -> Option<usize> {
        self.clients.iter().position(|c| c.frame == w)
    }

    fn publish(&self) {
        let list: Vec<u32> = self.clients.iter().map(|c| c.win).collect();
        let _ = self.ui.conn.change_property32(PropMode::REPLACE, self.ui.root, self.a_client_list, AtomEnum::WINDOW, &list);
        let _ = self.ui.conn.change_property32(PropMode::REPLACE, self.ui.root, self.a_active, AtomEnum::WINDOW, &[self.active.unwrap_or(0)]);
        let hidden: Vec<u32> = self.clients.iter().filter(|c| c.hidden).map(|c| c.win).collect();
        let _ = self.ui.conn.change_property32(PropMode::REPLACE, self.ui.root, self.a_minimized, AtomEnum::WINDOW, &hidden);
    }

    fn title_of(&self, win: Window) -> String {
        let get = |prop: Atom, ty: Atom| {
            self.ui.conn.get_property(false, win, prop, ty, 0, 256).ok().and_then(|c| c.reply().ok()).map(|r| r.value).filter(|v| !v.is_empty())
        };
        let raw = get(self.a_net_name, self.a_utf8).or_else(|| get(AtomEnum::WM_NAME.into(), AtomEnum::ANY.into())).unwrap_or_default();
        let s = String::from_utf8_lossy(&raw).into_owned();
        if s.is_empty() { "Untitled".into() } else { s }
    }

    fn handle(&mut self, ev: Event) {
        match ev {
            Event::MapRequest(e) => self.manage(e.window),
            Event::ConfigureRequest(e) => self.configure_request(e),
            Event::UnmapNotify(e) => {
                if let Some(i) = self.by_win(e.window) {
                    if e.event == self.clients[i].frame {
                        self.unmanage(i, true);
                    }
                }
            }
            Event::DestroyNotify(e) => {
                if let Some(i) = self.by_win(e.window) {
                    self.unmanage(i, false);
                }
            }
            Event::Expose(e) if e.count == 0 => {
                if let Some(i) = self.by_frame(e.window) {
                    self.draw(i);
                }
            }
            Event::PropertyNotify(e) if e.window == self.ui.root => {
                if e.atom == self.a_reload {
                    self.ui.theme = Theme::load();
                    let _ = self.ui.conn.change_window_attributes(self.ui.root, &ChangeWindowAttributesAux::new().background_pixel(self.ui.theme.desk));
                    let _ = self.ui.conn.clear_area(false, self.ui.root, 0, 0, 0, 0);
                    for i in 0..self.clients.len() {
                        self.draw(i);
                    }
                }
            }
            Event::KeyPress(e) => {
                let ctrl = u16::from(e.state) & u16::from(ModMask::CONTROL) != 0;
                if let Some(&(_, _, action)) = self.keys.iter().find(|k| k.0 == e.detail && k.1 == ctrl) {
                    self.action(action);
                }
            }
            Event::ClientMessage(e) if e.type_ == self.a_minimize => {
                if let Some(i) = self.by_win(e.window) {
                    self.minimize(i);
                }
            }
            Event::PropertyNotify(e) => {
                if let Some(i) = self.by_win(e.window) {
                    if e.atom == self.a_net_name || e.atom == u32::from(AtomEnum::WM_NAME) {
                        self.clients[i].title = self.title_of(e.window);
                        self.draw(i);
                        self.publish();
                    }
                }
            }
            Event::ButtonPress(e) => self.press(e),
            Event::MotionNotify(e) => self.motion(e.root_x as i32, e.root_y as i32),
            Event::ButtonRelease(_) => self.drag = Drag::None,
            Event::ClientMessage(e) if e.type_ == self.a_active => {
                if let Some(i) = self.by_win(e.window) {
                    self.focus(i);
                }
            }
            _ => {}
        }
    }

    fn manage(&mut self, win: Window) {
        if let Some(i) = self.by_win(win) {
            let _ = self.ui.conn.map_window(win);
            self.focus(i);
            return;
        }
        let c = &self.ui.conn;
        let Some(attr) = c.get_window_attributes(win).ok().and_then(|r| r.reply().ok()) else { return };
        if attr.override_redirect {
            let _ = c.map_window(win);
            return;
        }
        let Some(g) = c.get_geometry(win).ok().and_then(|r| r.reply().ok()) else { return };
        let (w, h) = (g.width as i32, g.height as i32);
        let (sw, sh) = (self.ui.sw as i32, self.ui.sh as i32 - PANEL_H as i32);
        let (mut x, mut y) = (g.x as i32, g.y as i32);
        if x <= 0 && y <= 0 {
            // centre big windows, cascade the rest
            let off = 24 * (self.cascade % 8);
            self.cascade += 1;
            x = ((sw - w - 2 * B) / 2).max(0).min(40 + off);
            y = ((sh - h - T - 2 * B) / 2).max(0).min(30 + off);
            if w > sw * 2 / 3 {
                x = ((sw - w - 2 * B) / 2).max(0);
            }
        }
        let Ok(frame) = self.ui.window(
            x as i16,
            y as i16,
            (w + 2 * B) as u16,
            (h + T + 2 * B) as u16,
            pal::FACE,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::BUTTON_MOTION | EventMask::EXPOSURE,
            true,
        ) else { return };
        let _ = c.change_save_set(SetMode::INSERT, win);
        let _ = c.configure_window(win, &ConfigureWindowAux::new().border_width(0));
        let _ = c.reparent_window(win, frame, B as i16, (B + T) as i16);
        let _ = c.change_window_attributes(win, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE));
        let _ = c.grab_button(false, win, EventMask::BUTTON_PRESS, GrabMode::SYNC, GrabMode::ASYNC, x11rb::NONE, x11rb::NONE, ButtonIndex::M1, ModMask::ANY);
        let _ = c.map_window(win);
        let _ = c.map_window(frame);
        let title = self.title_of(win);
        self.clients.push(Client { win, frame, x, y, w, h, title, saved: None, hidden: false });
        let i = self.clients.len() - 1;
        self.notify(i);
        self.focus(i);
    }

    fn unmanage(&mut self, i: usize, reparent: bool) {
        let c = self.clients.remove(i);
        if reparent {
            let _ = self.ui.conn.reparent_window(c.win, self.ui.root, c.x as i16, c.y as i16);
            let _ = self.ui.conn.change_save_set(SetMode::DELETE, c.win);
        }
        let _ = self.ui.conn.destroy_window(c.frame);
        if self.active == Some(c.win) {
            self.active = None;
            if let Some(j) = self.clients.iter().rposition(|c| !c.hidden) {
                self.focus(j);
                return;
            }
            let _ = self.ui.conn.set_input_focus(InputFocus::POINTER_ROOT, self.ui.root, x11rb::CURRENT_TIME);
        }
        self.publish();
    }

    fn focus(&mut self, i: usize) {
        let old = self.active;
        let win = self.clients[i].win;
        if self.clients[i].hidden {
            self.clients[i].hidden = false;
            let _ = self.ui.conn.map_window(self.clients[i].frame);
        }
        self.active = Some(win);
        let _ = self.ui.conn.configure_window(self.clients[i].frame, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
        let _ = self.ui.conn.set_input_focus(InputFocus::POINTER_ROOT, win, x11rb::CURRENT_TIME);
        if let Some(j) = old.and_then(|o| self.by_win(o)) {
            self.draw(j);
        }
        self.draw(i);
        self.publish();
    }

    /// Push our idea of the geometry to the frame and client, and tell the
    /// client where it really is on screen (ICCCM synthetic ConfigureNotify).
    fn apply(&self, i: usize) {
        let c = &self.clients[i];
        let conn = &self.ui.conn;
        let _ = conn.configure_window(c.frame, &ConfigureWindowAux::new().x(c.x).y(c.y).width((c.w + 2 * B) as u32).height((c.h + T + 2 * B) as u32));
        let _ = conn.configure_window(c.win, &ConfigureWindowAux::new().x(B).y(B + T).width(c.w as u32).height(c.h as u32));
        self.notify(i);
    }

    fn notify(&self, i: usize) {
        let c = &self.clients[i];
        let ev = ConfigureNotifyEvent {
            response_type: CONFIGURE_NOTIFY_EVENT,
            sequence: 0,
            event: c.win,
            window: c.win,
            above_sibling: x11rb::NONE,
            x: (c.x + B) as i16,
            y: (c.y + B + T) as i16,
            width: c.w as u16,
            height: c.h as u16,
            border_width: 0,
            override_redirect: false,
        };
        let _ = self.ui.conn.send_event(false, c.win, EventMask::STRUCTURE_NOTIFY, ev);
    }

    fn configure_request(&mut self, e: ConfigureRequestEvent) {
        let m = e.value_mask;
        if let Some(i) = self.by_win(e.window) {
            let c = &mut self.clients[i];
            if m.contains(ConfigWindow::WIDTH) {
                c.w = (e.width as i32).max(40);
            }
            if m.contains(ConfigWindow::HEIGHT) {
                c.h = (e.height as i32).max(20);
            }
            self.apply(i);
            self.draw(i);
        } else {
            let mut aux = ConfigureWindowAux::new();
            if m.contains(ConfigWindow::X) { aux = aux.x(e.x as i32); }
            if m.contains(ConfigWindow::Y) { aux = aux.y(e.y as i32); }
            if m.contains(ConfigWindow::WIDTH) { aux = aux.width(e.width as u32); }
            if m.contains(ConfigWindow::HEIGHT) { aux = aux.height(e.height as u32); }
            if m.contains(ConfigWindow::BORDER_WIDTH) { aux = aux.border_width(e.border_width as u32); }
            let _ = self.ui.conn.configure_window(e.window, &aux);
        }
    }

    fn press(&mut self, e: ButtonPressEvent) {
        if let Some(i) = self.by_win(e.event) {
            // click inside an application: focus it, then let the click through
            if self.active != Some(e.event) {
                self.focus(i);
            } else {
                let _ = self.ui.conn.configure_window(self.clients[i].frame, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
            }
            let _ = self.ui.conn.allow_events(Allow::REPLAY_POINTER, e.time);
            return;
        }
        let Some(i) = self.by_frame(e.event) else { return };
        self.focus(i);
        let c = &self.clients[i];
        let (fx, fy) = (e.event_x as i32, e.event_y as i32);
        let (fw, fh) = (c.w + 2 * B, c.h + T + 2 * B);
        let (frame, win) = (c.frame, c.win);
        let by = B + (T - 2 - BTN) / 2;
        let close_x = fw - B - BTN - 2;
        let max_x = close_x - BTN - 2;
        let min_x = max_x - BTN - 2;
        if fy >= by && fy < by + BTN && fx >= min_x && fx < min_x + BTN {
            self.minimize(i);
        } else if fy >= by && fy < by + BTN && fx >= close_x && fx < close_x + BTN {
            self.close(win);
        } else if fy >= by && fy < by + BTN && fx >= max_x && fx < max_x + BTN {
            self.toggle_max(i);
        } else if fx >= fw - 18 && fy >= fh - 18 {
            self.drag = Drag::Resize { frame, sx: e.root_x as i32, sy: e.root_y as i32, w: c.w, h: c.h };
        } else {
            self.drag = Drag::Move { frame, dx: e.root_x as i32 - c.x, dy: e.root_y as i32 - c.y };
        }
    }

    fn motion(&mut self, rx: i32, ry: i32) {
        match self.drag {
            Drag::Move { frame, dx, dy } => {
                if let Some(i) = self.by_frame(frame) {
                    let max_y = self.ui.sh as i32 - PANEL_H as i32 - T;
                    let c = &mut self.clients[i];
                    c.x = rx - dx;
                    c.y = (ry - dy).clamp(0, max_y);
                    c.saved = None;
                    let _ = self.ui.conn.configure_window(frame, &ConfigureWindowAux::new().x(c.x).y(c.y));
                    self.notify(i);
                }
            }
            Drag::Resize { frame, sx, sy, w, h } => {
                if let Some(i) = self.by_frame(frame) {
                    let c = &mut self.clients[i];
                    c.w = (w + rx - sx).max(120);
                    c.h = (h + ry - sy).max(60);
                    c.saved = None;
                    self.apply(i);
                    self.draw(i);
                }
            }
            Drag::None => {}
        }
    }

    fn minimize(&mut self, i: usize) {
        self.clients[i].hidden = true;
        let _ = self.ui.conn.unmap_window(self.clients[i].frame);
        if self.active == Some(self.clients[i].win) {
            self.active = None;
            match self.clients.iter().rposition(|c| !c.hidden) {
                Some(j) => return self.focus(j),
                None => {
                    let _ = self.ui.conn.set_input_focus(InputFocus::POINTER_ROOT, self.ui.root, x11rb::CURRENT_TIME);
                }
            }
        }
        self.publish();
    }

    fn action(&mut self, a: Action) {
        let cur = self.active.and_then(|w| self.by_win(w));
        match (a, cur) {
            (Action::Run(cmd), _) => dtui::spawn(cmd),
            (Action::ShowDesktop, _) => {
                // tuck everything away, or if it all is already, bring back
                let all_hidden = self.clients.iter().all(|c| c.hidden);
                for i in 0..self.clients.len() {
                    if all_hidden {
                        self.focus(i);
                    } else if !self.clients[i].hidden {
                        self.minimize(i);
                    }
                }
            }
            (Action::Next, _) => {
                // cycle through windows in the order they were opened
                let n = self.clients.len();
                let start = cur.map(|i| i + 1).unwrap_or(0);
                if let Some(j) = (0..n).map(|k| (start + k) % n).find(|j| Some(*j) != cur) {
                    self.focus(j);
                }
            }
            (Action::Close, Some(i)) => self.close(self.clients[i].win),
            (Action::Minimize, Some(i)) => self.minimize(i),
            (Action::Maximize, Some(i)) => self.toggle_max(i),
            _ => {}
        }
    }

    fn toggle_max(&mut self, i: usize) {
        let (sw, sh) = (self.ui.sw as i32, self.ui.sh as i32 - PANEL_H as i32);
        let c = &mut self.clients[i];
        if let Some((x, y, w, h)) = c.saved.take() {
            (c.x, c.y, c.w, c.h) = (x, y, w, h);
        } else {
            c.saved = Some((c.x, c.y, c.w, c.h));
            (c.x, c.y, c.w, c.h) = (0, 0, sw - 2 * B, sh - T - 2 * B);
        }
        self.apply(i);
        self.draw(i);
    }

    fn close(&self, win: Window) {
        let conn = &self.ui.conn;
        let polite = conn
            .get_property(false, win, self.a_protocols, AtomEnum::ATOM, 0, 32)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().map(|mut v| v.any(|a| a == self.a_delete)))
            .unwrap_or(false);
        if polite {
            let ev = ClientMessageEvent::new(32, win, self.a_protocols, [self.a_delete, x11rb::CURRENT_TIME, 0, 0, 0]);
            let _ = conn.send_event(false, win, EventMask::NO_EVENT, ev);
        } else {
            let _ = conn.kill_client(win);
        }
    }

    fn draw(&self, i: usize) {
        let c = &self.clients[i];
        let ui = &self.ui;
        let f = c.frame;
        let (fw, fh) = (c.w + 2 * B, c.h + T + 2 * B);
        let on = self.active == Some(c.win);
        ui.bevel(f, 0, 0, fw, fh, true, pal::FACE);
        // title bar: a solid colour that breaks up into stripes of the accent
        let (tx, ty, tw, th) = (B, B, fw - 2 * B, T - 2);
        let (main, second) = if on { (ui.theme.title, ui.theme.title2) } else { (pal::TITLE_OFF, pal::SHADE) };
        ui.fill(f, main, tx, ty, tw, th);
        // the stripes give way to a long title
        let room = tw - 3 * BTN - 12;
        let want = 14 + ui.text_w(&c.title);
        let stripes_w = (tw / 3).min(160).min(room - want).max(24);
        let sx0 = tx + room - stripes_w;
        let mut k = 0;
        while k * 6 < stripes_w {
            ui.fill(f, second, sx0 + k * 6, ty, 1 + k / 4, th);
            k += 1;
        }
        ui.fill(f, second, sx0 + stripes_w, ty, tx + tw - sx0 - stripes_w, th);
        if on {
            ui.fill(f, ui.theme.accent, tx, ty + th - 2, tw, 2);
        }
        let max_chars = ((sx0 - tx - 12) / ui.cw as i32).max(0) as usize;
        let title: String = c.title.chars().take(max_chars).collect();
        ui.text(f, tx + 6, ty + (th - ui.ch as i32) / 2, pal::WHITE, main, &title);
        // buttons
        let by = B + (T - 2 - BTN) / 2;
        let close_x = fw - B - BTN - 2;
        let max_x = close_x - BTN - 2;
        ui.bevel(f, close_x, by, BTN, BTN, true, pal::FACE);
        for d in 0..8 {
            ui.fill(f, pal::BLACK, close_x + 5 + d, by + 5 + d, 2, 1);
            ui.fill(f, pal::BLACK, close_x + 12 - d, by + 5 + d, 2, 1);
        }
        ui.bevel(f, max_x, by, BTN, BTN, true, pal::FACE);
        ui.fill(f, pal::BLACK, max_x + 4, by + 4, 10, 3);
        ui.fill(f, pal::BLACK, max_x + 4, by + 4, 1, 10);
        ui.fill(f, pal::BLACK, max_x + 13, by + 4, 1, 10);
        ui.fill(f, pal::BLACK, max_x + 4, by + 13, 10, 1);
        let min_x = max_x - BTN - 2;
        ui.bevel(f, min_x, by, BTN, BTN, true, pal::FACE);
        ui.fill(f, pal::BLACK, min_x + 4, by + 12, 10, 2);
        // resize grip
        for d in 0..3 {
            ui.fill(f, pal::SHADE, fw - 4 - d * 4, fh - 4, 2, 2);
            ui.fill(f, pal::SHADE, fw - 4, fh - 4 - d * 4, 2, 2);
        }
    }
}
