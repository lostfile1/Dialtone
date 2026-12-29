//! Notices: small pop-ups above the panel, a count beside the clock, and a
//! list of recent ones.

use super::*;
use dtui::Go;
use std::path::PathBuf;
use std::time::Instant;

const TOAST_W: i32 = 320;
const LIST_W: i32 = 400;
const SHOWN_FOR: Duration = Duration::from_secs(7);
const KEPT: usize = 50;

pub struct Notice {
    title: String,
    text: String,
    go: Go,
    at: String,
}

struct Toast {
    win: Window,
    until: Instant,
    title: String,
    lines: Vec<String>,
    go: Go,
    h: i32,
}

pub struct Notices {
    all: Vec<Notice>,
    pub unseen: usize,
    toasts: Vec<Toast>,
    list: Window,
    pub list_open: bool,
    popups: bool,
    sounds: bool,
    last_sound: Option<Instant>,
}

impl Notices {
    pub fn new(ui: &Ui) -> Res<Notices> {
        let list = ui.window(0, 0, LIST_W as u16, 100, pal::FACE, EventMask::EXPOSURE | EventMask::BUTTON_PRESS, true)?;
        let mut n = Notices { all: vec![], unseen: 0, toasts: vec![], list, list_open: false, popups: true, sounds: true, last_sound: None };
        n.settings();
        Ok(n)
    }
    pub fn settings(&mut self) {
        self.popups = dtui::setting("popups").as_deref() != Some("off");
        self.sounds = dtui::setting("sounds").as_deref() != Some("off");
    }
}

/// The sounds are made here, from the two tones of a telephone line:
/// 350 and 440 Hz for a message, a rising pair for mail.
fn wave(notes: &[(f32, f32, f32)]) -> Vec<u8> {
    const RATE: f32 = 22050.0;
    let mut pcm: Vec<i16> = vec![];
    for (a, b, secs) in notes {
        let n = (secs * RATE) as usize;
        for i in 0..n {
            let t = i as f32 / RATE;
            // ease in and out so it doesn't click
            let edge = (i.min(n - i) as f32 / (0.012 * RATE)).min(1.0);
            let tone = |f: f32| (t * f * std::f32::consts::TAU).sin();
            pcm.push(((tone(*a) + tone(*b)) * 0.16 * edge * i16::MAX as f32) as i16);
        }
        pcm.extend(std::iter::repeat_n(0, (0.05 * RATE) as usize));
    }
    let bytes = pcm.len() as u32 * 2;
    let mut w = Vec::with_capacity(44 + bytes as usize);
    w.extend(b"RIFF");
    w.extend((36 + bytes).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend(1u16.to_le_bytes());
    w.extend(1u16.to_le_bytes());
    w.extend((RATE as u32).to_le_bytes());
    w.extend((RATE as u32 * 2).to_le_bytes());
    w.extend(2u16.to_le_bytes());
    w.extend(16u16.to_le_bytes());
    w.extend(b"data");
    w.extend(bytes.to_le_bytes());
    w.extend(pcm.iter().flat_map(|s| s.to_le_bytes()));
    w
}

fn chime(mail: bool) {
    let dir = PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache/dialtone/sounds");
    let file = dir.join(if mail { "mail.wav" } else { "message.wav" });
    if !file.exists() {
        let w = if mail { wave(&[(350.0, 440.0, 0.12), (440.0, 554.0, 0.12), (554.0, 659.0, 0.2)]) } else { wave(&[(350.0, 440.0, 0.11), (350.0, 440.0, 0.16)]) };
        if std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, w)).is_err() {
            return;
        }
    }
    // whichever player this computer has
    let q = format!("'{}'", file.display().to_string().replace('\'', "'\\''"));
    dtui::spawn(&format!("paplay {q} || pw-play {q} || aplay -q {q}"));
}

impl Panel {
    /// Read and clear what programs have left for us.
    pub fn collect_notices(&mut self) {
        let Some(r) = self.ui.conn.get_property(true, self.ui.root, self.a_notices, AtomEnum::ANY, 0, 64 * 1024).ok().and_then(|c| c.reply().ok()) else { return };
        for line in String::from_utf8_lossy(&r.value).lines() {
            let mut f = line.splitn(3, '\t');
            let (Some(go), Some(title), Some(text)) = (f.next(), f.next(), f.next()) else { continue };
            let go = match go {
                "mail" => Go::Mail,
                "calendar" => Go::Calendar,
                g => g.parse().map(Go::Window).unwrap_or(Go::Nowhere),
            };
            self.notice(title.into(), text.into(), go);
        }
    }

    fn notice(&mut self, title: String, text: String, go: Go) {
        let n = &mut self.notices;
        n.all.insert(0, Notice { title: title.clone(), text: text.clone(), go, at: self.clock.clone() });
        n.all.truncate(KEPT);
        if n.list_open {
            self.show_list(true);
        } else {
            n.unseen += 1;
        }
        let n = &mut self.notices;
        if n.sounds && n.last_sound.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            n.last_sound = Some(Instant::now());
            chime(go == Go::Mail);
        }
        if n.popups && !n.list_open {
            self.toast(title, &text, go);
        }
    }

    fn toast(&mut self, title: String, text: &str, go: Go) {
        // more from the same source replaces what it said before
        if let Some(i) = self.notices.toasts.iter().position(|t| t.title == title) {
            self.end_toast(i);
        }
        while self.notices.toasts.len() >= 3 {
            self.end_toast(0);
        }
        let ch = self.ui.ch as i32;
        let mut lines = dtui::wrap(text, ((TOAST_W - 28) / self.ui.cw as i32) as usize);
        lines.truncate(3);
        let h = ch + 14 + lines.len() as i32 * (ch + 1) + 10;
        let Ok(win) = self.ui.window(0, 0, TOAST_W as u16, h as u16, pal::PAPER, EventMask::EXPOSURE | EventMask::BUTTON_PRESS, true) else { return };
        self.notices.toasts.push(Toast { win, until: Instant::now() + SHOWN_FOR, title, lines, go, h });
        self.stack_toasts();
        let _ = self.ui.conn.map_window(win);
    }

    fn end_toast(&mut self, i: usize) {
        let t = self.notices.toasts.remove(i);
        let _ = self.ui.conn.destroy_window(t.win);
    }

    /// Newest lowest, older ones pushed up.
    pub fn stack_toasts(&self) {
        let x = self.ui.sw as i32 - TOAST_W - 8;
        if self.ui.theme.top {
            // the other way up: newest first, below the panel
            let mut y = PANEL_H as i32 + 8;
            for t in self.notices.toasts.iter().rev() {
                let _ = self.ui.conn.configure_window(t.win, &ConfigureWindowAux::new().x(x).y(y).stack_mode(StackMode::ABOVE));
                y += t.h + 6;
            }
            return;
        }
        let mut y = self.ui.sh as i32 - PANEL_H as i32 - 8;
        for t in self.notices.toasts.iter().rev() {
            y -= t.h;
            let _ = self.ui.conn.configure_window(t.win, &ConfigureWindowAux::new().x(self.ui.sw as i32 - TOAST_W - 8).y(y).stack_mode(StackMode::ABOVE));
            y -= 6;
        }
    }

    pub fn redraw_toasts(&self) {
        for t in &self.notices.toasts {
            self.draw_notices(t.win);
        }
    }

    /// Take down pop-ups that have had their time.
    pub fn tick_notices(&mut self) {
        let n = self.notices.toasts.len();
        while let Some(i) = self.notices.toasts.iter().position(|t| t.until <= Instant::now()) {
            self.end_toast(i);
        }
        if self.notices.toasts.len() != n {
            self.stack_toasts();
        }
    }

    pub fn draw_notices(&self, win: Window) {
        let ui = &self.ui;
        let ch = ui.ch as i32;
        if let Some(t) = self.notices.toasts.iter().find(|t| t.win == win) {
            ui.bevel(win, 0, 0, TOAST_W, t.h, true, pal::PAPER);
            ui.fill(win, ui.theme.title, 3, 3, TOAST_W - 6, ch + 6);
            ui.fill(win, ui.theme.accent, 3, ch + 9, TOAST_W - 6, 2);
            let cols = ((TOAST_W - 24) / ui.cw as i32) as usize;
            ui.text(win, 10, 6, pal::WHITE, ui.theme.title, &t.title.chars().take(cols).collect::<String>());
            for (i, l) in t.lines.iter().enumerate() {
                ui.text(win, 12, ch + 16 + i as i32 * (ch + 1), pal::BLACK, pal::PAPER, l);
            }
        } else if win == self.notices.list {
            let (h, row) = self.list_size();
            ui.bevel(win, 0, 0, LIST_W, h, true, pal::FACE);
            ui.text(win, 12, 8, pal::BLACK, pal::FACE, "Notices");
            ui.button(win, LIST_W - 84, 5, 76, ch + 8, "Clear", false);
            let cols = ((LIST_W - 28) / ui.cw as i32) as usize;
            if self.notices.all.is_empty() {
                ui.text(win, 12, ch + 22, pal::SHADE, pal::FACE, "Nothing new.");
            }
            for (i, n) in self.notices.all.iter().take(self.list_rows()).enumerate() {
                let y = ch + 18 + i as i32 * row;
                ui.bevel(win, 6, y, LIST_W - 12, row - 2, false, pal::PAPER);
                let room = cols.saturating_sub(n.at.len() + 2);
                ui.text(win, 13, y + 3, ui.theme.title, pal::PAPER, &n.title.chars().take(room).collect::<String>());
                ui.text(win, LIST_W - 14 - ui.text_w(&n.at), y + 3, pal::SHADE, pal::PAPER, &n.at);
                ui.text(win, 13, y + 4 + ch, pal::BLACK, pal::PAPER, &n.text.chars().take(cols).collect::<String>());
            }
        }
    }

    fn list_rows(&self) -> usize {
        let row = self.ui.ch as i32 * 2 + 10;
        self.notices.all.len().min(10).min(((self.ui.sh as i32 - PANEL_H as i32 - 60) / row).max(1) as usize)
    }
    fn list_size(&self) -> (i32, i32) {
        let row = self.ui.ch as i32 * 2 + 10;
        (self.ui.ch as i32 + 24 + (self.list_rows().max(1)) as i32 * row, row)
    }

    pub fn show_list(&mut self, open: bool) {
        let list = self.notices.list;
        self.notices.list_open = open;
        if !open {
            let _ = self.ui.conn.ungrab_pointer(x11rb::CURRENT_TIME);
            let _ = self.ui.conn.unmap_window(list);
            return;
        }
        self.notices.unseen = 0;
        while !self.notices.toasts.is_empty() {
            self.end_toast(0);
        }
        let (h, _) = self.list_size();
        let c = &self.ui.conn;
        let _ = c.configure_window(list, &ConfigureWindowAux::new().x((self.ui.sw as i32 - LIST_W - 4).max(0)).y(if self.ui.theme.top { PANEL_H as i32 } else { self.ui.sh as i32 - PANEL_H as i32 - h }).height(h as u32).stack_mode(StackMode::ABOVE));
        let _ = c.map_window(list);
        self.hold_mouse(list);
        self.draw_notices(list);
    }

    /// The calendar, brought forward if it is open already.
    pub fn open_calendar(&mut self) {
        match self.tasks.iter().find(|t| t.title == "Calendar").map(|t| t.win) {
            Some(w) => self.activate(w),
            None => dtui::spawn("dtcal"),
        }
    }

    fn follow(&mut self, go: Go) {
        match go {
            Go::Nowhere => {}
            Go::Mail => {
                // a mail window that is already open comes forward
                match self.tasks.iter().find(|t| t.title == "Mail").map(|t| t.win) {
                    Some(w) => self.activate(w),
                    None => dtui::spawn("dtmail"),
                }
            }
            Go::Calendar => self.open_calendar(),
            Go::Window(w) => self.activate(w),
        }
    }

    /// Clicks on our windows. True if it was one of them.
    pub fn click_notices(&mut self, win: Window, x: i32, y: i32) -> bool {
        if let Some(i) = self.notices.toasts.iter().position(|t| t.win == win) {
            let go = self.notices.toasts[i].go;
            self.end_toast(i);
            self.stack_toasts();
            self.notices.unseen = self.notices.unseen.saturating_sub(1);
            self.follow(go);
            return true;
        }
        if win != self.notices.list {
            return false;
        }
        let (h, row) = self.list_size();
        let ch = self.ui.ch as i32;
        if x < 0 || y < 0 || x >= LIST_W || y >= h {
            self.show_list(false);
        } else if y < ch + 16 {
            if x >= LIST_W - 84 {
                self.notices.all.clear();
                self.show_list(false);
            }
        } else {
            let i = ((y - ch - 18).max(0) / row) as usize;
            let go = self.notices.all.get(i).filter(|_| i < self.list_rows()).map(|n| n.go);
            if let Some(go) = go {
                self.show_list(false);
                self.follow(go);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sound_files_are_well_formed() {
        let w = super::wave(&[(350.0, 440.0, 0.1), (440.0, 550.0, 0.1)]);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize, w.len() - 8);
        assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize, w.len() - 44);
        let peak = w[44..].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap();
        assert!(peak > 5000 && peak < 20000, "{peak}");
    }
}
