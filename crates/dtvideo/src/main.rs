//! dtvideo - watch videos. ffmpeg reads them: one gives the pictures in the
//! size of the window, another the sound, and both begin again from
//! wherever one jumps to.

use dtui::{pal, Key, Res, Ui};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{sync_channel, Receiver};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const BAR: i32 = 34;
pub const KINDS: [&str; 14] = ["mp4", "mkv", "webm", "avi", "mov", "m4v", "mpg", "mpeg", "ogv", "wmv", "flv", "3gp", "ts", "m2ts"];

/// What ffprobe says about a file.
#[derive(Clone, Default, Debug, PartialEq)]
struct About {
    secs: f64,
    w: i32,
    h: i32,
    fps: f64,
    sound: bool,
}
/// Read the lines of `ffprobe -show_entries stream=codec_type,width,height,avg_frame_rate:format=duration -of default=nw=1`.
fn about(text: &str) -> About {
    let mut a = About::default();
    let mut kind = "";
    for l in text.lines() {
        let Some((k, v)) = l.trim().split_once('=') else { continue };
        match k {
            "codec_type" => {
                kind = if v == "video" { "video" } else if v == "audio" { "audio" } else { "" };
                a.sound |= kind == "audio";
            }
            // the first picture counts; a cover in a song has no pace
            "width" if a.w == 0 => a.w = v.parse().unwrap_or(0),
            "height" if a.h == 0 => a.h = v.parse().unwrap_or(0),
            "avg_frame_rate" if kind == "video" && a.fps == 0.0 => {
                let (n, d) = v.split_once('/').unwrap_or((v, "1"));
                let (n, d): (f64, f64) = (n.parse().unwrap_or(0.0), d.parse().unwrap_or(1.0));
                if d > 0.0 && n > 0.0 {
                    a.fps = n / d;
                }
            }
            "duration" => a.secs = v.parse().unwrap_or(0.0),
            _ => {}
        }
    }
    a
}
fn clock(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}
/// The largest size of the same shape that fits, in even numbers.
fn fit(pw: i32, ph: i32, w: i32, h: i32) -> (i32, i32) {
    if pw <= 0 || ph <= 0 {
        return (0, 0);
    }
    let z = (w as f64 / pw as f64).min(h as f64 / ph as f64);
    ((((pw as f64 * z) as i32) & !1).max(2), (((ph as f64 * z) as i32) & !1).max(2))
}

/// What runs while a video plays.
struct Run {
    pictures: Option<Child>,
    sound: Vec<Child>,
    rx: Receiver<Vec<u8>>,
    /// where in the video this began, and when
    from: f64,
    since: Instant,
    w: i32,
    h: i32,
    fps: f64,
    /// pictures taken from it so far
    n: u64,
    done: bool,
}
impl Drop for Run {
    fn drop(&mut self) {
        for c in self.pictures.iter_mut().chain(self.sound.iter_mut()) {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
impl Run {
    fn start(file: &PathBuf, a: &About, from: f64, (w, h): (i32, i32), volume: i32) -> Run {
        let (tx, rx) = sync_channel::<Vec<u8>>(3);
        let fps = if a.fps > 0.0 { a.fps.min(30.0) } else { 25.0 };
        let at = format!("{from:.3}");
        let mut pictures = None;
        if w > 0 && h > 0 {
            let c = Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-ss", &at, "-i"]).arg(file)
                .args(["-an", "-sn", "-vf", &format!("fps={fps:.3},scale={w}:{h}"), "-f", "rawvideo", "-pix_fmt", "bgra", "-"])
                .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
            if let Ok(mut c) = c {
                if let Some(mut out) = c.stdout.take() {
                    let size = (w * h * 4) as usize;
                    std::thread::spawn(move || loop {
                        let mut f = vec![0u8; size];
                        if out.read_exact(&mut f).is_err() || tx.send(f).is_err() {
                            break;
                        }
                    });
                }
                pictures = Some(c);
            }
        }
        let mut sound = vec![];
        if a.sound && volume > 0 {
            let c = Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-ss", &at, "-i"]).arg(file)
                .args(["-vn", "-sn", "-af", &format!("volume={:.2}", volume as f64 / 100.0), "-f", "s16le", "-ar", "44100", "-ac", "2", "-"])
                .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
            if let (Ok(mut c), Some(mut p)) = (c, dtsound::start_player()) {
                if let (Some(mut out), Some(mut to)) = (c.stdout.take(), p.stdin.take()) {
                    std::thread::spawn(move || {
                        let mut b = [0u8; 8192];
                        while let Ok(n) = out.read(&mut b) {
                            if n == 0 || to.write_all(&b[..n]).is_err() {
                                break;
                            }
                        }
                    });
                }
                sound = vec![c, p];
            }
        }
        Run { pictures, sound, rx, from, since: Instant::now(), w, h, fps, n: 0, done: false }
    }
    fn at(&self) -> f64 {
        self.from + self.since.elapsed().as_secs_f64()
    }
}

struct App {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    all: Vec<PathBuf>,
    i: usize,
    is: About,
    run: Option<Run>,
    /// where it stands while it doesn't run
    stopped: f64,
    frame: Option<(i32, i32, Vec<u32>)>,
    volume: i32,
    full: bool,
    /// the window changed its size: begin again in the new one, soon
    resized: Option<Instant>,
    moved: Instant,
    note: String,
    have: bool,
}

impl App {
    fn file(&self) -> Option<&PathBuf> {
        self.all.get(self.i)
    }
    fn room(&self) -> (i32, i32, i32, i32) {
        if self.bar() { (0, 0, self.w, (self.h - BAR).max(1)) } else { (0, 0, self.w, self.h) }
    }
    /// Is the strip with the buttons there? Over the whole screen only while the mouse moves.
    fn bar(&self) -> bool {
        !self.full || self.moved.elapsed() < Duration::from_secs(3) || self.run.is_none()
    }
    fn at(&self) -> f64 {
        self.run.as_ref().map_or(self.stopped, |r| r.at()).min(if self.is.secs > 0.0 { self.is.secs } else { f64::MAX })
    }
    fn open(&mut self) {
        self.run = None;
        self.frame = None;
        self.stopped = 0.0;
        self.note.clear();
        let Some(f) = self.file().cloned() else { return };
        self.ui.set_title(self.win, &f.file_name().map_or("Videos".into(), |n| n.to_string_lossy().into_owned()));
        if !self.have {
            return;
        }
        let out = Command::new("ffprobe").args(["-v", "error", "-show_entries", "stream=codec_type,width,height,avg_frame_rate:format=duration", "-of", "default=nw=1"]).arg(&f).stdin(Stdio::null()).output();
        self.is = out.map(|o| about(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default();
        if self.is.w == 0 && !self.is.sound {
            self.note = "This file can't be played.".into();
            return;
        }
        self.play(0.0);
    }
    fn play(&mut self, from: f64) {
        let Some(f) = self.file().cloned() else { return };
        let from = from.clamp(0.0, (self.is.secs - 0.2).max(0.0));
        let k = self.ui.conn.size();
        let (_, _, w, h) = if self.full { (0, 0, self.w, self.h) } else { (0, 0, self.w, (self.h - BAR).max(1)) };
        // never more points than the video has twice over, nor than a full HD screen
        let size = fit(self.is.w, self.is.h, (w * k).min(self.is.w * 2).min(1920), (h * k).min(self.is.h * 2).min(1080));
        self.run = None;
        self.run = Some(Run::start(&f, &self.is, from, size, self.volume));
        self.stopped = from;
    }
    fn pause(&mut self) {
        match self.run.take() {
            Some(r) => self.stopped = r.at(),
            None if self.have && self.is.secs > 0.0 && self.stopped >= self.is.secs - 0.3 => self.play(0.0),
            None if self.have => self.play(self.stopped),
            None => {}
        }
    }
    fn seek(&mut self, to: f64) {
        let to = to.clamp(0.0, self.is.secs.max(0.0));
        if self.run.is_some() {
            self.play(to);
        } else {
            self.stopped = to;
            self.still();
        }
    }
    /// One picture of where it stands, while it doesn't run.
    fn still(&mut self) {
        let Some(f) = self.file().cloned() else { return };
        let k = self.ui.conn.size();
        let (_, _, w, h) = self.room();
        let (pw, ph) = fit(self.is.w, self.is.h, (w * k).min(1920), (h * k).min(1080));
        if pw == 0 {
            return;
        }
        let out = Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-ss", &format!("{:.3}", self.stopped), "-i"]).arg(&f)
            .args(["-an", "-frames:v", "1", "-vf", &format!("scale={pw}:{ph}"), "-f", "rawvideo", "-pix_fmt", "bgra", "-"]).stdin(Stdio::null()).stderr(Stdio::null()).output();
        if let Ok(o) = out {
            if o.stdout.len() == (pw * ph * 4) as usize {
                self.frame = Some((pw, ph, o.stdout.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()));
            }
        }
    }
    fn go(&mut self, by: i32) {
        let n = self.all.len() as i32;
        if n > 1 {
            self.i = (self.i as i32 + by).rem_euclid(n) as usize;
            self.open();
        }
    }
    fn louder(&mut self, by: i32) {
        self.volume = (self.volume + by).clamp(0, 100);
        dtui::set_setting("videovolume", &self.volume.to_string());
        if self.run.is_some() {
            let at = self.at();
            self.play(at);
        }
    }
    fn fill(&mut self) {
        self.full = !self.full;
        let (state, full) = (self.ui.atom("_NET_WM_STATE"), self.ui.atom("_NET_WM_STATE_FULLSCREEN"));
        let ev = ClientMessageEvent::new(32, self.win, state, [self.full as u32, full, 0, 1, 0]);
        let _ = self.ui.conn.send_event(false, self.ui.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
    }
    /// Take the pictures whose time has come. True if there is a new one to show.
    fn tick(&mut self) -> bool {
        let Some(r) = &mut self.run else { return false };
        let mut new = false;
        let due = ((r.since.elapsed().as_secs_f64()) * r.fps) as u64;
        while r.n <= due {
            match r.rx.try_recv() {
                Ok(f) => {
                    r.n += 1;
                    // one that is late is only looked at if none follows at once
                    if r.n > due || r.n + 1 >= due {
                        self.frame = Some((r.w, r.h, f.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()));
                        new = true;
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    r.done = true;
                    break;
                }
            }
        }
        let at = r.at();
        // without pictures, and at the end of them, the length says when it is over
        let over = if r.pictures.is_some() { r.done } else { self.is.secs > 0.0 && at >= self.is.secs };
        if over || (self.is.secs > 0.0 && at > self.is.secs + 1.0) {
            self.run = None;
            self.stopped = self.is.secs.max(0.0);
            if self.i + 1 < self.all.len() {
                self.go(1);
            }
            return true;
        }
        new
    }
    /// Where the strip's parts are: play, the line, the sound, and full screen.
    fn parts(&self) -> [(i32, i32); 4] {
        let cw = self.ui.cw as i32;
        let play = (6, 58);
        let full = (self.w - 50, 44);
        let sound = (full.0 - 96, 88);
        let line = (play.0 + play.1 + 13 * cw + 16, (sound.0 - (play.0 + play.1 + 13 * cw + 16) - 12).max(20));
        [play, line, sound, full]
    }
    fn draw(&self) {
        let (ui, b) = (&self.ui, self.buf);
        let (_, _, w, h) = self.room();
        let k = ui.conn.size();
        ui.fill(b, 0x000000, 0, 0, self.w, self.h);
        match &self.frame {
            Some((pw, ph, px)) => ui.sharp_picture(b, (w - pw / k) / 2, (h - ph / k) / 2, *pw as usize, px),
            None => {
                let t = if !self.have {
                    vec!["Videos are played with ffmpeg, which isn't installed.".to_string(), "Put it in with your system's package manager, for example:".into(), "sudo pacman -S ffmpeg    or    sudo apt install ffmpeg".into()]
                } else if !self.note.is_empty() {
                    vec![self.note.clone()]
                } else if self.file().is_none() {
                    vec!["Open a video from Files, or drop one on this program.".into()]
                } else if self.is.w == 0 {
                    vec!["Sound only.".into()]
                } else {
                    vec![]
                };
                for (i, l) in t.iter().enumerate() {
                    ui.text(b, (w - ui.text_w(l)) / 2, h / 2 - 20 + i as i32 * (ui.ch as i32 + 4), 0xd0d0d0, 0x000000, l);
                }
            }
        }
        if !self.bar() {
            return;
        }
        let y = self.h - BAR;
        ui.bevel(b, 0, y, self.w, BAR, true, pal::FACE);
        let [play, line, sound, full] = self.parts();
        ui.button(b, play.0, y + 5, play.1, 24, if self.run.is_some() { "Pause" } else { "Play" }, false);
        let at = self.at();
        ui.text(b, play.0 + play.1 + 8, y + (BAR - ui.ch as i32) / 2, pal::BLACK, pal::FACE, &format!("{} / {}", clock(at), clock(self.is.secs)));
        ui.bevel(b, line.0, y + 12, line.1, 10, false, pal::PAPER);
        if self.is.secs > 0.0 {
            ui.fill(b, ui.theme.title, line.0 + 2, y + 14, ((line.1 - 4) as f64 * (at / self.is.secs).clamp(0.0, 1.0)) as i32, 6);
        }
        ui.text(b, sound.0, y + (BAR - ui.ch as i32) / 2, pal::BLACK, pal::FACE, "Vol");
        let vx = sound.0 + 4 * ui.cw as i32;
        ui.bevel(b, vx, y + 12, sound.1 - 4 * ui.cw as i32, 10, false, pal::PAPER);
        ui.fill(b, ui.theme.title, vx + 2, y + 14, (sound.1 - 4 * ui.cw as i32 - 4) * self.volume / 100, 6);
        ui.button(b, full.0, y + 5, full.1, 24, "Full", self.full);
    }
    fn show(&self) {
        self.draw();
        let _ = self.ui.conn.copy_area(self.buf, self.win, self.ui.gc, 0, 0, 0, 0, self.w as u16, self.h as u16);
    }
    fn press(&mut self, x: i32, y: i32, button: u8, double: bool) {
        self.moved = Instant::now();
        match button {
            4 => return self.louder(5),
            5 => return self.louder(-5),
            1 => {}
            _ => return,
        }
        if !self.bar() || y < self.h - BAR {
            return if double { self.fill() } else { self.pause() };
        }
        let [play, line, sound, full] = self.parts();
        let vx = sound.0 + 4 * self.ui.cw as i32;
        if (play.0..play.0 + play.1).contains(&x) {
            self.pause();
        } else if (line.0..line.0 + line.1).contains(&x) && self.is.secs > 0.0 {
            self.seek(self.is.secs * (x - line.0) as f64 / line.1 as f64);
        } else if (vx..sound.0 + sound.1).contains(&x) {
            let to = ((x - vx) * 100 / (sound.1 - 4 * self.ui.cw as i32).max(1)).clamp(0, 100);
            self.louder((to + 2) / 5 * 5 - self.volume);
        } else if (full.0..full.0 + full.1).contains(&x) {
            self.fill();
        }
    }
    /// False to close.
    fn key(&mut self, k: Key, shift: bool, ctrl: bool) -> bool {
        self.moved = Instant::now();
        let by = if shift { 60.0 } else { 5.0 };
        match k {
            Key::Escape if self.full => self.fill(),
            Key::Escape => return false,
            Key::Char('q' | 'w') if ctrl => return false,
            Key::Char(' ' | 'k' | 'K') | Key::Enter => self.pause(),
            Key::Left => self.seek(self.at() - by),
            Key::Right => self.seek(self.at() + by),
            Key::Home => self.seek(0.0),
            Key::Up => self.louder(5),
            Key::Down => self.louder(-5),
            Key::Char('m' | 'M') => self.louder(if self.volume > 0 { -self.volume } else { 60 }),
            Key::Char('f' | 'F') | Key::F(11) => self.fill(),
            Key::Char('n' | 'N') | Key::PageDown => self.go(1),
            Key::Char('p' | 'P') | Key::PageUp => self.go(-1),
            _ => {}
        }
        true
    }
}

fn main() -> Res<()> {
    let mut all: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).map(|p| p.canonicalize().unwrap_or(p)).collect();
    // one file: the others of its folder come after it
    if let [one] = &all[..] {
        if let Some(dir) = one.parent().filter(|_| one.is_file()) {
            let mut more: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| KINDS.contains(&e.to_string_lossy().to_lowercase().as_str()))).collect();
            more.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
            if let Some(i) = more.iter().position(|p| p == one) {
                more.rotate_left(i);
                all = more;
            }
        }
    }
    let ui = Ui::new()?;
    let on = ui.free(ui.screen_in_use());
    let (w, h) = (720.min(on.w - 20), (405 + BAR).min(on.h - 40));
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::POINTER_MOTION | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, 0x000000, mask, false)?;
    let del = ui.setup_app(win, "Videos");
    ui.limits(win, (340, 220), None);
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let have = Command::new("ffmpeg").arg("-version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    let volume = dtui::setting("videovolume").and_then(|v| v.parse().ok()).unwrap_or(80).clamp(0, 100);
    let mut a = App { ui, win, buf, w, h, all, i: 0, is: About::default(), run: None, stopped: 0.0, frame: None, volume, full: false, resized: None, moved: Instant::now(), note: String::new(), have };
    a.open();
    let (mut dirty, mut last, mut shown, mut awake) = (true, (0u32, 0i32, 0i32), Instant::now(), Instant::now());
    loop {
        while let Some(ev) = a.ui.conn.poll_for_event()? {
            dirty |= a.ui.settings_changed(&ev);
            match ev {
                Event::KeyPress(e) => {
                    let s = u16::from(e.state);
                    if !a.key(keys.lookup(e.detail, e.state.into()), s & 1 != 0, s & 4 != 0) {
                        return Ok(());
                    }
                    dirty = true;
                }
                Event::ButtonPress(e) => {
                    let (x, y) = (e.event_x as i32, e.event_y as i32);
                    let double = e.detail == 1 && e.time.wrapping_sub(last.0) < 350 && (x - last.1).abs() < 4 && (y - last.2).abs() < 4;
                    // the first click of two has paused it: the second takes that back
                    if double {
                        a.pause();
                    }
                    last = if double { (0, 0, 0) } else { (e.time, x, y) };
                    a.press(x, y, e.detail, double);
                    dirty = true;
                }
                Event::MotionNotify(_) => {
                    dirty |= a.full && a.moved.elapsed() > Duration::from_secs(3);
                    a.moved = Instant::now();
                }
                Event::ConfigureNotify(e) if (e.width as i32, e.height as i32) != (a.w, a.h) => {
                    (a.w, a.h) = (e.width as i32, e.height as i32);
                    a.ui.fit_buffer(&mut a.buf, a.win, a.w, a.h)?;
                    a.resized = Some(Instant::now());
                    dirty = true;
                }
                Event::Expose(_) => dirty = true,
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
                _ => {}
            }
        }
        if a.resized.is_some_and(|t| t.elapsed() > Duration::from_millis(350)) {
            a.resized = None;
            if a.run.is_some() {
                let at = a.at();
                a.play(at);
            } else if a.have && a.file().is_some() {
                a.still();
            }
            dirty = true;
        }
        dirty |= a.tick();
        // the time moves on, and the strip goes away by itself
        if a.run.is_some() && shown.elapsed() > Duration::from_millis(500) {
            dirty = true;
        }
        if a.run.is_some() && awake.elapsed() > Duration::from_secs(20) {
            awake = Instant::now();
            let _ = a.ui.conn.force_screen_saver(ScreenSaver::RESET);
        }
        if dirty {
            a.show();
            a.ui.flush();
            (dirty, shown) = (false, Instant::now());
        }
        std::thread::sleep(Duration::from_millis(if a.run.is_some() { 5 } else { 30 }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_ffprobe_says() {
        let a = about("codec_type=video\nwidth=1280\nheight=720\navg_frame_rate=30000/1001\ncodec_type=audio\navg_frame_rate=0/0\nduration=12.500000\n");
        assert_eq!((a.w, a.h, a.sound, a.secs), (1280, 720, true, 12.5));
        assert!((a.fps - 29.97).abs() < 0.01);
        assert_eq!(about("codec_type=audio\nduration=N/A\n"), About { sound: true, ..About::default() });
        assert_eq!((clock(59.9), clock(3723.0), clock(-4.0)), ("0:59".into(), "1:02:03".into(), "0:00".into()));
        assert_eq!((fit(1280, 720, 640, 480), fit(100, 100, 33, 90), fit(0, 0, 10, 10)), ((640, 360), (32, 32), (0, 0)));
    }
}
