//! dtdoc - read PDFs and text documents. PDF pages are drawn by pdftoppm
//! (poppler) or mutool; the words of a .docx or .odt come out of the zip
//! that it is, without their looks.

use dtui::{pal, Clip, Key, Res, Ui};
use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const BAR: i32 = 36;
const FOOT: i32 = 24;
/// a document in a zip is read up to this size
const TEXT_MAX: u64 = 24 << 20;
const BUTTONS: [(&str, Do); 7] = [("<", Do::Before), (">", Do::After), ("-", Do::Out), ("+", Do::In), ("Fit", Do::Fit), ("Find", Do::Find), ("Page...", Do::Goto)];

#[derive(Clone, Copy, PartialEq)]
enum Do { Before, After, Out, In, Fit, Find, Goto }

/// Which program draws the pages.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Tool { Poppler, Mutool }

enum Is {
    /// so many pages, and the text of each once it was looked for
    Pdf(usize, Tool),
    /// lines as they are; they are wrapped to the window when shown
    Text(Vec<String>),
    Not(String),
}

/// A page as it was drawn: which, how wide, and its points.
struct Drawn {
    page: usize,
    /// how wide it was asked for, which a tool may miss by a point
    asked: usize,
    w: usize,
    h: usize,
    px: Vec<u32>,
}

/// What a P6 picture holds: width, height and points.
fn ppm(d: &[u8]) -> Option<(usize, usize, Vec<u32>)> {
    let mut at = 0;
    let mut word = || {
        while d.get(at).is_some_and(|c| c.is_ascii_whitespace()) {
            at += 1;
        }
        // a line of remarks
        while d.get(at) == Some(&b'#') {
            while d.get(at).is_some_and(|c| *c != b'\n') {
                at += 1;
            }
            while d.get(at).is_some_and(|c| c.is_ascii_whitespace()) {
                at += 1;
            }
        }
        let from = at;
        while d.get(at).is_some_and(|c| !c.is_ascii_whitespace()) {
            at += 1;
        }
        std::str::from_utf8(&d[from..at]).ok().map(String::from)
    };
    if word()? != "P6" {
        return None;
    }
    let (w, h, max): (usize, usize, usize) = (word()?.parse().ok()?, word()?.parse().ok()?, word()?.parse().ok()?);
    let from = at + 1;
    if max != 255 || w == 0 || h == 0 || w > 16_000 || h > 40_000 || d.len() < from + w * h * 3 {
        return None;
    }
    Some((w, h, d[from..from + w * h * 3].chunks_exact(3).map(|c| u32::from_be_bytes([0, c[0], c[1], c[2]])).collect()))
}

/// The text between the marks of an XML file, a line for each paragraph.
fn xml_text(xml: &str, para: &[&str], breaks: &[&str], tabs: &[&str]) -> Vec<String> {
    let (mut out, mut line) = (vec![], String::new());
    let mut rest = xml;
    while let Some(i) = rest.find('<') {
        line.push_str(&plain(&rest[..i]));
        let Some(j) = rest[i..].find('>') else { break };
        let tag = &rest[i + 1..i + j];
        let name = tag.trim_start_matches('/').split([' ', '/', '\t', '\n']).next().unwrap_or("");
        if tag.starts_with('/') && para.contains(&name) || breaks.contains(&name) {
            out.push(std::mem::take(&mut line));
        } else if tabs.contains(&name) {
            line.push_str("    ");
        }
        rest = &rest[i + j + 1..];
    }
    if !line.trim().is_empty() {
        out.push(line);
    }
    out
}
fn plain(s: &str) -> String {
    if !s.contains('&') {
        return s.replace(['\n', '\r'], "");
    }
    s.replace(['\n', '\r'], "").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}
/// One file out of a zip, if it isn't too large.
fn from_zip(p: &Path, name: &str) -> Result<String, String> {
    let f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|_| "it is damaged".to_string())?;
    let e = z.by_name(name).map_err(|_| "it isn't the kind of file its name says".to_string())?;
    let mut s = String::new();
    e.take(TEXT_MAX).read_to_string(&mut s).map_err(|_| "it is damaged".to_string())?;
    Ok(s)
}
fn has(tool: &str) -> bool {
    Command::new(tool).arg("-v").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok()
}

fn open(p: &Path) -> Is {
    let kind = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let not = |e: String| Is::Not(format!("It can't be shown: {e}."));
    match kind.as_str() {
        "docx" => from_zip(p, "word/document.xml").map(|x| Is::Text(xml_text(&x, &["w:p"], &["w:br"], &["w:tab"]))).unwrap_or_else(not),
        "odt" => from_zip(p, "content.xml").map(|x| {
            // what comes before the text is only how it looks
            let body = x.find("<office:body").map_or(x.as_str(), |i| &x[i..]);
            Is::Text(xml_text(body, &["text:p", "text:h"], &["text:line-break"], &["text:tab"]))
        }).unwrap_or_else(not),
        "txt" | "md" | "log" | "text" => std::fs::read(p).map(|d| Is::Text(String::from_utf8_lossy(&d[..d.len().min(TEXT_MAX as usize)]).lines().map(|l| l.replace('\t', "    ")).collect())).unwrap_or_else(|e| not(e.to_string())),
        _ => {
            if has("pdftoppm") && has("pdfinfo") {
                let out = Command::new("pdfinfo").arg(p).stdin(Stdio::null()).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
                match out.lines().find_map(|l| l.strip_prefix("Pages:")).and_then(|n| n.trim().parse::<usize>().ok()).filter(|n| *n > 0) {
                    Some(n) => Is::Pdf(n, Tool::Poppler),
                    None => Is::Not("It can't be shown: it is damaged, or needs a password.".into()),
                }
            } else if has("mutool") {
                let out = Command::new("mutool").args(["show"]).arg(p).arg("trailer/Root/Pages/Count").stdin(Stdio::null()).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
                match out.trim().parse::<usize>().ok().filter(|n| *n > 0) {
                    Some(n) => Is::Pdf(n, Tool::Mutool),
                    None => Is::Not("It can't be shown: it is damaged, or needs a password.".into()),
                }
            } else {
                Is::Not("PDFs are drawn by poppler, which isn't installed. Put it in with your system's package manager: sudo pacman -S poppler   or   sudo apt install poppler-utils".into())
            }
        }
    }
}

struct App {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    file: PathBuf,
    is: Is,
    page: usize,
    /// how much of the width of the window a page takes, in hundredths
    zoom: i32,
    /// what of the page is at the top left, in real points; for text, the line
    top: i32,
    left: i32,
    kept: VecDeque<Drawn>,
    /// typing what to find, or which page to go to
    asking: Option<(Do, String)>,
    found: String,
    words: Vec<Option<String>>,
    note: String,
    clip: Clip,
}

impl App {
    fn pages(&self) -> usize {
        match &self.is { Is::Pdf(n, _) => *n, _ => 1 }
    }
    /// Room for the page, in our points.
    fn room(&self) -> (i32, i32) {
        (self.w, (self.h - BAR - FOOT).max(1))
    }
    /// How wide a page is drawn, in real points.
    fn width(&self) -> usize {
        ((self.w - 24) * self.ui.conn.size() * self.zoom / 100).clamp(64, 6000) as usize
    }
    fn lines(&self) -> Vec<String> {
        let Is::Text(t) = &self.is else { return vec![] };
        let per = ((self.w - 40) / self.ui.cw as i32).max(10) as usize;
        t.iter().flat_map(|l| if l.is_empty() { vec![String::new()] } else { dtui::wrap(l, per) }).collect()
    }
    fn draw_page(&mut self) -> Option<usize> {
        let Is::Pdf(_, tool) = self.is else { return None };
        let w = self.width();
        if let Some(i) = self.kept.iter().position(|d| d.page == self.page && d.asked == w) {
            return Some(i);
        }
        let n = (self.page + 1).to_string();
        let out = match tool {
            Tool::Poppler => Command::new("pdftoppm").args(["-f", &n, "-l", &n, "-scale-to-x", &w.to_string(), "-scale-to-y", "-1"]).arg(&self.file).stdin(Stdio::null()).stderr(Stdio::null()).output(),
            Tool::Mutool => Command::new("mutool").args(["draw", "-q", "-F", "ppm", "-o", "-", "-w", &w.to_string()]).arg(&self.file).arg(&n).stdin(Stdio::null()).stderr(Stdio::null()).output(),
        };
        let (pw, ph, px) = out.ok().and_then(|o| ppm(&o.stdout))?;
        if self.kept.len() >= 4 {
            self.kept.pop_front();
        }
        self.kept.push_back(Drawn { page: self.page, asked: w, w: pw, h: ph, px });
        Some(self.kept.len() - 1)
    }
    /// Keep what is shown inside the page.
    fn hold(&mut self) {
        let k = self.ui.conn.size();
        let (rw, rh) = self.room();
        match &self.is {
            Is::Pdf(..) => {
                let (pw, ph) = self.kept.iter().find(|d| d.page == self.page && d.asked == self.width()).map_or((0, 0), |d| (d.w as i32, d.h as i32));
                self.top = self.top.clamp(0, (ph - rh * k + 24 * k).max(0));
                self.left = self.left.clamp(0, (pw - rw * k + 24 * k).max(0));
            }
            Is::Text(_) => {
                let n = self.lines().len() as i32;
                self.top = self.top.clamp(0, (n - rh / (self.ui.ch as i32 + 3) + 2).max(0));
            }
            Is::Not(_) => {}
        }
    }
    fn turn(&mut self, by: i32, to_end: bool) {
        let to = (self.page as i32 + by).clamp(0, self.pages() as i32 - 1) as usize;
        if to != self.page {
            (self.page, self.top) = (to, if to_end { i32::MAX } else { 0 });
        }
    }
    /// Down or up by so many real points; past the edge it is the next page.
    fn scroll(&mut self, by: i32) {
        let was = self.top;
        if let Is::Text(_) = self.is {
            self.top += by.signum() * (by.abs() / (self.ui.ch as i32 + 3) / self.ui.conn.size()).max(1);
            return self.hold();
        }
        self.top = self.top.saturating_add(by);
        self.draw_page();
        self.hold();
        if self.top == was && by.abs() > 60 {
            self.turn(by.signum(), by < 0);
        }
    }
    /// All the text of a page, for finding and copying.
    fn text_of(&mut self, page: usize) -> String {
        let Is::Pdf(_, tool) = self.is else { return String::new() };
        if self.words.len() <= page {
            self.words.resize(page + 1, None);
        }
        if let Some(t) = &self.words[page] {
            return t.clone();
        }
        let n = (page + 1).to_string();
        let out = match tool {
            Tool::Poppler => Command::new("pdftotext").args(["-f", &n, "-l", &n, "-layout"]).arg(&self.file).arg("-").stdin(Stdio::null()).stderr(Stdio::null()).output(),
            Tool::Mutool => Command::new("mutool").args(["draw", "-q", "-F", "txt", "-o", "-"]).arg(&self.file).arg(&n).stdin(Stdio::null()).stderr(Stdio::null()).output(),
        };
        let t = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        self.words[page] = Some(t.clone());
        t
    }
    /// Go to where the words are next, from the page after this one round to this one.
    fn find(&mut self, again: bool) {
        let want = self.found.to_lowercase();
        if want.is_empty() {
            return;
        }
        if let Is::Text(_) = self.is {
            let l = self.lines();
            let from = if again { self.top as usize + 1 } else { self.top as usize };
            match (from..l.len()).chain(0..from.min(l.len())).find(|i| l[*i].to_lowercase().contains(&want)) {
                Some(i) => (self.top, self.note) = (i as i32, String::new()),
                None => self.note = format!("\"{}\" isn't in here.", self.found),
            }
            return self.hold();
        }
        let n = self.pages();
        let first = if again { 1 } else { 0 };
        // a long one is searched a stretch at a time, so that nothing hangs for long
        for k in first..(n + first).min(first + 400) {
            let p = (self.page + k) % n;
            if self.text_of(p).to_lowercase().contains(&want) {
                (self.page, self.top, self.note) = (p, 0, format!("\"{}\" is on this page.", self.found));
                return;
            }
        }
        self.note = if n > 400 { format!("\"{}\" isn't on the next 400 pages. Enter looks further.", self.found) } else { format!("\"{}\" isn't in here.", self.found) };
        if n > 400 {
            self.page = (self.page + 399).min(n - 1);
        }
    }
    fn act(&mut self, d: Do) {
        match d {
            Do::Before => self.turn(-1, false),
            Do::After => self.turn(1, false),
            Do::Out => self.zoom = (self.zoom * 4 / 5).max(25),
            Do::In => self.zoom = (self.zoom * 5 / 4).min(400),
            Do::Fit => (self.zoom, self.left) = (100, 0),
            Do::Find | Do::Goto => self.asking = Some((d, String::new())),
        }
    }
    fn buttons(&self) -> Vec<(i32, i32, Do)> {
        let mut x = 6;
        BUTTONS.iter().map(|(l, d)| {
            let w = self.ui.text_w(l) + 18;
            x += w + 4;
            (x - w - 4, w, *d)
        }).collect()
    }
    fn draw(&mut self) {
        let shown = self.draw_page();
        self.hold();
        let (ui, b, k) = (&self.ui, self.buf, self.ui.conn.size());
        let (rw, rh) = self.room();
        ui.fill(b, 0x6a6a72, 0, BAR, self.w, rh);
        match &self.is {
            Is::Pdf(..) => match shown.and_then(|i| self.kept.get(i)) {
                Some(d) => {
                    // only the rows and columns that are in view
                    let (vw, vh) = ((rw * k) as usize, (rh * k) as usize);
                    let x0 = if d.w <= vw { 0 } else { self.left as usize };
                    let (cols, y0) = (d.w.min(vw).min(d.w - x0), (self.top as usize).min(d.h.saturating_sub(1)));
                    let rows = (d.h - y0).min(vh.saturating_sub(12 * k as usize));
                    let part: Vec<u32> = (y0..y0 + rows).flat_map(|y| d.px[y * d.w + x0..y * d.w + x0 + cols].iter().copied()).collect();
                    let x = if d.w <= vw { (rw - (d.w as i32) / k) / 2 } else { 0 };
                    ui.sharp_picture(b, x, BAR + 12, cols, &part);
                }
                None => ui.text(b, 20, BAR + 20, 0xffffff, 0x6a6a72, "This page can't be drawn."),
            },
            Is::Text(_) => {
                ui.fill(b, pal::PAPER, 10, BAR + 6, self.w - 20, rh - 6);
                let lh = ui.ch as i32 + 3;
                for (i, l) in self.lines().iter().skip(self.top as usize).take((rh / lh) as usize).enumerate() {
                    ui.text(b, 20, BAR + 12 + i as i32 * lh, pal::BLACK, pal::PAPER, l);
                }
            }
            Is::Not(why) => {
                for (i, l) in dtui::wrap(why, ((self.w - 40) / ui.cw as i32).max(10) as usize).iter().enumerate() {
                    ui.text(b, 20, BAR + 20 + i as i32 * (ui.ch as i32 + 4), 0xffffff, 0x6a6a72, l);
                }
            }
        }
        ui.bevel(b, 0, 0, self.w, BAR, true, pal::FACE);
        for (x, w, d) in self.buttons() {
            let label = BUTTONS.iter().find(|b| b.1 == d).map_or("", |b| b.0);
            ui.button(b, x, 6, w, 24, label, false);
        }
        let where_ = match &self.is {
            Is::Pdf(n, _) => format!("Page {} of {n}   {}%", self.page + 1, self.zoom),
            Is::Text(_) => format!("Line {} of {}", self.top + 1, self.lines().len()),
            Is::Not(_) => String::new(),
        };
        ui.text(b, self.w - ui.text_w(&where_) - 10, (BAR - ui.ch as i32) / 2, pal::BLACK, pal::FACE, &where_);
        ui.bevel(b, 0, self.h - FOOT, self.w, FOOT, true, pal::FACE);
        let foot = match &self.asking {
            Some((Do::Find, t)) => format!("Find: {t}_   (Enter: look, Esc: leave it)"),
            Some((_, t)) => format!("Go to page: {t}_   (Enter: go, Esc: leave it)"),
            None if !self.note.is_empty() => self.note.clone(),
            None => "Space, PgDn: on   Arrows: move   + -: size   Ctrl+F: find   G: page   Ctrl+P: print   Ctrl+C: copy the words".into(),
        };
        ui.text(b, 8, self.h - FOOT + (FOOT - ui.ch as i32) / 2, pal::BLACK, pal::FACE, &Ui::cut(&foot, ((self.w - 16) / ui.cw as i32).max(8) as usize));
        let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, self.w as u16, self.h as u16);
    }
    fn press(&mut self, x: i32, y: i32, button: u8, ctrl: bool) {
        let step = 90 * self.ui.conn.size();
        match button {
            4 if ctrl => self.act(Do::In),
            5 if ctrl => self.act(Do::Out),
            4 => self.scroll(-step),
            5 => self.scroll(step),
            1 if y < BAR => {
                if let Some((_, _, d)) = self.buttons().into_iter().find(|(bx, w, _)| (*bx..bx + w).contains(&x)) {
                    self.act(d);
                }
            }
            _ => {}
        }
    }
    /// False to close.
    fn key(&mut self, k: Key, ctrl: bool, time: u32) -> bool {
        if let Some((what, t)) = &mut self.asking {
            match k {
                Key::Escape => self.asking = None,
                Key::Backspace => { t.pop(); }
                Key::Char(c) if !ctrl && t.chars().count() < 60 && (*what == Do::Find || c.is_ascii_digit()) => t.push(c),
                Key::Enter => {
                    let (what, t) = (*what, t.clone());
                    self.asking = None;
                    if what == Do::Find {
                        self.found = t;
                        self.find(false);
                    } else if let Ok(n) = t.parse::<usize>() {
                        (self.page, self.top) = (n.clamp(1, self.pages()) - 1, 0);
                    }
                }
                _ => {}
            }
            return true;
        }
        self.note.clear();
        let (_, rh) = self.room();
        let screen = (rh - 40) * self.ui.conn.size();
        match k {
            Key::Escape => return false,
            Key::Char('q' | 'w') if ctrl => return false,
            Key::Char('p') if ctrl => dtui::spawn(&format!("dtprint '{}'", self.file.display().to_string().replace('\'', "'\\''"))),
            Key::Char('f') if ctrl => self.act(Do::Find),
            Key::Char('/') => self.act(Do::Find),
            Key::Char('c') if ctrl => {
                let t = match &self.is { Is::Pdf(..) => self.text_of(self.page), Is::Text(l) => l.join("\n"), Is::Not(_) => String::new() };
                if !t.trim().is_empty() {
                    self.clip.copy(&self.ui, self.win, t, time);
                    self.note = "The words of this page can be pasted now.".into();
                } else {
                    self.note = "This page has no words to copy; it may be a picture of a page.".into();
                }
            }
            Key::Enter if !self.found.is_empty() => self.find(true),
            Key::Char('g' | 'G') => self.act(Do::Goto),
            Key::Char(' ') | Key::PageDown => self.scroll(screen),
            Key::PageUp | Key::Backspace => self.scroll(-screen),
            Key::Down => self.scroll(50 * self.ui.conn.size()),
            Key::Up => self.scroll(-50 * self.ui.conn.size()),
            Key::Right if self.zoom > 100 => self.left += 60 * self.ui.conn.size(),
            Key::Left if self.zoom > 100 => self.left -= 60 * self.ui.conn.size(),
            Key::Right | Key::Char('n' | 'N') => self.turn(1, false),
            Key::Left | Key::Char('p' | 'P') => self.turn(-1, false),
            Key::Home => (self.page, self.top) = (0, 0),
            Key::End => (self.page, self.top) = (self.pages() - 1, 0),
            Key::Char('+' | '=') => self.act(Do::In),
            Key::Char('-') => self.act(Do::Out),
            Key::Char('0' | 'w' | 'W') => self.act(Do::Fit),
            _ => {}
        }
        true
    }
}

fn main() -> Res<()> {
    let Some(file) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: dtdoc FILE.pdf (or .docx, .odt, .txt)");
        std::process::exit(2);
    };
    let file = file.canonicalize().unwrap_or(file);
    let ui = Ui::new()?;
    let on = ui.free(ui.screen_in_use());
    let (w, h) = (760.min(on.w - 20), (on.h - 40).min(900));
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, &file.file_name().map_or("Documents".into(), |n| n.to_string_lossy().into_owned()));
    ui.limits(win, (500, 260), None);
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let is = dtkeep::trouble::calmly(|| open(&file)).unwrap_or_else(|| Is::Not("It can't be shown: it is damaged.".into()));
    let mut a = App { ui, win, buf, w, h, file, is, page: 0, zoom: 100, top: 0, left: 0, kept: VecDeque::new(), asking: None, found: String::new(), words: vec![], note: String::new(), clip: Clip::default() };
    let mut dirty = true;
    loop {
        while let Some(ev) = a.ui.conn.poll_for_event()? {
            dirty |= a.ui.settings_changed(&ev);
            match ev {
                Event::KeyPress(e) => {
                    if !a.key(keys.lookup(e.detail, e.state.into()), u16::from(e.state) & 4 != 0, e.time) {
                        return Ok(());
                    }
                    dirty = true;
                }
                Event::ButtonPress(e) => {
                    a.press(e.event_x as i32, e.event_y as i32, e.detail, u16::from(e.state) & 4 != 0);
                    dirty = true;
                }
                Event::ConfigureNotify(e) if (e.width as i32, e.height as i32) != (a.w, a.h) => {
                    (a.w, a.h) = (e.width as i32, e.height as i32);
                    a.ui.fit_buffer(&mut a.buf, a.win, a.w, a.h)?;
                    dirty = true;
                }
                Event::Expose(_) => dirty = true,
                Event::SelectionRequest(e) => a.clip.lend(&a.ui, &e),
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
                _ => {}
            }
        }
        if dirty {
            a.draw();
            a.ui.flush();
            dirty = false;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pictures_and_words() {
        let mut d = b"P6\n# made by a test\n2 1\n255\n".to_vec();
        d.extend([255, 0, 0, 0, 0, 255]);
        assert_eq!(ppm(&d), Some((2, 1, vec![0xff0000, 0x0000ff])));
        assert_eq!(ppm(b"P6\n2 2\n255\nxx"), None);
        assert_eq!(ppm(b"P5\n1 1\n255\nx"), None);
        let x = "<w:body><w:p><w:r><w:t>Dear Ann &amp; Bo,</w:t></w:r></w:p><w:p><w:r><w:t>one</w:t><w:tab/><w:t>two</w:t><w:br/><w:t>three</w:t></w:r></w:p></w:body>";
        assert_eq!(xml_text(x, &["w:p"], &["w:br"], &["w:tab"]), ["Dear Ann & Bo,", "one    two", "three"]);
        assert_eq!(xml_text("<text:h>Top</text:h><text:p>a<text:line-break/>b</text:p>", &["text:p", "text:h"], &["text:line-break"], &["text:tab"]), ["Top", "a", "b"]);
    }
}
