//! Shared look for the Dialtone desktop: chunky bevels, a core X bitmap
//! font, and a small palette. Everything is drawn with plain X11 requests.

use std::error::Error;
use x11rb::connection::{Connection, RequestConnection as _};
use x11rb::protocol::xproto::*;
use x11rb::wrapper::ConnectionExt as _;

pub use x11rb;

mod choose;
mod term;
pub mod keys;
pub mod alarms;

/// A time as the clock on the wall has it here: year, month, day, hour,
/// minute, second, and the day of the year.
pub fn local(t: u64) -> (i32, u32, u32, u32, u32, u32, u32) {
    let t = t as libc::time_t;
    // SAFETY: both point at values of ours, and localtime_r keeps nothing
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    };
    (tm.tm_year + 1900, tm.tm_mon as u32 + 1, tm.tm_mday as u32, tm.tm_hour as u32, tm.tm_min as u32, tm.tm_sec as u32, tm.tm_yday as u32)
}
pub mod drag;
pub mod rec;
pub mod tunes;
mod icons;
mod pets;
mod scale;
mod screens;
mod text;
mod theme;
pub use choose::*;
pub use term::*;
pub use icons::*;
pub use pets::*;
pub use scale::Conn;
pub use screens::*;
pub use text::{row_of, rows, Clip, Text};
pub use theme::*;

/// changes on the root window when menus should close
pub const CLOSE_MENUS: &str = "_DT_CLOSE_MENUS";
pub const PANEL_H: u16 = 30;
pub const PANEL_SELECTION: &str = "_DT_PANEL";
/// Held while the screensaver or the lock is up.
pub const SAVER_ON: &str = "_DT_SAVER_ON";
/// 1 on the root window while something has the whole main screen.
pub const FULL_ON: &str = "_DT_FULL";
pub const NOTICE_PROPERTY: &str = "_DT_NOTICES";

/// Where clicking a notice takes you.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Go {
    Nowhere,
    Mail,
    Calendar,
    /// the window that puts in a newer version
    Update,
    Window(Window),
}

pub use dtkeep::config_dir;

/// Read one `key=value` setting from the desktop config file.
pub fn setting(key: &str) -> Option<String> {
    let text = std::fs::read_to_string(config_dir().join("desktop")).ok()?;
    text.lines().find_map(|l| l.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v.trim().to_string()))
}

pub fn set_setting(key: &str, value: &str) {
    let path = config_dir().join("desktop");
    let _turn = dtkeep::lock();
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        // better not changed than all the others lost
        Err(_) => return,
    };
    let mut lines: Vec<String> = text.lines().filter(|l| l.split_once('=').map(|(k, _)| k) != Some(key)).map(String::from).collect();
    lines.push(format!("{key}={value}"));
    let _ = dtkeep::write(&path, &(lines.join("\n") + "\n"));
}

/// Break text into lines of at most `cols` characters, at spaces if it can.
pub fn wrap(text: &str, cols: usize) -> Vec<String> {
    let cols = cols.max(4);
    let mut out = vec![];
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let mut word: Vec<char> = word.chars().collect();
            if !line.is_empty() && line.chars().count() + 1 + word.len() > cols {
                out.push(std::mem::take(&mut line));
            } else if !line.is_empty() {
                line.push(' ');
            }
            while word.len() > cols {
                let rest = word.split_off(cols);
                out.push(word.into_iter().collect());
                word = rest;
            }
            line.extend(word);
        }
        out.push(line);
    }
    out
}

/// Start a program in the background, detached from us.
pub fn spawn(cmd: &str) {
    let mut c = std::process::Command::new("sh");
    tell_others(&mut c);
    let _ = c.arg("-c").arg(format!("({cmd}\n) >/dev/null 2>&1 &")).status();
}

/// Let menu entries and shortcuts find the other Dialtone programs that
/// sit next to the running one.
pub fn add_own_dir_to_path() {
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        let path = std::env::var("PATH").unwrap_or_default();
        std::env::set_var("PATH", format!("{}:{path}", dir.display()));
    }
}

pub struct Ui {
    pub conn: Conn,
    pub root: Window,
    pub depth: u8,
    pub visual: Visualid,
    /// all of the desktop, over every screen
    pub sw: u16,
    pub sh: u16,
    /// the screens it is on, the main one first
    pub screens: Vec<Area>,
    pub gc: Gcontext,
    /// character cell width / height and baseline offset of the font
    pub cw: i16,
    pub ch: i16,
    pub ascent: i16,
    pub theme: Theme,
    /// which characters the font can draw, if it goes beyond basic English
    glyphs: Option<Vec<bool>>,
}

pub type Res<T> = Result<T, Box<dyn Error>>;

impl Ui {
    pub fn new() -> Res<Ui> {
        dtkeep::trouble::watch(env!("CARGO_PKG_VERSION"), |p| {
            // the one that tells of it must not tell of itself
            if !std::env::current_exe().is_ok_and(|e| e.ends_with("dtreport")) {
                std::env::remove_var("DIALTONE_FAIL");
                spawn(&format!("dtreport '{}'", p.display().to_string().replace('\'', "'\\''")));
            }
        });
        // to try out what comes of a fault
        if std::env::var_os("DIALTONE_FAIL").is_some() {
            panic!("it was asked to fail");
        }
        let (conn, n) = Conn::open(size_for)?;
        keep_size(conn.size());
        let s = &conn.setup().roots[n];
        let (root, depth, visual, sw, sh) = (s.root, s.root_depth, s.root_visual, s.width_in_pixels, s.height_in_pixels);
        let font = conn.generate_id()?;
        let mut opened = false;
        let mut wide = false;
        // the same letters, first with those of other languages too
        let larger: &[&str] = match words_from_now() {
            2 => &["-misc-fixed-medium-r-normal--20-200-75-75-c-100-iso10646-1", "10x20"],
            1 => &["-misc-fixed-bold-r-normal--18-120-100-100-c-90-iso10646-1", "9x18bold"],
            _ => &[],
        };
        for name in larger.iter().copied().chain(["-misc-fixed-bold-r-normal--15-140-75-75-c-90-iso10646-1", "-misc-fixed-medium-r-normal--15-140-75-75-c-90-iso10646-1", "9x15bold", "9x15", "-misc-fixed-medium-r-normal--13-120-75-75-c-80-iso10646-1", "8x13", "fixed"]) {
            if conn.open_font(font, name.as_bytes())?.check().is_ok() {
                opened = true;
                wide = name.ends_with("10646-1");
                break;
            }
        }
        if !opened {
            return Err("no usable X font (not even 'fixed')".into());
        }
        let q = conn.query_font(font)?.reply()?;
        let glyphs = wide.then(|| {
            let mut g = vec![false; 0x1_0000];
            let (lo, hi) = (q.min_char_or_byte2 as usize, q.max_char_or_byte2 as usize);
            for (i, c) in q.char_infos.iter().enumerate() {
                let at = ((q.min_byte1 as usize + i / (hi - lo + 1)) << 8) + lo + i % (hi - lo + 1);
                if let Some(x) = g.get_mut(at) {
                    *x = c.character_width > 0;
                }
            }
            g
        });
        let gc = conn.generate_id()?;
        conn.create_gc(gc, root, &CreateGCAux::new().font(font).graphics_exposures(0))?;
        conn.set_font(font, q.max_bounds.character_width.max(1) as i32, (q.font_ascent + q.font_descent) as i32, q.font_ascent as i32);
        let mut ui = Ui {
            conn,
            root,
            depth,
            visual,
            sw,
            sh,
            screens: vec![],
            gc,
            cw: q.max_bounds.character_width.max(1),
            ch: q.font_ascent + q.font_descent,
            ascent: q.font_ascent,
            theme: Theme::load(),
            glyphs,
        };
        ui.look_at_screens();
        Ok(ui)
    }

    pub fn atom(&self, name: &str) -> Atom {
        self.conn.intern_atom(false, name.as_bytes()).ok().and_then(|c| c.reply().ok()).map(|r| r.atom).unwrap_or(0)
    }

    /// A picture to draw a window in, as large as that has become.
    pub fn fit_buffer(&self, buf: &mut Pixmap, win: Window, w: i32, h: i32) -> Res<()> {
        let _ = self.conn.free_pixmap(*buf);
        *buf = self.conn.generate_id()?;
        self.conn.create_pixmap(self.depth, *buf, win, w.max(1) as u16, h.max(1) as u16)?;
        Ok(())
    }
    pub fn window(&self, x: i16, y: i16, w: u16, h: u16, bg: u32, mask: EventMask, override_redirect: bool) -> Res<Window> {
        let win = self.conn.generate_id()?;
        let aux = CreateWindowAux::new().background_pixel(self.theme.show(bg)).event_mask(mask).override_redirect(override_redirect as u32);
        self.conn.create_window(self.depth, win, self.root, x, y, w.max(1), h.max(1), 0, WindowClass::INPUT_OUTPUT, self.visual, &aux)?;
        Ok(win)
    }

    /// Give a normal application window a title and a close protocol.
    pub fn setup_app(&self, win: Window, title: &str) -> Atom {
        let del = self.atom("WM_DELETE_WINDOW");
        self.set_title(win, title);
        let me = std::env::args().next().unwrap_or_default();
        let me = me.rsplit('/').next().unwrap_or_default();
        self.set_icon(win, OURS.iter().find(|o| o.0 == me).map_or("computer", |o| o.1));
        let _ = self.conn.change_property32(PropMode::REPLACE, win, self.atom("WM_PROTOCOLS"), AtomEnum::ATOM, &[del]);
        del
    }

    /// Say how small a window may become, and how large if that has an end:
    /// the window manager keeps to it.
    pub fn limits(&self, win: Window, least: (i32, i32), most: Option<(i32, i32)>) {
        // in points of the screen, as every program says it
        let k = self.conn.size();
        let m = most.unwrap_or((0, 0));
        let hints = [16 | if most.is_some() { 32 } else { 0 }, 0, 0, 0, 0, least.0 * k, least.1 * k, m.0 * k, m.1 * k, 0, 0, 0, 0, 0, 0, 0, 0, 0].map(|v| v as u32);
        let _ = self.conn.change_property32(PropMode::REPLACE, win, AtomEnum::WM_NORMAL_HINTS, AtomEnum::WM_SIZE_HINTS, &hints);
    }
    /// A window that has one size only.
    pub fn one_size(&self, win: Window, w: i32, h: i32) {
        self.limits(win, (w, h), Some((w, h)));
    }

    pub fn set_title(&self, win: Window, title: &str) {
        let plain: Vec<u8> = title.chars().map(|c| if (c as u32) < 256 { c as u8 } else { b'?' }).collect();
        let _ = self.conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, &plain);
        let _ = self.conn.change_property8(PropMode::REPLACE, win, self.atom("_NET_WM_NAME"), self.atom("UTF8_STRING"), title.as_bytes());
    }

    pub fn fill(&self, d: Drawable, color: u32, x: i32, y: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let _ = self.conn.change_gc(self.gc, &ChangeGCAux::new().foreground(self.theme.show(color)));
        let _ = self.conn.poly_fill_rectangle(d, self.gc, &[Rectangle { x: x as i16, y: y as i16, width: w as u16, height: h as u16 }]);
    }

    /// A two-pixel 3D edge, raised or sunken, around a filled face.
    pub fn bevel(&self, d: Drawable, x: i32, y: i32, w: i32, h: i32, raised: bool, face: u32) {
        let (tl, br, tl2, br2) = if raised { (pal::LIGHT, pal::DARK, face, pal::SHADE) } else { (pal::SHADE, pal::LIGHT, pal::DARK, face) };
        self.fill(d, face, x, y, w, h);
        self.fill(d, tl, x, y, w, 1);
        self.fill(d, tl, x, y, 1, h);
        self.fill(d, br, x, y + h - 1, w, 1);
        self.fill(d, br, x + w - 1, y, 1, h);
        self.fill(d, tl2, x + 1, y + 1, w - 2, 1);
        self.fill(d, tl2, x + 1, y + 1, 1, h - 2);
        self.fill(d, br2, x + 1, y + h - 2, w - 2, 1);
        self.fill(d, br2, x + w - 2, y + 1, 1, h - 2);
    }

    /// Draw text with its top-left corner at (x, y), on a solid background.
    pub fn text(&self, d: Drawable, x: i32, y: i32, fg: u32, bg: u32, s: &str) {
        let (fg, bg) = self.theme.words(fg, bg);
        if let Some(g) = &self.glyphs {
            let chars: Vec<Char2b> = s.chars().take(250).map(|c| if g.get(c as usize) == Some(&true) { c as u16 } else { b'?' as u16 }).map(|c| Char2b { byte1: (c >> 8) as u8, byte2: c as u8 }).collect();
            if !chars.is_empty() {
                let _ = self.conn.change_gc(self.gc, &ChangeGCAux::new().foreground(fg).background(bg));
                let _ = self.conn.image_text16(d, self.gc, x as i16, (y + self.ascent as i32) as i16, &chars);
            }
            return;
        }
        let bytes: Vec<u8> = s.chars().map(|c| if (' '..='~').contains(&c) { c as u8 } else { b'?' }).take(250).collect();
        if bytes.is_empty() {
            return;
        }
        let _ = self.conn.change_gc(self.gc, &ChangeGCAux::new().foreground(fg).background(bg));
        let _ = self.conn.image_text8(d, self.gc, x as i16, (y + self.ascent as i32) as i16, &bytes);
    }

    /// Words over a picture: white with a dark edge, and nothing behind.
    pub fn label(&self, d: Drawable, x: i32, y: i32, s: &str) {
        // a font may miss some; see text()
        let chars: Vec<u16> = s.chars().take(120).map(|c| match &self.glyphs { Some(g) if g.get(c as usize) == Some(&true) => c as u16, None if (' '..='~').contains(&c) => c as u16, _ => b'?' as u16 }).collect();
        if chars.is_empty() {
            return;
        }
        let mut item = vec![chars.len() as u8, 0];
        for c in &chars {
            if self.glyphs.is_some() {
                item.extend(c.to_be_bytes());
            } else {
                item.push(*c as u8);
            }
        }
        for (dx, dy, col) in [(-1, 0, 0), (1, 0, 0), (0, -1, 0), (0, 1, 0), (1, 1, 0), (0, 0, 0xffffff)] {
            let _ = self.conn.change_gc(self.gc, &ChangeGCAux::new().foreground(col));
            let (px, py) = ((x + dx) as i16, (y + dy + self.ascent as i32) as i16);
            let _ = if self.glyphs.is_some() { self.conn.poly_text16(d, self.gc, px, py, &item) } else { self.conn.poly_text8(d, self.gc, px, py, &item) };
        }
    }

    /// Hear of it when the settings change.
    pub fn watch_settings(&self) {
        let _ = self.conn.change_window_attributes(self.root, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE));
    }
    /// Take them in, if this event says they have. True if so.
    pub fn settings_changed(&mut self, e: &x11rb::protocol::Event) -> bool {
        let new = matches!(e, x11rb::protocol::Event::PropertyNotify(p) if p.window == self.root && p.atom == self.atom("_DT_RELOAD"));
        if new {
            self.theme = Theme::load();
            // the layout of the keyboard may be another now
            let s = self.conn.setup();
            let (min, max) = (s.min_keycode, s.max_keycode);
            if let Some(r) = self.conn.get_keyboard_mapping(min, max - min + 1).ok().and_then(|c| c.reply().ok()) {
                if let Ok(mut n) = keys::NEWER.lock() {
                    *n = Some((min, r.keysyms_per_keycode as usize, r.keysyms));
                }
            }
        }
        new
    }

    /// Send a picture, a colour for each point, in as many pieces as it takes.
    pub fn picture(&self, d: Drawable, x: i32, y: i32, w: usize, px: &[u32]) {
        if w == 0 || !self.plain_pixels() {
            return;
        }
        let rows = (self.conn.maximum_request_bytes().saturating_sub(64) / (w * 4)).clamp(1, 256);
        for (i, part) in px.chunks(w * rows).enumerate() {
            let data: Vec<u8> = part.iter().flat_map(|p| p.to_le_bytes()).collect();
            let _ = self.conn.put_image(ImageFormat::Z_PIXMAP, d, self.gc, w as u16, (part.len() / w) as u16, x as i16, (y + (i * rows) as i32) as i16, 0, self.depth, &data);
        }
    }

    /// The same for a picture that has a point for each real one, however
    /// large everything else is. `w` is its real width.
    pub fn sharp_picture(&self, d: Drawable, x: i32, y: i32, w: usize, px: &[u32]) {
        if w == 0 || !self.plain_pixels() {
            return;
        }
        let (c, k) = (self.conn.raw(), self.conn.size());
        let rows = (c.maximum_request_bytes().saturating_sub(64) / (w * 4)).clamp(1, 256);
        for (i, part) in px.chunks(w * rows).enumerate() {
            let data: Vec<u8> = part.iter().flat_map(|p| p.to_le_bytes()).collect();
            let _ = c.put_image(ImageFormat::Z_PIXMAP, d, self.gc, w as u16, (part.len() / w) as u16, (x * k) as i16, (y * k + (i * rows) as i32) as i16, 0, self.depth, &data);
        }
    }

    /// Is a character in the desktop's font?
    pub fn has_letter(&self, c: char) -> bool {
        match &self.glyphs {
            Some(g) => g.get(c as usize).copied().unwrap_or(false),
            None => (' '..='~').contains(&c) || ('\u{a0}'..='\u{ff}').contains(&c),
        }
    }
    pub fn text_w(&self, s: &str) -> i32 {
        s.chars().count() as i32 * self.cw as i32
    }

    /// A push button with centred text.
    pub fn button(&self, d: Drawable, x: i32, y: i32, w: i32, h: i32, label: &str, down: bool) {
        let face = if down { pal::PAPER } else { pal::FACE };
        self.bevel(d, x, y, w, h, !down, face);
        let o = down as i32;
        self.text(d, x + (w - self.text_w(label)) / 2 + o, y + (h - self.ch as i32) / 2 + o, pal::BLACK, face, label);
    }

    /// As much of a line as fits in so many letters. Two dots stand for the rest.
    pub fn cut(s: &str, n: usize) -> String {
        if s.chars().count() <= n {
            return s.into();
        }
        let t: String = s.chars().take(n.saturating_sub(2)).collect();
        format!("{}..", t.trim_end())
    }

    /// Keep the keys for a menu that is open, so Esc and the arrows work.
    pub fn hold_keys(&self, win: Window, on: bool) {
        if on {
            let _ = self.conn.grab_keyboard(true, win, x11rb::CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC);
        } else {
            let _ = self.conn.ungrab_keyboard(x11rb::CURRENT_TIME);
        }
    }

    /// Ask our own menus to let go of the mouse and the keys.
    pub fn close_menus(&self) {
        let _ = self.conn.change_property8(PropMode::REPLACE, self.root, self.atom(CLOSE_MENUS), AtomEnum::STRING, b"1");
        let _ = self.conn.sync();
    }

    /// Can we send pictures as plain 32-bit pixels?
    pub fn plain_pixels(&self) -> bool {
        let s = self.conn.setup();
        self.depth >= 24 && s.image_byte_order == ImageOrder::LSB_FIRST && s.pixmap_formats.iter().any(|f| f.depth == self.depth && f.bits_per_pixel == 32)
    }

    /// The window the user is working in.
    pub fn active_window(&self) -> Window {
        self.conn.get_property(false, self.root, self.atom("_NET_ACTIVE_WINDOW"), AtomEnum::WINDOW, 0, 1).ok().and_then(|c| c.reply().ok()).and_then(|r| r.value32().and_then(|mut v| v.next())).unwrap_or(0)
    }

    /// Tell the user something, by way of the panel. It is left as a line
    /// on the root window, which the panel takes away as it reads it; with
    /// no panel running nothing is left behind.
    pub fn notify(&self, title: &str, text: &str, go: Go) {
        let go = match go {
            Go::Nowhere => "-".to_string(),
            Go::Mail => "mail".to_string(),
            Go::Calendar => "calendar".to_string(),
            Go::Update => "update".to_string(),
            Go::Window(w) => w.to_string(),
        };
        self.leave_notice(title, text, &go)
    }
    /// A click on this one opens a folder.
    pub fn notify_folder(&self, title: &str, text: &str, dir: &std::path::Path) {
        self.leave_notice(title, text, &format!("folder={}", dir.display()))
    }
    /// A click on this one opens a picture to be drawn on.
    pub fn notify_edit(&self, title: &str, text: &str, file: &std::path::Path) {
        self.leave_notice(title, text, &format!("edit={}", file.display()))
    }
    /// A click on this one opens what others share with us in a world.
    pub fn notify_shared(&self, title: &str, text: &str, addr: &str) {
        self.leave_notice(title, text, &format!("shared={addr}"))
    }
    /// A click on this one opens the chat of a world, or goes into it.
    pub fn notify_place(&self, title: &str, text: &str, addr: &str, chat: bool) {
        self.leave_notice(title, text, &format!("{}={addr}", if chat { "chat" } else { "world" }))
    }
    fn leave_notice(&self, title: &str, text: &str, go: &str) {
        let owner = self.conn.get_selection_owner(self.atom(PANEL_SELECTION)).ok().and_then(|c| c.reply().ok()).map_or(0, |r| r.owner);
        if owner == 0 {
            return;
        }
        let clean = |s: &str, n: usize| s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(n).collect::<String>();
        let line = format!("{}\t{}\t{}\n", clean(go, 2000), clean(title, 60), clean(text, 300));
        let _ = self.conn.change_property8(PropMode::APPEND, self.root, self.atom(NOTICE_PROPERTY), self.atom("UTF8_STRING"), line.as_bytes());
    }

    /// Tell the window manager and panel to re-read the settings file.
    pub fn announce_settings(&self) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u32).unwrap_or(0);
        let _ = self.conn.change_property32(PropMode::REPLACE, self.root, self.atom("_DT_RELOAD"), AtomEnum::CARDINAL, &[t]);
        // wait until it has arrived: whoever says it may be about to finish,
        // and what a program left behind unread is thrown away
        let _ = self.conn.sync();
    }

    /// Is the screensaver or the lock up?
    pub fn saver_on(&self) -> bool {
        self.conn.get_selection_owner(self.atom(SAVER_ON)).ok().and_then(|c| c.reply().ok()).is_some_and(|r| r.owner != 0)
    }

    /// Has some window the whole of the main screen?
    pub fn full_on(&self) -> bool {
        self.conn.get_property(false, self.root, self.atom(FULL_ON), AtomEnum::CARDINAL, 0, 1).ok().and_then(|c| c.reply().ok()).and_then(|r| r.value32().and_then(|mut v| v.next())) == Some(1)
    }

    pub fn flush(&self) {
        let _ = self.conn.flush();
    }

    pub fn keymap(&self) -> Res<Keymap> {
        let s = self.conn.setup();
        let (min, max) = (s.min_keycode, s.max_keycode);
        let r = self.conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
        Ok(Keymap { min, per: r.keysyms_per_keycode as usize, syms: r.keysyms, dead: std::cell::Cell::new(None) })
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    Char(char),
    Enter,
    Backspace,
    Escape,
    Tab,
    Left,
    Right,
    Up,
    Down,
    PageUp,
    Home,
    End,
    Delete,
    PageDown,
    Insert,
    F(u8),
    Other,
}

pub struct Keymap {
    min: u8,
    per: usize,
    syms: Vec<u32>,
    /// an accent waiting for its letter
    dead: std::cell::Cell<Option<usize>>,
}

impl Keymap {
    /// The keycode that produces a keysym, for grabbing shortcuts.
    pub fn keycode_for(&self, sym: u32) -> Option<u8> {
        (0..self.syms.len() / self.per.max(1)).find(|i| self.syms[i * self.per] == sym).map(|i| self.min + i as u8)
    }

    /// What a key press means, given the state of Shift, Caps Lock and the
    /// rest that came with it.
    pub fn lookup(&self, code: u8, state: u16) -> Key {
        let (shift, caps, num, altgr) = (state & 1 != 0, state & 2 != 0, state & 0x10 != 0, state & 0x80 != 0);
        // a table that came after ours counts
        let newer = keys::NEWER.lock().ok();
        let (min, per, syms) = match newer.as_ref().and_then(|n| n.as_ref()) {
            Some((min, per, syms)) => (*min, *per, syms.as_slice()),
            None => (self.min, self.per, self.syms.as_slice()),
        };
        let base = (code.saturating_sub(min)) as usize * per;
        let get = |i: usize| if i < per { syms.get(base + i).copied().unwrap_or(0) } else { 0 };
        // two symbols for each keyboard layout, then those with AltGr
        let mut at = if altgr && get(4) != 0 { 4 } else if state & 0x6000 != 0 && get(2) != 0 { 2 } else { 0 };
        if altgr && at == 0 && get(2) != 0 {
            at = 2;
        }
        let (s0, s1) = (get(at), get(at + 1));
        let pad = |s: u32| (0xffaa..=0xffb9).contains(&s);
        let shift = if pad(s1) && !pad(s0) { shift != num } else { shift };
        let sym = if !shift {
            s0
        } else if s1 != 0 {
            s1
        } else if (0x61..=0x7a).contains(&s0) {
            s0 - 0x20
        } else {
            s0
        };
        if (0xfe50..0xfe50 + ACCENTS.len() as u32).contains(&sym) {
            self.dead.set(Some((sym - 0xfe50) as usize));
            return Key::Other;
        }
        if let Some(mut c) = keysym_char(sym) {
            if caps && c.is_alphabetic() {
                let other: Vec<char> = if c.is_lowercase() { c.to_uppercase().collect() } else { c.to_lowercase().collect() };
                if let [o] = other[..] {
                    c = o;
                }
            }
            if let Some(a) = self.dead.take() {
                let mut pairs = ACCENTS[a].split(' ').filter(|p| !p.is_empty()).map(|p| p.chars());
                c = pairs.find_map(|mut p| (p.next() == Some(c)).then(|| p.next())).flatten().unwrap_or(c);
            }
            return Key::Char(c);
        }
        // Shift and its like don't use up a waiting accent
        if !(0xffe1..=0xffee).contains(&sym) && !(0xfe01..=0xfe13).contains(&sym) {
            self.dead.set(None);
        }
        match sym {
            0xff0d | 0xff8d => Key::Enter,
            0xff08 => Key::Backspace,
            0xff1b => Key::Escape,
            0xff09 | 0xfe20 => Key::Tab,
            0xff51 | 0xff96 => Key::Left,
            0xff52 | 0xff97 => Key::Up,
            0xff53 | 0xff98 => Key::Right,
            0xff54 | 0xff99 => Key::Down,
            0xff50 | 0xff95 => Key::Home,
            0xff57 | 0xff9c => Key::End,
            0xffff | 0xff9f => Key::Delete,
            0xff55 | 0xff9a => Key::PageUp,
            0xff56 | 0xff9b => Key::PageDown,
            0xff63 | 0xff9e => Key::Insert,
            0xffbe..=0xffc9 => Key::F((sym - 0xffbd) as u8),
            _ => Key::Other,
        }
    }
}

/// What each accent key makes of the letter after it, from grave to ogonek.
const ACCENTS: [&str; 13] = [
    "aà eè iì oò uù AÀ EÈ IÌ OÒ UÙ nǹ NǸ",
    "aá eé ií oó uú yý AÁ EÉ IÍ OÓ UÚ YÝ cć CĆ lĺ LĹ nń NŃ rŕ RŔ sś SŚ zź ZŹ ''",
    "aâ eê iî oô uû AÂ EÊ IÎ OÔ UÛ cĉ CĈ gĝ GĜ hĥ HĤ jĵ JĴ sŝ SŜ wŵ WŴ yŷ YŶ",
    "aã nñ oõ AÃ NÑ OÕ iĩ IĨ uũ UŨ",
    "aā eē iī oō uū AĀ EĒ IĪ OŌ UŪ",
    "aă AĂ gğ GĞ uŭ UŬ eĕ EĔ oŏ OŎ iĭ IĬ",
    "cċ CĊ eė EĖ gġ GĠ zż ZŻ Iİ",
    "aä eë iï oö uü yÿ AÄ EË IÏ OÖ UÜ YŸ",
    "aå AÅ uů UŮ",
    "oő OŐ uű UŰ",
    "cč CČ dď DĎ eě EĚ nň NŇ rř RŘ sš SŠ tť TŤ zž ZŽ lľ LĽ",
    "cç CÇ sş SŞ tţ TŢ kķ KĶ lļ LĻ nņ NŅ gģ GĢ rŗ RŖ",
    "aą AĄ eę EĘ iį IĮ uų UŲ",
];

const LATIN2: &str = "\u{a0}Ą˘Ł¤ĽŚ§¨ŠŞŤŹ\u{ad}ŽŻ°ą˛ł´ľśˇ¸šşťź˝žżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";
const CYRILLIC: &str = "юабцдефгхийклмнопярстужвьызшэщчъЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ";
const GREEK: &str = "ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣ ΤΥΦΧΨΩ       αβγδεζηθικλμνξοπρσςτυφχψω";

/// The character a key's symbol stands for.
fn keysym_char(s: u32) -> Option<char> {
    let nth = |t: &str, i: u32| t.chars().nth(i as usize).filter(|c| *c != ' ');
    match s {
        0x20..=0x7e | 0xa0..=0xff => char::from_u32(s),
        0x1a0..=0x1ff => nth(LATIN2, s - 0x1a0),
        0x6a3 => Some('ё'),
        0x6b3 => Some('Ё'),
        0x6a4..=0x6af => nth("єѕіїјљњћќґўџ", s - 0x6a4),
        0x6b4..=0x6bf => nth("ЄЅІЇЈЉЊЋЌҐЎЏ", s - 0x6b4),
        0x6c0..=0x6ff => nth(CYRILLIC, s - 0x6c0),
        0x7c1..=0x7f9 => nth(GREEK, s - 0x7c1),
        0x20ac => Some('€'),
        0xffb0..=0xffb9 => char::from_u32(s - 0xffb0 + 0x30),
        0xffaa..=0xffaf => nth("*+,-./", s - 0xffaa),
        0x100_0100..=0x110_ffff => char::from_u32(s - 0x100_0000).filter(|c| !c.is_control()),
        _ => None,
    }
}

/// As many of these hints, from the first, as fit in `cols`.
pub fn hints(all: &[&str], cols: usize) -> String {
    let mut out = String::new();
    for h in all {
        if !out.is_empty() && out.chars().count() + 3 + h.chars().count() > cols {
            break;
        }
        if !out.is_empty() {
            out.push_str("   ");
        }
        out.push_str(h);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn keys(syms: &[u32]) -> Keymap {
        let mut s = syms.to_vec();
        s.resize(7, 0);
        s.extend([0xfe51, 0xfe57, 0, 0, 0, 0, 0, 0x65, 0x45, 0, 0, 0x20ac, 0, 0, 0xffe1, 0, 0, 0, 0, 0, 0]);
        Keymap { min: 8, per: 7, syms: s, dead: Default::default() }
    }
    #[test]
    fn letters_and_accents() {
        let k = keys(&[0x61, 0x41]);
        assert_eq!([k.lookup(8, 0), k.lookup(8, 1), k.lookup(8, 2), k.lookup(8, 3)], [Key::Char('a'), Key::Char('A'), Key::Char('A'), Key::Char('a')]);
        // an accent, Shift, then the letter
        assert_eq!([k.lookup(9, 0), k.lookup(11, 0), k.lookup(10, 1), k.lookup(10, 0)], [Key::Other, Key::Other, Key::Char('É'), Key::Char('e')]);
        assert_eq!((k.lookup(9, 1), k.lookup(8, 0)), (Key::Other, Key::Char('ä')));
        assert_eq!(k.lookup(10, 0x80), Key::Char('€'));
    }
    #[test]
    fn number_pad_and_layouts() {
        let k = keys(&[0xff95, 0xffb7]);
        assert_eq!([k.lookup(8, 0), k.lookup(8, 0x10), k.lookup(8, 1), k.lookup(8, 0x11)], [Key::Home, Key::Char('7'), Key::Char('7'), Key::Home]);
        let k = keys(&[0x66, 0x46, 0x6c1, 0x6e1]);
        assert_eq!([k.lookup(8, 0), k.lookup(8, 0x2000), k.lookup(8, 0x2001), k.lookup(8, 0x2002)], [Key::Char('f'), Key::Char('а'), Key::Char('А'), Key::Char('А')]);
        assert_eq!([keysym_char(0x7e1), keysym_char(0x7f9), keysym_char(0x7d2), keysym_char(0x1b3), keysym_char(0x1000_161), keysym_char(0xffaf)], [Some('α'), Some('ω'), Some('Σ'), Some('ł'), Some('š'), Some('/')]);
        assert!(LATIN2.chars().count() == 96 && CYRILLIC.chars().count() == 64);
    }
    #[test]
    fn hints_fit() {
        assert_eq!(hints(&["one", "two", "three"], 10), "one   two");
        assert_eq!(hints(&["much too long"], 4), "much too long");
    }
}
