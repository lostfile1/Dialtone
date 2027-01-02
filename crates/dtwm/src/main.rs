//! dtwm - the Dialtone window manager.
//!
//! A small reparenting X11 window manager: every window gets a bevelled
//! frame with a title bar, maximise and close buttons, drag-to-move and a
//! resize grip. It publishes the window list for the panel.
//!
//! Shortcuts: Alt+Tab next window, Alt+F4 close, Alt+F9 minimise,
//! Alt+F10 maximise, Alt+F11 full screen, Print pictures of the screen,
//! Ctrl+Alt+T terminal, Ctrl+Alt+W world browser,
//! Ctrl+Alt+F files, Ctrl+Alt+M mail,
//! Ctrl+Alt+A add a shortcut, Ctrl+Alt+D show the desktop,
//! Ctrl+Alt+L lock the screen, Ctrl+Alt and an arrow or a number another
//! desktop, with Shift to take the window along; Windows key and an arrow a
//! part of the screen.

mod desks;

use desks::{Part, Way};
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
    /// it has a part of the screen: which, and where it was before
    saved: Option<(i32, i32, i32, i32)>,
    part: Part,
    /// none for one that is on every desktop
    desk: Option<usize>,
    hidden: bool,
    /// all of a screen is its own, without a frame: where it was before
    full: Option<(i32, i32, i32, i32)>,
    /// the least it wants to be, and the most if it says so
    least: (i32, i32),
    most: Option<(i32, i32)>,
}

impl Client {
    /// One size only: nothing to pull at, and no part of the screen to fill.
    fn fixed(&self) -> bool {
        self.most.is_some_and(|m| m.0 <= self.least.0 && m.1 <= self.least.1)
    }
    /// A size that it can take.
    fn fit(&self, w: i32, h: i32) -> (i32, i32) {
        let (w, h) = (w.max(self.least.0), h.max(self.least.1));
        match self.most {
            Some(m) => (w.min(m.0.max(self.least.0)), h.min(m.1.max(self.least.1))),
            None => (w, h),
        }
    }
}

enum Drag {
    None,
    Move { frame: Window, dx: i32, dy: i32 },
    /// by the corner both ways, by an edge one way
    Resize { frame: Window, sx: i32, sy: i32, w: i32, h: i32, wide: bool, high: bool },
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
    a_state: Atom,
    a_full: Atom,
    a_maxv: Atom,
    a_maxh: Atom,
    a_away: Atom,
    a_close: Atom,
    a_over: Atom,
    a_wm_state: Atom,
    a_change: Atom,
    a_motif: Atom,
    a_extents: Atom,
    a_room: Atom,
    /// (keycode, which of Alt, Ctrl and Shift, action)
    keys: Vec<(u8, u16, Action)>,
    /// how terminals look
    term: dtui::Term,
    /// the Windows keys, and whether one is down with nothing else since
    supers: Vec<u8>,
    alone: bool,
    map: dtui::Keymap,
    desks: usize,
    desk: usize,
    /// what was in use on each
    last: Vec<Option<Window>>,
    a_desks: Atom,
    a_desk: Atom,
    a_wm_desk: Atom,
    /// may windows be dragged to an edge?
    snaps: bool,
    hinted: Option<(Part, Area)>,
    lines: Vec<Window>,
    /// where the window was when it was taken up
    lifted_from: Option<(i32, i32)>,
    menu: Option<desks::Menu>,
}

#[derive(Clone, Copy)]
enum Action {
    Next,
    ShowDesktop,
    Close,
    Minimize,
    Maximize,
    Full,
    Run(&'static str),
    Desk(usize),
    Step(i32, bool),
    Arrow(Way),
    Menu,
    Terminal,
}

fn main() -> Res<()> {
    let ui = Ui::new()?;
    dtui::add_own_dir_to_path();
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY | EventMask::PROPERTY_CHANGE;
    if ui.conn.change_window_attributes(ui.root, &ChangeWindowAttributesAux::new().event_mask(mask))?.check().is_err() {
        return Err("another window manager is already running".into());
    }
    dtwall::cursor::put_on(&ui);
    // a plain colour until dtdesk has a background, unless it was quicker
    let hung = ui.conn.get_property(false, ui.root, ui.atom("_XROOTPMAP_ID"), AtomEnum::PIXMAP, 0, 1)?.reply()?.value_len > 0;
    if !hung {
        ui.conn.change_window_attributes(ui.root, &ChangeWindowAttributesAux::new().background_pixel(ui.theme.desk))?;
        ui.conn.clear_area(false, ui.root, 0, 0, 0, 0)?;
    }

    // keyboard shortcuts: grabbed on the root so they work everywhere
    let km = ui.keymap()?;
    let mut keys = vec![];
    let (alt, both) = (ModMask::M1, ModMask::M1 | ModMask::CONTROL);
    let along = both | ModMask::SHIFT;
    let numbers = (0..desks::DESKS_MAX).map(|n| (0x31 + n as u32, both, Action::Desk(n)));
    for (sym, with, action) in numbers.chain([
        (0xff09, alt, Action::Next),
        (0xffc1, alt, Action::Close),
        (0xffc6, alt, Action::Minimize),
        (0xffc7, alt, Action::Maximize),
        (0xffc8, alt, Action::Full),
        (0x74, both, Action::Terminal),
        (0x77, both, Action::Run("dtworld")),
        (0x66, both, Action::Run("dtfiles")),
        (0x6d, both, Action::Run("dtmail")),
        (0x61, both, Action::Run("dtapps")),
        (0x64, both, Action::ShowDesktop),
        (0x6c, both, Action::Run("dtsaver --lock")),
        (0xff61, ModMask::from(0u16), Action::Run("dtshot")),
        (0xff61, alt, Action::Run("dtshot --window")),
        (0xff61, ModMask::SHIFT, Action::Run("dtshot --part")),
        (0x20, alt, Action::Menu),
        (0xff51, both, Action::Step(-1, false)),
        (0xff53, both, Action::Step(1, false)),
        (0xff51, along, Action::Step(-1, true)),
        (0xff53, along, Action::Step(1, true)),
        (0xff51, ModMask::M4, Action::Arrow(Way::Left)),
        (0xff53, ModMask::M4, Action::Arrow(Way::Right)),
        (0xff52, ModMask::M4, Action::Arrow(Way::Up)),
        (0xff54, ModMask::M4, Action::Arrow(Way::Down)),
        (0x76, ModMask::M4, Action::Run("dtclip")),
        (0x3d, ModMask::M4, Action::Run("dtlens --more")),
        (0x2b, ModMask::M4, Action::Run("dtlens --more")),
        (0xffab, ModMask::M4, Action::Run("dtlens --more")),
        (0x2d, ModMask::M4, Action::Run("dtlens --less")),
        (0xffad, ModMask::M4, Action::Run("dtlens --less")),
        (0x72, ModMask::M4, Action::Run("dtrec --flip")),
        (0xff1b, ModMask::CONTROL | ModMask::SHIFT, Action::Run("dttop")),
    ]) {
        let Some(code) = km.keycode_for(sym) else { continue };
        // also with Caps Lock / Num Lock on
        for extra in [ModMask::from(0u16), ModMask::LOCK, ModMask::M2, ModMask::LOCK | ModMask::M2] {
            ui.conn.grab_key(true, ui.root, with | extra, code, GrabMode::ASYNC, GrabMode::ASYNC)?;
        }
        keys.push((code, u16::from(with), action));
    }

    // the Windows key by itself: what is pressed with it comes here too, so
    // that we know whether it was
    let supers: Vec<u8> = [0xffeb, 0xffec].iter().filter_map(|k| km.keycode_for(*k)).collect();
    for code in &supers {
        for extra in [ModMask::from(0u16), ModMask::LOCK, ModMask::M2, ModMask::LOCK | ModMask::M2] {
            ui.conn.grab_key(true, ui.root, extra, *code, GrabMode::ASYNC, GrabMode::ASYNC)?;
        }
    }
    let term = dtui::Term::load(&ui.theme);
    let desks = desks::how_many();
    let a_desk = ui.atom("_NET_CURRENT_DESKTOP");
    // we may have begun again
    let desk = ui.conn.get_property(false, ui.root, a_desk, AtomEnum::CARDINAL, 0, 1)?.reply()?.value32().and_then(|mut v| v.next()).map_or(0, |d| d as usize).min(desks - 1);
    let mut wm = Wm {
        a_desks: ui.atom("_NET_NUMBER_OF_DESKTOPS"),
        a_desk,
        a_wm_desk: ui.atom("_NET_WM_DESKTOP"),
        map: km,
        supers,
        alone: false,
        desks,
        desk,
        last: vec![None; desks::DESKS_MAX],
        snaps: dtui::setting("snap").as_deref() != Some("off"),
        hinted: None,
        lines: vec![],
        lifted_from: None,
        menu: None,
        a_minimize: ui.atom("_DT_MINIMIZE"),
        a_minimized: ui.atom("_DT_MINIMIZED"),
        a_reload: ui.atom("_DT_RELOAD"),
        a_state: ui.atom("_NET_WM_STATE"),
        a_full: ui.atom("_NET_WM_STATE_FULLSCREEN"),
        a_maxv: ui.atom("_NET_WM_STATE_MAXIMIZED_VERT"),
        a_maxh: ui.atom("_NET_WM_STATE_MAXIMIZED_HORZ"),
        a_away: ui.atom("_NET_WM_STATE_HIDDEN"),
        a_close: ui.atom("_NET_CLOSE_WINDOW"),
        a_over: ui.atom(dtui::FULL_ON),
        a_wm_state: ui.atom("WM_STATE"),
        a_change: ui.atom("WM_CHANGE_STATE"),
        a_motif: ui.atom("_MOTIF_WM_HINTS"),
        a_extents: ui.atom("_NET_FRAME_EXTENTS"),
        a_room: ui.atom("_NET_WORKAREA"),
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
        term,
    };
    wm.ui.watch_screens();
    wm.introduce()?;
    wm.ui.share_terminal();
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
    /// They may look different from now on, also those that are open.
    fn terminals(&mut self) {
        self.ui.share_terminal();
        let new = dtui::Term::load(&self.ui.theme);
        if new != std::mem::replace(&mut self.term, new) {
            std::thread::spawn(move || dtui::change_open_terminals(&new));
        }
    }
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
        // the panel stays below what has the whole main screen
        let over = self.over_main() as u32;
        let had = self.ui.conn.get_property(false, self.ui.root, self.a_over, AtomEnum::CARDINAL, 0, 1).ok().and_then(|c| c.reply().ok()).and_then(|r| r.value32().and_then(|mut v| v.next()));
        if had != Some(over) {
            let _ = self.ui.conn.change_property32(PropMode::REPLACE, self.ui.root, self.a_over, AtomEnum::CARDINAL, &[over]);
        }
    }

    /// Is the window in use over all of the main screen?
    fn over_main(&self) -> bool {
        let m = self.ui.main();
        self.active.and_then(|w| self.by_win(w)).is_some_and(|i| self.clients[i].full.is_some() && (self.clients[i].x, self.clients[i].y) == (m.x, m.y))
    }

    /// Say what we can do, in the way that programs look for it.
    fn introduce(&self) -> Res<()> {
        let (c, root) = (&self.ui.conn, self.ui.root);
        let me = self.ui.window(-10, -10, 1, 1, 0, EventMask::NO_EVENT, true)?;
        let check = self.ui.atom("_NET_SUPPORTING_WM_CHECK");
        for w in [me, root] {
            c.change_property32(PropMode::REPLACE, w, check, AtomEnum::WINDOW, &[me])?;
        }
        c.change_property8(PropMode::REPLACE, me, self.a_net_name, self.a_utf8, b"dtwm")?;
        let can = [self.ui.atom("_NET_SUPPORTED"), check, self.a_net_name, self.a_client_list, self.a_active, self.a_close, self.a_state, self.a_full, self.a_maxv, self.a_maxh, self.a_away, self.a_extents, self.a_room, self.a_desks, self.a_desk, self.a_wm_desk];
        c.change_property32(PropMode::REPLACE, root, can[0], AtomEnum::ATOM, &can[1..])?;
        self.say_desks();
        self.say_room();
        Ok(())
    }
    /// Where windows can be, in real points as others count.
    fn say_room(&self) {
        let (r, k) = (self.ui.free(self.ui.main()), self.ui.conn.size());
        let _ = self.ui.conn.raw().change_property32(PropMode::REPLACE, self.ui.root, self.a_room, AtomEnum::CARDINAL, &[r.x, r.y, r.w, r.h].map(|v| (v * k) as u32));
    }
    /// What a window is now, for the program it is of.
    fn say_state(&self, i: usize) {
        let c = &self.clients[i];
        let mut v = vec![];
        if c.full.is_some() {
            v.push(self.a_full);
        }
        if c.saved.is_some() && c.part == Part::All {
            v.extend([self.a_maxv, self.a_maxh]);
        }
        if c.hidden {
            v.push(self.a_away);
        }
        let _ = self.ui.conn.change_property32(PropMode::REPLACE, c.win, self.a_state, AtomEnum::ATOM, &v);
        let _ = self.ui.conn.change_property32(PropMode::REPLACE, c.win, self.a_wm_state, self.a_wm_state, &[if c.hidden { 3 } else { 1 }, 0]);
        let k = self.ui.conn.size() as u32;
        let e = if c.full.is_some() { [0; 4] } else { [B, B, B + T, B].map(|v| v as u32 * k) };
        let _ = self.ui.conn.change_property32(PropMode::REPLACE, c.win, self.a_extents, AtomEnum::CARDINAL, &e);
    }
    /// How small and how large a window says it can be.
    fn limits(&self, win: Window) -> ((i32, i32), Option<(i32, i32)>) {
        let h = self.prop(win, AtomEnum::WM_NORMAL_HINTS.into());
        // they say it in points of the screen, and ours may be larger
        let k = self.ui.conn.size().max(1);
        let pair = |bit: u32, at: usize, up: i32| (h.first().is_some_and(|f| f & bit != 0) && h.len() > at + 1).then(|| ((h[at] as i32 + up) / k, (h[at + 1] as i32 + up) / k)).filter(|p| p.0 > 0 && p.1 > 0);
        let least = pair(16, 5, k - 1).map_or((120, 60), |m| (m.0.clamp(120, 4000), m.1.clamp(60, 4000)));
        // some say "at most" and mean no end
        (least, pair(32, 7, 0).filter(|m| m.0 < 10_000 && m.1 < 10_000))
    }
    fn prop(&self, win: Window, a: Atom) -> Vec<u32> {
        self.ui.conn.get_property(false, win, a, AtomEnum::ANY, 0, 64).ok().and_then(|c| c.reply().ok()).and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default()
    }

    /// The whole screen for one window, or back to what it was.
    fn set_full(&mut self, i: usize, on: bool) {
        if on == self.clients[i].full.is_some() {
            return;
        }
        let c = &self.clients[i];
        let s = self.ui.screen_at(c.x + c.w / 2, c.y + c.h / 2);
        if on && c.most.is_some_and(|m| m.0 < s.w || m.1 < s.h) {
            return;
        }
        let c = &mut self.clients[i];
        match c.full.take() {
            Some(at) => (c.x, c.y, c.w, c.h) = at,
            None => {
                c.full = Some((c.x, c.y, c.w, c.h));
                (c.x, c.y, c.w, c.h) = (s.x, s.y, s.w, s.h);
            }
        }
        self.drop_drag();
        self.say_state(i);
        // the panel hears of it before it is covered, or it would come up again
        if self.seen(i) {
            self.focus(i);
        }
        self.apply(i);
        self.draw(i);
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
        if self.menu_event(&ev) {
            return;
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
                    self.terminals();
                    self.snaps = dtui::setting("snap").as_deref() != Some("off");
                    self.count_desks();
                    // the desktop itself is looked after by dtdesk
                    dtwall::cursor::put_on(&self.ui);
                    if old.top != self.ui.theme.top {
                        self.panel_moved();
                        self.say_room();
                    }
                    for i in 0..self.clients.len() {
                        self.draw(i);
                    }
                }
            }
            Event::KeyRelease(e) if self.supers.contains(&e.detail) => {
                if std::mem::take(&mut self.alone) {
                    dtui::spawn("dtsearch");
                }
            }
            Event::KeyPress(e) => {
                self.alone = self.supers.contains(&e.detail);
                let with = u16::from(e.state) & u16::from(ModMask::M1 | ModMask::CONTROL | ModMask::SHIFT | ModMask::M4);
                if let Some(&(_, _, action)) = self.keys.iter().find(|k| k.0 == e.detail && k.1 == with) {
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
                    } else if e.atom == u32::from(AtomEnum::WM_NORMAL_HINTS) {
                        (self.clients[i].least, self.clients[i].most) = self.limits(e.window);
                        self.draw(i);
                    }
                }
            }
            Event::ButtonPress(e) => {
                self.alone = false;
                self.press(e)
            }
            Event::MotionNotify(e) => self.motion(e.root_x as i32, e.root_y as i32),
            Event::ButtonRelease(_) => self.let_go(),
            Event::ClientMessage(e) if e.type_ == self.a_desk => self.go_to(e.data.as_data32()[0] as usize),
            Event::ClientMessage(e) if e.type_ == self.a_wm_desk => {
                let d = e.data.as_data32()[0];
                if let Some(i) = self.by_win(e.window).filter(|_| d == u32::MAX || (d as usize) < self.desks) {
                    self.send_to(i, (d != u32::MAX).then_some(d as usize));
                }
            }
            Event::ClientMessage(e) if e.type_ == self.a_active => {
                if let Some(i) = self.by_win(e.window) {
                    self.focus(i);
                }
            }
            Event::ClientMessage(e) if e.type_ == self.a_close => {
                if self.by_win(e.window).is_some() {
                    self.close(e.window);
                }
            }
            Event::ClientMessage(e) if e.type_ == self.a_change && e.data.as_data32()[0] == 3 => {
                if let Some(i) = self.by_win(e.window) {
                    self.minimize(i);
                }
            }
            Event::ClientMessage(e) if e.type_ == self.a_state => {
                let d = e.data.as_data32();
                let Some(i) = self.by_win(e.window) else { return };
                let want = |is: bool| match d[0] { 0 => false, 1 => true, _ => !is };
                if d[1..3].contains(&self.a_full) {
                    self.set_full(i, want(self.clients[i].full.is_some()));
                }
                if (d[1..3].contains(&self.a_maxv) || d[1..3].contains(&self.a_maxh)) && want(self.filled(i)) != self.filled(i) {
                    self.toggle_max(i);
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
        // some ask for the whole screen from the start; older ones do it by
        // being as large as it, with a wish for no frame
        let bare = self.prop(win, self.a_motif).get(..3).is_some_and(|m| m[0] & 2 != 0 && m[2] == 0);
        let wish = self.prop(win, self.a_state);
        let full = wish.contains(&self.a_full) || bare && w >= on.w && h >= on.h;
        let max = wish.contains(&self.a_maxv) && wish.contains(&self.a_maxh);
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
        // the right button brings a window up too: what its menu does may
        // need the keys
        for b in [ButtonIndex::M1, ButtonIndex::M3] {
            let _ = c.grab_button(false, win, EventMask::BUTTON_PRESS, GrabMode::SYNC, GrabMode::ASYNC, x11rb::NONE, x11rb::NONE, b, ModMask::ANY);
        }
        let _ = c.map_window(win);
        let title = self.title_of(win);
        // those that were open before we began stay on their desktops
        let desk = if self.quiet { self.wish_of(win) } else { Some(self.desk) };
        let (least, most) = self.limits(win);
        self.clients.push(Client { win, frame, x, y, w, h, title, saved: None, part: Part::All, desk, hidden: false, full: None, least, most });
        let i = self.clients.len() - 1;
        self.say_desk_of(i);
        self.say_state(i);
        self.notify(i);
        if self.on_this(i) {
            let _ = self.ui.conn.map_window(frame);
            self.focus(i);
        }
        if max {
            self.toggle_max(i);
        }
        if full {
            self.set_full(i, true);
        }
        if !self.quiet {
            dtchime::play(dtchime::On::Open);
        }
    }

    fn unmanage(&mut self, i: usize, reparent: bool) {
        if self.menu.is_some() {
            self.close_menu();
        }
        let c = self.clients.remove(i);
        dtchime::play(dtchime::On::Close);
        if reparent {
            let _ = self.ui.conn.reparent_window(c.win, self.ui.root, c.x as i16, c.y as i16);
            let _ = self.ui.conn.change_save_set(SetMode::DELETE, c.win);
            let _ = self.ui.conn.delete_property(c.win, self.a_state);
            let _ = self.ui.conn.change_property32(PropMode::REPLACE, c.win, self.a_wm_state, self.a_wm_state, &[0, 0]);
        }
        let _ = self.ui.conn.destroy_window(c.frame);
        if self.active == Some(c.win) {
            self.active = None;
            if let Some(j) = self.topmost() {
                self.focus(j);
                return;
            }
            let _ = self.ui.conn.set_input_focus(InputFocus::POINTER_ROOT, self.ui.root, x11rb::CURRENT_TIME);
        }
        self.publish();
    }

    fn focus(&mut self, i: usize) {
        // what is wanted may be on another desktop
        if !self.on_this(i) {
            let d = self.clients[i].desk.unwrap_or(self.desk);
            self.clients[i].hidden &= false;
            self.say_state(i);
            self.last[d] = Some(self.clients[i].win);
            return self.go_to(d);
        }
        let old = self.active;
        let win = self.clients[i].win;
        if self.clients[i].hidden {
            self.clients[i].hidden = false;
            let _ = self.ui.conn.map_window(self.clients[i].frame);
            self.say_state(i);
        }
        self.active = Some(win);
        if self.over_main() {
            self.publish(); // so that the panel knows before it is covered
        }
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
        if c.full.is_some() {
            let all = ConfigureWindowAux::new().width(c.w as u32).height(c.h as u32);
            let _ = conn.configure_window(c.frame, &all.x(c.x).y(c.y));
            let _ = conn.configure_window(c.win, &all.x(0).y(0));
            return self.notify(i);
        }
        let _ = conn.configure_window(c.frame, &ConfigureWindowAux::new().x(c.x).y(c.y).width((c.w + 2 * B) as u32).height((c.h + T + 2 * B) as u32));
        let _ = conn.configure_window(c.win, &ConfigureWindowAux::new().x(B).y(B + T).width(c.w as u32).height(c.h as u32));
        self.notify(i);
    }

    fn notify(&self, i: usize) {
        let c = &self.clients[i];
        let (dx, dy) = if c.full.is_some() { (0, 0) } else { (B, B + T) };
        let ev = ConfigureNotifyEvent {
            response_type: CONFIGURE_NOTIFY_EVENT,
            sequence: 0,
            event: c.win,
            window: c.win,
            above_sibling: x11rb::NONE,
            x: (c.x + dx) as i16,
            y: (c.y + dy) as i16,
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
            if c.full.is_some() {
                return self.apply(i);
            }
            // what a program asks for itself it gets, whatever it said before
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
        if matches!(e.detail, 4 | 5) {
            return;
        }
        self.focus(i);
        if e.detail == 3 {
            return self.open_menu(i, e.root_x as i32, e.root_y as i32);
        }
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
        } else if (fx >= fw - B || fy >= fh - B) && fy > B + T {
            // the corner pulls both ways, the right and the lower edge one
            if !c.fixed() {
                let corner = fx >= fw - 18 && fy >= fh - 18;
                self.drag = Drag::Resize { frame, sx: e.root_x as i32, sy: e.root_y as i32, w: c.w, h: c.h, wide: corner || fx >= fw - B, high: corner || fy >= fh - B };
            }
        } else {
            self.lifted_from = c.saved.is_none().then_some((c.x, c.y));
            self.drag = Drag::Move { frame, dx: e.root_x as i32 - c.x, dy: e.root_y as i32 - c.y };
        }
    }

    fn motion(&mut self, rx: i32, ry: i32) {
        match self.drag {
            Drag::Move { frame, dx, dy } => {
                if let Some(i) = self.by_frame(frame) {
                    // one that has a part of the screen gets its size back,
                    // once it is clear that it is being moved
                    let c = &self.clients[i];
                    if let Some((.., w, _)) = c.saved {
                        if (rx - dx - c.x).abs().max((ry - dy - c.y).abs()) < 8 {
                            return;
                        }
                        let dx = (rx - c.x) * (w + 2 * B) / (c.w + 2 * B);
                        let at = (rx - dx, c.y);
                        self.clients[i].saved = self.clients[i].saved.map(|s| (at.0, at.1, s.2, s.3));
                        self.free_again(i);
                        self.drag = Drag::Move { frame, dx, dy };
                        return self.motion(rx, ry);
                    }
                    let room = self.ui.free(self.ui.screen_at(rx, ry));
                    let c = &mut self.clients[i];
                    c.x = rx - dx;
                    c.y = (ry - dy).clamp(room.y, room.bottom() - T);
                    let _ = self.ui.conn.configure_window(frame, &ConfigureWindowAux::new().x(c.x).y(c.y));
                    self.notify(i);
                    self.hint(rx, ry);
                }
            }
            Drag::Resize { frame, sx, sy, w, h, wide, high } => {
                if let Some(i) = self.by_frame(frame) {
                    let c = &mut self.clients[i];
                    (c.w, c.h) = c.fit(if wide { w + rx - sx } else { w }, if high { h + ry - sy } else { h });
                    let was = c.saved.take().is_some();
                    self.apply(i);
                    self.draw(i);
                    if was {
                        self.say_state(i);
                    }
                }
            }
            Drag::None => {}
        }
    }

    fn minimize(&mut self, i: usize) {
        self.clients[i].hidden = true;
        self.say_state(i);
        if self.on_this(i) {
            let _ = self.ui.conn.unmap_window(self.clients[i].frame);
        }
        if self.active == Some(self.clients[i].win) {
            self.active = None;
            match self.topmost() {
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
                let here: Vec<usize> = (0..self.clients.len()).filter(|i| self.on_this(*i)).collect();
                let all_hidden = here.iter().all(|i| self.clients[*i].hidden);
                for i in here {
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
                if let Some(j) = (0..n).map(|k| (start + k) % n).find(|j| Some(*j) != cur && self.on_this(*j)) {
                    self.focus(j);
                }
            }
            (Action::Desk(n), _) => self.go_to(n),
            (Action::Step(by, along), _) => self.step(by, along),
            (Action::Arrow(w), Some(i)) => self.arrow(i, w),
            (Action::Menu, Some(i)) => {
                let c = &self.clients[i];
                self.open_menu(i, c.x + B, c.y + T);
            }
            (Action::Close, Some(i)) => self.close(self.clients[i].win),
            (Action::Minimize, Some(i)) => self.minimize(i),
            (Action::Maximize, Some(i)) => self.toggle_max(i),
            (Action::Full, Some(i)) => self.set_full(i, self.clients[i].full.is_none()),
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
            if c.full.is_some() {
                continue;
            }
            c.y = (c.y + by).clamp(top, top + room - T);
            if let Some(s) = &mut c.saved {
                s.1 = (s.1 + by).max(top);
                let a = c.part.of(self.ui.free(main));
                (c.y, c.h) = (a.y, a.h - T - 2 * B);
            }
            self.apply(i);
        }
    }

    /// Screens came, went or changed: every window has to be on one, and
    /// those that filled theirs fill it again.
    fn screens_moved(&mut self) {
        self.say_room();
        for i in 0..self.clients.len() {
            let c = &self.clients[i];
            if c.full.is_some() {
                let s = self.ui.screen_at(c.x + c.w / 2, c.y + c.h / 2);
                let c = &mut self.clients[i];
                (c.x, c.y, c.w, c.h) = (s.x, s.y, s.w, s.h);
                self.apply(i);
                continue;
            }
            let room = self.ui.free(self.ui.screen_at(c.x + c.w / 2, c.y + T));
            let c = &mut self.clients[i];
            let was = (c.x, c.y, c.w, c.h);
            if c.saved.is_some() {
                let a = c.part.of(room);
                (c.x, c.y, c.w, c.h) = (a.x, a.y, a.w - 2 * B, a.h - T - 2 * B);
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

    fn filled(&self, i: usize) -> bool {
        self.clients[i].saved.is_some() && self.clients[i].part == Part::All
    }
    fn toggle_max(&mut self, i: usize) {
        if self.filled(i) {
            self.free_again(i);
        } else {
            self.put_in(i, Part::All);
        }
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
        if c.full.is_some() {
            return;
        }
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
        // grey for a window that has one size only
        let ink = if c.most.is_some() { pal::SHADE } else { pal::BLACK };
        ui.bevel(f, max_x, by, BTN, BTN, true, pal::FACE);
        ui.fill(f, ink, max_x + 4, by + 4, 10, 3);
        ui.fill(f, ink, max_x + 4, by + 4, 1, 10);
        ui.fill(f, ink, max_x + 13, by + 4, 1, 10);
        ui.fill(f, ink, max_x + 4, by + 13, 10, 1);
        ui.bevel(f, min_x, by, BTN, BTN, true, pal::FACE);
        ui.fill(f, pal::BLACK, min_x + 4, by + 12, 10, 2);
        // resize grip
        for d in 0..if c.fixed() { 0 } else { 3 } {
            ui.fill(f, pal::SHADE, fw - 4 - d * 4, fh - 4, 2, 2);
            ui.fill(f, pal::SHADE, fw - 4, fh - 4 - d * 4, 2, 2);
        }
    }
}
