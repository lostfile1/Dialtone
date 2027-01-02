//! dtview - look at pictures. dtview FILE opens one, with the others of its
//! folder before and after it.

use dtui::{pal, Clip, Key, Res, Ui};
use dtwall::{Fit, Image, Wall};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const BAR: i32 = 36;
const FOOT: i32 = 24;
const SHOW: Duration = Duration::from_secs(5);
const BUTTONS: [(&str, Do); 9] = [("<", Do::Before), (">", Do::After), ("-", Do::Out), ("+", Do::In), ("Fit", Do::Whole), ("1:1", Do::Real), ("Turn", Do::Turn), ("Show all", Do::Slides), ("More", Do::More)];
const MORE: [(&str, &str, Do); 6] = [("Full screen", "F", Do::Full), ("Copy its name", "Ctrl+C", Do::Copy), ("Use as background", "B", Do::Background), ("Open in Paint", "E", Do::Paint), ("Show in Files", "", Do::Files), ("Move to Trash", "Del", Do::Trash)];

#[derive(Clone, Copy, PartialEq)]
enum Do { Before, After, Out, In, Whole, Real, Turn, Slides, More, Full, Copy, Background, Paint, Files, Trash }

struct View {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    all: Vec<PathBuf>,
    at: usize,
    /// the picture, or each moment of one that moves
    is: Result<Vec<(Image, u32)>, String>,
    frame: usize,
    next: Instant,
    /// None: as large as fits
    zoom: Option<f64>,
    /// what of it is in the middle, in its own points
    mid: (f64, f64),
    held: Option<(i32, i32)>,
    slides: Option<Instant>,
    full: bool,
    menu: bool,
    note: String,
    clip: Clip,
}

fn main() -> Res<()> {
    let Some(first) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: dtview PICTURE");
        std::process::exit(2);
    };
    let ui = Ui::new()?;
    let first = first.canonicalize().unwrap_or(first);
    let dir = if first.is_dir() { first.clone() } else { first.parent().unwrap_or(Path::new("/")).to_path_buf() };
    let mut all: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| dtwall::is_shown(p) && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).take(20_000).collect();
    if first.is_file() && !all.contains(&first) {
        all.push(first.clone());
    }
    all.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    let at = all.iter().position(|p| *p == first).unwrap_or(0);
    let on = ui.free(ui.screen_in_use());
    let is = open(all.get(at));
    let (pw, ph) = is.as_ref().map_or((400, 200), |v| (v[0].0.w as i32, v[0].0.h as i32));
    let k = ui.conn.size();
    let (w, h) = ((pw / k).clamp(520, (on.w * 4 / 5).max(520)).min(on.w - 20), (ph / k + BAR + FOOT).clamp(360, (on.h * 4 / 5).max(360)).min(on.h - 40));
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::BUTTON1_MOTION | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Pictures");
    ui.limits(win, (440, 240), None);
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let mut v = View { ui, win, buf, w, h, all, at, is, frame: 0, next: Instant::now(), zoom: None, mid: (0.0, 0.0), held: None, slides: None, full: false, menu: false, note: String::new(), clip: Clip::default() };
    v.shown();
    let mut dirty = true;
    loop {
        while let Some(ev) = v.ui.conn.poll_for_event()? {
            dirty |= v.ui.settings_changed(&ev);
            match ev {
                Event::KeyPress(e) => {
                    if !v.key(keys.lookup(e.detail, e.state.into()), u16::from(e.state) & 4 != 0, e.time) {
                        return Ok(());
                    }
                    dirty = true;
                }
                Event::ButtonPress(e) => {
                    v.press(e.event_x as i32, e.event_y as i32, e.detail, e.time);
                    dirty = true;
                }
                Event::ButtonRelease(e) if e.detail == 1 => v.held = None,
                Event::MotionNotify(e) => {
                    let (x, y) = (e.event_x as i32, e.event_y as i32);
                    if let Some(h) = v.held.replace((x, y)) {
                        let z = v.scale() / v.ui.conn.size() as f64;
                        v.mid = (v.mid.0 - (x - h.0) as f64 / z, v.mid.1 - (y - h.1) as f64 / z);
                        v.hold();
                        dirty = true;
                    } else {
                        v.held = None;
                    }
                }
                Event::ConfigureNotify(e) if (e.width as i32, e.height as i32) != (v.w, v.h) => {
                    (v.w, v.h) = (e.width as i32, e.height as i32);
                    v.ui.fit_buffer(&mut v.buf, v.win, v.w, v.h)?;
                    v.hold();
                    dirty = true;
                }
                Event::Expose(_) => dirty = true,
                Event::SelectionRequest(e) => v.clip.lend(&v.ui, &e),
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
                _ => {}
            }
        }
        if v.slides.is_some_and(|t| t.elapsed() > SHOW) {
            v.go(1);
            v.slides = Some(Instant::now());
            dirty = true;
        }
        if let Ok(f) = &v.is {
            if f.len() > 1 && Instant::now() >= v.next {
                v.frame = (v.frame + 1) % f.len();
                v.next = Instant::now() + Duration::from_millis(f[v.frame].1.max(20) as u64);
                dirty = true;
            }
        }
        if dirty {
            v.draw();
            v.ui.flush();
            dirty = false;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn open(p: Option<&PathBuf>) -> Result<Vec<(Image, u32)>, String> {
    let p = p.ok_or("There are no pictures here.")?;
    // a damaged one must not end the program
    dtkeep::trouble::calmly(|| dtwall::moments(p)).unwrap_or_else(|| Err("it is damaged".into())).map_err(|e| format!("It can't be shown: {e}."))
}
fn turned(i: &Image) -> Image {
    let mut px = Vec::with_capacity(i.px.len());
    for x in 0..i.w {
        for y in (0..i.h).rev() {
            px.push(i.px[y * i.w + x]);
        }
    }
    Image { w: i.h, h: i.w, px }
}

impl View {
    fn path(&self) -> Option<PathBuf> {
        self.all.get(self.at).cloned()
    }
    /// Another one is shown now.
    fn shown(&mut self) {
        let n = self.path().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or("Pictures".into());
        self.ui.set_title(self.win, &n);
        (self.frame, self.zoom, self.next) = (0, None, Instant::now());
        self.note.clear();
        self.center();
    }
    fn center(&mut self) {
        self.mid = self.is.as_ref().map_or((0.0, 0.0), |v| (v[0].0.w as f64 / 2.0, v[0].0.h as f64 / 2.0));
    }
    fn go(&mut self, by: i32) {
        if self.all.is_empty() {
            return;
        }
        self.at = (self.at as i32 + by).rem_euclid(self.all.len() as i32) as usize;
        self.is = open(self.all.get(self.at));
        self.shown();
    }
    /// Where the picture goes, in our points.
    fn room(&self) -> (i32, i32, i32, i32) {
        if self.full { (0, 0, self.w, self.h) } else { (0, BAR, self.w, (self.h - BAR - FOOT).max(1)) }
    }
    /// Real points of the screen for each of the picture.
    fn scale(&self) -> f64 {
        let Ok(v) = &self.is else { return 1.0 };
        let k = self.ui.conn.size() as f64;
        let (_, _, w, h) = self.room();
        self.zoom.unwrap_or_else(|| (w as f64 * k / v[0].0.w as f64).min(h as f64 * k / v[0].0.h as f64).min(if self.full { 8.0 } else { 1.0 }))
    }
    /// It can't be dragged out of sight.
    fn hold(&mut self) {
        let Ok(v) = &self.is else { return };
        let z = self.scale() / self.ui.conn.size() as f64;
        let (_, _, w, h) = self.room();
        let one = |m: f64, len: usize, room: i32| {
            let half = room as f64 / z / 2.0;
            if half * 2.0 >= len as f64 { len as f64 / 2.0 } else { m.clamp(half, len as f64 - half) }
        };
        self.mid = (one(self.mid.0, v[0].0.w, w), one(self.mid.1, v[0].0.h, h));
    }
    /// Nearer or further, with the point under the mouse staying there.
    fn zoom_by(&mut self, f: f64, at: Option<(i32, i32)>) {
        let k = self.ui.conn.size() as f64;
        let (rx, ry, w, h) = self.room();
        let (dx, dy) = at.map_or((0.0, 0.0), |(x, y)| ((x - rx) as f64 - w as f64 / 2.0, (y - ry) as f64 - h as f64 / 2.0));
        let old = self.scale();
        let new = (old * f).clamp(0.02, 32.0);
        self.mid = (self.mid.0 + dx * k / old - dx * k / new, self.mid.1 + dy * k / old - dy * k / new);
        self.zoom = Some(new);
        self.hold();
    }
    fn act(&mut self, d: Do, time: u32) {
        self.menu = d == Do::More && !self.menu;
        self.note.clear();
        match d {
            Do::Before | Do::After => {
                self.go(if d == Do::After { 1 } else { -1 });
                self.slides = self.slides.map(|_| Instant::now());
            }
            Do::Out => self.zoom_by(0.8, None),
            Do::In => self.zoom_by(1.25, None),
            Do::Whole => {
                self.zoom = None;
                self.center();
            }
            Do::Real => {
                self.zoom = Some(1.0);
                self.hold();
            }
            Do::Turn => {
                if let Ok(v) = &mut self.is {
                    v.iter_mut().for_each(|f| f.0 = turned(&f.0));
                }
                self.center();
                self.hold();
            }
            Do::Slides => {
                self.slides = if self.slides.is_some() { None } else { Some(Instant::now()) };
                if self.slides.is_some() != self.full {
                    self.fill();
                }
            }
            Do::Full => self.fill(),
            Do::More => {}
            Do::Copy => if let Some(p) = self.path() {
                self.clip.copy(&self.ui, self.win, p.display().to_string(), time);
                self.note = "Its name and place can be pasted now.".into();
            },
            Do::Background => if let Some(p) = self.path().filter(|p| self.is.is_ok() && dtwall::is_picture(p)) {
                Wall::Picture(p, match Wall::load() { Wall::Picture(_, f) => f, _ => Fit::Fill }).keep();
                self.ui.announce_settings();
                self.note = "It is your background now. Settings has more.".into();
            } else {
                self.note = "This kind can't be a background.".into();
            },
            Do::Paint | Do::Files => if let Some(p) = self.path() {
                let (prog, p) = if d == Do::Paint { ("dtpaint", p.as_path()) } else { ("dtfiles", p.parent().unwrap_or(&p)) };
                if let Err(e) = std::process::Command::new(prog).arg(p).spawn() {
                    self.note = format!("{prog} doesn't start: {e}");
                }
            },
            Do::Trash => if let Some(p) = self.path() {
                let stop = AtomicBool::new(false);
                let ask = |_: &dtops::Clash| (dtops::Answer::Both, true);
                let mut r = dtops::Run::new(&stop, &|_| {}, &ask);
                r.go(dtops::Work::Trash(vec![p]));
                let wrong = r.wrong.pop();
                if let Some(e) = wrong {
                    self.note = e;
                } else {
                    self.all.remove(self.at);
                    self.at = self.at.min(self.all.len().saturating_sub(1));
                    self.is = open(self.all.get(self.at));
                    self.shown();
                    self.note = "In the Trash. Files can put it back.".into();
                }
            },
        }
    }
    /// All of the screen, or no longer.
    fn fill(&mut self) {
        self.full = !self.full;
        let (state, full) = (self.ui.atom("_NET_WM_STATE"), self.ui.atom("_NET_WM_STATE_FULLSCREEN"));
        let ev = ClientMessageEvent::new(32, self.win, state, [self.full as u32, full, 0, 1, 0]);
        let _ = self.ui.conn.send_event(false, self.ui.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
        self.hold();
    }
    /// False to close.
    fn key(&mut self, k: Key, ctrl: bool, time: u32) -> bool {
        let d = match k {
            Key::Escape if self.menu => { self.menu = false; return true }
            Key::Escape if self.slides.is_some() => Do::Slides,
            Key::Escape if self.full => Do::Full,
            Key::Escape => return false,
            Key::Char('q' | 'w') if ctrl => return false,
            Key::Char('c') if ctrl => Do::Copy,
            Key::Char('p') if ctrl => {
                if let Some(p) = self.path() {
                    dtui::spawn(&format!("dtprint '{}'", p.display().to_string().replace('\'', "'\\''")));
                }
                return true;
            }
            Key::Left | Key::PageUp | Key::Backspace => Do::Before,
            Key::Right | Key::PageDown | Key::Char(' ') => Do::After,
            Key::Home if !self.all.is_empty() => { self.at = self.all.len() - 1; Do::After }
            Key::End => { self.at = 0; Do::Before }
            Key::Char('+' | '=') | Key::Up => Do::In,
            Key::Char('-') | Key::Down => Do::Out,
            Key::Char('0') => Do::Whole,
            Key::Char('1') => Do::Real,
            Key::Char('r' | 't') => Do::Turn,
            Key::Char('s') => Do::Slides,
            Key::Char('f') | Key::F(11) | Key::Enter => Do::Full,
            Key::Char('b') => Do::Background,
            Key::Char('e') => Do::Paint,
            Key::Delete => Do::Trash,
            _ => return true,
        };
        self.act(d, time);
        true
    }
    fn bar(&self) -> Vec<(i32, i32, &'static str, Do)> {
        let mut x = 6;
        BUTTONS.iter().map(|(t, d)| {
            let w = (self.ui.text_w(t) + 16).max(30);
            x += w + 4;
            (x - w - 4, w, *t, *d)
        }).collect()
    }
    fn menu_at(&self) -> (i32, i32, i32) {
        let b = self.bar();
        (b[b.len() - 1].0.min(self.w - 236).max(0), BAR - 2, 232)
    }
    fn press(&mut self, x: i32, y: i32, button: u8, time: u32) {
        let row = self.ui.ch as i32 + 10;
        if self.menu {
            let (mx, my, mw) = self.menu_at();
            let i = (y - my - 4).div_euclid(row);
            self.menu = false;
            if (mx..mx + mw).contains(&x) && (0..MORE.len() as i32).contains(&i) {
                self.act(MORE[i as usize].2, time);
            }
            return;
        }
        match button {
            4 => return self.zoom_by(1.15, Some((x, y))),
            5 => return self.zoom_by(1.0 / 1.15, Some((x, y))),
            8 => return self.act(Do::Before, time),
            9 => return self.act(Do::After, time),
            _ => {}
        }
        if self.full {
            if button == 1 && self.scale() <= 1.0 && self.slides.is_some() {
                self.act(Do::After, time);
            } else {
                self.held = Some((x, y));
            }
            return;
        }
        if y < BAR {
            if let Some(b) = self.bar().into_iter().find(|b| (b.0..b.0 + b.1).contains(&x)) {
                self.act(b.3, time);
            }
        } else if button == 3 {
            self.menu = true;
        } else if button == 1 {
            self.held = Some((x, y));
        }
    }

    fn draw(&self) {
        let (ui, b, w, h) = (&self.ui, self.buf, self.w, self.h);
        let ch = ui.ch as i32;
        let (rx, ry, rw, rh) = self.room();
        ui.fill(b, pal::DARK, 0, 0, w, h);
        match &self.is {
            Ok(v) => {
                let i = &v[self.frame.min(v.len() - 1)].0;
                let k = ui.conn.size();
                let z = self.scale();
                let (sw, sh) = ((rw * k) as usize, (rh * k) as usize);
                // only what is seen, each point as the mean of what it covers
                let (pw, ph) = (((i.w as f64 * z).round() as usize).clamp(1, sw), ((i.h as f64 * z).round() as usize).clamp(1, sh));
                let (fx, fy) = ((self.mid.0 - pw as f64 / z / 2.0).max(0.0), (self.mid.1 - ph as f64 / z / 2.0).max(0.0));
                let n = ((1.0 / z).ceil() as usize).clamp(1, 4);
                let spots = |len: usize, from: f64, max: usize| -> Vec<Vec<usize>> { (0..len).map(|p| (0..n).map(|q| ((from + (p as f64 + (q as f64 + 0.5) / n as f64) / z) as usize).min(max - 1)).collect()).collect() };
                let (xs, ys) = (spots(pw, fx, i.w), spots(ph, fy, i.h));
                let mut px = Vec::with_capacity(pw * ph);
                for y in &ys {
                    for x in &xs {
                        let (mut r, mut g, mut bl) = (0, 0, 0);
                        for q in y {
                            for p in x {
                                let c = i.px[q * i.w + p];
                                (r, g, bl) = (r + (c >> 16 & 255), g + (c >> 8 & 255), bl + (c & 255));
                            }
                        }
                        let all = (n * n) as u32;
                        px.push((r / all) << 16 | (g / all) << 8 | bl / all);
                    }
                }
                ui.sharp_picture(b, rx + (rw - pw as i32 / k) / 2, ry + (rh - ph as i32 / k) / 2, pw, &px);
            }
            Err(e) => {
                for (n, l) in dtui::wrap(e, ((w - 40) / ui.cw as i32).max(10) as usize).iter().enumerate() {
                    ui.text(b, (w - ui.text_w(l)) / 2, ry + rh / 2 - ch + n as i32 * (ch + 3), pal::WHITE, pal::DARK, l);
                }
            }
        }
        if !self.full {
            ui.fill(b, pal::FACE, 0, 0, w, BAR);
            for (x, bw, t, d) in self.bar() {
                ui.button(b, x, 4, bw, 28, t, d == Do::More && self.menu || d == Do::Whole && self.zoom.is_none());
            }
            ui.bevel(b, 0, h - FOOT, w, FOOT, true, pal::FACE);
            let right = if self.all.is_empty() { String::new() } else { format!("{} of {}", self.at + 1, self.all.len()) };
            let left = if !self.note.is_empty() { self.note.clone() } else {
                self.is.as_ref().map_or(String::new(), |v| format!("{} x {}   {:.0}%   {}", v[0].0.w, v[0].0.h, self.scale() * 100.0, self.path().and_then(|p| p.metadata().ok()).map_or(String::new(), |m| size(m.len()))))
            };
            let room = (w - 24 - ui.text_w(&right)) / ui.cw as i32;
            ui.text(b, 8, h - FOOT + (FOOT - ch) / 2, pal::BLACK, pal::FACE, &Ui::cut(&left, room.max(4) as usize));
            ui.text(b, w - 8 - ui.text_w(&right), h - FOOT + (FOOT - ch) / 2, pal::SHADE, pal::FACE, &right);
        }
        if self.menu {
            let (x, y, mw) = self.menu_at();
            let row = ch + 10;
            ui.bevel(b, x, y, mw, MORE.len() as i32 * row + 8, true, pal::FACE);
            for (i, (t, k, _)) in MORE.iter().enumerate() {
                let y = y + 4 + i as i32 * row + 5;
                ui.text(b, x + 12, y, pal::BLACK, pal::FACE, t);
                ui.text(b, x + mw - 10 - ui.text_w(k), y, pal::SHADE, pal::FACE, k);
            }
        }
        let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
    }
}
fn size(n: u64) -> String {
    if n < 1 << 20 { format!("{} KB", n.div_ceil(1024)) } else { format!("{:.1} MB", n as f64 / 1048576.0) }
}
