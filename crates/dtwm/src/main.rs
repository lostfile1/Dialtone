//! dtwm - the Dialtone window manager.
//!
//! A small reparenting X11 window manager: every window gets a bevelled
//! frame with a title bar, maximise and close buttons, drag-to-move and a
//! resize grip. It publishes the window list for the panel.
//!
//! Shortcuts: Alt+Tab next window, Alt+F4 close, Alt+F9 minimise,
//! Alt+F10 maximise, Ctrl+Alt+T terminal, Ctrl+Alt+W world browser,
//! Ctrl+Alt+F files, Ctrl+Alt+M mail,
//! Ctrl+Alt+A add a shortcut, Ctrl+Alt+D show the desktop,
//! Ctrl+Alt+L lock the screen.

use dtui::{Area, pal, Bars, Res, Theme, Ui, PANEL_H};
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
    /// no sounds for windows that were open already
    quiet: bool,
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
    Terminal,
}

fn main() -> Res<()> {
    let ui = Ui::new()?;
    dtui::add_own_dir_to_path();
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY | EventMask::PROPERTY_CHANGE;
    if ui.conn.change_window_attributes(ui.root, &ChangeWindowAttributesAux::new().event_mask(mask).background_pixel(ui.theme.desk))?.check().is_err() {
        return Err("another window manager is already running".into());
    }
    dtwall::cursor::put_on(&ui);
    ui.conn.clear_area(false, ui.root, 0, 0, 0, 0)?;

    // keyboard shortcuts: grabbed on the root so they work everywhere
    let km = ui.keymap()?;
    let mut keys = vec![];
    for (sym, ctrl, action) in [
        (0xff09, false, Action::Next),
        (0xffc1, false, Action::Close),
        (0xffc6, false, Action::Minimize),
        (0xffc7, false, Action::Maximize),
        (0x74, true, Action::Terminal),
        (0x77, true, Action::Run("dtworld")),
        (0x66, true, Action::Run("dtfiles")),
        (0x6d, true, Action::Run("dtmail")),
        (0x61, true, Action::Run("dtapps")),
        (0x64, true, Action::ShowDesktop),
        (0x6c, true, Action::Run("dtsaver --lock")),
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
        quiet: false,
    };
    wm.ui.watch_screens();
    wm.adopt();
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
        if self.ui.screens_changed(&ev) {
            if self.ui.other_size() {
                dtui::begin_again(&[]);
            }
            self.ui.fill_the_window();
            return self.screens_moved();
        }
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
                    if self.ui.other_size() {
                        dtui::begin_again(&[]);
                    }
                    let old = self.ui.theme;
                    self.ui.theme = Theme::load();
                    // the desktop itself is looked after by dtdesk
                    dtwall::cursor::put_on(&self.ui);
                    if old.top != self.ui.theme.top {
                        self.panel_moved();
                    }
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
        let (mut w, mut h) = (g.width as i32, g.height as i32);
        let (gx, gy) = (g.x as i32, g.y as i32);
        // on the screen it asks for, or else where the mouse is
        let own = gx <= 0 && gy <= 0;
        let on = if own { self.ui.screen_in_use() } else { self.ui.screen_at(gx + w / 2, gy + h / 2) };
        let room = self.ui.free(on);
        let (top, sh, sw) = (room.y, room.h, room.w);
        // no larger than the screen has room for
        if w > sw - 2 * B || h > sh - T - 2 * B {
            (w, h) = (w.min(sw - 2 * B).max(80), h.min(sh - T - 2 * B).max(60));
            let _ = c.configure_window(win, &ConfigureWindowAux::new().width(w as u32).height(h as u32));
        }
        let (mut x, mut y) = (gx, gy);
        if own {
            // centre big windows, cascade the rest
            let off = 24 * (self.cascade % 8);
            self.cascade += 1;
            x = ((sw - w - 2 * B) / 2).max(0).min(104 + off); // clear of the icons
            y = top + ((sh - h - T - 2 * B) / 2).max(0).min(30 + off);
            if w > sw * 2 / 3 {
                x = ((sw - w - 2 * B) / 2).max(0);
            }
            x += room.x;
        }
        y = y.max(top);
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
        if !self.quiet {
            dtchime::play(dtchime::On::Open);
        }
    }

    fn unmanage(&mut self, i: usize, reparent: bool) {
        let c = self.clients.remove(i);
        dtchime::play(dtchime::On::Close);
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
        let [close_x, max_x, min_x] = self.buttons(fw);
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
                    let room = self.ui.free(self.ui.screen_at(rx, ry));
                    let c = &mut self.clients[i];
                    c.x = rx - dx;
                    c.y = (ry - dy).clamp(room.y, room.bottom() - T);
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
            (Action::Terminal, _) => dtui::spawn(&self.ui.theme.terminal()),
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

    /// The panel went to the other edge: windows make way.
    fn panel_moved(&mut self) {
        let main = self.ui.main();
        let Area { y: top, h: room, .. } = self.ui.free(main);
        let by = if self.ui.theme.top { PANEL_H as i32 } else { -(PANEL_H as i32) };
        for i in 0..self.clients.len() {
            if self.ui.screen_at(self.clients[i].x + self.clients[i].w / 2, self.clients[i].y + T) != main {
                continue;
            }
            let c = &mut self.clients[i];
            c.y = (c.y + by).clamp(top, top + room - T);
            if let Some(s) = &mut c.saved {
                s.1 = (s.1 + by).max(top);
            }
            self.apply(i);
        }
    }

    /// Screens came, went or changed: every window has to be on one, and
    /// those that filled theirs fill it again.
    fn screens_moved(&mut self) {
        for i in 0..self.clients.len() {
            let c = &self.clients[i];
            let room = self.ui.free(self.ui.screen_at(c.x + c.w / 2, c.y + T));
            let c = &mut self.clients[i];
            let was = (c.x, c.y, c.w, c.h);
            if c.saved.is_some() {
                (c.x, c.y, c.w, c.h) = (room.x, room.y, room.w - 2 * B, room.h - T - 2 * B);
            } else {
                (c.w, c.h) = (c.w.min(room.w - 2 * B).max(80), c.h.min(room.h - T - 2 * B).max(60));
                (c.x, c.y) = room.hold(c.x, c.y, c.w + 2 * B, c.h + T + 2 * B);
            }
            if was != (c.x, c.y, c.w, c.h) {
                self.apply(i);
                self.draw(i);
            }
        }
    }

    /// Take over windows that were there before us, in the order they lie.
    fn adopt(&mut self) {
        let hidden: Vec<u32> = self.ui.conn.get_property(false, self.ui.root, self.a_minimized, AtomEnum::WINDOW, 0, 1024).ok().and_then(|c| c.reply().ok()).and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default();
        let Some(t) = self.ui.conn.query_tree(self.ui.root).ok().and_then(|r| r.reply().ok()) else { return };
        self.quiet = true;
        for w in t.children {
            let seen = self.ui.conn.get_window_attributes(w).ok().and_then(|r| r.reply().ok()).is_some_and(|a| !a.override_redirect && a.class == WindowClass::INPUT_OUTPUT && a.map_state != MapState::UNMAPPED);
            if !seen {
                continue;
            }
            // where it was is where its frame would leave it again
            if let Some(g) = self.ui.conn.get_geometry(w).ok().and_then(|r| r.reply().ok()).filter(|g| g.x > 0 || g.y > 0) {
                let _ = self.ui.conn.configure_window(w, &ConfigureWindowAux::new().x((g.x as i32 - B).max(1)).y((g.y as i32 - B - T).max(1)));
            }
            self.manage(w);
        }
        for i in 0..self.clients.len() {
            if hidden.contains(&self.clients[i].win) {
                self.minimize(i);
            }
        }
        self.quiet = false;
    }

    /// Where the close, maximise and minimise buttons begin.
    fn buttons(&self, fw: i32) -> [i32; 3] {
        let step = BTN + 2;
        if self.ui.theme.left {
            [B + 3, B + 3 + 2 * step, B + 3 + step]
        } else {
            let c = fw - B - BTN - 2;
            [c, c - step, c - 2 * step]
        }
    }

    fn toggle_max(&mut self, i: usize) {
        let c = &self.clients[i];
        let room = self.ui.free(self.ui.screen_at(c.x + c.w / 2, c.y + c.h / 2));
        let c = &mut self.clients[i];
        if let Some((x, y, w, h)) = c.saved.take() {
            (c.x, c.y, c.w, c.h) = (x, y, w, h);
        } else {
            c.saved = Some((c.x, c.y, c.w, c.h));
            (c.x, c.y, c.w, c.h) = (room.x, room.y, room.w - 2 * B, room.h - T - 2 * B);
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
        // the title has the room that the buttons leave
        let own = 3 * (BTN + 2) + 6;
        let (t0, room) = if ui.theme.left { (tx + own, tw - own) } else { (tx, tw - own) };
        let end = if ui.theme.left { tx + tw } else { t0 + room };
        // what comes after it gives way to a long one
        let want = 14 + ui.text_w(&c.title);
        let deco = (tw / 3).min(160).min(room - want).max(if ui.theme.bars == Bars::Plain { 0 } else { 24 });
        let sx0 = end - deco;
        match ui.theme.bars {
            Bars::Plain => {}
            Bars::Stripes => {
                for k in 0..deco / 6 + 1 {
                    ui.fill(f, second, sx0 + k * 6, ty, (1 + k / 4).min(end - sx0 - k * 6), th);
                }
                ui.fill(f, second, end, ty, tx + tw - end, th);
            }
            Bars::Fade => {
                // over all that the words don't need
                let (from, n) = (t0 + want.min(room - 24), 24);
                let (a, z) = (ui.theme.show(main), ui.theme.show(second));
                let w = tx + tw - from;
                for k in 0..n {
                    ui.fill(f, dtui::mix(a, z, (k + 1) as f32 / n as f32), from + w * k / n, ty, w / n + 1, th);
                }
            }
            Bars::Lines => {
                let from = t0 + want.min(room - 24);
                for y in (ty + 4..ty + th - 5).step_by(3) {
                    ui.fill(f, second, from, y, end - from - 4, 1);
                }
            }
            Bars::Dots => {
                for k in 0..deco / 4 {
                    for q in 0..th / 4 {
                        // closer together towards the end
                        if (k * 7 + q * 5) % 9 < 1 + k * 9 / (deco / 4).max(1) {
                            ui.fill(f, second, sx0 + k * 4, ty + 2 + q * 4, 2, 2);
                        }
                    }
                }
            }
        }
        if on {
            ui.fill(f, ui.theme.accent, tx, ty + th - 2, tw, 2);
        }
        let last = match ui.theme.bars { Bars::Stripes | Bars::Dots | Bars::Plain => sx0, _ => end - 24 };
        let max_chars = ((last - t0 - 12) / ui.cw as i32).max(0) as usize;
        let title = dtui::Ui::cut(&c.title, max_chars);
        ui.text(f, t0 + 6, ty + (th - ui.ch as i32) / 2, pal::WHITE, main, &title);
        // buttons
        let by = B + (T - 2 - BTN) / 2;
        let [close_x, max_x, min_x] = self.buttons(fw);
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
        ui.bevel(f, min_x, by, BTN, BTN, true, pal::FACE);
        ui.fill(f, pal::BLACK, min_x + 4, by + 12, 10, 2);
        // resize grip
        for d in 0..3 {
            ui.fill(f, pal::SHADE, fw - 4 - d * 4, fh - 4, 2, 2);
            ui.fill(f, pal::SHADE, fw - 4, fh - 4 - d * 4, 2, 2);
        }
    }
}
