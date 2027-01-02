//! dtclock - alarms, timers and a stopwatch. Alarms and timers ring even
//! when this window is closed: the desktop reads them from their file.

use dtui::{pal, Key, Res, Ui};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use dtui::alarms::{Alarm, Rings, ALARMS_MAX, TIMERS_MAX};
use std::time::{Duration, Instant};

const W: i32 = 480;
const H: i32 = 330;
const TABS: [&str; 3] = ["Alarm", "Timer", "Stopwatch"];

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
fn watch(d: Duration) -> String {
    let t = d.as_millis();
    format!("{:02}:{:02}.{}", t / 60_000, t / 1000 % 60, t / 100 % 10)
}

struct Clock {
    tab: usize,
    rings: Rings,
    sel: usize,
    mins: u32,
    /// the stopwatch: what it had before it last started, and since when it runs
    had: Duration,
    since: Option<Instant>,
    laps: Vec<Duration>,
}
impl Clock {
    fn run(&self) -> Duration {
        self.had + self.since.map_or(Duration::ZERO, |s| s.elapsed())
    }
    /// The buttons of the page that is open: where, how wide, and what they say.
    fn buttons(&self) -> Vec<(i32, i32, i32, String)> {
        let b = |x: i32, y: i32, w: i32, t: &str| (x, y, w, t.to_string());
        match self.tab {
            0 => vec![b(16, 250, 60, "New"), b(84, 250, 44, "H -"), b(132, 250, 44, "H +"), b(184, 250, 44, "M -"), b(232, 250, 44, "M +"), b(284, 250, 60, "On/Off"), b(350, 250, 64, "Remove")],
            1 => vec![b(16, 84, 40, "-5"), b(60, 84, 40, "-1"), b(170, 84, 40, "+1"), b(214, 84, 40, "+5"), b(280, 84, 80, "Start"), b(16, 284, 110, "Cancel it")],
            _ => vec![b(16, 110, 90, if self.since.is_some() { "Stop" } else { "Start" }), b(114, 110, 70, "Lap"), b(192, 110, 70, "Reset")],
        }
    }
    fn press(&mut self, what: &str) {
        let r = &mut self.rings;
        match (self.tab, what) {
            (0, "New") if r.alarms.len() < ALARMS_MAX => {
                r.alarms.push(Alarm { h: 7, m: 0, on: true });
                self.sel = r.alarms.len() - 1;
            }
            (0, _) => {
                let n = r.alarms.len();
                let Some(a) = r.alarms.get_mut(self.sel) else { return };
                match what {
                    "H -" => a.h = (a.h + 23) % 24,
                    "H +" => a.h = (a.h + 1) % 24,
                    "M -" => a.m = (a.m + 55) % 60,
                    "M +" => a.m = (a.m + 5) % 60,
                    "On/Off" => a.on = !a.on,
                    "Remove" => {
                        r.alarms.remove(self.sel);
                        self.sel = self.sel.min(n.saturating_sub(2));
                    }
                    _ => return,
                }
            }
            (1, "Start") if r.timers.len() < TIMERS_MAX => r.timers.push((now() + self.mins as u64 * 60, self.mins)),
            (1, "Cancel it") => {
                if self.sel < r.timers.len() {
                    r.timers.remove(self.sel);
                    self.sel = 0;
                }
            }
            (1, by) => {
                self.mins = (self.mins as i32 + by.parse::<i32>().unwrap_or(0)).clamp(1, 600) as u32;
                return;
            }
            (_, "Start") => self.since = Some(Instant::now()),
            (_, "Stop") => {
                self.had = self.run();
                self.since = None;
            }
            (_, "Lap") if self.laps.len() < 50 && self.run() > Duration::ZERO => self.laps.push(self.run()),
            (_, "Reset") => (self.had, self.since, self.laps) = (Duration::ZERO, None, vec![]),
            _ => {}
        }
        if self.tab < 2 {
            self.rings.save();
        }
    }
}

fn main() -> Res<()> {
    let ui = Ui::new()?;
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS;
    let win = ui.window(0, 0, W as u16, H as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Clock");
    ui.one_size(win, W, H);
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, W as u16, H as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    let tab = match std::env::args().nth(1).as_deref() { Some("--timer") => 1, Some("--stopwatch") => 2, _ => 0 };
    let mut c = Clock { tab, rings: Rings::load(), sel: 0, mins: 10, had: Duration::ZERO, since: None, laps: vec![] };
    let (mut dirty, mut drawn, mut read) = (true, Instant::now(), Instant::now());
    loop {
        while let Some(ev) = ui.conn.poll_for_event()? {
            match ev {
                Event::KeyPress(e) => match keys.lookup(e.detail, e.state.into()) {
                    Key::Escape => return Ok(()),
                    Key::Tab => (c.tab, c.sel) = ((c.tab + 1) % 3, 0),
                    Key::Up => c.sel = c.sel.saturating_sub(1),
                    Key::Down => c.sel += 1,
                    Key::Char(' ') | Key::Enter if c.tab == 2 => c.press(if c.since.is_some() { "Stop" } else { "Start" }),
                    _ => {}
                },
                Event::ButtonPress(e) if e.detail == 1 => {
                    let (x, y) = (e.event_x as i32, e.event_y as i32);
                    if y < 34 {
                        (c.tab, c.sel) = (((x - 8) / 110).clamp(0, 2) as usize, 0);
                    } else if let Some(b) = c.buttons().into_iter().find(|b| (b.0..b.0 + b.2).contains(&x) && (b.1..b.1 + 26).contains(&y)) {
                        c.press(&b.3);
                    } else {
                        let top = if c.tab == 0 { 56 } else { 150 };
                        if c.tab < 2 && y >= top && (y - top) / 26 < 6 {
                            c.sel = ((y - top) / 26) as usize;
                        }
                    }
                }
                Event::Expose(_) => {}
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
                _ => continue,
            }
            dirty = true;
        }
        // the desktop takes timers off when they have rung
        if read.elapsed() > Duration::from_secs(2) {
            read = Instant::now();
            let r = Rings::load();
            if r != c.rings {
                (c.rings, dirty) = (r, true);
            }
        }
        c.sel = c.sel.min(if c.tab == 0 { c.rings.alarms.len() } else { c.rings.timers.len() }.saturating_sub(1));
        if drawn.elapsed() > Duration::from_millis(if c.tab == 2 && c.since.is_some() { 80 } else { 500 }) {
            dirty = true;
        }
        if dirty {
            let (b, ch) = (buf, ui.ch as i32);
            ui.fill(b, pal::FACE, 0, 0, W, H);
            for (i, t) in TABS.iter().enumerate() {
                ui.button(b, 8 + i as i32 * 110, 6, 106, 26, t, i == c.tab);
            }
            let row = |i: usize, y: i32, t: &str| {
                let (fg, bg) = if i == c.sel { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::PAPER) };
                ui.fill(b, bg, 18, y, W - 36, 26);
                ui.text(b, 28, y + (26 - ch) / 2, fg, bg, t);
            };
            match c.tab {
                0 => {
                    ui.bevel(b, 16, 54, W - 32, 6 * 26 + 4, false, pal::PAPER);
                    for (i, a) in c.rings.alarms.iter().enumerate() {
                        row(i, 56 + i as i32 * 26, &format!("{:02}:{:02}    every day    {}", a.h, a.m, if a.on { "on" } else { "off" }));
                    }
                    if c.rings.alarms.is_empty() {
                        ui.text(b, 28, 62, pal::SHADE, pal::PAPER, "No alarm yet. New makes one.");
                    }
                    ui.text(b, 16, 222, pal::SHADE, pal::FACE, "They ring also when this window is closed.");
                    ui.text(b, 16, 292, pal::SHADE, pal::FACE, "The computer has to be on and you logged in.");
                }
                1 => {
                    ui.text(b, 16, 56, pal::BLACK, pal::FACE, "Ring after so many minutes:");
                    ui.text(b, 112, 84 + (26 - ch) / 2, pal::BLACK, pal::FACE, &format!("{:>3}", c.mins));
                    ui.text(b, 16, 128, pal::BLACK, pal::FACE, "Running:");
                    ui.bevel(b, 16, 148, W - 32, 5 * 26 + 4, false, pal::PAPER);
                    for (i, t) in c.rings.timers.iter().enumerate().take(5) {
                        let left = t.0.saturating_sub(now());
                        row(i, 150 + i as i32 * 26, &format!("{} min    {}:{:02} left", t.1, left / 60, left % 60));
                    }
                }
                _ => {
                    let t = watch(c.run());
                    ui.bevel(b, 16, 50, W - 32, 44, false, pal::PAPER);
                    // as large as the letters come: twice over, side by side
                    ui.text(b, (W - ui.text_w(&t)) / 2, 50 + (44 - ch) / 2, pal::BLACK, pal::PAPER, &t);
                    for (i, l) in c.laps.iter().enumerate().rev().take(6).enumerate().map(|(row, (i, l))| (row, (i, l))).map(|(row, (i, l))| (row, format!("Lap {}    {}    {}", i + 1, watch(*l), if i > 0 { format!("+{}", watch(*l - c.laps[i - 1])) } else { String::new() }))) {
                        ui.text(b, 24, 150 + i as i32 * (ch + 6), pal::BLACK, pal::FACE, &l);
                    }
                }
            }
            for (x, y, w, t) in c.buttons() {
                ui.button(b, x, y, w, 26, &t, false);
            }
            ui.conn.copy_area(b, win, ui.gc, 0, 0, 0, 0, W as u16, H as u16)?;
            ui.flush();
            (dirty, drawn) = (false, Instant::now());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}
