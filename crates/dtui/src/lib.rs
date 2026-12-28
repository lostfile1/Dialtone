//! Shared look for the Dialtone desktop: chunky bevels, a core X bitmap
//! font, and a small palette. Everything is drawn with plain X11 requests.

use std::error::Error;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

pub use x11rb;

pub mod pal {
    pub const DESK: u32 = 0x1f7a7a;
    pub const FACE: u32 = 0xc3c0b8;
    pub const LIGHT: u32 = 0xffffff;
    pub const SHADE: u32 = 0x85827a;
    pub const DARK: u32 = 0x1c1a18;
    pub const TITLE: u32 = 0x4b2a8c;
    pub const TITLE2: u32 = 0x18a0a0;
    pub const TITLE_OFF: u32 = 0x7d7a74;
    pub const ACCENT: u32 = 0xf2c230;
    pub const HOT: u32 = 0xe0408a;
    pub const WHITE: u32 = 0xffffff;
    pub const BLACK: u32 = 0x000000;
    pub const PAPER: u32 = 0xfbf8ee;
}

pub const PANEL_H: u16 = 30;
pub const PANEL_SELECTION: &str = "_DT_PANEL";
pub const NOTICE_PROPERTY: &str = "_DT_NOTICES";

/// Where clicking a notice takes you.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Go {
    Nowhere,
    Mail,
    Calendar,
    Window(Window),
}

/// The colours a person can change in Settings.
#[derive(Clone, Copy)]
pub struct Theme {
    pub desk: u32,
    pub title: u32,
    pub title2: u32,
    pub accent: u32,
    pub clock24: bool,
}

pub const THEMES: [(&str, &str, [u32; 4]); 5] = [
    ("teal", "Teal & Violet", [0x1f7a7a, 0x4b2a8c, 0x18a0a0, 0xf2c230]),
    ("sunset", "Sunset", [0x7a3b5c, 0xb8402c, 0xf09a2a, 0xffe08a]),
    ("slate", "Slate", [0x3a4658, 0x1d2f6f, 0x8a94a8, 0xe0408a]),
    ("mint", "Mint", [0x4f9a80, 0x1f5f4f, 0x9ad8b0, 0xff8a5c]),
    ("midnight", "Midnight", [0x141428, 0x6a1fb0, 0xe0408a, 0x30e0d0]),
];

pub fn config_dir() -> std::path::PathBuf {
    if let Ok(x) = std::env::var("XDG_CONFIG_HOME") {
        return std::path::PathBuf::from(x).join("dialtone");
    }
    std::path::PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".config/dialtone")
}

/// Read one `key=value` setting from the desktop config file.
pub fn setting(key: &str) -> Option<String> {
    let text = std::fs::read_to_string(config_dir().join("desktop")).ok()?;
    text.lines().find_map(|l| l.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v.trim().to_string()))
}

pub fn set_setting(key: &str, value: &str) {
    let path = config_dir().join("desktop");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = text.lines().filter(|l| l.split_once('=').map(|(k, _)| k) != Some(key)).map(String::from).collect();
    lines.push(format!("{key}={value}"));
    let _ = std::fs::create_dir_all(config_dir());
    let _ = std::fs::write(path, lines.join("\n") + "\n");
}

impl Theme {
    pub fn load() -> Theme {
        let id = setting("theme").unwrap_or_default();
        let c = THEMES.iter().find(|t| t.0 == id).unwrap_or(&THEMES[0]).2;
        Theme { desk: c[0], title: c[1], title2: c[2], accent: c[3], clock24: setting("clock").as_deref() != Some("12") }
    }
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
    let _ = std::process::Command::new("sh").arg("-c").arg(format!("({cmd}\n) >/dev/null 2>&1 &")).status();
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
    pub conn: RustConnection,
    pub root: Window,
    pub depth: u8,
    pub visual: Visualid,
    pub sw: u16,
    pub sh: u16,
    pub gc: Gcontext,
    /// character cell width / height and baseline offset of the font
    pub cw: i16,
    pub ch: i16,
    pub ascent: i16,
    pub theme: Theme,
}

pub type Res<T> = Result<T, Box<dyn Error>>;

impl Ui {
    pub fn new() -> Res<Ui> {
        let (conn, n) = x11rb::connect(None)?;
        let s = &conn.setup().roots[n];
        let (root, depth, visual, sw, sh) = (s.root, s.root_depth, s.root_visual, s.width_in_pixels, s.height_in_pixels);
        let font = conn.generate_id()?;
        let mut opened = false;
        for name in ["9x15bold", "9x15", "8x13", "fixed"] {
            if conn.open_font(font, name.as_bytes())?.check().is_ok() {
                opened = true;
                break;
            }
        }
        if !opened {
            return Err("no usable X font (not even 'fixed')".into());
        }
        let q = conn.query_font(font)?.reply()?;
        let gc = conn.generate_id()?;
        conn.create_gc(gc, root, &CreateGCAux::new().font(font).graphics_exposures(0))?;
        Ok(Ui {
            conn,
            root,
            depth,
            visual,
            sw,
            sh,
            gc,
            cw: q.max_bounds.character_width.max(1),
            ch: q.font_ascent + q.font_descent,
            ascent: q.font_ascent,
            theme: Theme::load(),
        })
    }

    pub fn atom(&self, name: &str) -> Atom {
        self.conn.intern_atom(false, name.as_bytes()).ok().and_then(|c| c.reply().ok()).map(|r| r.atom).unwrap_or(0)
    }

    pub fn window(&self, x: i16, y: i16, w: u16, h: u16, bg: u32, mask: EventMask, override_redirect: bool) -> Res<Window> {
        let win = self.conn.generate_id()?;
        let aux = CreateWindowAux::new().background_pixel(bg).event_mask(mask).override_redirect(override_redirect as u32);
        self.conn.create_window(self.depth, win, self.root, x, y, w.max(1), h.max(1), 0, WindowClass::INPUT_OUTPUT, self.visual, &aux)?;
        Ok(win)
    }

    /// Give a normal application window a title and a close protocol.
    pub fn setup_app(&self, win: Window, title: &str) -> Atom {
        let del = self.atom("WM_DELETE_WINDOW");
        let _ = self.conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, title.as_bytes());
        let _ = self.conn.change_property32(PropMode::REPLACE, win, self.atom("WM_PROTOCOLS"), AtomEnum::ATOM, &[del]);
        del
    }

    pub fn set_title(&self, win: Window, title: &str) {
        let _ = self.conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, title.as_bytes());
    }

    pub fn fill(&self, d: Drawable, color: u32, x: i32, y: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let _ = self.conn.change_gc(self.gc, &ChangeGCAux::new().foreground(color));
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
        let bytes: Vec<u8> = s.chars().map(|c| if (' '..='~').contains(&c) { c as u8 } else { b'?' }).take(250).collect();
        if bytes.is_empty() {
            return;
        }
        let _ = self.conn.change_gc(self.gc, &ChangeGCAux::new().foreground(fg).background(bg));
        let _ = self.conn.image_text8(d, self.gc, x as i16, (y + self.ascent as i32) as i16, &bytes);
    }

    pub fn text_w(&self, s: &str) -> i32 {
        s.chars().count() as i32 * self.cw as i32
    }

    /// A push button with centred text.
    pub fn button(&self, d: Drawable, x: i32, y: i32, w: i32, h: i32, label: &str, down: bool) {
        self.bevel(d, x, y, w, h, !down, pal::FACE);
        let o = down as i32;
        self.text(d, x + (w - self.text_w(label)) / 2 + o, y + (h - self.ch as i32) / 2 + o, pal::BLACK, pal::FACE, label);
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
        let owner = self.conn.get_selection_owner(self.atom(PANEL_SELECTION)).ok().and_then(|c| c.reply().ok()).map_or(0, |r| r.owner);
        if owner == 0 {
            return;
        }
        let clean = |s: &str, n: usize| s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(n).collect::<String>();
        let go = match go {
            Go::Nowhere => "-".to_string(),
            Go::Mail => "mail".to_string(),
            Go::Calendar => "calendar".to_string(),
            Go::Window(w) => w.to_string(),
        };
        let line = format!("{go}\t{}\t{}\n", clean(title, 60), clean(text, 300));
        let _ = self.conn.change_property8(PropMode::APPEND, self.root, self.atom(NOTICE_PROPERTY), self.atom("UTF8_STRING"), line.as_bytes());
    }

    /// Tell the window manager and panel to re-read the settings file.
    pub fn announce_settings(&self) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u32).unwrap_or(0);
        let _ = self.conn.change_property32(PropMode::REPLACE, self.root, self.atom("_DT_RELOAD"), AtomEnum::CARDINAL, &[t]);
    }

    pub fn flush(&self) {
        let _ = self.conn.flush();
    }

    pub fn keymap(&self) -> Res<Keymap> {
        let s = self.conn.setup();
        let (min, max) = (s.min_keycode, s.max_keycode);
        let r = self.conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
        Ok(Keymap { min, per: r.keysyms_per_keycode as usize, syms: r.keysyms })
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
    F(u8),
    Other,
}

pub struct Keymap {
    min: u8,
    per: usize,
    syms: Vec<u32>,
}

impl Keymap {
    /// The keycode that produces a keysym, for grabbing shortcuts.
    pub fn keycode_for(&self, sym: u32) -> Option<u8> {
        (0..self.syms.len() / self.per.max(1)).find(|i| self.syms[i * self.per] == sym).map(|i| self.min + i as u8)
    }

    pub fn lookup(&self, code: u8, shift: bool) -> Key {
        let base = (code.saturating_sub(self.min)) as usize * self.per;
        let get = |i: usize| self.syms.get(base + i).copied().unwrap_or(0);
        let (s0, s1) = (get(0), if self.per > 1 { get(1) } else { 0 });
        let sym = if shift {
            if s1 != 0 { s1 } else if (0x61..=0x7a).contains(&s0) { s0 - 0x20 } else { s0 }
        } else {
            s0
        };
        match sym {
            0x20..=0x7e => Key::Char(sym as u8 as char),
            0xff0d | 0xff8d => Key::Enter,
            0xff08 => Key::Backspace,
            0xff1b => Key::Escape,
            0xff09 => Key::Tab,
            0xff51 => Key::Left,
            0xff52 => Key::Up,
            0xff53 => Key::Right,
            0xff54 => Key::Down,
            0xffb0..=0xffb9 => Key::Char((b'0' + (sym - 0xffb0) as u8) as char),
            0xffae => Key::Char('.'),
            0xff50 => Key::Home,
            0xff57 => Key::End,
            0xffff => Key::Delete,
            0xff55 => Key::PageUp,
            0xff56 => Key::PageDown,
            0xffbe..=0xffc9 => Key::F((sym - 0xffbd) as u8),
            _ => Key::Other,
        }
    }
}
