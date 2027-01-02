//! dttunes - the music player.
//!
//! dttunes [FILES, FOLDERS, PLAYLISTS]    play these
//! dttunes --toggle | --next | --before | --stop | --quit
//!
//! There is one of it: a second hands over what it was given. Closing the
//! window while something plays leaves it playing, with buttons in the panel.

mod lists;

use dtsound::{About, Engine, Music};
use dtui::drag::Taker;
use dtui::{pal, Choose, Key, Res, Said, Ui};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;

const SIDE: i32 = 176;
const TOP: i32 = 38;
const FOOT: i32 = 84;
const ROW: i32 = 22;
const HEAD: i32 = 24;
/// a file larger than this isn't taken into memory
const LARGEST: u64 = 400_000_000;

/// What is shown at the right.
#[derive(Clone, PartialEq)]
enum At {
    /// all that is in the Music folder
    Music,
    /// what was opened from elsewhere
    Opened,
    List(String),
}
struct Playing {
    path: PathBuf,
    data: Arc<[u8]>,
    ms: u32,
    /// when it began, if it is not held
    since: Option<Instant>,
    /// how far it was when it was held
    at: Duration,
}
#[derive(Clone, PartialEq)]
enum Do {
    Play,
    AddTo(String),
    AddNew,
    Remove,
    Files,
    Rename,
    Drop,
}
struct Menu {
    x: i32,
    y: i32,
    rows: Vec<(String, Do)>,
}
/// A line being typed.
enum Ask {
    Find,
    /// a new playlist, with these in it
    New(Vec<PathBuf>),
    Rename(String),
}
enum Told {
    About(PathBuf, About),
    Songs(Vec<PathBuf>),
    Ready(u64, PathBuf, Result<(Arc<[u8]>, u32), String>),
}

struct App {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    up: bool,
    engine: Engine,
    tx: Sender<Told>,
    about: HashMap<PathBuf, About>,
    want_about: Sender<Vec<PathBuf>>,
    music: Vec<PathBuf>,
    opened: Vec<PathBuf>,
    names: Vec<String>,
    at: At,
    /// what is in the one shown
    songs: Vec<PathBuf>,
    find: String,
    /// those shown, by where they are in `songs`
    seen: Vec<usize>,
    sel: usize,
    top: usize,
    side_top: usize,
    /// what is being played through, and in which order
    queue: Vec<PathBuf>,
    order: Vec<usize>,
    pos: usize,
    now: Option<Playing>,
    asked: u64,
    waiting: bool,
    /// the Music folder has been read
    looked: bool,
    /// one after another that could not be played
    bad: usize,
    mix: bool,
    again: bool,
    loud: i32,
    ask: Option<(Ask, String)>,
    menu: Option<Menu>,
    choose: Option<Choose>,
    note: String,
    held: Option<Hold>,
    last: (u32, usize),
    taker: Taker,
}
#[derive(Clone, Copy, PartialEq)]
enum Hold {
    Seek(f64),
    Loud,
}

fn seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64) | 1
}
fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}
fn stem(p: &std::path::Path) -> String {
    p.file_stem().map_or("?".into(), |n| n.to_string_lossy().into_owned())
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let word = args.first().and_then(|a| a.strip_prefix("--"));
    if word.is_some_and(|w| !["toggle", "next", "before", "stop", "quit"].contains(&w)) {
        eprintln!("usage: dttunes [FILES, FOLDERS, PLAYLISTS] | --toggle | --next | --before | --stop | --quit");
        std::process::exit(2);
    }
    let ui = Ui::new()?;
    let files: Vec<String> = if word.is_some() { vec![] } else { args.iter().map(|a| std::path::absolute(a).unwrap_or(a.into()).to_string_lossy().into_owned()).filter(|a| !a.contains('\n')).collect() };
    let tell = match word {
        Some(w) => w.to_string(),
        None => std::iter::once("show".to_string()).chain(files.iter().map(|f| format!("open {f}"))).chain((!files.is_empty()).then(|| "play".into())).collect::<Vec<_>>().join("\n"),
    };
    if ui.tell_player(&tell) || word.is_some_and(|w| w != "toggle") {
        ui.conn.sync()?;
        return Ok(());
    }
    let (w, h) = (780.min(ui.main().w - 24), 500.min(ui.main().h - 80));
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::BUTTON1_MOTION | EventMask::STRUCTURE_NOTIFY | EventMask::PROPERTY_CHANGE;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Music");
    ui.limits(win, (420, 300), None);
    ui.conn.set_selection_owner(win, ui.atom(dtui::tunes::PLAYER), x11rb::CURRENT_TIME)?;
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    // asked for by a key alone, it plays without showing itself
    let up = word.is_none();
    if up {
        ui.conn.map_window(win)?;
    }
    let keys = ui.keymap()?;
    ui.watch_settings();
    let (tx, rx) = channel();
    let want_about = reader(tx.clone());
    let loud = dtui::setting("musicloud").and_then(|v| v.parse().ok()).unwrap_or(80).clamp(0, 100);
    let on = |k: &str| dtui::setting(k).as_deref() == Some("on");
    let taker = Taker::new(&ui, win);
    let engine = Engine::new();
    engine.gain(loud as f32 / 100.0);
    let mut a = App { ui, win, buf, w, h, up, engine, tx: tx.clone(), about: HashMap::new(), want_about, music: vec![], opened: vec![], names: lists::all(), at: At::Music, songs: vec![], find: String::new(), seen: vec![], sel: 0, top: 0, side_top: 0, queue: vec![], order: vec![], pos: 0, now: None, asked: 0, waiting: false, looked: false, bad: 0, mix: on("musicmix"), again: on("musicagain"), loud, ask: None, menu: None, choose: None, note: String::new(), held: None, last: (0, usize::MAX), taker };
    a.look_for_music();
    a.show(At::Music);
    a.say();
    let do_ = a.ui.atom(dtui::tunes::DO);
    // the keys that play begin with what there is
    let mut start = word == Some("toggle");
    for f in &files {
        a.open(PathBuf::from(f));
    }
    if !files.is_empty() {
        a.play_opened();
    }
    let mut dirty = true;
    let mut drawn = u64::MAX;
    loop {
        while let Some(ev) = a.ui.conn.poll_for_event()? {
            dirty |= !matches!(ev, Event::PropertyNotify(_));
            dirty |= a.ui.settings_changed(&ev);
            match ev {
                Event::KeyPress(e) => {
                    let st = u16::from(e.state);
                    if !a.key(keys.lookup(e.detail, st), st & 4 != 0) {
                        return a.end();
                    }
                }
                Event::ButtonPress(e) => a.press(e.event_x as i32, e.event_y as i32, e.detail, e.time),
                Event::ButtonRelease(e) if e.detail == 1 => a.let_go(),
                Event::MotionNotify(e) => a.drag(e.event_x as i32),
                Event::ConfigureNotify(e) if (e.width as i32, e.height as i32) != (a.w, a.h) => {
                    (a.w, a.h) = (e.width as i32, e.height as i32);
                    a.ui.fit_buffer(&mut a.buf, a.win, a.w, a.h)?;
                    (a.choose, a.menu) = (None, None);
                    a.scroll(0);
                }
                Event::PropertyNotify(e) if e.window == a.win && e.atom == do_ && e.state == Property::NEW_VALUE => {
                    let v = a.ui.conn.get_property(true, a.win, do_, AtomEnum::ANY, 0, 1 << 20)?.reply()?.value;
                    let fresh = String::from_utf8_lossy(&v).lines().any(|l| l.starts_with("open "));
                    if fresh {
                        a.opened.clear();
                    }
                    for l in String::from_utf8_lossy(&v).lines() {
                        if l == "quit" {
                            return a.end();
                        }
                        a.told_to(l);
                    }
                    dirty = true;
                }
                Event::SelectionNotify(e) => {
                    let mut t = a.taker.take();
                    if let Some((_, _, v)) = t.landed(&a.ui, a.win, &e) {
                        a.landed(v);
                    }
                    a.taker = t;
                }
                // another took our place
                Event::SelectionClear(e) if e.selection == a.ui.atom(dtui::tunes::PLAYER) => return Ok(()),
                Event::ClientMessage(e) => {
                    if e.data.as_data32()[0] == del && e.type_ == a.ui.atom("WM_PROTOCOLS") {
                        if a.now.as_ref().is_none_or(|n| n.since.is_none()) && !a.waiting {
                            return a.end();
                        }
                        a.up = false;
                        a.ui.conn.unmap_window(a.win)?;
                        if dtui::setting("musicstays").is_none() {
                            dtui::set_setting("musicstays", "told");
                            a.ui.notify("The music plays on", "The panel has buttons for it. The right mouse button on them brings the window back.", dtui::Go::Nowhere);
                        }
                    } else {
                        let mut t = a.taker.take();
                        t.message(&a.ui, a.win, &e, |_, _| true);
                        a.taker = t;
                    }
                }
                _ => {}
            }
        }
        while let Ok(t) = rx.try_recv() {
            dirty = true;
            a.told(t);
            if start && !a.music.is_empty() {
                start = false;
                a.play_here(None);
            }
        }
        a.tick();
        if !a.up && a.now.is_none() && !a.waiting && !start {
            return a.end();
        }
        if start && a.looked && a.music.is_empty() {
            return a.end();
        }
        let sec = a.where_at().as_millis() as u64 / 250;
        if a.up && (dirty || sec != drawn) {
            drawn = sec;
            a.draw();
        }
        a.ui.flush();
        dirty = false;
        std::thread::sleep(Duration::from_millis(if a.up { 20 } else { 60 }));
    }
}

/// Reads what songs say of themselves, the last asked for first.
fn reader(tx: Sender<Told>) -> Sender<Vec<PathBuf>> {
    let (ask, asked): (Sender<Vec<PathBuf>>, Receiver<Vec<PathBuf>>) = channel();
    std::thread::spawn(move || {
        while let Ok(mut v) = asked.recv() {
            let mut i = 0;
            while i < v.len() {
                if let Ok(newer) = asked.try_recv() {
                    (v, i) = (newer, 0);
                    continue;
                }
                let p = v[i].clone();
                i += 1;
                let a = dtsound::about(&p);
                if tx.send(Told::About(p, a)).is_err() {
                    return;
                }
            }
        }
    });
    ask
}

impl App {
    fn end(self) -> Res<()> {
        self.engine.stop();
        let _ = self.ui.conn.delete_property(self.ui.root, self.ui.atom(dtui::tunes::PLAYS));
        self.ui.conn.sync()?;
        // the player gets to hear of it
        drop(self.engine);
        std::thread::sleep(Duration::from_millis(60));
        Ok(())
    }
    fn look_for_music(&self) {
        let tx = self.tx.clone();
        std::thread::spawn(move || tx.send(Told::Songs(lists::in_folder(&lists::music()))));
    }
    fn name(&self, p: &PathBuf) -> String {
        match self.about.get(p) {
            Some(About { title: Some(t), by: Some(b), .. }) => format!("{t} - {b}"),
            Some(About { title: Some(t), .. }) => t.clone(),
            _ => stem(p),
        }
    }
    /// Tell the panel.
    fn say(&self) {
        match &self.now {
            Some(n) => self.ui.say_plays(n.since.is_some(), &self.name(&n.path)),
            None => {
                let _ = self.ui.conn.delete_property(self.ui.root, self.ui.atom(dtui::tunes::PLAYS));
            }
        }
        self.ui.set_title(self.win, &self.now.as_ref().map_or("Music".into(), |n| format!("{} - Music", self.name(&n.path))));
    }

    // ---- lists ----

    fn show(&mut self, at: At) {
        if at != self.at {
            (self.sel, self.top) = (0, 0);
            self.find.clear();
        }
        self.at = at;
        self.songs = match &self.at {
            At::Music => self.music.clone(),
            At::Opened => self.opened.clone(),
            At::List(n) => lists::load(n),
        };
        let ask: Vec<PathBuf> = self.songs.iter().filter(|p| !self.about.contains_key(*p)).cloned().collect();
        if !ask.is_empty() {
            let _ = self.want_about.send(ask);
        }
        self.sift();
    }
    fn sift(&mut self) {
        let f = self.find.to_lowercase();
        self.seen = (0..self.songs.len()).filter(|i| f.is_empty() || self.name(&self.songs[*i]).to_lowercase().contains(&f) || self.songs[*i].to_string_lossy().to_lowercase().contains(&f)).collect();
        self.sel = self.sel.min(self.seen.len().saturating_sub(1));
        self.scroll(0);
    }
    fn rows(&self) -> usize {
        ((self.h - TOP - FOOT - HEAD - 6) / ROW).max(1) as usize
    }
    fn scroll(&mut self, by: i32) {
        self.top = (self.top as i32 + by).clamp(0, self.seen.len().saturating_sub(self.rows()) as i32) as usize;
    }
    fn choose(&mut self, i: usize) {
        self.sel = i.min(self.seen.len().saturating_sub(1));
        self.top = self.top.clamp((self.sel + 1).saturating_sub(self.rows()), self.sel);
    }
    fn chosen(&self) -> Option<PathBuf> {
        self.seen.get(self.sel).map(|i| self.songs[*i].clone())
    }
    fn change(&mut self, name: &str, f: impl FnOnce(&mut Vec<PathBuf>)) -> bool {
        let r = lists::change(name, f);
        self.names = lists::all();
        match r {
            Ok(_) => {
                if self.at == At::List(name.into()) {
                    self.show(self.at.clone());
                }
                true
            }
            Err(e) => {
                self.note = format!("It could not be saved: {e}");
                false
            }
        }
    }
    fn open(&mut self, p: PathBuf) {
        let v: Vec<PathBuf> = lists::songs_of(&p).into_iter().filter(|p| !self.opened.contains(p)).collect();
        self.opened.extend(v);
        self.show(At::Opened);
    }
    fn landed(&mut self, v: Vec<PathBuf>) {
        let new: Vec<PathBuf> = v.iter().filter(|p| p.is_dir() || lists::is_song(p) || lists::is_list(p)).flat_map(|p| lists::songs_of(p)).collect();
        if new.is_empty() {
            self.note = "There are no songs in that.".into();
            return;
        }
        let n = new.len();
        match self.at.clone() {
            At::List(l) => {
                if self.change(&l, |v| v.extend(new)) {
                    self.note = format!("{n} added to {l}.");
                }
            }
            _ => {
                self.opened.extend(new);
                self.show(At::Opened);
            }
        }
    }

    // ---- playing ----

    fn told_to(&mut self, l: &str) {
        match l.split_once(' ').unwrap_or((l, "")) {
            ("open", p) => self.open(PathBuf::from(p)),
            ("play", _) => self.play_opened(),
            ("toggle", _) => self.toggle(),
            ("next", _) => self.go(1),
            ("before", _) => self.go(-1),
            ("stop", _) => self.halt(),
            ("show", _) => {
                if !self.up {
                    self.up = true;
                    let _ = self.ui.conn.map_window(self.win);
                }
                let ev = ClientMessageEvent::new(32, self.win, self.ui.atom("_NET_ACTIVE_WINDOW"), [2, 0, 0, 0, 0]);
                let _ = self.ui.conn.send_event(false, self.ui.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
            }
            _ => {}
        }
    }
    fn play_opened(&mut self) {
        self.find.clear();
        self.show(At::Opened);
        self.play_here(Some(0));
    }
    /// Play the list that is shown, from one of its rows.
    fn play_here(&mut self, row: Option<usize>) {
        if self.seen.is_empty() {
            self.note = "There is nothing to play here.".into();
            return;
        }
        self.queue = self.seen.iter().map(|i| self.songs[*i].clone()).collect();
        self.put_in_order(row);
        self.pos = if self.mix { 0 } else { row.unwrap_or(0) };
        self.bad = 0;
        self.begin();
    }
    fn put_in_order(&mut self, first: Option<usize>) {
        self.order = if self.mix { lists::mixed(self.queue.len(), first, seed()) } else { (0..self.queue.len()).collect() };
    }
    /// Read the one it is the turn of; it plays when it is ready.
    fn begin(&mut self) {
        let Some(p) = self.order.get(self.pos).and_then(|i| self.queue.get(*i)).cloned() else { return };
        self.engine.stop();
        self.now = None;
        self.asked += 1;
        self.waiting = true;
        let (n, tx) = (self.asked, self.tx.clone());
        std::thread::spawn(move || {
            let r = (|| {
                let m = std::fs::metadata(&p).map_err(|_| "it isn't there any more".to_string())?;
                if !m.is_file() || m.len() > LARGEST {
                    return Err("it is too large".into());
                }
                let d: Arc<[u8]> = std::fs::read(&p).map_err(|e| e.to_string())?.into();
                let ms = dtsound::probe(d.clone())?;
                Ok((d, ms))
            })();
            tx.send(Told::Ready(n, p, r))
        });
    }
    fn told(&mut self, t: Told) {
        match t {
            Told::Songs(v) => {
                self.looked = true;
                if v.is_empty() {
                    self.note = "No songs in your Music folder yet. Drop some here, or press Open.".into();
                }
                self.music = v;
                if self.at == At::Music {
                    self.show(At::Music);
                }
            }
            Told::About(p, a) => {
                let now = self.now.as_ref().is_some_and(|n| n.path == p);
                self.about.insert(p, a);
                if now {
                    self.say();
                }
            }
            Told::Ready(n, path, r) if n == self.asked && self.waiting => {
                self.waiting = false;
                match r {
                    Ok((data, ms)) => {
                        self.bad = 0;
                        if !self.about.contains_key(&path) {
                            let _ = self.want_about.send(vec![path.clone()]);
                        }
                        if let Some(a) = self.about.get_mut(&path) {
                            a.ms = Some(ms);
                        }
                        let since = Instant::now();
                        self.engine.play(Music::File(data.clone()), since);
                        self.now = Some(Playing { path, data, ms, since: Some(since), at: Duration::ZERO });
                        self.say();
                    }
                    Err(e) => {
                        self.note = format!("{} can't be played: {e}", stem(&path));
                        self.bad += 1;
                        self.say();
                        if self.bad < self.queue.len().min(50) {
                            self.step(1);
                        }
                    }
                }
            }
            Told::Ready(..) => {}
        }
    }
    fn where_at(&self) -> Duration {
        self.now.as_ref().map_or(Duration::ZERO, |n| n.since.map_or(n.at, |s| s.elapsed()).min(Duration::from_millis(n.ms as u64)))
    }
    fn toggle(&mut self) {
        let at = self.where_at();
        match &mut self.now {
            Some(n) if n.since.is_some() => {
                (n.since, n.at) = (None, at);
                self.engine.stop();
            }
            Some(_) => return self.seek(at),
            None if self.waiting => {}
            None if self.order.is_empty() => return self.play_here(Some(self.sel)),
            None => return self.begin(),
        }
        self.say();
    }
    fn seek(&mut self, to: Duration) {
        if let Some(n) = &mut self.now {
            let Some(since) = Instant::now().checked_sub(to) else { return };
            (n.since, n.at) = (Some(since), to);
            self.engine.play(Music::File(n.data.clone()), since);
            self.say();
        }
    }
    fn halt(&mut self) {
        self.engine.stop();
        (self.now, self.waiting) = (None, false);
        self.say();
    }
    /// The next or the one before, as asked for.
    fn go(&mut self, by: i32) {
        if self.order.is_empty() {
            return self.play_here(Some(self.sel));
        }
        self.bad = 0;
        // well into a song, back means its beginning
        if by < 0 && self.where_at() > Duration::from_secs(4) {
            return self.seek(Duration::ZERO);
        }
        self.step(by);
    }
    fn step(&mut self, by: i32) {
        let n = self.order.len() as i32;
        let to = self.pos as i32 + by;
        if to >= n && !self.again {
            self.pos = 0;
            return self.halt();
        }
        if to >= n && self.mix {
            self.put_in_order(None);
        }
        self.pos = to.rem_euclid(n.max(1)) as usize;
        self.begin();
    }
    fn tick(&mut self) {
        if let Some(n) = &self.now {
            if n.since.is_some_and(|s| s.elapsed() > Duration::from_millis(n.ms as u64 + 250)) {
                self.step(1);
            }
        }
    }
    fn set_loud(&mut self, v: i32) {
        self.loud = v.clamp(0, 100);
        self.engine.gain(self.loud as f32 / 100.0);
    }

    // ---- hands ----

    fn at_name(&self, i: usize) -> Option<At> {
        match i {
            0 => Some(At::Music),
            1 => Some(At::Opened),
            _ => self.names.get(i - 2).map(|n| At::List(n.clone())),
        }
    }
    fn side_rows(&self) -> usize {
        ((self.h - TOP - FOOT - 40) / ROW).max(1) as usize
    }
    fn tops(&self) -> Vec<(i32, i32, &'static str)> {
        let mut x = 8;
        ["Open...", "Find", "Look again"].map(|t| {
            let w = self.ui.text_w(t) + 20;
            x += w + 6;
            (x - w - 6, w, t)
        }).to_vec()
    }
    /// Those under the bar: before, play, next, stop; then the two that stay.
    fn feet(&self) -> Vec<(i32, i32, usize)> {
        [(8, 34), (44, 44), (90, 34), (126, 34), (176, 60), (240, 68)].iter().enumerate().map(|(i, (x, w))| (*x, *w, i)).collect()
    }
    /// The bar for where in the song we are, and the one for how loud.
    fn bar(&self) -> (i32, i32) {
        (70, self.w - 140)
    }
    fn loud_bar(&self) -> (i32, i32) {
        let w = (self.w - 316 - 60).clamp(60, 140);
        (self.w - w - 14, w)
    }
    fn press(&mut self, x: i32, y: i32, b: u8, time: u32) {
        if let Some(c) = &mut self.choose {
            match b {
                4 => c.scroll(-3),
                5 => c.scroll(3),
                _ => match c.click(x, y, time) {
                    Said::Took(p) => self.picked(p),
                    Said::Closed => self.choose = None,
                    Said::Nothing => {}
                },
            }
            return;
        }
        if let Some(m) = self.menu.take() {
            let i = (y - m.y - 4).div_euclid(ROW);
            if (m.x..m.x + 220).contains(&x) && (0..m.rows.len() as i32).contains(&i) {
                self.act(m.rows[i as usize].1.clone());
            }
            return;
        }
        if let Some((Ask::Find, _)) = self.ask {
            self.ask = None;
        } else if self.ask.is_some() {
            return;
        }
        if b <= 3 {
            self.note.clear();
        }
        let foot = self.h - FOOT;
        if y < TOP {
            match self.tops().iter().find(|t| (t.0..t.0 + t.1).contains(&x)).map(|t| t.2) {
                Some("Open...") => self.choose = Some(Choose::new("Which song or playlist?", |p| lists::is_song(p) || lists::is_list(p), "Music", (12, 12, self.w - 24, self.h - 24))),
                Some("Find") => self.ask = Some((Ask::Find, self.find.clone())),
                Some(_) => {
                    self.names = lists::all();
                    self.look_for_music();
                    self.show(self.at.clone());
                }
                None => {}
            }
        } else if y >= foot {
            let (lx, lw) = self.loud_bar();
            if matches!(b, 4 | 5) {
                self.set_loud(self.loud + if b == 4 { 5 } else { -5 });
                return self.keep_loud();
            }
            if y < foot + 34 {
                if self.now.is_some() {
                    self.held = Some(Hold::Seek(0.0));
                    self.drag(x);
                }
            } else if x >= lx - 6 && x < lx + lw + 8 {
                self.held = Some(Hold::Loud);
                self.drag(x);
            } else if let Some(i) = self.feet().iter().find(|f| (f.0..f.0 + f.1).contains(&x)).map(|f| f.2) {
                match i {
                    0 => self.go(-1),
                    1 => self.toggle(),
                    2 => self.go(1),
                    3 => self.halt(),
                    4 => self.flip_mix(),
                    _ => self.flip_again(),
                }
            }
        } else if x < SIDE {
            if matches!(b, 4 | 5) {
                self.side_top = (self.side_top as i32 + if b == 4 { -2 } else { 2 }).clamp(0, (self.names.len() + 2).saturating_sub(self.side_rows()) as i32) as usize;
            } else if y >= foot - 34 {
                self.ask = Some((Ask::New(vec![]), String::new()));
            } else if let Some(at) = self.at_name(((y - TOP - 4).max(0) / ROW) as usize + self.side_top) {
                let own = matches!(at, At::List(_));
                self.show(at);
                if b == 3 && own {
                    self.menu = Some(Menu { x, y, rows: vec![("Play".into(), Do::Play), ("Rename...".into(), Do::Rename), ("Delete this playlist".into(), Do::Drop)] });
                    self.hold_menu();
                }
            }
        } else {
            match b {
                4 | 5 => return self.scroll(if b == 4 { -3 } else { 3 }),
                _ => {}
            }
            let r = (y - TOP - HEAD - 2).div_euclid(ROW);
            let i = self.top as i32 + r;
            if r < 0 || i as usize >= self.seen.len() {
                return;
            }
            self.choose(i as usize);
            if b == 3 {
                let mut rows = vec![("Play".into(), Do::Play)];
                rows.extend(self.names.iter().take(8).filter(|n| At::List((*n).clone()) != self.at).map(|n| (format!("Add to {}", Ui::cut(n, 18)), Do::AddTo(n.clone()))));
                rows.push(("Add to a new playlist...".into(), Do::AddNew));
                if self.at != At::Music {
                    rows.push(("Take off this list".into(), Do::Remove));
                }
                rows.push(("Show in Files".into(), Do::Files));
                self.menu = Some(Menu { x, y, rows });
                self.hold_menu();
            } else if self.last == (self.last.0, i as usize) && time.wrapping_sub(self.last.0) < 400 {
                self.play_here(Some(self.sel));
                self.last.1 = usize::MAX;
            } else {
                self.last = (time, i as usize);
            }
        }
    }
    fn hold_menu(&mut self) {
        let (w, h) = (self.w, self.h);
        if let Some(m) = &mut self.menu {
            m.x = m.x.min(w - 222).max(0);
            m.y = m.y.min(h - m.rows.len() as i32 * ROW - 10).max(0);
        }
    }
    fn drag(&mut self, x: i32) {
        match self.held {
            Some(Hold::Seek(_)) => {
                let (bx, bw) = self.bar();
                self.held = Some(Hold::Seek(((x - bx) as f64 / bw.max(1) as f64).clamp(0.0, 1.0)));
            }
            Some(Hold::Loud) => {
                let (bx, bw) = self.loud_bar();
                self.set_loud((x - bx) * 100 / bw.max(1));
            }
            None => {}
        }
    }
    fn let_go(&mut self) {
        match self.held.take() {
            Some(Hold::Seek(f)) => {
                let Some(n) = &self.now else { return };
                let (to, plays) = (Duration::from_millis((n.ms as f64 * f) as u64), n.since.is_some());
                if plays {
                    self.seek(to);
                } else if let Some(n) = &mut self.now {
                    n.at = to;
                }
            }
            Some(Hold::Loud) => self.keep_loud(),
            None => {}
        }
    }
    fn keep_loud(&self) {
        dtui::set_setting("musicloud", &self.loud.to_string());
    }
    fn flip_mix(&mut self) {
        self.mix = !self.mix;
        dtui::set_setting("musicmix", if self.mix { "on" } else { "off" });
        let now = self.order.get(self.pos).copied();
        self.put_in_order(now);
        self.pos = if self.mix { 0 } else { now.unwrap_or(0) };
    }
    fn flip_again(&mut self) {
        self.again = !self.again;
        dtui::set_setting("musicagain", if self.again { "on" } else { "off" });
    }
    fn picked(&mut self, p: PathBuf) {
        self.choose = None;
        self.open(p.clone());
        let first = lists::songs_of(&p).first().and_then(|f| self.songs.iter().position(|s| s == f));
        self.play_here(first);
    }
    fn act(&mut self, d: Do) {
        match d {
            Do::Play => self.play_here(Some(self.sel)),
            Do::AddTo(n) => if let Some(p) = self.chosen() {
                if self.change(&n, |v| v.push(p)) {
                    self.note = format!("Added to {n}.");
                }
            },
            Do::AddNew => self.ask = self.chosen().map(|p| (Ask::New(vec![p]), String::new())),
            Do::Remove => self.remove(),
            Do::Files => if let Some(d) = self.chosen().and_then(|p| Some(p.parent()?.to_path_buf())) {
                let _ = std::process::Command::new("dtfiles").arg(d).spawn();
            },
            Do::Rename => if let At::List(n) = &self.at {
                self.ask = Some((Ask::Rename(n.clone()), n.clone()));
            },
            Do::Drop => if let At::List(n) = self.at.clone() {
                lists::drop_list(&n);
                self.names = lists::all();
                self.show(At::Music);
                self.note = format!("{n} is gone. The songs themselves stay where they are.");
            },
        }
    }
    /// Off the list, not off the disk.
    fn remove(&mut self) {
        let Some(i) = self.seen.get(self.sel).copied() else { return };
        let p = self.songs[i].clone();
        match self.at.clone() {
            At::Music => self.note = "This is your Music folder. Files can delete things from it.".into(),
            At::Opened => {
                self.opened.remove(i);
                self.show(At::Opened);
            }
            At::List(n) => {
                self.change(&n, |v| if v.get(i) == Some(&p) { v.remove(i); });
            }
        }
    }
    /// False to end.
    fn key(&mut self, k: Key, ctrl: bool) -> bool {
        if let Some(c) = &mut self.choose {
            match c.key(k) {
                Said::Took(p) => self.picked(p),
                Said::Closed => self.choose = None,
                Said::Nothing => {}
            }
            return true;
        }
        if self.menu.is_some() {
            self.menu = None;
            return true;
        }
        if let Some((what, line)) = &mut self.ask {
            match k {
                Key::Escape => {
                    if matches!(what, Ask::Find) {
                        self.find.clear();
                        self.ask = None;
                        self.sift();
                    }
                    self.ask = None;
                    return true;
                }
                Key::Enter => {
                    self.answer();
                    return true;
                }
                Key::Backspace => { line.pop(); }
                Key::Char(c) if !ctrl && line.chars().count() < 40 => line.push(c),
                _ => {}
            }
            if matches!(what, Ask::Find) {
                self.find = line.clone();
                self.sift();
            }
            return true;
        }
        let page = self.rows();
        match k {
            Key::Char('q') if ctrl => return false,
            Key::Char('f') if ctrl => self.ask = Some((Ask::Find, self.find.clone())),
            Key::Char('n') if ctrl => self.ask = Some((Ask::New(vec![]), String::new())),
            Key::Escape if !self.find.is_empty() => {
                self.find.clear();
                self.sift();
            }
            Key::Char(' ') => self.toggle(),
            Key::Char('s') => self.flip_mix(),
            Key::Char('r') => self.flip_again(),
            Key::Char('+' | '=') | Key::Char('-') => {
                self.set_loud(self.loud + if k == Key::Char('-') { -5 } else { 5 });
                self.keep_loud();
            }
            Key::Enter => self.play_here(Some(self.sel)),
            Key::Up => self.choose(self.sel.saturating_sub(1)),
            Key::Down => self.choose(self.sel + 1),
            Key::PageUp => self.choose(self.sel.saturating_sub(page)),
            Key::PageDown => self.choose(self.sel + page),
            Key::Home => self.choose(0),
            Key::End => self.choose(usize::MAX - 1),
            Key::Left if ctrl => self.go(-1),
            Key::Right if ctrl => self.go(1),
            Key::Left => self.seek(self.where_at().saturating_sub(Duration::from_secs(5))),
            Key::Right => self.seek(self.where_at() + Duration::from_secs(5)),
            Key::Delete => self.remove(),
            _ => {}
        }
        true
    }
    fn answer(&mut self) {
        let Some((what, line)) = self.ask.take() else { return };
        let n = line.trim().to_string();
        match what {
            Ask::Find => {}
            Ask::New(_) | Ask::Rename(_) if !lists::good_name(&n) || self.names.contains(&n) => {
                self.note = if self.names.contains(&n) { "There is one of that name already.".into() } else { "That can't be a name.".into() };
            }
            Ask::New(v) => {
                if self.change(&n, |l| l.extend(v)) {
                    self.show(At::List(n));
                }
            }
            Ask::Rename(old) => {
                let v = lists::load(&old);
                if self.change(&n, |l| *l = v) {
                    lists::drop_list(&old);
                    self.names = lists::all();
                    self.show(At::List(n));
                }
            }
        }
    }

    // ---- drawing ----

    fn draw(&self) {
        let (ui, b, w, h) = (&self.ui, self.buf, self.w, self.h);
        let (ch, cw) = (ui.ch as i32, ui.cw as i32);
        let foot = h - FOOT;
        ui.fill(b, pal::FACE, 0, 0, w, h);
        for (x, bw, t) in self.tops() {
            ui.button(b, x, 6, bw, 26, t, t == "Find" && !self.find.is_empty());
        }
        let tx = self.tops().last().map_or(8, |t| t.0 + t.1 + 12);
        let head = match &self.ask {
            Some((Ask::Find, l)) => format!("Find: {l}_"),
            _ if !self.note.is_empty() => self.note.clone(),
            _ if !self.find.is_empty() => format!("With \"{}\"", self.find),
            _ => String::new(),
        };
        ui.text(b, tx, 6 + (26 - ch) / 2, pal::BLACK, pal::FACE, &Ui::cut(&head, ((w - tx - 8) / cw).max(1) as usize));
        // the lists
        ui.bevel(b, 6, TOP, SIDE - 10, foot - TOP - 38, false, pal::PAPER);
        for r in 0..self.side_rows() {
            let Some(at) = self.at_name(r + self.side_top) else { break };
            let y = TOP + 4 + r as i32 * ROW;
            let on = at == self.at;
            let (fg, bg) = if on { (pal::WHITE, pal::TITLE) } else { (pal::BLACK, pal::PAPER) };
            if on {
                ui.fill(b, bg, 8, y, SIDE - 14, ROW);
            }
            let n = match &at { At::Music => "Music folder", At::Opened => "Opened", At::List(n) => n };
            ui.text(b, 14, y + (ROW - ch) / 2, fg, bg, &Ui::cut(n, ((SIDE - 26) / cw) as usize));
        }
        ui.button(b, 6, foot - 32, SIDE - 10, 26, "New playlist...", false);
        // the songs
        let lw = w - SIDE - 6;
        ui.bevel(b, SIDE, TOP, lw, foot - TOP - 6, false, pal::PAPER);
        ui.fill(b, pal::FACE, SIDE + 2, TOP + 2, lw - 4, HEAD - 2);
        let ms: u64 = self.seen.iter().filter_map(|i| self.about.get(&self.songs[*i])?.ms).map(|m| m as u64).sum();
        let n = self.seen.len();
        ui.text(b, SIDE + 8, TOP + 2 + (HEAD - ch) / 2, pal::SHADE, pal::FACE, &format!("{n} song{}{}", if n == 1 { "" } else { "s" }, if ms > 0 { format!(", {}", clock(ms)) } else { String::new() }));
        let playing = self.now.as_ref().map(|n| &n.path);
        for r in 0..self.rows() {
            let Some(i) = self.seen.get(self.top + r) else { break };
            let p = &self.songs[*i];
            let y = TOP + HEAD + 2 + r as i32 * ROW;
            let on = self.top + r == self.sel;
            let (fg, bg) = if on { (pal::WHITE, pal::TITLE) } else { (pal::BLACK, pal::PAPER) };
            if on {
                ui.fill(b, bg, SIDE + 2, y, lw - 4, ROW);
            }
            if playing == Some(p) {
                for k in 0..5 {
                    ui.fill(b, if on { pal::WHITE } else { ui.theme.words(ui.theme.title2, pal::PAPER).0 }, SIDE + 8 + k, y + 6 + k, 1, 10 - 2 * k);
                }
            }
            let len = self.about.get(p).and_then(|a| a.ms).map_or(String::new(), |m| clock(m as u64));
            let room = (lw - 24 - 12) / cw - len.len() as i32 - 1;
            ui.text(b, SIDE + 20, y + (ROW - ch) / 2, fg, bg, &Ui::cut(&self.name(p), room.max(3) as usize));
            ui.text(b, SIDE + lw - 10 - ui.text_w(&len), y + (ROW - ch) / 2, if on { fg } else { pal::SHADE }, bg, &len);
        }
        if n > self.rows() {
            let (all, y0) = (foot - TOP - HEAD - 12, TOP + HEAD + 2);
            let th = (all * self.rows() as i32 / n as i32).max(12);
            ui.fill(b, pal::SHADE, w - 11, y0 + (all - th) * self.top as i32 / (n - self.rows()).max(1) as i32, 3, th);
        }
        // the bar for where we are
        let len = self.now.as_ref().map_or(0, |n| n.ms as u64);
        let at = match self.held { Some(Hold::Seek(f)) => (len as f64 * f) as u64, _ => self.where_at().as_millis() as u64 };
        let (bx, bw) = self.bar();
        ui.text(b, bx - 10 - ui.text_w(&clock(at)), foot + 10, pal::BLACK, pal::FACE, &clock(at));
        ui.text(b, bx + bw + 10, foot + 10, pal::SHADE, pal::FACE, &clock(len));
        let slide = |x: i32, y: i32, w: i32, f: f64| {
            ui.bevel(b, x, y, w, 8, false, pal::PAPER);
            let to = ((w - 4) as f64 * f) as i32;
            ui.fill(b, ui.theme.title2, x + 2, y + 2, to, 4);
            ui.bevel(b, x + to - 3, y - 5, 10, 18, true, pal::FACE);
        };
        slide(bx, foot + 13, bw, if len > 0 { at as f64 / len as f64 } else { 0.0 });
        let y = foot + 40;
        let plays = self.now.as_ref().is_some_and(|n| n.since.is_some());
        for (x, fw, i) in self.feet() {
            let down = i == 4 && self.mix || i == 5 && self.again;
            ui.button(b, x, y, fw, 30, match i { 4 => "Mixed", 5 => "Repeat", _ => "" }, down);
            let (cx, cy) = (x + fw / 2, y + 15);
            let ink = ui.theme.words(pal::BLACK, pal::FACE).0;
            let arrow = |x: i32, dir: i32| for k in 0..7 {
                ui.fill(b, ink, x + dir * k, cy - 7 + k, 1, 15 - 2 * k);
            };
            match i {
                0 => { arrow(cx + 5, -1); ui.fill(b, ink, cx - 5, cy - 7, 2, 15); }
                1 if plays || self.waiting => { ui.fill(b, ink, cx - 6, cy - 7, 4, 15); ui.fill(b, ink, cx + 2, cy - 7, 4, 15); }
                1 => for k in 0..12 { ui.fill(b, ink, cx - 5 + k, cy - 7 + k * 7 / 12, 1, 15 - 2 * (k * 7 / 12)); },
                2 => { arrow(cx - 5, 1); ui.fill(b, ink, cx + 4, cy - 7, 2, 15); }
                3 => ui.fill(b, ink, cx - 6, cy - 6, 12, 12),
                _ => {}
            }
        }
        let (vx, vw) = self.loud_bar();
        slide(vx, y + 11, vw, self.loud as f64 / 100.0);
        if vx - 320 > 60 {
            ui.text(b, vx - 8 - ui.text_w("Loud"), y + (30 - ch) / 2, pal::BLACK, pal::FACE, "Loud");
        }
        if let Some(m) = &self.menu {
            ui.bevel(b, m.x, m.y, 220, m.rows.len() as i32 * ROW + 8, true, pal::FACE);
            for (i, (t, _)) in m.rows.iter().enumerate() {
                ui.text(b, m.x + 12, m.y + 4 + i as i32 * ROW + (ROW - ch) / 2, pal::BLACK, pal::FACE, &Ui::cut(t, (200 / cw) as usize));
            }
        }
        if let Some((a, l)) = self.ask.as_ref().filter(|a| !matches!(a.0, Ask::Find)) {
            let (x, y) = ((w - 360) / 2, h / 2 - 60);
            ui.bevel(b, x, y, 360, 100, true, pal::FACE);
            ui.text(b, x + 14, y + 12, pal::BLACK, pal::FACE, if matches!(a, Ask::New(_)) { "A name for the playlist:" } else { "A new name for it:" });
            ui.bevel(b, x + 12, y + 34, 336, 26, false, pal::PAPER);
            let t = format!("{l}_");
            let skip = t.chars().count().saturating_sub((320 / cw) as usize);
            ui.text(b, x + 18, y + 34 + (26 - ch) / 2, pal::BLACK, pal::PAPER, &t.chars().skip(skip).collect::<String>());
            ui.text(b, x + 14, y + 72, pal::SHADE, pal::FACE, "Enter keeps it, Esc doesn't.");
        }
        if let Some(c) = &self.choose {
            ui.fill(b, pal::FACE, 0, 0, w, h);
            c.draw(ui, b);
        }
        let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
    }
}
