//! dtrec - a video of the screen, a window or a part of the screen.
//!
//! dtrec           choose what, and begin
//! dtrec --flip    begin with what was chosen last, or stop (Windows+R)
//!
//! They go to Videos/Recordings. The panel shows that it is on, and stops it.

mod mkv;
mod work;

use dtcast::grab::What;
use dtui::{pal, Key, Res, Ui};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use work::{Job, Sound};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;

const W: i32 = 430;
const H: i32 = 330;
const BW: i32 = 126;
const WHAT: [&str; 3] = ["Whole screen", "A window", "A part of it"];
const SOUND: [&str; 3] = ["None", "What plays", "Microphone"];

struct App {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    what: usize,
    sound: usize,
    /// open windows, while one is being chosen
    list: Option<Vec<(String, Window)>>,
    job: Option<Job>,
    made: Option<PathBuf>,
    said: String,
    up: bool,
}

fn main() -> Res<()> {
    let flip = match std::env::args().nth(1).as_deref() {
        None => false,
        Some("--flip") => true,
        _ => {
            eprintln!("usage: dtrec [--flip]");
            std::process::exit(2);
        }
    };
    dtui::add_own_dir_to_path();
    let ui = Ui::new()?;
    if ui.stop_recorder() {
        ui.conn.sync()?;
        return Ok(());
    }
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, W as u16, H as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Screen Recorder");
    ui.one_size(win, W, H);
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, W as u16, H as u16)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let get = |k: &str| dtui::setting(k).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0).min(2);
    let mut a = App { what: get("recwhat"), sound: get("recsound"), ui, win, buf, list: None, job: None, made: None, said: String::new(), up: false };
    if flip {
        // a window can't be chosen by a key; then it is all of the screen
        a.what = 0;
        a.begin(None);
    } else {
        a.show();
    }
    let stop = a.ui.atom(dtui::rec::STOP);
    let mut dirty = true;
    loop {
        while let Some(ev) = a.ui.conn.poll_for_event()? {
            dirty = true;
            a.ui.settings_changed(&ev);
            match ev {
                Event::KeyPress(e) => match keys.lookup(e.detail, e.state.into()) {
                    Key::Escape if a.list.is_some() => a.list = None,
                    Key::Escape if a.job.is_none() => return Ok(()),
                    Key::Enter if a.job.is_none() && a.list.is_none() => a.start(),
                    _ => {}
                },
                Event::ButtonPress(e) if e.detail == 1 => a.click(e.event_x as i32, e.event_y as i32),
                Event::PropertyNotify(e) if e.window == a.win && e.atom == stop && e.state == Property::NEW_VALUE => {
                    if let Some(j) = &a.job {
                        j.stop.store(true, Ordering::Relaxed);
                    }
                }
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => match &a.job {
                    Some(j) => j.stop.store(true, Ordering::Relaxed),
                    None => return Ok(()),
                },
                _ => {}
            }
        }
        if let Some(j) = &a.job {
            if j.stop.load(Ordering::Relaxed) && !a.up {
                a.show();
                dirty = true;
            }
        }
        if let Some(r) = a.job.as_ref().and_then(|j| j.done.try_recv().ok()) {
            a.job = None;
            a.ui.conn.set_selection_owner(x11rb::NONE, a.ui.atom(dtui::rec::RECORDS), x11rb::CURRENT_TIME)?;
            match r {
                Ok(m) => {
                    let n = m.file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    a.said = format!("{n} is in Videos/Recordings. {}", m.note);
                    a.made = Some(m.file);
                }
                Err(e) => a.said = e,
            }
            a.show();
            dirty = true;
        }
        dirty |= a.job.is_some();
        if dirty && a.up {
            a.draw();
        }
        dirty = false;
        a.ui.flush();
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn folder() -> std::io::Result<PathBuf> {
    let d = dtui::home().join("Videos").join("Recordings");
    std::fs::create_dir_all(&d)?;
    Ok(d)
}
fn now() -> String {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut m: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut m);
        format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", m.tm_year + 1900, m.tm_mon + 1, m.tm_mday, m.tm_hour, m.tm_min, m.tm_sec)
    }
}

impl App {
    fn show(&mut self) {
        if !self.up {
            self.up = true;
            let _ = self.ui.conn.map_window(self.win);
        }
    }
    fn windows(&self) -> Vec<(String, Window)> {
        let c = &self.ui.conn;
        let get = |w: Window, a: Atom, n: u32| c.get_property(false, w, a, AtomEnum::ANY, 0, n).ok().and_then(|r| r.reply().ok());
        let v: Vec<Window> = get(self.ui.root, self.ui.atom("_NET_CLIENT_LIST"), 1024).and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default();
        v.into_iter().filter(|w| *w != self.win).filter_map(|w| {
            let up = c.get_window_attributes(w).ok()?.reply().ok()?.map_state == MapState::VIEWABLE;
            let t = get(w, self.ui.atom("_NET_WM_NAME"), 100).filter(|r| !r.value.is_empty()).or_else(|| get(w, AtomEnum::WM_NAME.into(), 100))?;
            up.then(|| (String::from_utf8_lossy(&t.value).into_owned(), w))
        }).take(9).collect()
    }
    fn start(&mut self) {
        dtui::set_setting("recwhat", &self.what.to_string());
        dtui::set_setting("recsound", &self.sound.to_string());
        (self.made, self.said) = (None, String::new());
        match self.what {
            1 => {
                let v = self.windows();
                if v.is_empty() {
                    self.said = "No other window is open here.".into();
                } else {
                    self.list = Some(v);
                }
            }
            _ => self.begin(None),
        }
    }
    fn begin(&mut self, one: Option<Window>) {
        // out of the way first, and gone from the screen
        if self.up {
            self.up = false;
            let _ = self.ui.conn.unmap_window(self.win);
            let _ = self.ui.conn.sync();
            std::thread::sleep(Duration::from_millis(350));
        }
        let c = self.ui.conn.raw();
        let all = c.get_geometry(self.ui.root).ok().and_then(|r| r.reply().ok()).map_or((0, 0, 1, 1), |g| (0, 0, g.width as i32, g.height as i32));
        let k = self.ui.conn.size();
        let what = match (one, self.what) {
            (Some(w), _) => What::Window(w),
            (_, 2) => match dtshot::choose(&self.ui, all) {
                Ok(Some((p, was))) => {
                    let _ = c.free_pixmap(was);
                    What::Part(p.0, p.1, p.2, p.3)
                }
                _ => return self.show(),
            },
            // the one screen that is in use, if there are several
            _ => {
                let a = self.ui.screen_in_use();
                What::Part(a.x * k, a.y * k, (a.w * k).min(all.2 - a.x * k), (a.h * k).min(all.3 - a.y * k))
            }
        };
        let to = folder().map(|d| (1..).map(|i| d.join(if i == 1 { format!("{}.mkv", now()) } else { format!("{} {i}.mkv", now()) })).find(|p| !p.exists() && !p.with_extension("mp4").exists()).unwrap_or_default());
        let r = to.map_err(|e| e.to_string()).and_then(|to| work::start(what, [Sound::None, Sound::Heard, Sound::Mic][self.sound], to));
        match r {
            Ok(j) => {
                self.job = Some(j);
                let _ = self.ui.conn.set_selection_owner(self.win, self.ui.atom(dtui::rec::RECORDS), x11rb::CURRENT_TIME);
                if self.ui.conn.get_selection_owner(self.ui.atom(dtui::PANEL_SELECTION)).ok().and_then(|r| r.reply().ok()).is_none_or(|r| r.owner == 0) {
                    self.show(); // without a panel this is how to stop it
                }
            }
            Err(e) => {
                self.said = format!("It could not begin: {e}");
                self.show();
            }
        }
    }
    fn click(&mut self, x: i32, y: i32) {
        if let Some(j) = &self.job {
            if y > H - 44 {
                j.stop.store(true, Ordering::Relaxed);
            }
            return;
        }
        if let Some(l) = &self.list {
            let i = (y - 44).div_euclid(26);
            let w = (i >= 0).then(|| l.get(i as usize)).flatten().map(|w| w.1);
            self.list = None;
            if w.is_some() {
                self.begin(w);
            }
            return;
        }
        let col = (x - 16).div_euclid(BW + 8);
        let hit = |top: i32| (top..top + 28).contains(&y) && (0..3).contains(&col);
        if hit(38) {
            self.what = col as usize;
        } else if hit(108) {
            self.sound = col as usize;
        } else if (H - 44..H - 12).contains(&y) {
            if x < 16 + 150 {
                self.start();
            } else if let Some(m) = &self.made {
                let q = |p: &std::path::Path| dtlaunch::quote(&p.display().to_string());
                if (x - 174) / 110 == 0 {
                    dtui::spawn(&dtlaunch::opener(m));
                } else {
                    dtui::spawn(&format!("dtfiles {}", q(m.parent().unwrap_or(m))));
                }
            }
        }
    }
    fn draw(&self) {
        let (ui, b, ch) = (&self.ui, self.buf, self.ui.ch as i32);
        ui.fill(b, pal::FACE, 0, 0, W, H);
        let cols = ((W - 32) / ui.cw as i32) as usize;
        if let Some(j) = &self.job {
            let s = j.since.elapsed().as_secs();
            let on = !j.stop.load(Ordering::Relaxed);
            if on && Instant::now().duration_since(j.since).as_millis() / 500 % 2 == 0 {
                ui.fill(b, pal::HOT, 16, 22, 12, 12);
            }
            let t = if on { format!("Recording   {}:{:02}   {} MB", s / 60, s % 60, j.bytes.load(Ordering::Relaxed) >> 20) } else if j.packing.load(Ordering::Relaxed) { "Making it smaller. This can take a while.".into() } else { "Writing the end...".into() };
            ui.text(b, 36, 20, pal::BLACK, pal::FACE, &t);
            if on {
                ui.button(b, 16, H - 44, 150, 32, "Stop", false);
            }
        } else if let Some(l) = &self.list {
            ui.text(b, 16, 16, pal::BLACK, pal::FACE, "Which one?");
            for (i, (t, _)) in l.iter().enumerate() {
                ui.button(b, 16, 44 + i as i32 * 26, W - 32, 24, &Ui::cut(t, cols - 2), false);
            }
        } else {
            for (top, name, v, on) in [(38, "What to record", WHAT, self.what), (108, "Sound", SOUND, self.sound)] {
                ui.text(b, 16, top - ch - 5, pal::BLACK, pal::FACE, name);
                for (i, t) in v.iter().enumerate() {
                    ui.button(b, 16 + i as i32 * (BW + 8), top, BW, 28, t, i == on);
                }
            }
            let t = if self.said.is_empty() { "This window goes away while it records. The red dot in the panel stops it, and so does Windows key and R, which also begins one.".into() } else { self.said.clone() };
            for (i, l) in dtui::wrap(&t, cols).iter().take(6).enumerate() {
                ui.text(b, 16, 152 + i as i32 * (ch + 3), pal::SHADE, pal::FACE, l);
            }
            ui.button(b, 16, H - 44, 150, 32, "Record", false);
            if self.made.is_some() {
                ui.button(b, 174, H - 44, 102, 32, "Play", false);
                ui.button(b, 284, H - 44, 130, 32, "Show in Files", false);
            }
        }
        let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, W as u16, H as u16);
    }
}
