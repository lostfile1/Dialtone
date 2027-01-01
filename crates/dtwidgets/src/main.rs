//! dtwidgets - small things on the desktop, under the windows: sticky notes,
//! the weather, a music player, who is about, and a pet.
//!
//! dtwidgets          keeps them there
//! dtwidgets --note   adds a sticky note
//!
//! A sticky note is a file in ~/Dialtone/Notes; one that is taken off goes
//! to the folder Old in there.

mod weather;

use dtsound::{Engine, Music};
use dtui::{pal, Clip, Key, Res, Text, Theme, Ui};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use weather::{State, Weather};
use x11rb::connection::Connection;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const HERE: &str = "_DT_WIDGETS";
const HEAD: i32 = 18;
const PAPERS: [(u32, u32); 5] = [(0xfff0a0, 0xe8d070), (0xffd0d8, 0xe8a0b0), (0xc8f0c0, 0x98d090), (0xc4e4fa, 0x90c0e4), (0xe4d4fa, 0xc0a4e8)];
/// points of a pet on the screen for each of its own
const Z: i32 = 3;

#[derive(Serialize, Deserialize, Clone, Copy, Default)]
struct Spot {
    x: i32,
    y: i32,
    #[serde(default)]
    paper: u8,
    /// when a note is to remind of itself, in seconds since 1970; 0 is never
    #[serde(default)]
    remind: u64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Note,
    Weather,
    Music,
    Friends,
}
const KINDS: [(&str, Kind, i32, i32); 3] = [("weather", Kind::Weather, 230, 132), ("music", Kind::Music, 230, 104), ("friends", Kind::Friends, 200, 124)];

struct Widget {
    kind: Kind,
    /// what its place is kept under; a note's is the name of its file
    name: String,
    win: Window,
    buf: Pixmap,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    paper: u8,
    remind: u64,
    /// it has reminded, and nobody has looked yet
    rang: bool,
    note: Text,
    /// when a note was last typed on, if that isn't written yet
    typed: Option<Instant>,
    focus: bool,
}

struct Player {
    songs: Vec<PathBuf>,
    i: usize,
    engine: Option<Engine>,
    /// what is on, and since when; how far it was when it was stopped
    data: Option<Arc<[u8]>>,
    since: Option<Instant>,
    at: Duration,
    len: Duration,
    volume: i32,
    said: String,
}

struct Pet {
    win: Window,
    kind: usize,
    coat: usize,
    x: f32,
    to: f32,
    right: bool,
    /// walking, sitting or asleep, until when
    doing: usize,
    until: Instant,
    /// a heart over it, until when
    happy: Option<Instant>,
    shown: (usize, usize, usize, bool, bool),
    up: bool,
}

struct App {
    ui: Ui,
    all: Vec<Widget>,
    spots: BTreeMap<String, Spot>,
    drag: Option<(usize, i32, i32, bool)>,
    clip: Clip,
    weather: State,
    asked: Option<Instant>,
    place: String,
    typing: String,
    tx: Sender<Result<Weather, String>>,
    rx: Receiver<Result<Weather, String>>,
    player: Player,
    about: Vec<(String, String)>,
    looked: Option<Instant>,
    /// when the notes with a bell were last drawn
    ticked: Option<Instant>,
    /// when the alarms were last looked at, and the minute they last rang in
    rings_at: Option<Instant>,
    rang: Option<(u32, u32)>,
    pet: Option<Pet>,
    dirty: bool,
    rng: u32,
}

/// A bell rings so long after it was set: each click on it is the next.
const AFTER: [u64; 6] = [600, 1_800, 3_600, 3 * 3_600, 8 * 3_600, 86_400];
fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn notes_dir() -> PathBuf {
    dtui::home().join("Dialtone").join("Notes")
}
fn places_file() -> PathBuf {
    dtui::config_dir().join("widgets.json")
}

fn main() -> Res<()> {
    let note = std::env::args().nth(1);
    if note.as_deref().is_some_and(|a| a != "--note") {
        eprintln!("usage: dtwidgets [--note]");
        std::process::exit(2);
    }
    let ui = Ui::new()?;
    let here = ui.atom(HERE);
    let other = ui.conn.get_selection_owner(here)?.reply()?.owner;
    if other != 0 {
        if note.is_some() {
            ui.conn.send_event(false, other, EventMask::NO_EVENT, ClientMessageEvent::new(32, other, here, [1, 0, 0, 0, 0]))?;
            ui.conn.get_input_focus()?.reply()?;
        }
        return Ok(());
    }
    let own = ui.window(-10, -10, 1, 1, 0, EventMask::NO_EVENT, true)?;
    ui.conn.set_selection_owner(own, here, x11rb::CURRENT_TIME)?;
    ui.watch_settings();
    ui.watch_screens();
    let keys = ui.keymap()?;
    let (tx, rx) = channel();
    let spots = std::fs::read_to_string(places_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let volume = dtui::setting("musicvolume").and_then(|v| v.parse().ok()).unwrap_or(70);
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(5, |d| d.subsec_nanos()) | 1;
    let mut a = App {
        ui, all: vec![], spots, drag: None, clip: Clip::default(), weather: State::None, asked: None, place: String::new(), typing: String::new(), tx, rx,
        player: Player { songs: vec![], i: 0, engine: None, data: None, since: None, at: Duration::ZERO, len: Duration::ZERO, volume, said: String::new() },
        about: vec![], looked: None, ticked: None, rings_at: None, rang: None, pet: None, dirty: true, rng: seed,
    };
    a.settings();
    a.read_notes();
    if note.is_some() {
        a.new_note();
    }
    loop {
        while let Some(ev) = a.ui.conn.poll_for_event()? {
            if a.ui.screens_changed(&ev) {
                if a.ui.other_size() {
                    dtui::begin_again(&[]);
                }
                a.screens_moved();
            }
            if a.ui.settings_changed(&ev) {
                if a.ui.other_size() {
                    dtui::begin_again(&[]);
                }
                a.settings();
            }
            match ev {
                Event::ClientMessage(e) if e.type_ == here => a.new_note(),
                Event::SelectionClear(e) if e.selection == here => return Ok(()),
                Event::Expose(e) if e.count == 0 => match a.pet.as_mut().filter(|p| p.win == e.window) {
                    Some(p) => p.shown.0 = 99,
                    None => a.dirty = true,
                },
                Event::ButtonPress(e) => a.press(&e),
                Event::MotionNotify(e) => a.motion(e.root_x as i32, e.root_y as i32),
                Event::ButtonRelease(e) if e.detail == 1 => a.let_go(),
                Event::KeyPress(e) => {
                    let st = u16::from(e.state);
                    a.key(e.event, keys.lookup(e.detail, st), st & 1 != 0, st & 4 != 0, e.time);
                }
                // only when it is given to a window, not when the mouse is over it
                Event::FocusIn(e) if !matches!(e.detail, NotifyDetail::POINTER | NotifyDetail::POINTER_ROOT) => a.focus(e.event, true),
                Event::FocusOut(e) if !matches!(e.detail, NotifyDetail::POINTER | NotifyDetail::POINTER_ROOT) => a.focus(e.event, false),
                Event::SelectionRequest(e) => a.clip.lend(&a.ui, &e),
                Event::SelectionNotify(e) => {
                    if let (Some(s), Some(w)) = (Clip::answer(&a.ui, &e), a.all.iter_mut().find(|w| w.win == e.requestor && w.kind == Kind::Note)) {
                        w.note.put(&s);
                        w.typed = Some(Instant::now());
                        a.dirty = true;
                    }
                }
                _ => {}
            }
        }
        a.mind();
        if a.dirty {
            a.dirty = false;
            for i in 0..a.all.len() {
                a.draw(i);
            }
        }
        a.walk();
        a.ui.flush();
        std::thread::sleep(Duration::from_millis(if a.drag.is_some() { 16 } else { 50 }));
    }
}

fn songs(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut todo = vec![(dir.to_path_buf(), 0)];
    while let Some((d, deep)) = todo.pop() {
        for p in std::fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))) {
            if p.is_dir() && deep < 6 {
                todo.push((p, deep + 1));
            } else if p.extension().is_some_and(|e| ["mp3", "ogg", "flac", "wav"].iter().any(|x| e.eq_ignore_ascii_case(x))) {
                out.push(p);
            }
        }
        if out.len() > 5000 {
            break;
        }
    }
    out.sort();
    out
}

impl Player {
    fn name(&self) -> String {
        self.songs.get(self.i).and_then(|p| p.file_stem()).map_or("No music yet".into(), |n| n.to_string_lossy().replace('_', " "))
    }
    fn at(&self) -> Duration {
        self.since.map_or(self.at, |s| s.elapsed()).min(self.len)
    }
    fn stop(&mut self) {
        self.at = self.at();
        self.since = None;
        if let Some(e) = &self.engine {
            e.stop();
        }
    }
    fn go(&mut self) {
        if self.songs.is_empty() {
            self.songs = songs(&dtui::home().join("Music"));
            if self.songs.is_empty() {
                self.said = "Put MP3, Ogg, FLAC or WAV files in your Music folder.".into();
                return;
            }
        }
        // the ones that can't be played are passed over, but not for ever
        for _ in 0..self.songs.len().min(30) {
            if self.data.is_none() {
                let p = &self.songs[self.i];
                let ok = std::fs::metadata(p).is_ok_and(|m| m.len() < 300_000_000);
                let d: Option<Arc<[u8]>> = ok.then(|| std::fs::read(p).ok()).flatten().map(Into::into);
                match d.and_then(|d| dtsound::probe(d.clone()).ok().map(|ms| (d, ms))) {
                    Some((d, ms)) => (self.data, self.len, self.at) = (Some(d), Duration::from_millis(ms as u64), Duration::ZERO),
                    None => {
                        self.i = (self.i + 1) % self.songs.len();
                        continue;
                    }
                }
            }
            let began = Instant::now().checked_sub(self.at).unwrap_or_else(Instant::now);
            let v = self.volume;
            let e = self.engine.get_or_insert_with(Engine::new);
            e.gain(v as f32 / 100.0);
            e.play(Music::File(self.data.clone().unwrap()), began);
            self.since = Some(began);
            self.said.clear();
            return;
        }
        self.said = "None of those files could be played.".into();
    }
    fn skip(&mut self, by: i32) {
        let on = self.since.is_some();
        // back to its start first, unless it only just began
        let again = by < 0 && self.at() > Duration::from_secs(4);
        self.stop();
        self.at = Duration::ZERO;
        if !again && !self.songs.is_empty() {
            self.i = (self.i as i32 + by).rem_euclid(self.songs.len() as i32) as usize;
            self.data = None;
        }
        if on {
            self.go();
        }
    }
}

impl App {
    fn chance(&mut self, n: u32) -> u32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng % n.max(1)
    }
    /// Which there should be, as the settings have it.
    fn settings(&mut self) {
        self.ui.theme = Theme::load();
        let want = dtui::setting("widgets").unwrap_or_default();
        for (n, k, w, h) in KINDS {
            let there = self.all.iter().position(|x| x.kind == k);
            match (want.split(',').any(|x| x == n), there) {
                (true, None) => self.add(k, n.into(), w, h),
                (false, Some(i)) => {
                    if k == Kind::Music {
                        self.player.stop();
                    }
                    self.remove(i);
                }
                _ => {}
            }
        }
        let place = dtui::setting("weather").unwrap_or_default();
        if place != self.place {
            (self.place, self.asked, self.weather) = (place, None, State::None);
        }
        let kind = dtui::setting("pet").and_then(|p| dtui::PETS.iter().position(|x| x.0.eq_ignore_ascii_case(&p)));
        let coat = dtui::setting("petcoat").and_then(|p| dtui::COATS.iter().position(|x| x.0 == p)).unwrap_or(0);
        let on = kind.filter(|_| dtui::setting("petdesk").as_deref() != Some("off"));
        match (on, &mut self.pet) {
            (Some(k), Some(p)) => (p.kind, p.coat) = (k, coat),
            (Some(k), None) => self.pet = self.new_pet(k, coat),
            (None, _) => {
                if let Some(p) = self.pet.take() {
                    let _ = self.ui.conn.destroy_window(p.win);
                }
            }
        }
        self.dirty = true;
    }
    fn add(&mut self, kind: Kind, name: String, w: i32, h: i32) {
        let on = self.ui.free(self.ui.main());
        let (top, room) = (on.y, on.h);
        let key = if kind == Kind::Note { format!("note:{name}") } else { name.clone() };
        let spot = self.spots.get(&key).copied().unwrap_or_else(|| {
            // down the right side, then the next column
            let (mut x, mut y) = (on.right() - w - 14, top + 14);
            while let Some(o) = self.all.iter().find(|o| x < o.x + o.w && o.x < x + w && y < o.y + o.h && o.y < y + h) {
                y = o.y + o.h + 10;
                if y + h > top + room {
                    (x, y) = (o.x - w - 12, top + 14);
                }
                if x < on.x {
                    (x, y) = (on.x + on.w / 2, top + 40);
                    break;
                }
            }
            Spot { x, y, paper: (self.all.iter().filter(|o| o.kind == Kind::Note).count() % PAPERS.len()) as u8, remind: 0 }
        });
        // reachable, if the screen got smaller
        let (x, y) = self.ui.free(self.ui.screen_at(spot.x + w / 2, spot.y + h / 2)).hold(spot.x, spot.y, w, h);
        let mask = EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::BUTTON1_MOTION | EventMask::KEY_PRESS | EventMask::FOCUS_CHANGE;
        let Ok(win) = self.ui.window(x as i16, y as i16, w as u16, h as u16, pal::FACE, mask, true) else { return };
        let c = &self.ui.conn;
        let Ok(buf) = c.generate_id() else { return };
        let _ = c.create_pixmap(self.ui.depth, buf, win, w as u16, h as u16);
        let _ = c.configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::BELOW));
        let _ = c.map_window(win);
        let note = if kind == Kind::Note { Text::new(&std::fs::read_to_string(notes_dir().join(&name)).unwrap_or_default()) } else { Text::default() };
        self.all.push(Widget { kind, name: key, win, buf, x, y, w, h, paper: spot.paper % PAPERS.len() as u8, remind: spot.remind, rang: false, note, typed: None, focus: false });
        self.dirty = true;
    }
    fn remove(&mut self, i: usize) {
        let w = self.all.remove(i);
        let _ = self.ui.conn.destroy_window(w.win);
        let _ = self.ui.conn.free_pixmap(w.buf);
    }
    fn keep_spots(&mut self) {
        for w in &self.all {
            self.spots.insert(w.name.clone(), Spot { x: w.x, y: w.y, paper: w.paper, remind: w.remind });
        }
        let _ = std::fs::create_dir_all(dtui::config_dir());
        if let Ok(s) = serde_json::to_string_pretty(&self.spots) {
            let _ = dtnet::write_file(&places_file(), &s);
        }
    }

    // ---- notes ----
    fn read_notes(&mut self) {
        let mut v: Vec<String> = std::fs::read_dir(notes_dir()).into_iter().flatten().flatten().filter(|e| e.path().is_file()).filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.ends_with(".txt") && !n.starts_with('.')).collect();
        v.sort();
        for n in v.into_iter().take(30) {
            self.add(Kind::Note, n, 190, 150);
        }
    }
    fn new_note(&mut self) {
        if self.all.iter().filter(|w| w.kind == Kind::Note).count() >= 30 {
            return self.ui.notify("Sticky notes", "Thirty are enough for one desktop. Take one off first.", dtui::Go::Nowhere);
        }
        let _ = std::fs::create_dir_all(notes_dir());
        let name = (1..).map(|n| format!("note-{n}.txt")).find(|n| !notes_dir().join(n).exists()).unwrap();
        if let Err(e) = std::fs::write(notes_dir().join(&name), "") {
            return self.ui.notify("Sticky notes", &format!("Can't make one: {e}"), dtui::Go::Nowhere);
        }
        self.add(Kind::Note, name, 190, 150);
        self.keep_spots();
        if let Some(w) = self.all.last() {
            // over the windows until something else is clicked
            let _ = self.ui.conn.configure_window(w.win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
            let _ = self.ui.conn.get_input_focus().map(|r| r.reply());
            let _ = self.ui.conn.set_input_focus(InputFocus::POINTER_ROOT, w.win, x11rb::CURRENT_TIME);
        }
    }
    fn write_note(&mut self, i: usize) {
        let w = &mut self.all[i];
        if w.typed.take().is_none() {
            return;
        }
        let p = notes_dir().join(w.name.trim_start_matches("note:"));
        if let Err(e) = dtnet::write_file(&p, &w.note.all()) {
            self.ui.notify("Sticky notes", &format!("Could not save one: {e}"), dtui::Go::Nowhere);
        }
    }
    /// Off the desktop, but not gone.
    fn put_away(&mut self, i: usize) {
        self.write_note(i);
        let name = self.all[i].name.trim_start_matches("note:").to_string();
        let from = notes_dir().join(&name);
        if self.all[i].note.text.is_empty() {
            let _ = std::fs::remove_file(from);
        } else {
            let old = notes_dir().join("Old");
            let _ = std::fs::create_dir_all(&old);
            let to = (1..).map(|n| old.join(if n == 1 { name.clone() } else { format!("{n}-{name}") })).find(|p| !p.exists()).unwrap();
            if let Err(e) = std::fs::rename(from, to) {
                return self.ui.notify("Sticky notes", &format!("It can't be moved to Old: {e}"), dtui::Go::Nowhere);
            }
        }
        self.spots.remove(&self.all[i].name);
        self.remove(i);
        self.keep_spots();
    }

    // ---- what goes on by itself ----
    fn mind(&mut self) {
        // alarms and timers of the clock program ring from here, so that they do when it is closed
        if self.rings_at.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.rings_at = Some(Instant::now());
            let (_, _, _, h, m, _, _) = dtui::local(now());
            for said in dtui::alarms::Rings::load().due(now(), (h, m), &mut self.rang) {
                let (title, text) = said.split_once(": ").unwrap_or(("Clock", &said));
                self.ui.notify(title, text, dtui::Go::Nowhere);
            }
        }
        // a note whose time has come says so, until someone clicks it
        let t = now();
        for i in 0..self.all.len() {
            let a = &mut self.all[i];
            if a.remind > 0 && a.remind <= t && !a.rang {
                (a.rang, a.remind) = (true, 0);
                let line: String = a.note.text.iter().collect::<String>().lines().find(|l| !l.trim().is_empty()).unwrap_or("A sticky note").chars().take(80).collect();
                let win = a.win;
                self.ui.notify("Reminder", &line, dtui::Go::Nowhere);
                let _ = self.ui.conn.configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
                self.keep_spots();
                self.dirty = true;
            }
        }
        if self.all.iter().any(|a| a.rang || a.remind > 0) && self.ticked.is_none_or(|t| t.elapsed() > Duration::from_millis(500)) {
            (self.ticked, self.dirty) = (Some(Instant::now()), true);
        }
        for i in 0..self.all.len() {
            if self.all[i].typed.is_some_and(|t| t.elapsed() > Duration::from_secs(1)) {
                self.write_note(i);
            }
        }
        let has = |a: &App, k: Kind| a.all.iter().any(|w| w.kind == k);
        if has(self, Kind::Weather) {
            if !self.place.is_empty() && weather::due(&self.weather, self.asked) {
                self.asked = Some(Instant::now());
                if !matches!(self.weather, State::Known(_)) {
                    self.weather = State::Asking;
                }
                let (tx, place, f) = (self.tx.clone(), self.place.clone(), weather::fahrenheit());
                std::thread::spawn(move || tx.send(weather::ask(&place, f)));
                self.dirty = true;
            }
            while let Ok(r) = self.rx.try_recv() {
                self.weather = match r {
                    Ok(w) => State::Known(w),
                    // what we knew is better than nothing
                    Err(_) if matches!(self.weather, State::Known(_)) => continue,
                    Err(e) => State::Failed(e),
                };
                self.dirty = true;
            }
        }
        if self.looked.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            self.looked = Some(Instant::now());
            let p = &mut self.player;
            if p.since.is_some() {
                if p.at() >= p.len {
                    p.skip(1);
                }
                self.dirty = true;
            }
            if has(self, Kind::Friends) {
                let now = about();
                if now != self.about {
                    self.about = now;
                    self.dirty = true;
                }
            }
        }
    }

    // ---- mouse and keys ----
    fn at(&self, win: Window) -> Option<usize> {
        self.all.iter().position(|w| w.win == win)
    }
    fn focus(&mut self, win: Window, on: bool) {
        if let Some(i) = self.at(win) {
            self.all[i].focus = on;
            self.dirty = true;
            if !on {
                self.write_note(i);
                let _ = self.ui.conn.configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::BELOW));
            }
        }
    }
    fn press(&mut self, e: &ButtonPressEvent) {
        let (x, y) = (e.event_x as i32, e.event_y as i32);
        if let Some(p) = self.pet.as_mut().filter(|p| p.win == e.event) {
            p.happy = Some(Instant::now() + Duration::from_millis(1600));
            if p.doing == 2 {
                (p.doing, p.until) = (1, Instant::now() + Duration::from_secs(5));
            }
            return;
        }
        let Some(i) = self.at(e.event) else { return };
        self.dirty = true;
        let (kind, w, h) = (self.all[i].kind, self.all[i].w, self.all[i].h);
        // it has been seen
        if std::mem::take(&mut self.all[i].rang) && y < HEAD && x > w - 58 && x <= w - 40 {
            return;
        }
        if kind == Kind::Music && matches!(e.detail, 4 | 5) {
            let p = &mut self.player;
            p.volume = (p.volume + if e.detail == 4 { 5 } else { -5 }).clamp(0, 100);
            if let Some(g) = &p.engine {
                g.gain(p.volume as f32 / 100.0);
            }
            return dtui::set_setting("musicvolume", &p.volume.to_string());
        }
        if e.detail != 1 {
            return;
        }
        if y < HEAD {
            if x > w - 20 {
                return self.close(i);
            }
            if kind == Kind::Note && x > w - 40 {
                self.all[i].paper = (self.all[i].paper + 1) % PAPERS.len() as u8;
                return self.keep_spots();
            }
            // the bell: each click is a later time, and then none
            if kind == Kind::Note && x > w - 58 {
                let a = &mut self.all[i];
                let left = a.remind.saturating_sub(now());
                let next = if a.rang { None } else { AFTER.iter().find(|s| **s > left + 30) };
                (a.remind, a.rang) = (next.map_or(0, |s| now() + s), false);
                return self.keep_spots();
            }
            self.drag = Some((i, x, y, false));
            return;
        }
        match kind {
            Kind::Note | Kind::Weather => {
                if kind == Kind::Note {
                    let at = self.under(i, x, y);
                    self.all[i].note.move_to(at, u16::from(e.state) & 1 != 0);
                } else if y > h - 24 || self.place.is_empty() {
                    self.typing.clear();
                } else {
                    return;
                }
                let _ = self.ui.conn.set_input_focus(InputFocus::POINTER_ROOT, e.event, e.time);
            }
            Kind::Music if y >= h - 34 => {
                let on = self.player.since.is_some();
                match (x - 8).div_euclid(40) {
                    0 => self.player.skip(-1),
                    1 if on => self.player.stop(),
                    1 => self.player.go(),
                    2 => self.player.skip(1),
                    _ if x > 134 => {
                        self.player.volume = ((x - 140) * 100 / (w - 152)).clamp(0, 100);
                        if let Some(g) = &self.player.engine {
                            g.gain(self.player.volume as f32 / 100.0);
                        }
                        dtui::set_setting("musicvolume", &self.player.volume.to_string());
                    }
                    _ => {}
                }
            }
            Kind::Music => {}
            Kind::Friends => {
                // to the world browser, which knows the way
                let o = self.ui.conn.get_selection_owner(self.ui.atom("_DIALTONE_WORLD")).ok().and_then(|r| r.reply().ok()).map_or(0, |r| r.owner);
                if o == 0 {
                    dtui::add_own_dir_to_path();
                    return dtui::spawn("dtworld");
                }
                let m = ClientMessageEvent::new(32, o, self.ui.atom("_NET_ACTIVE_WINDOW"), [1, e.time, 0, 0, 0]);
                let _ = self.ui.conn.send_event(false, self.ui.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, m);
            }
        }
    }
    fn close(&mut self, i: usize) {
        if self.all[i].kind == Kind::Note {
            return self.put_away(i);
        }
        let name = self.all[i].name.clone();
        let left: Vec<String> = dtui::setting("widgets").unwrap_or_default().split(',').filter(|w| *w != name && !w.is_empty()).map(String::from).collect();
        dtui::set_setting("widgets", &left.join(","));
        self.ui.announce_settings();
    }
    fn motion(&mut self, rx: i32, ry: i32) {
        let Some((i, dx, dy, _)) = self.drag else { return };
        let on = self.ui.free(self.ui.screen_at(rx, ry));
        let Some(w) = self.all.get_mut(i) else { return };
        (w.x, w.y) = on.hold(rx - dx, ry - dy, w.w, w.h);
        let _ = self.ui.conn.configure_window(w.win, &ConfigureWindowAux::new().x(w.x).y(w.y));
        self.drag = Some((i, dx, dy, true));
    }
    /// Screens came, went or changed: everything has to be on one.
    fn screens_moved(&mut self) {
        for i in 0..self.all.len() {
            let w = &self.all[i];
            let spot = self.spots.get(&w.name).map_or((w.x, w.y), |s| (s.x, s.y));
            let at = self.ui.free(self.ui.screen_at(spot.0 + w.w / 2, spot.1 + w.h / 2)).hold(spot.0, spot.1, w.w, w.h);
            (self.all[i].x, self.all[i].y) = at;
            let _ = self.ui.conn.configure_window(self.all[i].win, &ConfigureWindowAux::new().x(at.0).y(at.1));
        }
        let on = self.ui.main();
        if let Some(p) = &mut self.pet {
            p.x = p.x.clamp(on.x as f32, (on.right() - 16 * Z) as f32);
            (p.to, p.up) = (p.x, false);
        }
    }
    fn let_go(&mut self) {
        if let Some((.., true)) = self.drag.take() {
            self.keep_spots();
        }
    }
    fn cols(&self, i: usize) -> usize {
        ((self.all[i].w - 16) / self.ui.cw as i32).max(4) as usize
    }
    fn rows(&self, i: usize) -> usize {
        ((self.all[i].h - HEAD - 10) / (self.ui.ch as i32 + 1)).max(1) as usize
    }
    /// The first row of a note that shows: the last ones, while it is typed.
    fn first(&self, i: usize, rows: &[(usize, usize)]) -> usize {
        let w = &self.all[i];
        if w.focus { (dtui::row_of(rows, w.note.cursor) + 1).saturating_sub(self.rows(i)) } else { 0 }
    }
    fn under(&self, i: usize, x: i32, y: i32) -> usize {
        let rows = dtui::rows(&self.all[i].note.text, self.cols(i));
        let r = (self.first(i, &rows) as i32 + (y - HEAD - 6).max(0) / (self.ui.ch as i32 + 1)).clamp(0, rows.len() as i32 - 1) as usize;
        (rows[r].0 + ((x - 8 + self.ui.cw as i32 / 2).max(0) / self.ui.cw as i32) as usize).min(rows[r].1)
    }
    fn key(&mut self, win: Window, k: Key, shift: bool, ctrl: bool, time: u32) {
        let Some(i) = self.at(win) else { return };
        self.dirty = true;
        if self.all[i].kind == Kind::Weather {
            match k {
                Key::Char(c) if !ctrl && self.typing.chars().count() < 40 => self.typing.push(c),
                Key::Backspace => {
                    self.typing.pop();
                }
                Key::Enter => {
                    let t = self.typing.trim().replace(['\n', '='], " ");
                    if !t.is_empty() {
                        dtui::set_setting("weather", &t);
                        self.settings();
                    }
                    self.leave_keys();
                }
                Key::Escape => self.leave_keys(),
                _ => {}
            }
            return;
        }
        let (cols, rows) = (self.cols(i), self.rows(i));
        let n = &mut self.all[i].note;
        match k {
            Key::Escape => self.leave_keys(),
            Key::Char(c) if ctrl => match c.to_ascii_lowercase() {
                'a' => (n.anchor, n.cursor) = (Some(0), n.text.len()),
                'z' if shift => { n.redo(); }
                'z' => { n.undo(); }
                'y' => { n.redo(); }
                c @ ('c' | 'x') => {
                    if let Some(p) = n.picked() {
                        if c == 'x' {
                            n.put("");
                        }
                        self.clip.copy(&self.ui, win, p, time);
                    }
                }
                'v' => Clip::ask(&self.ui, win, time),
                _ => {}
            },
            _ if n.text.len() < 4000 || !matches!(k, Key::Char(_) | Key::Enter | Key::Tab) => {
                n.key(k, shift, ctrl, cols, rows);
            }
            _ => {}
        }
        if let Some(w) = self.all.get_mut(i).filter(|w| w.note.changed) {
            w.note.changed = false;
            w.typed = Some(Instant::now());
        }
    }
    fn leave_keys(&mut self) {
        self.typing.clear();
        let to = self.ui.active_window();
        let _ = self.ui.conn.set_input_focus(InputFocus::POINTER_ROOT, if to == 0 { 1 } else { to }, x11rb::CURRENT_TIME);
    }

    // ---- drawing ----
    fn draw(&self, i: usize) {
        let (ui, a) = (&self.ui, &self.all[i]);
        let (b, w, h, ch, cw) = (a.buf, a.w, a.h, ui.ch as i32, ui.cw as i32);
        let fit = |s: &str, px: i32| Ui::cut(s, (px / cw).max(1) as usize);
        if a.kind == Kind::Note {
            let (paper, strip) = PAPERS[a.paper as usize % PAPERS.len()];
            ui.fill(b, 0x8a8468, 0, 0, w, h);
            ui.fill(b, paper, 1, 1, w - 2, h - 2);
            ui.fill(b, strip, 1, 1, w - 2, HEAD - 2);
            // another colour, and off
            for (k, c) in PAPERS.iter().enumerate().take(4) {
                ui.fill(b, c.1, w - 34 + k as i32 % 2 * 5, 5 + k as i32 / 2 * 5, 4, 4);
            }
            ui.fill(b, 0x4a4430, w - 38, 4, 1, 11);
            // a bell, dark when it is set, and how long until then
            let on = a.remind > 0 || a.rang;
            let blink = a.rang && std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() / 500) % 2 == 0;
            let ink = if blink { 0xd02020 } else if on { 0x4a4430 } else { 0xa89c70 };
            for (dx, dy, bw, bh) in [(4, 0, 2, 1), (3, 1, 4, 2), (2, 3, 6, 4), (1, 7, 8, 1), (4, 9, 2, 1)] {
                ui.fill(b, ink, w - 54 + dx, 4 + dy, bw, bh);
            }
            ui.fill(b, 0x4a4430, w - 57, 4, 1, 11);
            if a.rang {
                ui.text(b, 6, (HEAD - ch) / 2, if blink { 0xd02020 } else { 0x2a2410 }, strip, &fit("Reminder!", w - 70));
            } else if a.remind > 0 {
                let s = a.remind.saturating_sub(now());
                let t = if s >= 86_400 { format!("in {} d", s.div_ceil(86_400)) } else if s >= 3_600 { format!("in {} h", s.div_ceil(3_600)) } else { format!("in {} min", s.div_ceil(60).max(1)) };
                ui.text(b, 6, (HEAD - ch) / 2, 0x2a2410, strip, &fit(&t, w - 70));
            }
            for k in 0..8 {
                ui.fill(b, 0x4a4430, w - 14 + k, 5 + k, 2, 1);
                ui.fill(b, 0x4a4430, w - 7 - k, 5 + k, 2, 1);
            }
            let rows = dtui::rows(&a.note.text, self.cols(i));
            let sel = a.note.selection().filter(|_| a.focus);
            for (r, (s, e)) in rows.iter().skip(self.first(i, &rows)).take(self.rows(i)).enumerate() {
                let y = HEAD + 6 + r as i32 * (ch + 1);
                ui.text(b, 8, y, 0x2a2410, paper, &a.note.text[*s..*e].iter().collect::<String>());
                if let Some((p, q)) = sel.map(|(p, q)| (p.max(*s), q.min(*e))).filter(|(p, q)| p < q) {
                    ui.text(b, 8 + (p - s) as i32 * cw, y, 0xffffff, 0x5a5030, &a.note.text[p..q].iter().collect::<String>());
                }
                if a.focus && dtui::row_of(&rows, a.note.cursor) == r + self.first(i, &rows) {
                    ui.fill(b, 0xc02040, 7 + (a.note.cursor - s) as i32 * cw, y, 2, ch);
                }
            }
            if a.note.text.is_empty() && !a.focus {
                ui.text(b, 8, HEAD + 6, 0x8a8050, paper, "Click to write");
            }
        } else {
            ui.bevel(b, 0, 0, w, h, true, pal::FACE);
            ui.fill(b, ui.theme.title, 2, 2, w - 4, HEAD - 2);
            let title = match (a.kind, &self.weather) {
                (Kind::Weather, State::Known(x)) => x.place.clone(),
                (Kind::Weather, _) => "Weather".into(),
                (Kind::Music, _) => "Music".into(),
                _ => "Friends".into(),
            };
            ui.text(b, 8, 3, pal::WHITE, ui.theme.title, &fit(&title, w - 36));
            ui.text(b, w - 14, 3, pal::WHITE, ui.theme.title, "x");
        }
        match a.kind {
            Kind::Note => {}
            Kind::Weather => {
                if a.focus || self.place.is_empty() {
                    ui.text(b, 10, HEAD + 10, pal::BLACK, pal::FACE, "Which town?");
                    ui.bevel(b, 8, HEAD + 30, w - 16, 26, false, pal::FIELD);
                    let t = if a.focus { format!("{}_", self.typing) } else { String::new() };
                    let n = t.chars().count().saturating_sub(((w - 32) / cw) as usize);
                    ui.text(b, 14, HEAD + 35, pal::BLACK, pal::FIELD, &t.chars().skip(n).collect::<String>());
                    ui.text(b, 10, HEAD + 66, pal::SHADE, pal::FACE, &fit(if a.focus { "Enter: look it up" } else { "Click to type it" }, w - 16));
                } else {
                    match &self.weather {
                        State::Known(x) => {
                            self.sky(b, 12, HEAD + 8, x.code, x.day, 2);
                            let t = format!("{}°", x.now);
                            ui.text(b, 60, HEAD + 12, pal::BLACK, pal::FACE, &t);
                            ui.text(b, 60, HEAD + 14 + ch, pal::SHADE, pal::FACE, &fit(weather::words(x.code), w - 66));
                            for (k, (d, code, hi, lo)) in x.days.iter().enumerate() {
                                let dx = 8 + k as i32 * (w - 16) / 3;
                                let day = if k == 0 { "Today".into() } else { d.clone() };
                                ui.text(b, dx, HEAD + 48, pal::SHADE, pal::FACE, &day);
                                self.sky(b, dx + ui.text_w(&day) + 2, HEAD + 46, *code, true, 1);
                                ui.text(b, dx, HEAD + 64, pal::BLACK, pal::FACE, &format!("{hi}/{lo}"));
                            }
                        }
                        State::Failed(e) => dtui::wrap(e, ((w - 20) / cw) as usize).iter().take(4).enumerate().for_each(|(k, l)| ui.text(b, 10, HEAD + 12 + k as i32 * (ch + 2), pal::BLACK, pal::FACE, l)),
                        _ => ui.text(b, 10, HEAD + 12, pal::SHADE, pal::FACE, "Looking..."),
                    }
                    ui.text(b, 8, h - ch - 5, pal::SHADE, pal::FACE, &fit("Open-Meteo   Change", w - 14));
                }
            }
            Kind::Music => {
                let p = &self.player;
                let t = if p.said.is_empty() { p.name() } else { p.said.clone() };
                for (k, l) in dtui::wrap(&t, ((w - 20) / cw) as usize).iter().take(if p.said.is_empty() { 1 } else { 2 }).enumerate() {
                    ui.text(b, 10, HEAD + 6 + k as i32 * (ch + 1), pal::BLACK, pal::FACE, l);
                }
                if p.said.is_empty() {
                    ui.bevel(b, 10, HEAD + 26, w - 20, 8, false, pal::PAPER);
                    if !p.len.is_zero() {
                        ui.fill(b, pal::ACCENT, 12, HEAD + 28, ((w - 24) as f32 * p.at().as_secs_f32() / p.len.as_secs_f32()) as i32, 4);
                    }
                }
                let y = h - 34;
                for k in 0..3 {
                    ui.button(b, 8 + k * 40, y, 36, 26, "", false);
                    let (x, y) = (8 + k * 40 + 11, y + 7);
                    let arrow = |x: i32, left: bool| (0..6).for_each(|j| ui.fill(b, pal::BLACK, if left { x + 5 - j } else { x + j }, y + j, 1, 12 - 2 * j));
                    match k {
                        0 => { ui.fill(b, pal::BLACK, x, y, 2, 12); arrow(x + 3, true); arrow(x + 8, true) }
                        1 if p.since.is_some() => { ui.fill(b, pal::BLACK, x + 2, y, 4, 12); ui.fill(b, pal::BLACK, x + 9, y, 4, 12) }
                        1 => (0..11).for_each(|j| ui.fill(b, pal::BLACK, x + 2 + j, y + j / 2, 1, 12 - j / 2 * 2)),
                        _ => { arrow(x, false); arrow(x + 5, false); ui.fill(b, pal::BLACK, x + 12, y, 2, 12) }
                    }
                }
                // how loud
                let (x, vw) = (140, w - 152);
                for k in 0..10 {
                    let hh = 3 + k * 2;
                    ui.fill(b, if k * 10 < p.volume { pal::ACCENT } else { pal::SHADE }, x + k * vw / 10, y + 24 - hh, (vw / 10 - 2).max(1), hh);
                }
            }
            Kind::Friends => {
                ui.bevel(b, 6, HEAD + 5, w - 12, h - HEAD - 11, false, pal::PAPER);
                let vis = ((h - HEAD - 18) / (ch + 2)).max(1) as usize;
                if self.about.is_empty() {
                    let t = if dtnet::friends().is_empty() { "No friends yet. Click someone in a world to add them." } else { "Nobody is about in your worlds." };
                    for (k, l) in dtui::wrap(t, ((w - 26) / cw) as usize).iter().take(vis).enumerate() {
                        ui.text(b, 13, HEAD + 10 + k as i32 * (ch + 2), pal::SHADE, pal::PAPER, l);
                    }
                }
                for (k, (n, at)) in self.about.iter().take(vis).enumerate() {
                    let y = HEAD + 10 + k as i32 * (ch + 2);
                    ui.fill(b, 0x30b050, 13, y + 4, 6, 6);
                    ui.text(b, 24, y, pal::BLACK, pal::PAPER, &fit(&format!("{n}: {at}"), w - 38));
                }
            }
        }
        let _ = ui.conn.copy_area(b, a.win, ui.gc, 0, 0, 0, 0, w as u16, h as u16);
    }
    /// A small picture of the weather, `z` points to one of its own.
    fn sky(&self, b: Pixmap, x: i32, y: i32, code: u32, day: bool, z: i32) {
        const SUN: [&str; 12] = ["      y         ", "  y   y   y     ", "   y yyy y      ", "    yyyyy       ", "   yyyyyyy      ", " yyyyyyyyyyy    ", "   yyyyyyy      ", "    yyyyy       ", "   y yyy y      ", "  y   y   y     ", "      y         ", "                "];
        const MOON: [&str; 12] = ["                ", "     mmmm       ", "    mmm         ", "   mmm          ", "   mm           ", "   mm           ", "   mmm      m   ", "    mmmm  mmm   ", "     mmmmmmm    ", "       mmm      ", "                ", "                "];
        const CLOUD: [&str; 7] = ["      cccc      ", "    cccccccc    ", "  cccccccccccc  ", " cccccccccccccc ", " cccccccccccccc ", "  gggggggggggg  ", "                "];
        let put = |rows: &[&str], dy: i32| {
            for (r, row) in rows.iter().enumerate() {
                for (k, c) in row.bytes().enumerate() {
                    let c = match c { b'y' => 0xf2b830, b'm' => 0xe8e0b0, b'c' => 0xf0f0f4, b'g' => 0xb8bcc8, _ => continue };
                    self.ui.fill(b, c, x + k as i32 * z, y + (r as i32 + dy) * z, z, z);
                }
            }
        };
        let few = matches!(code, 0..=2);
        if few {
            put(if day { &SUN } else { &MOON }, 0);
        }
        if code > 0 {
            put(&CLOUD, if few { 5 } else { 1 });
        }
        let dots: &[(i32, i32)] = &[(3, 0), (7, 1), (11, 0), (5, 3), (9, 3), (13, 2)];
        let c = match code { 51..=67 | 80..=82 => 0x3a78d0, 71..=77 | 85 | 86 => 0x90b8e8, 95..=99 => 0xf2b830, 45 | 48 => 0x9098a4, _ => return };
        for (dx, dy) in dots {
            self.ui.fill(b, c, x + dx * z, y + (8 + dy) * z, z, if matches!(code, 71..=77 | 85 | 86) { z } else { 2 * z });
        }
    }

    // ---- the pet ----
    fn new_pet(&self, kind: usize, coat: usize) -> Option<Pet> {
        let (w, h) = (16 * Z, 18 * Z);
        let x = self.ui.main().x as f32 + self.ui.main().w as f32 * 0.7;
        let win = self.ui.window(x as i16, 0, w as u16, h as u16, 0, EventMask::BUTTON_PRESS | EventMask::EXPOSURE, true).ok()?;
        Some(Pet { win, kind, coat, x, to: x, right: false, doing: 1, until: Instant::now() + Duration::from_secs(3), happy: None, shown: (99, 99, 99, false, false), up: false })
    }
    /// Along the bottom of the desktop, with rests; out of sight while we
    /// are in a world, where it is with us.
    fn walk(&mut self) {
        if self.pet.is_none() {
            return;
        }
        let away = self.ui.conn.get_property(false, self.ui.root, self.ui.atom("_DIALTONE_VIEW"), AtomEnum::CARDINAL, 0, 3).ok().and_then(|r| r.reply().ok()).is_some_and(|r| r.value_len == 3);
        let (a, b, c) = (self.chance(1000), self.chance(1000), self.chance(1000));
        let on = self.ui.free(self.ui.main());
        let p = self.pet.as_mut().unwrap();
        let conn = &self.ui.conn;
        if away {
            if p.up {
                let _ = conn.unmap_window(p.win);
                p.up = false;
            }
            return;
        }
        let y = on.bottom() - 18 * Z;
        if !p.up {
            let _ = conn.configure_window(p.win, &ConfigureWindowAux::new().x(p.x as i32).y(y).stack_mode(StackMode::BELOW));
            let _ = conn.map_window(p.win);
            (p.up, p.shown.0) = (true, 99);
        }
        let now = Instant::now();
        let happy = p.happy.is_some_and(|t| t > now);
        if p.doing == 0 {
            let d = p.to - p.x;
            p.right = d > 0.0;
            if d.abs() < 2.0 {
                (p.doing, p.until) = (1, now + Duration::from_millis(2000 + a as u64 * 9));
            } else if !happy {
                p.x += d.signum() * 2.0;
            }
        } else if now > p.until {
            if p.doing == 1 && b < 300 {
                (p.doing, p.until) = (2, now + Duration::from_secs(20 + c as u64 / 10));
            } else {
                p.doing = 0;
                p.to = on.x as f32 + (c as f32 / 1000.0) * (on.w - 16 * Z) as f32;
            }
        }
        let step = match p.doing { 0 if !happy => ((p.x / 14.0) as usize) % 2, 2 => 2, _ => 0 };
        let show = (p.kind, p.coat, step, p.right, happy);
        if show != p.shown {
            p.shown = show;
            let px = dtui::pet(p.kind, p.coat, step, p.right);
            let mut all: Vec<(i32, i32, u32)> = px.iter().enumerate().filter(|(_, c)| **c >> 24 > 0).map(|(i, c)| (i as i32 % 16, 6 + i as i32 / 16, c & 0xffffff)).collect();
            if happy {
                for (r, l) in [" hh hh ", "hhhhhhh", " hhhhh ", "  hhh  ", "   h   "].iter().enumerate() {
                    all.extend(l.bytes().enumerate().filter(|c| c.1 == b'h').map(|(k, _)| (4 + k as i32, r as i32, 0xe0408a)));
                }
            }
            let r: Vec<Rectangle> = all.iter().map(|(x, y, _)| Rectangle { x: (x * Z) as i16, y: (y * Z) as i16, width: Z as u16, height: Z as u16 }).collect();
            let _ = conn.shape_rectangles(shape::SO::SET, shape::SK::BOUNDING, ClipOrdering::UNSORTED, p.win, 0, 0, &r);
            let _ = conn.shape_rectangles(shape::SO::SET, shape::SK::INPUT, ClipOrdering::UNSORTED, p.win, 0, 0, &r);
            for (x, y, c) in all {
                self.ui.fill(p.win, c, x * Z, y * Z, Z, Z);
            }
        }
        if p.doing == 0 {
            let _ = conn.configure_window(p.win, &ConfigureWindowAux::new().x(p.x as i32).y(y));
        }
    }
}

/// Which friends are where, as the world browser last wrote it down.
fn about() -> Vec<(String, String)> {
    let p = dtui::home().join(".cache/dialtone/about");
    // it goes stale when the world browser isn't there to look
    let fresh = std::fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e < Duration::from_secs(400));
    if !fresh {
        return vec![];
    }
    std::fs::read_to_string(p).unwrap_or_default().lines().filter_map(|l| l.split_once('\t')).map(|(a, b)| (a.to_string(), b.to_string())).take(50).collect()
}
