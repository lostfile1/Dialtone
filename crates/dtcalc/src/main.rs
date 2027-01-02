//! dtcalc - a calculator. Type a whole sum, or press the keys.

mod sums;

use dtui::{pal, Clip, Key, Res, Ui};
use sums::{other_ways, shown, work_out};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const W: i32 = 332;
const H: i32 = 480;
const M: i32 = 10;
const TAPE: i32 = 128;
const KH: i32 = 38;
const KEYS: [[&str; 5]; 6] = [
    ["sin", "cos", "tan", "√", "^"],
    ["7", "8", "9", "÷", "C"],
    ["4", "5", "6", "×", "<-"],
    ["1", "2", "3", "−", "("],
    ["0", ".", "%", "+", ")"],
    ["π", "e", "ln", "ans", "="],
];

struct App {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    /// how large the window is now
    w: i32,
    h: i32,
    line: Vec<char>,
    at: usize,
    last: f64,
    /// sums and their answers
    tape: Vec<(String, String)>,
    top: usize,
    wrong: String,
    /// an answer is in the line: the next number begins anew
    fresh: bool,
    clip: Clip,
}

fn main() -> Res<()> {
    let ui = Ui::new()?;
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, W as u16, H as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Calculator");
    ui.limits(win, (260, 300), None);
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, W as u16, H as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let mut a = App { ui, win, buf, w: W, h: H, line: vec![], at: 0, last: 0.0, tape: vec![], top: 0, wrong: String::new(), fresh: false, clip: Clip::default() };
    a.draw();
    loop {
        let ev = a.ui.conn.wait_for_event()?;
        a.ui.settings_changed(&ev);
        match ev {
            Event::KeyPress(e) => {
                let ctrl = u16::from(e.state) & 4 != 0;
                match keys.lookup(e.detail, e.state.into()) {
                    Key::Escape if a.line.is_empty() => return Ok(()),
                    Key::Char('c' | 'C') if ctrl => {
                        let t = if a.line.is_empty() { shown(a.last) } else { a.line.iter().collect() };
                        a.clip.copy(&a.ui, a.win, t, e.time);
                    }
                    Key::Char('v' | 'V') if ctrl => Clip::ask(&a.ui, a.win, e.time),
                    Key::Char('q' | 'Q' | 'w' | 'W') if ctrl => return Ok(()),
                    k => a.key(k),
                }
            }
            Event::ConfigureNotify(e) if e.window == a.win => {
                let (w, h) = (e.width as i32, e.height as i32);
                if (w, h) == (a.w, a.h) {
                    continue;
                }
                (a.w, a.h) = (w, h);
                a.ui.fit_buffer(&mut a.buf, a.win, w, h)?;
            }
            Event::ButtonPress(e) => a.click(e.event_x as i32, e.event_y as i32, e.detail),
            Event::SelectionRequest(e) => a.clip.lend(&a.ui, &e),
            Event::SelectionNotify(e) => {
                if let Some(t) = Clip::answer(&a.ui, &e) {
                    a.put(&t.chars().filter(|c| !c.is_control()).take(200).collect::<String>());
                }
            }
            Event::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
            _ => {}
        }
        a.draw();
    }
}

impl App {
    fn put(&mut self, s: &str) {
        self.wrong.clear();
        if std::mem::take(&mut self.fresh) && s.chars().next().is_some_and(|c| c.is_alphanumeric() || ".(√π".contains(c)) {
            (self.line, self.at) = (vec![], 0);
        }
        if self.line.len() + s.chars().count() <= 400 {
            for c in s.chars() {
                self.line.insert(self.at, c);
                self.at += 1;
            }
        }
    }
    fn equals(&mut self) {
        let s: String = self.line.iter().collect();
        if s.trim().is_empty() {
            return;
        }
        match work_out(&s, self.last) {
            Ok(v) => {
                let r = shown(v);
                self.last = v;
                if s != r {
                    self.tape.push((s, r.clone()));
                    if self.tape.len() > 200 {
                        self.tape.remove(0);
                    }
                }
                self.top = 0;
                self.line = r.chars().collect();
                self.at = self.line.len();
                self.fresh = true;
                self.wrong.clear();
            }
            Err(e) => self.wrong = e,
        }
    }
    fn key(&mut self, k: Key) {
        let n = self.line.len();
        if !matches!(k, Key::Enter | Key::Char(_) | Key::Other) {
            self.fresh = false;
        }
        match k {
            Key::Enter | Key::Char('=') => self.equals(),
            Key::Escape => (self.line, self.at, self.fresh, self.wrong) = (vec![], 0, false, String::new()),
            Key::Backspace if self.at > 0 => {
                self.at -= 1;
                self.line.remove(self.at);
            }
            Key::Delete if self.at < n => {
                self.line.remove(self.at);
            }
            Key::Left => self.at = self.at.saturating_sub(1),
            Key::Right => self.at = (self.at + 1).min(n),
            Key::Home => self.at = 0,
            Key::End => self.at = n,
            Key::Up => {
                if let Some((s, _)) = self.tape.iter().rev().nth(self.top) {
                    (self.line, self.top) = (s.chars().collect(), self.top + 1);
                    self.at = self.line.len();
                }
            }
            Key::Char(c) => self.put(&match c { '*' => '×', '/' => '÷', '-' => '−', c => c }.to_string()),
            _ => {}
        }
    }
    /// The window as it is now: how high the tape is, how wide and high a
    /// key, and where the keys begin. A larger window has more of the tape
    /// and larger keys.
    fn lay(&self) -> (i32, i32, i32, i32) {
        let more = self.h - H;
        let kw = ((self.w - 2 * M - 4 * 3) / 5).max(30);
        if more >= 0 {
            let kh = KH + more / 12;
            let tape = TAPE + more - 6 * (kh - KH);
            return (tape, kw, kh, M + tape + 78);
        }
        // a smaller one has less of the tape first, then lower keys
        let tape = (TAPE + more).max(40);
        let kh = ((self.h - (M + tape + 78) - M - 5 * 3) / 6).clamp(20, KH);
        (tape, kw, kh, M + tape + 78)
    }
    fn click(&mut self, x: i32, y: i32, button: u8) {
        let (w, (tape, kw, kh, keys_y)) = (self.w, self.lay());
        if y < M + tape {
            // a sum from before can be taken up again
            let rows = self.rows();
            let row = (y - M - 6).max(0) as usize / (self.ui.ch as usize + 3);
            let skip = self.tape.len().saturating_sub(rows);
            if let Some((s, r)) = self.tape.get(skip + row).filter(|_| button == 1) {
                let t = if x > w / 2 { r } else { s }.clone();
                self.fresh = false;
                self.put(&t);
            }
            return;
        }
        let (c, r) = ((x - M).div_euclid(kw + 3), (y - keys_y).div_euclid(kh + 3));
        if button != 1 || !(0..5).contains(&c) || !(0..6).contains(&r) {
            return;
        }
        match KEYS[r as usize][c as usize] {
            "C" => self.key(Key::Escape),
            "<-" => {
                self.fresh = false;
                self.key(Key::Backspace);
            }
            "=" => self.equals(),
            f @ ("sin" | "cos" | "tan" | "ln") => self.put(&format!("{f}(")),
            t => self.put(t),
        }
    }
    fn rows(&self) -> usize {
        ((self.lay().0 - 10) / (self.ui.ch as i32 + 3)) as usize
    }
    /// The font may not have all the signs.
    fn sign(&self, s: &str) -> String {
        s.chars().map(|c| if self.ui.has_letter(c) { c } else { match c { '×' => '*', '÷' => '/', '−' => '-', _ => c } }).collect::<String>().replace('√', if self.ui.has_letter('√') { "√" } else { "sqrt " }).replace('π', if self.ui.has_letter('π') { "π" } else { "pi" })
    }

    fn draw(&self) {
        let (ui, b) = (&self.ui, self.buf);
        let (ch, cw) = (ui.ch as i32, ui.cw as i32);
        let (w, h, (tape, kw, kh, keys_y)) = (self.w, self.h, self.lay());
        ui.fill(b, pal::FACE, 0, 0, w, h);
        ui.bevel(b, M, M, w - 2 * M, tape, false, pal::PAPER);
        let cols = ((w - 2 * M - 16) / cw).max(1) as usize;
        let skip = self.tape.len().saturating_sub(self.rows());
        for (i, (s, r)) in self.tape.iter().skip(skip).enumerate() {
            let y = M + 6 + i as i32 * (ch + 3);
            let r = Ui::cut(r, cols);
            let room = cols.saturating_sub(r.chars().count() + 3);
            if room > 3 {
                ui.text(b, M + 8, y, pal::SHADE, pal::PAPER, &Ui::cut(&self.sign(s), room));
            }
            ui.text(b, w - M - 8 - ui.text_w(&r), y, pal::BLACK, pal::PAPER, &r);
        }
        if self.tape.is_empty() {
            for (i, t) in ["Type a sum: 3 × (4 + 1)", "or 200 + 10%, sqrt 2, sin 30.", "Up brings one back."].iter().take(self.rows()).enumerate() {
                ui.text(b, M + 8, M + 6 + i as i32 * (ch + 3), pal::SHADE, pal::PAPER, &Ui::cut(&self.sign(t), cols));
            }
        }
        // the line, with its end in sight
        let y = M + tape + 8;
        ui.bevel(b, M, y, w - 2 * M, 34, false, pal::FIELD);
        let from = (self.at + 1).saturating_sub(cols);
        let t: String = self.line.iter().skip(from).take(cols).collect();
        ui.text(b, M + 8, y + (34 - ch) / 2, pal::BLACK, pal::FIELD, &t.chars().map(|c| if ui.has_letter(c) { c } else { match c { '×' => '*', '÷' => '/', '−' => '-', c => c } }).collect::<String>());
        ui.fill(b, pal::HOT, M + 8 + (self.at - from) as i32 * cw, y + 7, 2, 20);
        let note = if !self.wrong.is_empty() {
            (pal::HOT, self.wrong.clone())
        } else {
            let s: String = self.line.iter().collect();
            // what it comes to, while it is typed
            let now = if self.fresh { None } else { work_out(&s, self.last).ok().map(shown).filter(|r| *r != s) };
            (pal::SHADE, now.map(|r| format!("= {r}")).or_else(|| self.fresh.then(|| other_ways(self.last)).flatten()).unwrap_or_default())
        };
        ui.text(b, M + 4, y + 42, note.0, pal::FACE, &Ui::cut(&note.1, cols + 1));
        for (r, row) in KEYS.iter().enumerate() {
            for (c, k) in row.iter().enumerate() {
                let (x, y) = (M + c as i32 * (kw + 3), keys_y + r as i32 * (kh + 3));
                let k = &self.sign(k).trim().to_string();
                let face = match k.as_str() { "=" => pal::ACCENT, _ if k.len() == 1 && k.chars().all(|c| c.is_ascii_digit() || c == '.') => pal::PAPER, _ => pal::FACE };
                ui.bevel(b, x, y, kw, kh, true, face);
                ui.text(b, x + (kw - ui.text_w(k)) / 2, y + (kh - ch) / 2, if k == "C" { pal::HOT } else { pal::BLACK }, face, k);
            }
        }
        let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, w as u16, h as u16);
        ui.flush();
    }
}
