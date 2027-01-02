//! dtpaint - Paint: a small painting program. What it makes are PNG files,
//! which can be the background of the desktop or hang in a frame in a room.
//!
//! dtpaint [PICTURE]

mod canvas;

use canvas::{At, Canvas};
use dtui::{pal, Choose, Key, Res, Said, Ui};
use std::path::PathBuf;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const BAR: i32 = 34;
const SIDE: i32 = 78;
const FOOT: i32 = 68;
const BUTTONS: [&str; 8] = ["New", "Open", "Save", "Save as", "Undo", "Redo", "Picture", "Background"];
/// how high a tool's button is
const TH: i32 = 22;
const TOOLS: [(&str, Tool, char); 15] = [("Pencil", Tool::Pencil, 'p'), ("Brush", Tool::Brush, 'b'), ("Rubber", Tool::Rubber, 'e'), ("Spray", Tool::Spray, 'a'), ("Fill", Tool::Fill, 'f'), ("Pick", Tool::Pick, 'i'), ("Line", Tool::Line, 'l'), ("Box", Tool::Box, 'r'), ("Block", Tool::FullBox, 'g'), ("Oval", Tool::Oval, 'o'), ("Disc", Tool::FullOval, 'v'), ("Text", Tool::Text, 't'), ("Arrow", Tool::Arrow, 'w'), ("Blur", Tool::Blur, 'u'), ("Crop", Tool::Crop, 'c')];
const SIZES: [i32; 5] = [1, 2, 4, 8, 16];
const INKS: [u32; 32] = [
    0x1c1a18, 0x55524c, 0x85827a, 0xc3c0b8, 0xffffff, 0x6b2a1e, 0xb8402c, 0xe87050, 0xf0a030, 0xf2c230, 0xfcf0a0, 0x5a7020, 0x2c9a44, 0x8ad070, 0x105858, 0x18a0a0,
    0x7a4a24, 0xb98850, 0xecc890, 0xf6d3b0, 0xffd0d8, 0xe0408a, 0x9a2060, 0x4b2a8c, 0x8a60d0, 0xc8b0f0, 0x1c2c70, 0x2860c8, 0x60a8f0, 0xb8e0f8, 0x203a2c, 0xa8a040,
];
const SHEETS: [(&str, i32, i32); 5] = [("Small, 160 x 120", 160, 120), ("Card, 320 x 200", 320, 200), ("Frame, 480 x 320", 480, 320), ("Large, 640 x 400", 640, 400), ("Big, 960 x 600", 960, 600)];
const DO: [&str; 3] = ["Mirror it", "Turn it right", "Clear it"];
/// what a picture that is opened may measure
const MOST: usize = 3840;

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Pencil,
    Brush,
    Rubber,
    Spray,
    Fill,
    Pick,
    Line,
    Box,
    FullBox,
    Oval,
    FullOval,
    Text,
    /// a line with a head, to point at something
    Arrow,
    /// what is in a box made unreadable
    Blur,
    /// only what is in a box stays
    Crop,
}

#[derive(Clone, Copy, PartialEq)]
enum Next {
    Sheet(i32, i32),
    Open,
    Close,
}
#[derive(Clone, PartialEq)]
enum Ask {
    Name,
    Drop(Next),
    /// new sheet, or the size of this one
    Sheets(bool),
}

struct Paint {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    c: Canvas,
    /// the sheet as it was when a shape was begun, and where
    from: Option<(At, Canvas)>,
    last: At,
    button: u8,
    puffs: u32,
    undo: Vec<Canvas>,
    redo: Vec<Canvas>,
    changed: bool,
    path: Option<PathBuf>,
    tool: Tool,
    size: usize,
    ink: [u32; 2],
    zoom: i32,
    off: At,
    /// words being typed, and where
    words: Option<(At, String)>,
    ask: Option<Ask>,
    line: String,
    said: String,
    choose: Option<Choose>,
    mouse: At,
}

fn main() -> Res<()> {
    let ui = Ui::new()?;
    let (w, h) = (748, 560);
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Paint");
    ui.limits(win, (590, 440), None);
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    ui.watch_settings();
    let keys = ui.keymap()?;
    let mut p = Paint { ui, win, buf, w, h, c: Canvas::new(480, 320), from: None, last: (0, 0), button: 0, puffs: 0, undo: vec![], redo: vec![], changed: false, path: None, tool: Tool::Pencil, size: 2, ink: [INKS[0], INKS[4]], zoom: 1, off: (0, 0), words: None, ask: None, line: String::new(), said: String::new(), choose: None, mouse: (0, 0) };
    if let Some(f) = std::env::args_os().nth(1) {
        let f = PathBuf::from(f);
        p.open(std::path::absolute(&f).unwrap_or(f));
    }
    p.fit();
    p.title();
    loop {
        p.draw();
        p.ui.flush();
        let mut next = Some(p.ui.conn.wait_for_event()?);
        while let Some(ev) = next {
            p.ui.settings_changed(&ev);
            match ev {
                Event::KeyPress(e) => {
                    let st = u16::from(e.state);
                    if !p.key(keys.lookup(e.detail, st), st & 1 != 0, st & 4 != 0) {
                        return Ok(());
                    }
                }
                Event::ButtonPress(e) => p.press(e.event_x as i32, e.event_y as i32, e.detail, e.time),
                Event::MotionNotify(e) => p.motion(e.event_x as i32, e.event_y as i32, u16::from(e.state) & 1 != 0),
                Event::ButtonRelease(e) if e.detail == p.button => p.let_go(),
                Event::ConfigureNotify(e) if (e.width as i32, e.height as i32) != (p.w, p.h) => {
                    (p.w, p.h) = (e.width as i32, e.height as i32);
                    p.ui.fit_buffer(&mut p.buf, p.win, e.width as i32, e.height as i32)?;
                    p.choose = None;
                    p.fit();
                }
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => {
                    if !p.leave(Next::Close) {
                        return Ok(());
                    }
                }
                _ => {}
            }
            next = p.ui.conn.poll_for_event()?;
        }
    }
}

impl Paint {
    /// Where the sheet is shown: x, y, width, height.
    fn area(&self) -> (i32, i32, i32, i32) {
        (SIDE + 4, BAR + 2, (self.w - SIDE - 12).max(40), (self.h - BAR - FOOT - 6).max(40))
    }
    /// The largest whole size at which all of it can be seen.
    fn fit(&mut self) {
        let (_, _, w, h) = self.area();
        self.zoom = ((w - 4) / self.c.w).min((h - 4) / self.c.h).clamp(1, 8);
        self.scroll(0, 0);
    }
    fn scroll(&mut self, dx: i32, dy: i32) {
        let (_, _, w, h) = self.area();
        let most = |size: i32, view: i32| (size - (view - 4) / self.zoom).max(0);
        self.off = ((self.off.0 + dx).clamp(0, most(self.c.w, w)), (self.off.1 + dy).clamp(0, most(self.c.h, h)));
    }
    /// The top left of the sheet in the window; in the middle if it fits.
    fn corner(&self) -> At {
        let (x, y, w, h) = self.area();
        let mid = |size: i32, view: i32| ((view - size * self.zoom) / 2).max(2);
        (x + mid(self.c.w, w) - self.off.0 * self.zoom, y + mid(self.c.h, h) - self.off.1 * self.zoom)
    }
    fn on_sheet(&self, x: i32, y: i32) -> At {
        let c = self.corner();
        ((x - c.0).div_euclid(self.zoom), (y - c.1).div_euclid(self.zoom))
    }
    fn title(&self) {
        let n = self.path.as_ref().and_then(|p| p.file_name()).map_or("Untitled".into(), |n| n.to_string_lossy().into_owned());
        self.ui.set_title(self.win, &format!("{}{n} - Paint", if self.changed { "*" } else { "" }));
    }

    // ---- files ----
    fn open(&mut self, p: PathBuf) {
        if !p.exists() {
            self.path = Some(p.with_extension("png"));
            return;
        }
        match dtwall::open(&p) {
            Ok(i) => {
                let big = i.w > MOST || i.h > MOST;
                let i = if big {
                    let k = (i.w.max(i.h) as f32 / MOST as f32).max(1.0);
                    let (w, h) = ((i.w as f32 / k) as usize, (i.h as f32 / k) as usize);
                    dtwall::Image { px: dtwall::place(&i, w.max(1), h.max(1), dtwall::Fit::Stretch, 0xffffff), w: w.max(1), h: h.max(1) }
                } else {
                    i
                };
                self.c = Canvas { w: i.w as i32, h: i.h as i32, px: i.px.iter().map(|p| p & 0xffffff).collect() };
                (self.undo, self.redo, self.changed) = (vec![], vec![], false);
                // a JPEG, or one made smaller, isn't written over
                let png = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"));
                self.said = if big { format!("It was made smaller: at most {MOST} points across.") } else { String::new() };
                self.path = (png && !big).then_some(p);
                self.fit();
            }
            Err(e) => self.said = format!("Can't open it: {e}."),
        }
        self.title();
    }
    fn write(&self, p: &std::path::Path) -> Result<(), String> {
        let e = |x: &dyn std::fmt::Display| x.to_string();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|x| e(&x))?;
        }
        let tmp = p.with_extension("png.new");
        let mut out = std::io::BufWriter::new(std::fs::File::create(&tmp).map_err(|x| e(&x))?);
        let mut enc = png::Encoder::new(&mut out, self.c.w as u32, self.c.h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_compression(png::Compression::Best);
        let data: Vec<u8> = self.c.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
        let r = enc.write_header().and_then(|mut w| { w.write_image_data(&data)?; w.finish() }).map_err(|x| e(&x));
        let r = r.and_then(|_| std::io::Write::flush(&mut out).map_err(|x| e(&x)));
        drop(out);
        if let Err(x) = r {
            let _ = std::fs::remove_file(&tmp);
            return Err(x);
        }
        std::fs::rename(&tmp, p).map_err(|x| e(&x))
    }
    fn save(&mut self) -> bool {
        self.finish_words();
        let Some(p) = self.path.clone() else {
            self.name();
            return false;
        };
        match self.write(&p) {
            Ok(()) => (self.changed, self.said) = (false, format!("Saved {}", p.display())),
            Err(e) => self.said = format!("Could not save: {e}"),
        }
        self.title();
        !self.changed
    }
    fn name(&mut self) {
        self.ask = Some(Ask::Name);
        let dir = dtui::home().join("Pictures");
        let free = (1..).map(|n| format!("painting{}.png", if n == 1 { String::new() } else { format!("-{n}") })).find(|n| !dir.join(n).exists()).unwrap();
        self.line = self.path.as_ref().map_or(free, |p| p.display().to_string());
    }
    /// Go on to something that ends this picture. True if that has to wait.
    fn leave(&mut self, to: Next) -> bool {
        self.finish_words();
        if self.changed {
            self.ask = Some(Ask::Drop(to));
            return true;
        }
        match to {
            Next::Sheet(w, h) => {
                self.c = Canvas::new(w, h);
                (self.undo, self.redo, self.path) = (vec![], vec![], None);
                self.fit();
                self.title();
            }
            Next::Open => self.choose = Some(Choose::new("Choose a picture to open", dtwall::is_picture, "Pictures", (12, 10, self.w - 24, self.h - 20))),
            Next::Close => {}
        }
        false
    }
    fn to_background(&mut self) {
        if (self.changed || self.path.is_none()) && !self.save() {
            self.said = "Save it first; then it can be the background.".into();
            return;
        }
        if let Some(p) = self.path.clone() {
            dtwall::Wall::Picture(p, dtwall::Fit::Fill).keep();
            self.ui.announce_settings();
            self.said = "It is your background now. Settings has more.".into();
        }
    }

    // ---- painting ----
    fn mark(&mut self) {
        self.undo.push(self.c.clone());
        // some 60 MB at most
        let each = (self.c.px.len() * 4).max(1);
        while self.undo.len() > (60_000_000 / each).clamp(2, 100) {
            self.undo.remove(0);
        }
        self.redo.clear();
        if !self.changed {
            self.changed = true;
            self.title();
        }
    }
    fn step(&mut self, redo: bool) {
        self.words = None;
        let from = if redo { self.redo.pop() } else { self.undo.pop() };
        let Some(c) = from else {
            self.said = "Nothing left to do that to.".into();
            return;
        };
        let now = std::mem::replace(&mut self.c, c);
        let same = (now.w, now.h) == (self.c.w, self.c.h);
        if redo { self.undo.push(now) } else { self.redo.push(now) }
        self.changed = true;
        if !same {
            self.fit();
        }
        self.title();
    }
    fn thick(&self) -> i32 {
        SIZES[self.size]
    }
    fn begin(&mut self, at: At, button: u8) {
        let ink = self.ink[(button == 3) as usize];
        self.finish_words();
        match self.tool {
            Tool::Pick => {
                if let Some(c) = self.c.get(at) {
                    self.ink[(button == 3) as usize] = c;
                }
                return;
            }
            Tool::Text => {
                self.words = self.c.get(at).map(|_| (at, String::new()));
                return;
            }
            _ => {}
        }
        // a stroke may come in from beyond the edge, but a fill can't
        if self.tool == Tool::Fill && self.c.get(at).is_none() {
            return;
        }
        self.mark();
        (self.button, self.last) = (button, at);
        match self.tool {
            Tool::Fill => {
                self.c.fill(at, ink);
                self.button = 0;
            }
            Tool::Line | Tool::Box | Tool::FullBox | Tool::Oval | Tool::FullOval | Tool::Arrow | Tool::Blur | Tool::Crop => self.from = Some((at, self.c.clone())),
            _ => self.stroke(at),
        }
    }
    fn stroke(&mut self, to: At) {
        let (a, k, ink) = (self.last, self.thick(), self.ink[(self.button == 3) as usize]);
        match self.tool {
            Tool::Pencil => self.c.line(a, to, 1, ink),
            Tool::Brush => self.c.line(a, to, k.max(2), ink),
            Tool::Rubber => self.c.line(a, to, k.max(2) * 2, self.ink[1]),
            Tool::Spray => {
                self.puffs += 1;
                self.c.spray(to, k, ink, self.puffs);
            }
            _ => {}
        }
        self.last = to;
    }
    fn shape(&mut self, mut to: At, even: bool) {
        let Some((a, was)) = &self.from else { return };
        let (a, k, ink) = (*a, self.thick(), self.ink[(self.button == 3) as usize]);
        self.c = was.clone();
        let (dx, dy) = (to.0 - a.0, to.1 - a.1);
        if even {
            // a line straight or aslant, a box square, an oval round
            if self.tool == Tool::Line && dx.abs() > 2 * dy.abs() {
                to.1 = a.1;
            } else if self.tool == Tool::Line && dy.abs() > 2 * dx.abs() {
                to.0 = a.0;
            } else {
                let s = dx.abs().max(dy.abs());
                to = (a.0 + s * dx.signum(), a.1 + s * dy.signum());
            }
        }
        match self.tool {
            Tool::Line => self.c.line(a, to, k, ink),
            Tool::Box => self.c.frame(a, to, k, ink),
            Tool::FullBox => self.c.rect(a, to, ink),
            Tool::Oval => self.c.oval(a, to, Some(k), ink),
            Tool::FullOval => self.c.oval(a, to, None, ink),
            Tool::Arrow => self.c.arrow(a, to, k.max(2), ink),
            Tool::Blur => self.c.blur(a, to),
            // what will stay, in a frame that shows on anything
            Tool::Crop => {
                self.c.frame(a, to, 1, 0x1c1a18);
                self.c.frame((a.0 + dx.signum(), a.1 + dy.signum()), (to.0 - dx.signum(), to.1 - dy.signum()), 1, 0xffffff);
            }
            _ => {}
        }
        self.last = to;
    }
    fn motion(&mut self, x: i32, y: i32, even: bool) {
        self.mouse = (x, y);
        if self.button == 0 {
            return;
        }
        let at = self.on_sheet(x, y);
        if self.from.is_some() { self.shape(at, even) } else { self.stroke(at) }
    }
    fn let_go(&mut self) {
        // the box that was drawn is what stays
        if let (Tool::Crop, Some((a, was))) = (self.tool, self.from.take()) {
            let b = self.last;
            let (x0, y0) = (a.0.min(b.0).max(0), a.1.min(b.1).max(0));
            let (x1, y1) = ((a.0.max(b.0) + 1).min(was.w), (a.1.max(b.1) + 1).min(was.h));
            if self.button != 0 && x1 - x0 >= 4 && y1 - y0 >= 4 {
                self.c = was.part(x0, y0, x1 - x0, y1 - y0);
                self.said = format!("Cut to {} x {}. Ctrl+Z brings the rest back.", self.c.w, self.c.h);
                self.fit();
            } else {
                self.c = was;
            }
        }
        (self.button, self.from) = (0, None);
    }
    /// Put what was typed onto the sheet, in the letters of the desktop.
    fn finish_words(&mut self) {
        let Some((at, t)) = self.words.take().filter(|w| !w.1.is_empty()) else { return };
        let (w, h) = (self.ui.text_w(&t), self.ui.ch as i32);
        let Ok(p) = self.ui.conn.generate_id() else { return };
        let _ = self.ui.conn.create_pixmap(self.ui.depth, p, self.win, w as u16, h as u16);
        self.ui.text(p, 0, 0, 0, 0xffffff, &t);
        let r = self.ui.conn.get_image(ImageFormat::Z_PIXMAP, p, 0, 0, w as u16, h as u16, !0).ok().and_then(|c| c.reply().ok());
        let _ = self.ui.conn.free_pixmap(p);
        let Some(d) = r.filter(|r| r.data.len() == (w * h * 4) as usize) else { return };
        self.mark();
        // larger for a thicker brush
        let k = [1, 1, 2, 3, 5][self.size];
        for (i, v) in d.data.chunks(4).enumerate() {
            if v[1] < 128 {
                let (x, y) = (at.0 + i as i32 % w * k, at.1 + i as i32 / w * k);
                self.c.rect((x, y), (x + k - 1, y + k - 1), self.ink[0]);
            }
        }
    }

    // ---- keys and mouse ----
    fn chose(&mut self, s: Said) {
        match s {
            Said::Nothing => return,
            Said::Closed => {}
            Said::Took(p) => self.open(p),
        }
        self.choose = None;
    }
    /// False when the window should close.
    fn key(&mut self, k: Key, shift: bool, ctrl: bool) -> bool {
        if let Some(c) = &mut self.choose {
            let s = c.key(k);
            self.chose(s);
            return true;
        }
        match self.ask.clone() {
            Some(Ask::Drop(to)) => {
                let go = match k {
                    Key::Enter | Key::Char('s' | 'S' | 'y') => {
                        self.ask = None;
                        self.save()
                    }
                    Key::Char('d' | 'D' | 'n') => {
                        self.changed = false;
                        true
                    }
                    Key::Escape => {
                        self.ask = None;
                        return true;
                    }
                    _ => return true,
                };
                if go {
                    self.ask = None;
                    self.leave(to);
                    return to != Next::Close;
                }
                return true;
            }
            Some(Ask::Sheets(_)) => {
                if k == Key::Escape {
                    self.ask = None;
                }
                return true;
            }
            Some(Ask::Name) => {
                match k {
                    Key::Escape => self.ask = None,
                    Key::Backspace => {
                        self.line.pop();
                    }
                    Key::Char(c) if !ctrl && self.line.len() < 300 => self.line.push(c),
                    Key::Enter if !self.line.trim().is_empty() => {
                        let l = self.line.trim();
                        let p = match l.strip_prefix("~/") { Some(r) => dtui::home().join(r), None if l.starts_with('/') => l.into(), None => dtui::home().join("Pictures").join(l) };
                        let p = if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) { p } else { PathBuf::from(format!("{}.png", p.display())) };
                        if p.exists() && Some(&p) != self.path.as_ref() && !self.said.starts_with("There is already") {
                            self.said = "There is already a picture of that name. Enter again paints over it.".into();
                        } else {
                            (self.path, self.ask) = (Some(p), None);
                            self.save();
                        }
                    }
                    _ => {}
                }
                return true;
            }
            None => {}
        }
        self.said.clear();
        if let Some((_, t)) = &mut self.words {
            match k {
                Key::Char(c) if !ctrl => {
                    if t.chars().count() < 100 {
                        t.push(c);
                    }
                    return true;
                }
                Key::Backspace => {
                    t.pop();
                    return true;
                }
                Key::Enter => {
                    self.finish_words();
                    return true;
                }
                Key::Escape => {
                    self.words = None;
                    return true;
                }
                _ => {}
            }
        }
        match k {
            Key::Char(c) if ctrl => match c.to_ascii_lowercase() {
                's' if shift => self.name(),
                's' => {
                    self.save();
                }
                'o' => {
                    self.leave(Next::Open);
                }
                'n' => self.ask = Some(Ask::Sheets(true)),
                'q' | 'w' => return self.leave(Next::Close),
                'z' if shift => self.step(true),
                'z' => self.step(false),
                'y' => self.step(true),
                _ => {}
            },
            Key::Char(c @ '1'..='5') => self.size = c as usize - '1' as usize,
            Key::Char('x') => self.ink.swap(0, 1),
            Key::Char('+' | '=') => self.zoom_to(self.zoom + 1),
            Key::Char('-') => self.zoom_to(self.zoom - 1),
            Key::Char('0') => self.fit(),
            Key::Char(c) => {
                if let Some(t) = TOOLS.iter().find(|t| t.2 == c.to_ascii_lowercase()) {
                    self.tool = t.1;
                }
            }
            Key::Left => self.scroll(-24, 0),
            Key::Right => self.scroll(24, 0),
            Key::Up => self.scroll(0, -24),
            Key::Down => self.scroll(0, 24),
            _ => {}
        }
        true
    }
    fn zoom_to(&mut self, z: i32) {
        let (x, y, w, h) = self.area();
        // keep what is under the mouse there, or the middle
        let m = if (x..x + w).contains(&self.mouse.0) && (y..y + h).contains(&self.mouse.1) { self.mouse } else { (x + w / 2, y + h / 2) };
        let at = self.on_sheet(m.0, m.1);
        self.zoom = z.clamp(1, 12);
        let now = self.on_sheet(m.0, m.1);
        self.scroll(at.0 - now.0, at.1 - now.1);
    }
    fn bar(&self, i: usize) -> (i32, i32) {
        let w = |i: usize| self.ui.text_w(BUTTONS[i]) + 16;
        (6 + (0..i).map(|j| w(j) + 4).sum::<i32>(), w(i))
    }
    fn sheets(&self) -> (i32, i32, i32) {
        ((self.w - 260) / 2, (self.h - 270) / 2, 260)
    }
    fn press(&mut self, x: i32, y: i32, button: u8, time: u32) {
        if let Some(c) = &mut self.choose {
            match button {
                4 | 5 => c.scroll(if button == 5 { 3 } else { -3 }),
                1 => {
                    let s = c.click(x, y, time);
                    self.chose(s);
                }
                _ => {}
            }
            return;
        }
        if let Some(Ask::Sheets(new)) = self.ask {
            let (bx, by, bw) = self.sheets();
            let i = (y - by - 30).div_euclid(28);
            let n = SHEETS.len() as i32 + if new { 0 } else { DO.len() as i32 };
            self.ask = None;
            if !(bx..bx + bw).contains(&x) || !(0..n).contains(&i) {
                return;
            }
            if let Some((_, w, h)) = SHEETS.get(i as usize) {
                if new {
                    self.leave(Next::Sheet(*w, *h));
                } else {
                    self.mark();
                    self.c = self.c.sheet(*w, *h);
                    self.fit();
                }
                return;
            }
            self.mark();
            self.c = match i as usize - SHEETS.len() { 0 => self.c.flip(), 1 => self.c.turn(), _ => Canvas::new(self.c.w, self.c.h) };
            return self.fit();
        }
        if matches!(self.ask, Some(Ask::Drop(_) | Ask::Name)) || self.button != 0 {
            return;
        }
        if matches!(button, 4 | 5) {
            return self.zoom_to(self.zoom + if button == 4 { 1 } else { -1 });
        }
        self.said.clear();
        if y < BAR {
            let hit = (0..BUTTONS.len()).find(|i| { let (bx, bw) = self.bar(*i); x >= bx && x < bx + bw });
            match hit {
                Some(0) => self.ask = Some(Ask::Sheets(true)),
                Some(1) => { self.leave(Next::Open); }
                Some(2) => { self.save(); }
                Some(3) => self.name(),
                Some(4) => self.step(false),
                Some(5) => self.step(true),
                Some(6) => {
                    self.finish_words();
                    self.ask = Some(Ask::Sheets(false))
                }
                Some(7) => self.to_background(),
                _ => {}
            }
            return;
        }
        if y >= self.h - FOOT {
            let i = (x - 76).div_euclid(20) + if y >= self.h - FOOT + 24 { 16 } else { 0 };
            if (76..76 + 16 * 20).contains(&x) && (self.h - FOOT + 4..self.h - FOOT + 44).contains(&y) {
                self.ink[(button == 3) as usize] = INKS[i as usize];
            } else if x < 70 {
                self.ink.swap(0, 1);
            }
            return;
        }
        if x < SIDE {
            let i = (y - BAR - 2).div_euclid(TH);
            if let Some(t) = usize::try_from(i).ok().and_then(|i| TOOLS.get(i)) {
                self.finish_words();
                self.tool = t.1;
            } else if (y - BAR - 2 - TOOLS.len() as i32 * TH - 8).div_euclid(20) < 5 {
                self.size = (y - BAR - 2 - TOOLS.len() as i32 * TH - 8).div_euclid(20).clamp(0, 4) as usize;
            }
            return;
        }
        if button == 1 || button == 3 {
            let at = self.on_sheet(x, y);
            self.begin(at, button);
        }
    }

    // ---- drawing ----
    fn draw(&mut self) {
        let (ui, b, w, h) = (&self.ui, self.buf, self.w, self.h);
        let (ch, cw) = (ui.ch as i32, ui.cw as i32);
        ui.fill(b, pal::FACE, 0, 0, w, h);
        let show = || { let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16); };
        if let Some(c) = &self.choose {
            c.draw(ui, b);
            return show();
        }
        for (i, l) in BUTTONS.iter().enumerate() {
            let (x, bw) = self.bar(i);
            ui.button(b, x, 4, bw, 26, l, false);
        }
        for (i, (n, t, _)) in TOOLS.iter().enumerate() {
            ui.button(b, 4, BAR + 2 + i as i32 * TH, SIDE - 6, TH - 1, &n.chars().take(((SIDE - 8) / cw) as usize).collect::<String>(), *t == self.tool);
        }
        for (i, s) in SIZES.iter().enumerate() {
            let y = BAR + 2 + TOOLS.len() as i32 * TH + 8 + i as i32 * 20;
            if y + 20 > h - FOOT {
                break;
            }
            if i == self.size {
                ui.fill(b, pal::ACCENT, 6, y, SIDE - 10, 19);
            }
            ui.fill(b, pal::BLACK, 14, y + 10 - s / 2, SIDE - 26, *s);
        }
        // the sheet, as much of it as there is room for
        let (ax, ay, aw, ah) = self.area();
        ui.bevel(b, ax, ay, aw, ah, false, pal::SHADE);
        let (cx, cy) = self.corner();
        let z = self.zoom;
        let (x0, y0) = (cx.max(ax + 2), cy.max(ay + 2));
        let (x1, y1) = ((cx + self.c.w * z).min(ax + aw - 2), (cy + self.c.h * z).min(ay + ah - 2));
        if x1 > x0 && y1 > y0 {
            let pw = (x1 - x0) as usize;
            let mut px = Vec::with_capacity(pw * (y1 - y0) as usize);
            for y in y0..y1 {
                let row = ((y - cy) / z * self.c.w) as usize;
                px.extend((x0..x1).map(|x| self.c.px[row + ((x - cx) / z) as usize]));
            }
            ui.picture(b, x0, y0, pw, &px);
        }
        if let Some(((x, y), t)) = &self.words {
            let (x, y) = (cx + x * z, cy + y * z);
            let k = [1, 1, 2, 3, 5][self.size] * z;
            ui.fill(b, pal::HOT, x - 2, y, 1, ch * k);
            ui.text(b, x, y, self.ink[0], 0xffffff, &format!("{t}_"));
        }
        // the two colours in hand, and all there are
        let fy = h - FOOT + 4;
        ui.bevel(b, 28, fy + 14, 34, 26, true, self.ink[1]);
        ui.bevel(b, 8, fy, 34, 26, true, self.ink[0]);
        for (i, c) in INKS.iter().enumerate() {
            let (x, y) = (76 + i as i32 % 16 * 20, fy + i as i32 / 16 * 20);
            ui.fill(b, pal::DARK, x, y, 18, 18);
            ui.fill(b, *c, x + 1, y + 1, 16, 16);
        }
        let at = self.on_sheet(self.mouse.0, self.mouse.1);
        let info = format!("{} x {}   {}%", self.c.w, self.c.h, z * 100);
        ui.text(b, 412, fy + 2, pal::SHADE, pal::FACE, &info);
        if self.c.get(at).is_some() {
            ui.text(b, 412, fy + 20, pal::SHADE, pal::FACE, &format!("{}, {}", at.0, at.1));
        }
        let y = h - ch - 6;
        let room = ((w - 16) / cw).max(8) as usize;
        let foot = match &self.ask {
            Some(Ask::Drop(_)) => "It isn't saved.  Enter: save   D: throw it away   Esc: go back".into(),
            Some(Ask::Name) => { let t = format!("Save as: {}_", self.line); let n = t.chars().count(); t.chars().skip(n.saturating_sub(room)).collect() }
            _ if !self.said.is_empty() => self.said.clone(),
            _ if self.words.is_some() => "Type, then Enter. A thicker brush makes bigger letters.".into(),
            _ => dtui::hints(&["Right button: other colour", "Shift: even", "Wheel: closer", "1-5: size", "X: swap colours"], room),
        };
        ui.text(b, 8, y, if self.ask.is_some() { pal::HOT } else { pal::SHADE }, pal::FACE, &dtui::Ui::cut(&foot, room));
        if self.ask == Some(Ask::Name) && !self.said.is_empty() {
            ui.text(b, 8, y - ch - 4, pal::HOT, pal::FACE, &dtui::Ui::cut(&self.said, room));
        }
        if let Some(Ask::Sheets(new)) = self.ask {
            let (x, y, bw) = self.sheets();
            let rows: Vec<&str> = SHEETS.iter().map(|s| s.0).chain(if new { [].iter() } else { DO.iter() }.copied()).collect();
            ui.bevel(b, x, y, bw, 38 + rows.len() as i32 * 28, true, pal::FACE);
            ui.text(b, x + 12, y + 8, pal::BLACK, pal::FACE, if new { "A new sheet" } else { "This picture" });
            for (i, r) in rows.iter().enumerate() {
                ui.button(b, x + 10, y + 30 + i as i32 * 28, bw - 20, 26, r, false);
            }
        }
        show();
    }
}
