//! dttop - what the computer is doing: processor, memory, network, and the
//! programs that run, which can be ended here.

mod look;

use dtui::{pal, Key, Res, Ui};
use look::{size, Looker, Now, Prog};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const M: i32 = 12;
const GRAPH_H: i32 = 96;
const LIST_Y: i32 = M + GRAPH_H + 76;
const FOOT: i32 = 44;
const KEEP: usize = 90;
const EVERY: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, PartialEq)]
enum By {
    Cpu,
    Memory,
    Name,
}

struct App {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    now: Now,
    /// how it was: processor and memory from 0 to 1, bytes a second
    was: Vec<(f32, f32, f32)>,
    by: By,
    mine: bool,
    find: String,
    sel: Option<u32>,
    top: usize,
    /// asked to end this one, and whether it has to be made to
    ask: Option<(Prog, bool)>,
    note: String,
}

fn main() -> Res<()> {
    let ui = Ui::new()?;
    let on = ui.free(ui.screen_in_use());
    let (w, h) = (640.min(on.w - 20), 560.min(on.h - 40));
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "System Monitor");
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let mut l = Looker::default();
    l.look();
    std::thread::sleep(Duration::from_millis(200));
    let mut a = App { ui, win, buf, w, h, now: Now::default(), was: vec![], by: By::Cpu, mine: true, find: String::new(), sel: None, top: 0, ask: None, note: String::new() };
    let mut next = Instant::now();
    let mut dirty = true;
    loop {
        while let Some(ev) = a.ui.conn.poll_for_event()? {
            dirty |= a.ui.settings_changed(&ev);
            match ev {
                Event::KeyPress(e) => {
                    if !a.key(keys.lookup(e.detail, e.state.into())) {
                        return Ok(());
                    }
                    dirty = true;
                }
                Event::ButtonPress(e) => {
                    a.click(e.event_x as i32, e.event_y as i32, e.detail);
                    dirty = true;
                }
                Event::ConfigureNotify(e) if (e.width as i32, e.height as i32) != (a.w, a.h) => {
                    (a.w, a.h) = (e.width as i32, e.height as i32);
                    let _ = a.ui.conn.free_pixmap(a.buf);
                    a.buf = a.ui.conn.generate_id()?;
                    a.ui.conn.create_pixmap(a.ui.depth, a.buf, a.win, e.width.max(1), e.height.max(1))?;
                    dirty = true;
                }
                Event::Expose(_) => dirty = true,
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
                _ => {}
            }
        }
        if Instant::now() >= next {
            next = Instant::now() + EVERY;
            a.now = l.look();
            let n = &a.now;
            a.was.push((n.cpu, n.mem.0 as f32 / n.mem.1.max(1) as f32, n.net.0 + n.net.1));
            if a.was.len() > KEEP {
                a.was.remove(0);
            }
            dirty = true;
        }
        if dirty {
            a.draw();
            a.ui.flush();
            dirty = false;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

impl App {
    fn list(&self) -> Vec<&Prog> {
        let q = self.find.to_lowercase();
        let mut v: Vec<&Prog> = self.now.progs.iter().filter(|p| (p.mine || !self.mine) && (q.is_empty() || p.name.to_lowercase().contains(&q) || p.pid.to_string() == q)).collect();
        v.sort_by(|a, b| match self.by {
            By::Cpu => b.cpu.total_cmp(&a.cpu).then(b.mem.cmp(&a.mem)),
            By::Memory => b.mem.cmp(&a.mem),
            By::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.pid.cmp(&b.pid)),
        });
        v
    }
    fn row_h(&self) -> i32 {
        self.ui.ch as i32 + 5
    }
    fn rows(&self) -> usize {
        ((self.h - FOOT - LIST_Y - 28) / self.row_h()).max(1) as usize
    }
    fn chosen(&self) -> Option<Prog> {
        self.now.progs.iter().find(|p| Some(p.pid) == self.sel).cloned()
    }
    /// False to close.
    fn key(&mut self, k: Key) -> bool {
        if let Some((p, hard)) = self.ask.clone() {
            match k {
                Key::Enter => self.end(&p, hard),
                Key::Escape => self.ask = None,
                _ => {}
            }
            return true;
        }
        self.note.clear();
        let v: Vec<u32> = self.list().iter().map(|p| p.pid).collect();
        let at = self.sel.and_then(|s| v.iter().position(|p| *p == s));
        let go = |i: usize| v.get(i.min(v.len().saturating_sub(1))).copied();
        match k {
            Key::Escape if !self.find.is_empty() => self.find.clear(),
            Key::Escape => return false,
            Key::Down => self.sel = go(at.map_or(0, |i| i + 1)),
            Key::Up => self.sel = go(at.map_or(0, |i| i.saturating_sub(1))),
            Key::PageDown => self.sel = go(at.unwrap_or(0) + self.rows()),
            Key::PageUp => self.sel = go(at.unwrap_or(0).saturating_sub(self.rows())),
            Key::Delete => self.wonder(false),
            Key::Backspace => {
                self.find.pop();
            }
            Key::Char(c) if self.find.len() < 30 => {
                self.find.push(c);
                self.top = 0;
            }
            _ => {}
        }
        if let Some(i) = self.sel.and_then(|s| self.list().iter().position(|p| p.pid == s)) {
            self.top = self.top.clamp((i + 1).saturating_sub(self.rows()), i);
        }
        true
    }
    fn wonder(&mut self, hard: bool) {
        match self.chosen() {
            Some(p) => self.ask = Some((p, hard)),
            None => self.note = "Choose a program in the list first.".into(),
        }
    }
    fn end(&mut self, p: &Prog, hard: bool) {
        self.ask = None;
        // it may have gone, and another have its number
        let same = std::fs::read_to_string(format!("/proc/{}/stat", p.pid)).ok().and_then(|s| look::one(&s)).is_some_and(|s| p.name.starts_with(&s.0));
        if !same || p.pid <= 1 {
            self.note = format!("{} has already ended.", p.name);
            return;
        }
        let r = unsafe { libc::kill(p.pid as i32, if hard { libc::SIGKILL } else { libc::SIGTERM }) };
        self.note = if r == 0 { format!("{} was {}.", p.name, if hard { "stopped" } else { "asked to end. If it doesn't, use Force" }) } else { format!("{} isn't yours to end.", p.name) };
    }
    /// The buttons at the foot: x, width, words.
    fn foot(&self) -> [(i32, i32, &'static str); 3] {
        [(self.w - M - 90, 90, "Force..."), (self.w - M - 200, 104, "End it..."), (M, 190, if self.mine { "Showing: my programs" } else { "Showing: all programs" })]
    }
    /// Columns: right edges of name, processor, memory and number.
    fn cols(&self) -> [i32; 3] {
        let r = self.w - M - 10;
        [r - 250, r - 130, r - 20]
    }
    fn click(&mut self, x: i32, y: i32, button: u8) {
        if matches!(button, 4 | 5) {
            let n = self.list().len();
            self.top = if button == 5 { (self.top + 3).min(n.saturating_sub(self.rows())) } else { self.top.saturating_sub(3) };
            return;
        }
        if button != 1 {
            return;
        }
        let fy = self.h - FOOT + 8;
        if (fy..fy + 28).contains(&y) {
            if let Some((p, hard)) = self.ask.clone() {
                if (self.w - M - 90..self.w - M).contains(&x) {
                    self.end(&p, hard);
                } else {
                    self.ask = None;
                }
                return;
            }
            match self.foot().iter().position(|b| (b.0..b.0 + b.1).contains(&x)) {
                Some(0) => self.wonder(true),
                Some(1) => self.wonder(false),
                Some(2) => (self.mine, self.top) = (!self.mine, 0),
                _ => {}
            }
            return;
        }
        let head = LIST_Y;
        if (head..head + 24).contains(&y) {
            let c = self.cols();
            self.by = if x < c[0] - 80 { By::Name } else if x < c[1] - 40 { By::Cpu } else { By::Memory };
            self.top = 0;
            return;
        }
        if y > head + 24 {
            let i = self.top + ((y - head - 26) / self.row_h()) as usize;
            if let Some(p) = self.list().get(i).map(|p| p.pid) {
                self.sel = Some(p);
                self.note.clear();
            }
        }
    }

    fn graph(&self, x: i32, w: i32, name: &str, says: &str, v: &[f32], most: f32) {
        let (ui, b) = (&self.ui, self.buf);
        let (y, h) = (M + 20, GRAPH_H - 20);
        ui.text(b, x, M, pal::BLACK, pal::FACE, name);
        ui.text(b, x + w - ui.text_w(says), M, pal::SHADE, pal::FACE, says);
        ui.bevel(b, x, y, w, h, false, 0x0c1a14);
        let (x, y, w, h) = (x + 2, y + 2, w - 4, h - 4);
        for k in 1..4 {
            ui.fill(b, 0x1c3a2c, x, y + h * k / 4, w, 1);
        }
        for k in 1..6 {
            ui.fill(b, 0x1c3a2c, x + w * k / 6, y, 1, h);
        }
        // each reading as a bar, the newest at the right
        for i in 0..w {
            let at = v.len() as i32 - 1 - (w - 1 - i) * KEEP as i32 / w;
            if at >= 0 {
                let n = ((v[at as usize] / most).clamp(0.0, 1.0) * (h - 1) as f32) as i32;
                ui.fill(b, 0x1f6a48, x + i, y + h - n, 1, n);
                ui.fill(b, 0x58f0a0, x + i, y + h - 1 - n, 1, 2.min(n + 1));
            }
        }
    }
    fn gauge(&self, x: i32, y: i32, w: i32, t: &str, part: f32) {
        let (ui, b) = (&self.ui, self.buf);
        ui.text(b, x, y, pal::BLACK, pal::FACE, &Ui::cut(t, (w / ui.cw as i32).max(1) as usize));
        let y = y + ui.ch as i32 + 4;
        ui.bevel(b, x, y, w, 14, false, pal::FIELD);
        ui.fill(b, if part > 0.9 { pal::HOT } else { pal::TITLE2 }, x + 2, y + 2, ((w - 4) as f32 * part.clamp(0.0, 1.0)) as i32, 10);
    }

    fn draw(&self) {
        let (ui, b, w, h) = (&self.ui, self.buf, self.w, self.h);
        let ch = ui.ch as i32;
        let n = &self.now;
        ui.fill(b, pal::FACE, 0, 0, w, h);
        let gw = (w - 2 * M - 20) / 3;
        let col = |f: fn(&(f32, f32, f32)) -> f32| self.was.iter().map(f).collect::<Vec<f32>>();
        self.graph(M, gw, "Processor", &format!("{:.0}%", n.cpu * 100.0), &col(|v| v.0), 1.0);
        self.graph(M + gw + 10, gw, "Memory", &size(n.mem.0 as f64), &col(|v| v.1), 1.0);
        let net = col(|v| v.2);
        let most = net.iter().fold(20_000f32, |a, v| a.max(*v)) * 1.1;
        self.graph(M + 2 * (gw + 10), gw, "Network", &format!("{}/s", size((n.net.0 + n.net.1) as f64)), &net, most);
        let y = M + GRAPH_H + 10;
        let gb = |v: (u64, u64)| format!("{} of {}", size(v.0 as f64), size(v.1 as f64));
        self.gauge(M, y, gw, &gb(n.mem), n.mem.0 as f32 / n.mem.1.max(1) as f32);
        let swap = if n.swap.1 > 0 { (format!("Swap {}", gb(n.swap)), n.swap.0 as f32 / n.swap.1 as f32) } else { ("No swap".into(), 0.0) };
        self.gauge(M + gw + 10, y, gw, &swap.0, swap.1);
        if let Some(d) = n.disk {
            self.gauge(M + 2 * (gw + 10), y, gw, &format!("Disk {}", gb(d).replacen(" GB of", " of", 1)), d.0 as f32 / d.1.max(1) as f32);
        }
        // the programs
        let v = self.list();
        let (d, hr, mi) = (n.up / 86400, n.up / 3600 % 24, n.up / 60 % 60);
        let head = if self.find.is_empty() { format!("{} programs, {} processors, on for {}{hr}:{mi:02}", v.len(), n.cores, if d > 0 { format!("{d} days ") } else { String::new() }) } else { format!("With \"{}\": {}", self.find, v.len()) };
        ui.text(b, M, LIST_Y - 20, pal::BLACK, pal::FACE, &head);
        if self.find.is_empty() {
            let t = "Type to search";
            ui.text(b, w - M - ui.text_w(t), LIST_Y - 20, pal::SHADE, pal::FACE, t);
        }
        let c = self.cols();
        ui.bevel(b, M, LIST_Y, w - 2 * M, 24, true, pal::FACE);
        let ty = LIST_Y + (24 - ch) / 2;
        let mark = |by: By, t: &str| if self.by == by { format!("{t} v") } else { t.to_string() };
        ui.text(b, M + 8, ty, pal::BLACK, pal::FACE, &mark(By::Name, "Program"));
        for (x, t) in [(c[0], mark(By::Cpu, "Processor")), (c[1], mark(By::Memory, "Memory")), (c[2], "Number".into())] {
            ui.text(b, x - ui.text_w(&t), ty, pal::BLACK, pal::FACE, &t);
        }
        let (ly, rh) = (LIST_Y + 24, self.row_h());
        ui.bevel(b, M, ly, w - 2 * M, h - FOOT - ly, false, pal::PAPER);
        for (i, p) in v.iter().skip(self.top).take(self.rows()).enumerate() {
            let y = ly + 2 + i as i32 * rh;
            let on = self.sel == Some(p.pid);
            let (bg, fg) = if on { (pal::TITLE, pal::WHITE) } else { (pal::PAPER, pal::BLACK) };
            if on {
                ui.fill(b, bg, M + 2, y, w - 2 * M - 4, rh);
            }
            let y = y + 2;
            let room = ((c[0] - 80 - M - 8) / ui.cw as i32).max(4) as usize;
            ui.text(b, M + 8, y, fg, bg, &Ui::cut(&p.name, room));
            let hot = p.cpu > 50.0 && !on;
            for (x, t, col) in [(c[0], format!("{:.0}%", p.cpu), if hot { pal::HOT } else { fg }), (c[1], size(p.mem as f64), fg), (c[2], p.pid.to_string(), if on { fg } else { pal::SHADE })] {
                ui.text(b, x - ui.text_w(&t), y, col, bg, &t);
            }
        }
        let fy = h - FOOT + 8;
        if let Some((p, hard)) = &self.ask {
            let t = if *hard { format!("Stop {} at once? What it hasn't saved is lost.", p.name) } else { format!("Ask {} to end?", p.name) };
            ui.text(b, M, fy + (28 - ch) / 2, pal::HOT, pal::FACE, &Ui::cut(&t, ((w - 2 * M - 190) / ui.cw as i32).max(4) as usize));
            ui.button(b, w - M - 180, fy, 84, 28, "No", false);
            ui.button(b, w - M - 90, fy, 90, 28, "Yes", false);
        } else {
            for (x, bw, t) in self.foot() {
                ui.button(b, x, fy, bw, 28, t, false);
            }
        }
        if !self.note.is_empty() && self.ask.is_none() {
            // over the line above the list, where there is room for it
            ui.fill(b, pal::FACE, M, LIST_Y - 20, w - 2 * M, ch);
            ui.text(b, M, LIST_Y - 20, pal::HOT, pal::FACE, &Ui::cut(&self.note, ((w - 2 * M) / ui.cw as i32) as usize));
        }
        let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
    }
}
