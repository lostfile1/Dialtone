//! dtchat - the chat. It joins worlds by itself, only to talk, or shows what
//! is said where the world browser is. Each world is a tab.

mod clubs;
mod own;

use dtnet::talk::{self, FromChat, ToChat};
use dtui::{pal, Clip, Key, Res, Ui};
use own::Own;
use proto::*;
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const LOG_MAX: usize = 1000;
const TYPED_MAX: usize = 900;
const BAR: i32 = 32;

/// Where a tab's words come from.
enum From {
    /// a world browser: which, and its window
    Browser(u32, Window),
    Own(Box<Own>),
    /// on the way there
    Coming,
    Lost,
}

struct Tab {
    name: String,
    key: String,
    addr: String,
    from: From,
    /// what that world speaks, by the world browser
    ver: u32,
    log: Vec<(u32, String)>,
    /// names and keys
    people: Vec<(String, String)>,
    /// something was said while another tab was in front
    news: bool,
    typed: String,
    /// lines scrolled back from the newest
    back: usize,
    /// we heard what was said here ourselves
    heard: bool,
    chans: Vec<Room>,
    /// the channel in front, or what is said nearby
    chan: Option<String>,
    /// how far each was read
    read: BTreeMap<String, u64>,
    /// we may take back what others said
    tidy: bool,
    /// the clubs there, once we have asked, and whether we may start one
    clubs: Option<(Vec<proto::clubs::Card>, bool)>,
    /// what the world last answered
    answer: String,
}
/// A channel here.
struct Room {
    is: Chan,
    rows: Vec<Row>,
    asked: bool,
    back: usize,
}
enum Row {
    Word(Word),
    /// an answer from the world to something typed here
    Note(u32, String),
}
impl Tab {
    fn new(name: String, key: String, addr: String, from: From) -> Tab {
        Tab { name, key, addr, from, ver: 0, log: vec![], people: vec![], news: false, typed: String::new(), back: 0, heard: false, chans: vec![], chan: None, read: BTreeMap::new(), tidy: false, clubs: None, answer: String::new() }
    }
    fn say(&mut self, col: u32, text: String) {
        let text = match text.strip_prefix(talk::EARLIER) {
            Some(_) if self.heard => return,
            Some(t) => t.to_string(),
            None => text,
        };
        // answers are wanted where the question was
        if col != pal::BLACK && col != pal::SHADE {
            self.answer = text.clone();
            if let Some(r) = self.room() {
                r.rows.push(Row::Note(col, text.clone()));
            }
        }
        self.log.push((col, text));
        if self.log.len() > LOG_MAX {
            self.log.drain(0..200);
        }
        self.news = true;
    }
    fn room(&mut self) -> Option<&mut Room> {
        let c = self.chan.as_ref()?;
        self.chans.iter_mut().find(|r| r.is.name == *c)
    }
    /// Lines there that were not read yet.
    fn unread(&self, r: &Room) -> bool {
        self.chan.as_ref() != Some(&r.is.name) && r.is.last > self.read.get(&r.is.name).copied().unwrap_or(0)
    }
    fn speaks(&self) -> u32 {
        if let From::Own(o) = &self.from { o.ver } else { self.ver }
    }
    fn send(&mut self, browsers: &mut HashMap<u32, UnixStream>, m: C2S) {
        match &mut self.from {
            From::Own(o) => o.send(&m),
            From::Browser(n, _) => {
                if let Some(s) = browsers.get_mut(n) {
                    let _ = talk::send(s, &FromChat::Passed { m });
                }
            }
            _ => {}
        }
    }
    /// A channel is in front: get what was said there, and note it as read.
    fn look(&mut self, browsers: &mut HashMap<u32, UnixStream>) {
        let key = self.key.clone();
        let Some(r) = self.room() else {
            self.chan = None;
            return;
        };
        let (name, last, ask) = (r.is.name.clone(), r.is.last, !r.asked);
        r.asked = true;
        if self.read.get(&name).is_none_or(|n| *n < last) {
            self.read.insert(name.clone(), last);
            talk::mark_read(&key, &name, last);
        }
        if ask {
            self.send(browsers, C2S::Read { channel: name });
        }
    }
}

enum News {
    Browser(u32, UnixStream),
    Said(u32, ToChat),
    BrowserGone(u32),
    Joined(String, Result<(Own, String), String>),
}

struct App {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    ident: Arc<Identity>,
    tabs: Vec<Tab>,
    at: usize,
    browsers: HashMap<u32, UnixStream>,
    ignored: BTreeMap<String, String>,
    /// choosing a world to join: the list, which one, and an address typed
    pick: Option<(Vec<(String, String)>, usize, String)>,
    clip: Clip,
    tx: Sender<News>,
    title: String,
    /// when we came up, until we are shown: a world browser that called us
    /// says where it is, and we go beside it
    fresh: Option<Instant>,
    taker: dtui::drag::Taker,
    /// where people's names are: x, y, width, key and name
    /// where a click means a line, and the one a mark is chosen for
    spots: Vec<Spot>,
    marking: Option<u64>,
    faces: Vec<(i32, i32, i32, String, String)>,
    /// the clubs are shown instead of what is said
    club: Option<clubs::View>,
}

/// Wait for world browsers to call.
fn listen(l: UnixListener, tx: Sender<News>) {
    std::thread::spawn(move || {
        for (n, s) in l.incoming().flatten().enumerate() {
            let n = n as u32;
            let Ok(rd) = s.try_clone() else { continue };
            let _ = s.set_write_timeout(Some(Duration::from_millis(300)));
            if tx.send(News::Browser(n, s)).is_err() {
                return;
            }
            let tx = tx.clone();
            std::thread::spawn(move || {
                for l in BufReader::new(rd).lines().map_while(Result::ok) {
                    if let Ok(m) = serde_json::from_str(&l) {
                        let _ = tx.send(News::Said(n, m));
                    }
                }
                let _ = tx.send(News::BrowserGone(n));
            });
        }
    });
}

fn main() -> Res<()> {
    let start = std::env::args().nth(1);
    if start.as_deref().is_some_and(|a| a.starts_with('-')) {
        eprintln!("usage: dtchat [HOST[:PORT][/KEY]]");
        std::process::exit(2);
    }
    let path = talk::socket();
    // one is enough: the one that is open comes to the front
    if let Ok(mut s) = UnixStream::connect(&path) {
        talk::send(&mut s, &ToChat::Raise { typed: start.map(|a| format!("/join {a}")) })?;
        return Ok(());
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let _ = std::fs::remove_file(&path);
    let l = UnixListener::bind(&path)?;
    let _ = std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600));
    let (tx, rx) = channel();
    listen(l, tx.clone());

    let ui = Ui::new()?;
    let (w, h) = (460, 440);
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY | EventMask::FOCUS_CHANGE;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Chat");
    ui.limits(win, (440, 300), None);
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let ident = Arc::new(dtnet::identity()?);
    let taker = dtui::drag::Taker::new(&ui, win);
    let mut a = App { ui, win, buf, w, h, ident, tabs: vec![], at: 0, browsers: HashMap::new(), ignored: talk::ignored(), pick: None, clip: Clip::default(), tx, title: String::new(), fresh: Some(Instant::now()), taker, faces: vec![], spots: vec![], marking: None, club: None };
    let asked = start.is_some();
    if let Some(s) = start {
        a.join(&s);
    }
    let began = Instant::now();
    let mut pinged = Instant::now();
    let mut dirty = true;
    let done = |path: &std::path::Path| {
        let _ = std::fs::remove_file(path);
        Ok(())
    };
    loop {
        while let Some(ev) = a.ui.conn.poll_for_event()? {
            dirty |= a.ui.settings_changed(&ev);
            match ev {
                Event::KeyPress(e) => {
                    let st = u16::from(e.state);
                    a.key(keys.lookup(e.detail, st), st & 4 != 0, st & 1 != 0, e.time);
                    dirty = true;
                }
                Event::ButtonPress(e) => {
                    a.press(e.event_x as i32, e.event_y as i32, e.detail);
                    dirty = true;
                }
                Event::SelectionNotify(e) => {
                    if let Some((x, y, files)) = a.taker.landed(&a.ui, win, &e) {
                        a.give(x, y, files);
                        dirty = true;
                        continue;
                    }
                    if let Some(t) = Clip::answer(&a.ui, &e) {
                        let t: String = t.trim().chars().map(|c| if c.is_control() { ' ' } else { c }).take(800).collect();
                        a.type_on(&t);
                    }
                    dirty = true;
                }
                Event::SelectionRequest(e) => a.clip.lend(&a.ui, &e),
                Event::ConfigureNotify(e) if (e.width as i32, e.height as i32) != (a.w, a.h) => {
                    (a.w, a.h) = (e.width as i32, e.height as i32);
                    a.ui.fit_buffer(&mut a.buf, a.win, e.width as i32, e.height as i32)?;
                    dirty = true;
                }
                Event::Expose(_) => dirty = true,
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => return done(&path),
                Event::ClientMessage(e) => {
                    let (faces, h) = (&a.faces, a.ui.ch as i32 + 2);
                    dirty |= a.taker.message(&a.ui, win, &e, |x, y| face_at(faces, h, x, y).is_some());
                }
                _ => {}
            }
        }
        dirty |= a.hear(&rx);
        dirty |= a.pump();
        if a.fresh.is_some_and(|t| t.elapsed() > Duration::from_millis(350) || !a.tabs.is_empty()) {
            a.fresh = None;
            a.ui.conn.map_window(win)?;
        }
        // nothing to show, and no world browser that has something
        if a.tabs.is_empty() && a.pick.is_none() && !asked && began.elapsed() > Duration::from_millis(900) {
            a.choose_world();
            dirty = true;
        }
        if pinged.elapsed() > Duration::from_secs(120) {
            pinged = Instant::now();
            for t in &mut a.tabs {
                if let From::Own(o) = &mut t.from {
                    o.send(&C2S::Ping);
                }
            }
        }
        if dirty {
            a.draw();
            a.ui.flush();
            dirty = false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

impl App {
    /// Files let go on someone's name are for them.
    fn give(&mut self, x: i32, y: i32, files: Vec<std::path::PathBuf>) {
        let Some((key, name)) = face_at(&self.faces, self.ui.ch as i32 + 2, x, y).map(|i| (self.faces[i].3.clone(), self.faces[i].4.clone())) else { return };
        let Some(t) = self.tabs.get(self.at).filter(|_| !files.is_empty()) else { return };
        dtui::drag::errand(&["--give", &t.addr, &key, &name], &files);
        self.say(pal::SHADE, format!("Giving {} to {name}...", if files.len() == 1 { "a file".into() } else { format!("{} files", files.len()) }));
    }

    // ---- worlds ----
    fn choose_world(&mut self) {
        let last = self.tabs.get(self.at).map(|t| t.addr.clone()).or_else(|| dtui::setting("chatworld"));
        let v = dtnet::bookmarks();
        let i = v.iter().position(|b| Some(&b.0) == last.as_ref()).unwrap_or(0);
        self.pick = Some((v, i, String::new()));
    }
    fn join(&mut self, typed: &str) {
        let (world, _) = dtnet::split_place(typed.trim());
        let (addr, key) = dtnet::parse_addr(&world);
        self.pick = None;
        if let Some(i) = self.tabs.iter().position(|t| t.addr == addr) {
            self.at = i;
            if !matches!(self.tabs[i].from, From::Lost) {
                return;
            }
        } else {
            let name = dtnet::bookmarks().into_iter().find(|b| b.0 == addr).map_or_else(|| dtnet::short_addr(&addr), |b| b.1);
            self.tabs.push(Tab::new(name, String::new(), addr.clone(), From::Coming));
            self.at = self.tabs.len() - 1;
        }
        dtui::set_setting("chatworld", &addr);
        self.call(self.at, key);
    }
    fn call(&mut self, i: usize, key: Option<String>) {
        let t = &mut self.tabs[i];
        t.from = From::Coming;
        let (tx, id, addr) = (self.tx.clone(), self.ident.clone(), t.addr.clone());
        std::thread::spawn(move || {
            let r = own::join(&addr, key.as_deref(), &id);
            let _ = tx.send(News::Joined(addr, r));
        });
    }
    fn close(&mut self, i: usize) {
        if i < self.tabs.len() {
            self.tabs.remove(i);
            self.at = if self.at > i { self.at - 1 } else { self.at.min(self.tabs.len().saturating_sub(1)) };
            if self.tabs.is_empty() {
                self.choose_world();
            }
        }
    }
    fn front(&mut self, i: usize) {
        self.at = i;
        self.pick = None;
        if let Some(t) = self.tabs.get_mut(i) {
            t.look(&mut self.browsers);
        }
        if self.club.is_some() {
            self.open_clubs();
        }
    }

    /// Next to the world if there is room, and as tall.
    fn stand_beside(&self, win: Window) {
        let ui = &self.ui;
        let at = ui.conn.translate_coordinates(win, ui.root, 0, 0).ok().and_then(|c| c.reply().ok());
        let size = ui.conn.get_geometry(win).ok().and_then(|c| c.reply().ok());
        let (Some(at), Some(size)) = (at, size) else { return };
        let (wx, wy, ww, wh) = (at.dst_x as i32, at.dst_y as i32, size.width as i32, size.height as i32);
        let on = ui.free(ui.screen_at(wx + ww / 2, wy + wh / 2));
        let x = wx + ww + 8;
        let room = on.right() - x - 12;
        let (x, w) = if room >= 280 { (x, room.min(460)) } else { ((on.right() - 352).max(on.x + 1), 340) };
        let y = (wy - 28).clamp(on.y + 1, (on.bottom() - 200).max(on.y + 1));
        let h = wh.min(on.bottom() - y - 36).max(160);
        let _ = ui.conn.configure_window(self.win, &ConfigureWindowAux::new().x(x).y(y).width(w as u32).height(h as u32));
    }

    // ---- what comes in ----
    fn hear(&mut self, rx: &Receiver<News>) -> bool {
        let mut any = false;
        while let Ok(n) = rx.try_recv() {
            any = true;
            match n {
                News::Browser(n, mut s) => {
                    let _ = talk::send(&mut s, &FromChat::Here { win: self.win });
                    self.browsers.insert(n, s);
                }
                News::Said(n, m) => self.from_browser(n, m),
                News::BrowserGone(n) => {
                    self.browsers.remove(&n);
                    self.stay(n);
                }
                News::Joined(addr, r) => {
                    // a tab that a world browser took over, or that was closed
                    let Some(i) = self.tabs.iter().position(|t| t.addr == addr && matches!(t.from, From::Coming)) else { continue };
                    match r {
                        Ok((o, name)) => {
                            if let Some(j) = self.tabs.iter().position(|t| matches!(t.from, From::Browser(..)) && t.key == o.world_key) {
                                self.tabs.remove(i);
                                self.at = if j > i { j - 1 } else { j };
                                continue;
                            }
                            let t = &mut self.tabs[i];
                            t.heard = t.key == o.world_key;
                            (t.name, t.key, t.people) = (name, o.world_key.clone(), talk::here(o.players.values()));
                            t.say(pal::TITLE, format!("You are in the chat of {}. You hear what is said outside there.", t.name));
                            t.from = From::Own(Box::new(o));
                            t.chans.clear();
                    t.clubs = None;
                            t.read = talk::read_marks(&t.key);
                            self.keep_world(i);
                        }
                        Err(e) => {
                            let t = &mut self.tabs[i];
                            t.from = From::Lost;
                            t.people.clear();
                            t.say(pal::HOT, format!("Could not get to {}: {e}. Enter tries again.", t.name).replace("..", "."));
                        }
                    }
                }
            }
        }
        any
    }
    /// A world we got to belongs in the list.
    fn keep_world(&self, i: usize) {
        let t = &self.tabs[i];
        dtnet::change_bookmarks(|b| match b.iter_mut().find(|b| b.0 == t.addr) {
            Some(x) => x.1 = t.name.clone(),
            None => b.push((t.addr.clone(), t.name.clone())),
        });
    }
    fn tab_of(&self, n: u32) -> Option<usize> {
        self.tabs.iter().position(|t| matches!(t.from, From::Browser(m, _) if m == n))
    }
    /// The world browser has left: go on by ourselves.
    fn stay(&mut self, n: u32) {
        if let Some(i) = self.tab_of(n) {
            self.tabs[i].say(pal::SHADE, "The world is closed. You are still in its chat.".into());
            self.call(i, None);
        }
    }

    fn from_browser(&mut self, n: u32, m: ToChat) {
        match m {
            ToChat::World { name, key, addr, win, ver } => {
                if self.fresh.is_some() {
                    self.stand_beside(win);
                }
                let from = From::Browser(n, win);
                // it moved on to another world, or we were there already
                let i = self.tab_of(n).or_else(|| self.tabs.iter().position(|t| t.key == key || t.addr == addr));
                match i {
                    Some(i) => {
                        // two tabs for one world: the other one goes
                        if let Some(j) = self.tabs.iter().position(|t| t.key == key && !key.is_empty()).filter(|j| *j != i) {
                            self.tabs.remove(j);
                            let i = if j < i { i - 1 } else { i };
                            self.at = i;
                            let t = &mut self.tabs[i];
                            t.heard = t.key == key;
                            (t.name, t.key, t.addr, t.from) = (name, key, addr, from);
                        } else {
                            let t = &mut self.tabs[i];
                            t.heard = t.key == key;
                            (t.name, t.key, t.addr, t.from) = (name, key, addr, from);
                        }
                    }
                    None => {
                        self.tabs.push(Tab::new(name, key, addr, from));
                        self.at = self.tabs.len() - 1;
                    }
                }
                self.pick = None;
                if let Some(i) = self.tab_of(n) {
                    let t = &mut self.tabs[i];
                    t.ver = ver;
                    t.chans.clear();
                    t.clubs = None;
                    t.read = talk::read_marks(&t.key);
                    dtui::set_setting("chatworld", &t.addr);
                    t.send(&mut self.browsers, C2S::Channels);
                }
            }
            ToChat::Gone => self.stay(n),
            ToChat::People { names, keys } => {
                if let Some(i) = self.tab_of(n) {
                    self.tabs[i].people = names.into_iter().zip(keys.into_iter().chain(std::iter::repeat(String::new()))).collect();
                }
            }
            ToChat::Lines { lines } => {
                if let Some(i) = self.tab_of(n) {
                    for (c, l) in lines {
                        self.tabs[i].say(c, l);
                    }
                }
            }
            ToChat::Passed { m } => {
                if let Some(i) = self.tab_of(n) {
                    self.channel_msg(i, m);
                }
            }
            ToChat::Raise { typed } => {
                let ev = ClientMessageEvent::new(32, self.win, self.ui.atom("_NET_ACTIVE_WINDOW"), [1, x11rb::CURRENT_TIME, 0, 0, 0]);
                let _ = self.ui.conn.send_event(false, self.ui.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
                if let Some(i) = self.tab_of(n) {
                    self.front(i);
                }
                match typed {
                    Some(t) if t.starts_with("/join ") => self.join(&t[6..]),
                    Some(t) => {
                        if let Some(tab) = self.tabs.get_mut(self.at) {
                            tab.typed = t.chars().take(TYPED_MAX).collect();
                        }
                    }
                    None => {}
                }
            }
        }
    }

    /// What our own connections say.
    fn pump(&mut self) -> bool {
        let mut any = false;
        for i in 0..self.tabs.len() {
            let mut msgs = vec![];
            if let From::Own(o) = &self.tabs[i].from {
                while let Ok(m) = o.rx.try_recv() {
                    msgs.push(m);
                    if msgs.len() > 300 {
                        break;
                    }
                }
            }
            for m in msgs {
                any = true;
                match m {
                    Some(m) => self.take_in(i, m),
                    None => {
                        let t = &mut self.tabs[i];
                        t.from = From::Lost;
                        t.people.clear();
                        t.say(pal::HOT, "The connection to this world was lost. Enter tries again.".into());
                        break;
                    }
                }
            }
        }
        // what is in front has been seen
        if let Some(t) = self.tabs.get_mut(self.at).filter(|_| self.pick.is_none()) {
            t.news = false;
        }
        any
    }
    fn channel_msg(&mut self, i: usize, m: S2C) {
        let me = self.ident.public_hex();
        let front = i == self.at && self.pick.is_none();
        let t = &mut self.tabs[i];
        let mut tell = None;
        match m {
            S2C::Channels { list, tidy } => {
                t.tidy = tidy;
                let mut old = std::mem::take(&mut t.chans);
                t.chans = list.into_iter().take(40).map(|mut c| {
                    (c.name, c.topic) = (clean_text(&c.name, 16), clean_text(&c.topic, 200));
                    match old.iter().position(|o| o.is.name == c.name).map(|i| old.remove(i)) {
                        Some(o) => Room { is: c, ..o },
                        None => Room { is: c, rows: vec![], asked: false, back: 0 },
                    }
                }).collect();
            }
            S2C::Clubs { list, start } => {
                t.clubs = Some((clubs::honest(list), start));
                return;
            }
            S2C::Heard { channel, lines } => {
                if let Some(r) = t.chans.iter_mut().find(|r| r.is.name == channel) {
                    r.rows = lines.into_iter().map(Row::Word).collect();
                }
            }
            S2C::Word { channel, line } => {
                let Some(r) = t.chans.iter_mut().find(|r| r.is.name == channel) else { return };
                r.is.last = r.is.last.max(line.n);
                if self.ignored.contains_key(&line.key) {
                    return;
                }
                if line.key != me && matches!(t.from, From::Own(_)) && talk::names(&line.text, &dtnet::nick()) {
                    tell = Some((format!("{} mentioned you in #{channel}", talk::said_by(&line.from, &line.key)), clean_text(&line.text, 200)));
                }
                if r.back > 0 {
                    r.back += 1;
                }
                r.rows.push(Row::Word(line));
                if r.rows.len() > 400 {
                    r.rows.drain(..100);
                }
                t.news = true;
            }
            S2C::Unsaid { channel, ns } => {
                if let Some(r) = t.chans.iter_mut().find(|r| r.is.name == channel) {
                    r.rows.retain(|r| !matches!(r, Row::Word(w) if ns.contains(&w.n)));
                }
            }
            S2C::Marked { channel, n, marks } => {
                if let Some(w) = t.chans.iter_mut().find(|r| r.is.name == channel).and_then(|r| r.rows.iter_mut().find_map(|r| if let Row::Word(w) = r { (w.n == n).then_some(w) } else { None })) {
                    w.marks = marks;
                }
            }
            S2C::PhoneCode { code } => {
                let (_, a) = dtnet::split_addr(&t.addr);
                let a = if a.contains(':') { a.to_string() } else { format!("{a}:{DEFAULT_PORT}") };
                let to = format!("http://{a}/#{}", code.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>());
                self.clip.copy(&self.ui, self.win, to.clone(), x11rb::CURRENT_TIME);
                self.tabs[i].say(pal::TITLE, format!("Within ten minutes, open this on your phone: {to}  It is copied. From then on you are yourself there. What goes over that page is not encrypted."));
                return;
            }
            _ => return,
        }
        if front {
            self.tabs[i].look(&mut self.browsers);
        }
        if let Some((a, b)) = tell.filter(|_| self.ui.active_window() != self.win) {
            self.ui.notify(&a, &b, dtui::Go::Window(self.win));
        }
    }
    /// The one before or after, with what is said nearby as the first.
    fn step_channel(&mut self, by: i32) {
        let Some(t) = self.tabs.get_mut(self.at) else { return };
        let n = t.chans.len() as i32 + 1;
        self.club = None;
        let now = t.chan.as_ref().and_then(|c| t.chans.iter().position(|r| r.is.name == *c)).map_or(0, |i| i as i32 + 1);
        let i = (now + by).rem_euclid(n);
        t.chan = (i > 0).then(|| t.chans[i as usize - 1].is.name.clone());
        t.look(&mut self.browsers);
    }
    /// `/unsay` takes back our last line here, or somebody's.
    fn unsay(&mut self, who: &str) {
        let me = self.ident.public_hex();
        let Some(t) = self.tabs.get_mut(self.at) else { return };
        let tidy = t.tidy;
        let Some(r) = t.room() else { return self.say(pal::HOT, "That works in a channel. What is said nearby can't be taken back.".into()) };
        let who = who.to_lowercase();
        let n = r.rows.iter().rev().find_map(|r| match r { Row::Word(w) if if who.is_empty() { w.key == me } else { w.from.to_lowercase().starts_with(&who) } => Some(w.n), _ => None });
        let channel = r.is.name.clone();
        match n {
            Some(n) if who.is_empty() || tidy => t.send(&mut self.browsers, C2S::Unsay { channel, n }),
            Some(_) => self.say(pal::HOT, "Only those who keep order can take back what others said.".into()),
            None => self.say(pal::HOT, "There is no such line here.".into()),
        }
    }

    fn take_in(&mut self, i: usize, m: S2C) {
        if matches!(m, S2C::Channels { .. } | S2C::Clubs { .. } | S2C::Heard { .. } | S2C::Word { .. } | S2C::Unsaid { .. } | S2C::Marked { .. } | S2C::PhoneCode { .. }) {
            return self.channel_msg(i, m);
        }
        let mut tell = None;
        let mut past: Vec<String> = vec![];
        let me = self.ident.public_hex();
        let t = &mut self.tabs[i];
        let From::Own(o) = &mut t.from else { return };
        let line = match m {
            S2C::Join { player } => {
                let p = talk::honest(player);
                let l = (p.key != me).then(|| (pal::SHADE, format!("{} {}", p.name, if p.away { "is in the chat." } else { "arrived." })));
                o.players.insert(p.id, p);
                l
            }
            S2C::Leave { id } if id != o.you => o.players.remove(&id).filter(|p| p.key != me).map(|p| (pal::SHADE, format!("{} left{}.", p.name, if p.away { " the chat" } else { "" }))),
            S2C::Room { players, .. } => {
                o.players = players.into_iter().map(|p| (p.id, talk::honest(p))).collect();
                None
            }
            S2C::Badge { id, badge } => {
                if let Some(p) = o.players.get_mut(&id) {
                    p.badge = badge;
                    *p = talk::honest(p.clone());
                }
                None
            }
            S2C::Chat { from, .. } if o.players.values().any(|p| p.name == from && self.ignored.contains_key(&p.key)) => None,
            S2C::Chat { from, text, badge } => {
                let (from, text) = (clean_text(&from, 30), clean_text(&text, 200));
                let mine = o.players.get(&o.you).is_some_and(|p| p.name == from);
                if !mine && talk::names(&text, &dtnet::nick()) {
                    tell = Some((format!("{from} mentioned you"), text.clone()));
                }
                Some((pal::BLACK, talk::with_badge(badge.as_ref(), format!("<{from}> {text}"))))
            }
            S2C::Whisper { from_key, .. } if self.ignored.contains_key(&from_key) => None,
            S2C::Whisper { from_key, from_name, data } => {
                let name = dtnet::true_name(&from_name, &from_key);
                Some(match pm_open(&self.ident, &from_key, &data) {
                    Some((at, text)) => {
                        let age = now().saturating_sub(at);
                        let late = if age > 600 { format!(" (written {} min ago)", age / 60) } else { String::new() };
                        tell = Some((format!("Message from {name}"), clean_text(&text, 200)));
                        let l = format!("[from {name}]{late} {}", clean_text(&text, 1000));
                        o.last_from = Some((from_key, name));
                        (pal::HOT, l)
                    }
                    None => (pal::HOT, format!("A private message claiming to be from {name} did not check out, so it was ignored.")),
                })
            }
            S2C::Ring { home, name, .. } => {
                let name = clean_text(&name, 30);
                tell = Some((format!("{name} is at your door"), format!("At {}. /letin lets them in.", clean_text(&home, 40))));
                Some((pal::HOT, format!("{name} rings at {}. /letin {name} lets them in.", clean_text(&home, 40))))
            }
            S2C::Soon { text, .. } => Some((pal::TITLE, format!("Beginning soon, or now: {}", clean_text(&text, 200)))),
            S2C::Past { lines } => {
                past = lines.iter().rev().take(50).rev().filter(|l| !self.ignored.contains_key(&l.key)).map(talk::earlier).collect();
                None
            }
            S2C::Given { by, name, id, meta } => talk::given(&self.ident, &by, &name, &id, &meta).map(|(a, b)| {
                self.ui.notify_shared(&a, &format!("{b} Click to see it."), &t.addr);
                (pal::TITLE, format!("{b} It is in Storage, under Shared with me."))
            }),
            S2C::Info { text } => Some((pal::TITLE, clean_text(&text, 1000))),
            S2C::Error { text } => Some((pal::HOT, clean_text(&text, 400))),
            _ => None,
        };
        t.people = talk::here(o.players.values());
        past.into_iter().for_each(|l| t.say(pal::SHADE, l));
        if let Some((c, l)) = line {
            t.say(c, l);
        }
        if let Some((a, b)) = tell.filter(|_| self.ui.active_window() != self.win) {
            self.ui.notify(&a, &b, dtui::Go::Window(self.win));
        }
    }

    // ---- what the user says ----
    fn enter(&mut self) {
        let Some(t) = self.tabs.get_mut(self.at) else { return };
        t.back = 0;
        if matches!(t.from, From::Lost) {
            let at = self.at;
            return self.call(at, None);
        }
        if t.typed.trim().is_empty() || matches!(t.from, From::Coming) {
            return;
        }
        let line = std::mem::take(&mut t.typed);
        if let Some(a) = line.trim().strip_prefix("/join ") {
            return self.join(&a.to_string());
        }
        if line.trim() == "/unsay" || line.trim().starts_with("/unsay ") {
            return self.unsay(line.trim()[6..].trim());
        }
        if !line.starts_with('/') {
            if let Some(r) = t.room() {
                r.back = 0;
                let channel = r.is.name.clone();
                if !r.is.write {
                    t.typed = line;
                    return self.say(pal::HOT, format!("You can read #{channel}, but not write there."));
                }
                return t.send(&mut self.browsers, C2S::Say { channel, text: line });
            }
        }
        match &t.from {
            From::Browser(n, _) => {
                if let Some(s) = self.browsers.get_mut(n) {
                    let _ = talk::send(s, &FromChat::Line { text: line });
                }
            }
            _ => self.run(line.trim()),
        }
    }
    fn say(&mut self, col: u32, text: String) {
        if let Some(t) = self.tabs.get_mut(self.at) {
            t.say(col, text);
        }
    }
    /// Someone here by the start of their name, or a friend.
    fn person(&self, pat: &str) -> Result<(String, String), String> {
        let pat = pat.to_lowercase();
        let mut hits: Vec<(String, String)> = vec![];
        if let Some(From::Own(o)) = self.tabs.get(self.at).map(|t| &t.from) {
            hits.extend(o.players.values().map(|p| (p.key.clone(), p.name.clone())));
        }
        hits.extend(dtnet::friends().into_iter().map(|f| (f.key, f.name)));
        let me = self.ident.public_hex();
        hits.retain(|(k, n)| !pat.is_empty() && *k != me && n.to_lowercase().starts_with(&pat));
        hits.sort();
        hits.dedup_by(|a, b| a.0 == b.0);
        match hits.len() {
            1 => Ok(hits.remove(0)),
            0 => Err(format!("No friend, and nobody here, is called \"{pat}\".")),
            _ => Err(format!("Several people match \"{pat}\"; add the #key part.")),
        }
    }
    fn send(&mut self, m: C2S) {
        if let Some(From::Own(o)) = self.tabs.get_mut(self.at).map(|t| &mut t.from) {
            o.send(&m);
        }
    }
    fn whisper(&mut self, (key, name): (String, String), text: &str) {
        match pm_seal(&self.ident, &key, text) {
            Some(data) => {
                self.send(C2S::Whisper { to_key: key, data });
                self.say(pal::HOT, format!("[to {name}] {text}"));
            }
            None => self.say(pal::HOT, "That person's key is not usable.".into()),
        }
    }
    /// What needs our key or our files is done here; the rest goes to the
    /// world as it is.
    fn run(&mut self, line: &str) {
        let mut p = line.splitn(3, ' ');
        let (verb, a, b) = (p.next().unwrap_or(""), p.next().unwrap_or("").to_string(), p.next().unwrap_or("").trim().to_string());
        let who = |app: &App| app.person(&a);
        let r = match verb {
            "/msg" if !b.is_empty() => who(self).map(|w| self.whisper(w, &b)),
            "/r" if !a.is_empty() => {
                let last = match self.tabs.get(self.at).map(|t| &t.from) { Some(From::Own(o)) => o.last_from.clone(), _ => None };
                last.ok_or_else(|| "Nobody has written to you yet.".to_string()).map(|w| self.whisper(w, format!("{a} {b}").trim()))
            }
            "/mail" if !b.is_empty() => who(self).and_then(|(key, name)| {
                let data = pm_seal(&self.ident, &key, &b).ok_or("That person's key is not usable.")?;
                self.send(C2S::MailSend { to_key: key.clone(), data });
                let world = self.tabs[self.at].name.clone();
                let _ = dtnet::change_letters(|all| all.push(dtnet::Letter { key, name, text: b.clone(), time: now(), world, sent: true, read: true }));
                Ok(())
            }),
            "/msg" | "/mail" => Err(format!("Usage: {verb} NAME TEXT")),
            "/r" => Err("Usage: /r TEXT - answers the last private message.".into()),
            "/friend" => who(self).map(|(key, name)| {
                let mut new = false;
                dtnet::change_friends(|v| if v.iter().all(|f| f.key != key) {
                    v.push(dtnet::Friend { key, name: name.clone() });
                    new = true;
                });
                if !new {
                    return self.say(pal::TITLE, format!("{name} is already a friend."));
                }
                dtnet::store::friends_changed();
                self.say(pal::TITLE, format!("{name} is now a friend. They are not told."));
            }),
            "/ignore" if a.is_empty() => {
                self.ignored = talk::ignored();
                let l: Vec<&str> = self.ignored.values().map(String::as_str).collect();
                let t = if l.is_empty() { "You ignore nobody. /ignore NAME does.".into() } else { format!("Ignored: {}", l.join(", ")) };
                self.say(pal::TITLE, t);
                Ok(())
            }
            "/ignore" => {
                self.ignored = talk::ignored();
                let old: Vec<(String, String)> = self.ignored.iter().filter(|(_, n)| n.to_lowercase().starts_with(&a.to_lowercase())).map(|(k, n)| (k.clone(), n.clone())).collect();
                match &old[..] { [one] => Ok(one.clone()), _ => who(self) }.map(|(key, name)| {
                    let on;
                    (on, self.ignored) = talk::ignore(&key, &name);
                    self.say(pal::TITLE, if on { format!("You won't see {name} any more, in any world. /ignore again undoes it.") } else { format!("You can see {name} again.") });
                })
            }
            "/invite" => {
                let t = &self.tabs[self.at];
                let to = if dtnet::split_addr(&t.addr).0.is_some() { t.addr.clone() } else { format!("{}/{}", t.addr, t.key) };
                self.clip.copy(&self.ui, self.win, to.clone(), x11rb::CURRENT_TIME);
                self.say(pal::TITLE, format!("Copied: {to}  Send it to someone; they paste it at \"Go to address\" in the World Browser."));
                Ok(())
            }
            "/send" if !b.is_empty() => who(self).map(|(key, name)| {
                let p = b.strip_prefix("~/").map(|r| dtnet::home().join(r)).unwrap_or_else(|| b.clone().into());
                dtui::drag::errand(&["--give", &self.tabs[self.at].addr, &key, &name], &[p]);
            }),
            "/send" => Err("Usage: /send NAME FILE - or drag a file onto their name.".into()),
            "/portal" | "/wear" | "/page" | "/accept" | "/decline" => Err("For that, go into the world with the World Browser.".into()),
            _ => {
                self.send(C2S::Chat { text: line.to_string() });
                Ok(())
            }
        };
        if let Err(e) = r {
            self.say(pal::HOT, e);
        }
    }

    // ---- keys and mouse ----
    fn type_on(&mut self, s: &str) {
        let (t, most) = match (&mut self.pick, self.tabs.get_mut(self.at)) {
            (Some(p), _) => (&mut p.2, 200),
            (None, Some(t)) => (&mut t.typed, TYPED_MAX),
            _ => return,
        };
        let room = most - t.chars().count().min(most);
        t.extend(s.chars().take(room));
    }
    fn scroll(&mut self, by: i32) {
        if let Some(t) = self.tabs.get_mut(self.at) {
            if let Some(r) = t.room() {
                r.back = (r.back as i32 + by).max(0) as usize;
                return;
            }
            t.back = (t.back as i32 + by).max(0) as usize;
        }
    }
    fn key(&mut self, k: Key, ctrl: bool, shift: bool, time: u32) {
        if self.pick.is_none() && self.club.is_some() && self.club_key(&k, ctrl) {
            return;
        }
        match k {
            Key::Char('v' | 'V') if ctrl => return Clip::ask(&self.ui, self.win, time),
            Key::Char('w' | 'W') if ctrl => return self.close(self.at),
            Key::Char('t' | 'T') if ctrl => return self.choose_world(),
            Key::Tab if self.tabs.len() > 1 => {
                let n = self.tabs.len();
                return self.front((self.at + if shift { n - 1 } else { 1 }) % n);
            }
            Key::Char(c) if !ctrl => return self.type_on(&c.to_string()),
            _ => {}
        }
        if let Some((v, i, typed)) = &mut self.pick {
            match k {
                Key::Up => *i = i.saturating_sub(1),
                Key::Down => *i = (*i + 1).min(v.len().saturating_sub(1)),
                Key::Backspace => {
                    typed.pop();
                }
                Key::Enter => {
                    let to = if typed.trim().is_empty() { v.get(*i).map(|b| b.0.clone()) } else { Some(typed.clone()) };
                    if let Some(a) = to {
                        self.join(&a);
                    }
                }
                Key::Escape if !self.tabs.is_empty() => self.pick = None,
                _ => {}
            }
            return;
        }
        match k {
            Key::Backspace => {
                if let Some(t) = self.tabs.get_mut(self.at) {
                    t.typed.pop();
                }
            }
            Key::Escape if self.marking.is_some() => self.marking = None,
            Key::Enter => self.enter(),
            // back to walking about
            Key::Escape => {
                if let Some(From::Browser(_, win)) = self.tabs.get(self.at).map(|t| &t.from) {
                    let ev = ClientMessageEvent::new(32, *win, self.ui.atom("_NET_ACTIVE_WINDOW"), [1, x11rb::CURRENT_TIME, 0, 0, 0]);
                    let _ = self.ui.conn.send_event(false, self.ui.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
                }
            }
            Key::Up if ctrl => self.step_channel(-1),
            Key::Down if ctrl => self.step_channel(1),
            Key::Up => self.scroll(1),
            Key::Down => self.scroll(-1),
            Key::PageUp => self.scroll(10),
            Key::PageDown => self.scroll(-10),
            _ => {}
        }
    }

    /// Where each tab is: x and width. After them the buttons for more
    /// worlds and for the clubs of the one in front.
    fn bar(&self) -> Vec<(i32, i32)> {
        let more = self.ui.text_w("Worlds...") + 18;
        let clubs = self.ui.text_w("Clubs") + 18;
        let room = self.w - 12 - more - 4 - clubs - 4;
        let most = if self.tabs.is_empty() { 0 } else { room / self.tabs.len() as i32 - 4 };
        let mut x = 6;
        let mut v: Vec<(i32, i32)> = self.tabs.iter().map(|t| {
            let w = (self.ui.text_w(&t.name) + 18 + 20).min(most).max(24);
            x += w + 4;
            (x - w - 4, w)
        }).collect();
        v.push((self.w - 6 - more, more));
        v.push((self.w - 6 - more - 4 - clubs, clubs));
        v
    }
    /// Where each channel is: x, y and width, what is said nearby first. In
    /// as many rows as they take.
    fn chips(&self) -> Vec<(i32, i32, i32)> {
        let Some(t) = self.tabs.get(self.at).filter(|t| !t.chans.is_empty() && self.pick.is_none()) else { return vec![] };
        let (mut x, mut y) = (6, BAR + 2);
        std::iter::once("Nearby".to_string()).chain(t.chans.iter().map(|r| format!("#{}", r.is.name))).map(|n| {
            let w = self.ui.text_w(&n) + 12;
            if x + w > self.w - 6 && x > 6 {
                (x, y) = (6, y + self.ui.ch as i32 + 8);
            }
            x += w + 2;
            (x - w - 2, y, w)
        }).collect()
    }
    /// Where the talk begins, below the tabs and channels.
    fn below(&self) -> i32 {
        self.chips().last().map_or(BAR, |c| c.1 + self.ui.ch as i32 + 6)
    }
    fn press(&mut self, x: i32, y: i32, button: u8) {
        match button {
            4 | 5 if self.club.is_some() => return self.club_wheel(button == 5),
            4 => return self.scroll(3),
            5 => return self.scroll(-3),
            1 | 2 => {}
            3 => {
                self.press_mark(x, y);
                return;
            }
            _ => return,
        }
        if y < BAR {
            let bar = self.bar();
            if let Some(i) = bar.iter().position(|b| x >= b.0 && x < b.0 + b.1) {
                if i == self.tabs.len() {
                    return self.choose_world();
                }
                if i > self.tabs.len() {
                    return self.show_clubs();
                }
                // its cross, at the right
                if button == 2 || x >= bar[i].0 + bar[i].1 - 20 {
                    return self.close(i);
                }
                self.front(i);
            }
            return;
        }
        let ch = self.ui.ch as i32;
        if self.pick.is_none() && self.club.is_some() && y >= self.below() {
            return self.club_press(x, y);
        }
        if let Some(i) = self.chips().iter().position(|c| (c.0..c.0 + c.2).contains(&x) && (c.1..c.1 + ch + 6).contains(&y)) {
            self.club = None;
            let t = &mut self.tabs[self.at];
            t.chan = (i > 0).then(|| t.chans[i - 1].is.name.clone());
            return t.look(&mut self.browsers);
        }
        if self.pick.is_none() && self.press_mark(x, y) {
            return;
        }
        if let Some((v, i, _)) = &mut self.pick {
            let n = (y - self::pick_top(ch)).div_euclid(ch + 8);
            if n >= 0 && (n as usize) < v.len() && y < self.h - 2 * ch - 40 {
                *i = n as usize;
                let a = v[*i].0.clone();
                self.join(&a);
            }
        }
    }

    // ---- looks ----
    fn draw(&mut self) {
        let title = match self.tabs.get(self.at) {
            Some(t) if self.pick.is_none() => format!("{} - Chat", t.name),
            _ => "Chat".into(),
        };
        if title != self.title {
            self.ui.set_title(self.win, &title);
            self.title = title;
        }
        let (ui, b, w, h) = (&self.ui, self.buf, self.w, self.h);
        let (ch, cw) = (ui.ch as i32, ui.cw as i32);
        ui.fill(b, pal::FACE, 0, 0, w, h);
        let bar = self.bar();
        for (i, t) in self.tabs.iter().enumerate() {
            let (x, tw) = bar[i];
            let on = i == self.at && self.pick.is_none();
            ui.bevel(b, x, 4, tw, 25, !on, if on { pal::PAPER } else { pal::FACE });
            let name = dtui::Ui::cut(&t.name, ((tw - 30) / cw).max(1) as usize);
            ui.text(b, x + 7, 4 + (25 - ch) / 2, if t.news && !on { pal::HOT } else { pal::BLACK }, if on { pal::PAPER } else { pal::FACE }, &name);
            ui.text(b, x + tw - 8 - cw, 4 + (25 - ch) / 2, pal::SHADE, if on { pal::PAPER } else { pal::FACE }, "x");
        }
        let more = bar[self.tabs.len()];
        ui.button(b, more.0, 4, more.1, 25, "Worlds...", self.pick.is_some());
        let c = bar[self.tabs.len() + 1];
        ui.button(b, c.0, 4, c.1, 25, "Clubs", self.club.is_some() && self.pick.is_none());
        if self.pick.is_some() {
            self.draw_pick();
        } else if self.club.is_some() {
            self.draw_clubs();
        } else {
            self.draw_talk();
        }
        let _ = self.ui.conn.copy_area(b, self.win, self.ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
    }

    fn draw_pick(&self) {
        let Some((v, sel, typed)) = &self.pick else { return };
        let (ui, b, w, h) = (&self.ui, self.buf, self.w, self.h);
        let ch = ui.ch as i32;
        ui.text(b, 12, BAR + 8, pal::BLACK, pal::FACE, "Whose chat? You can talk there without going in.");
        let top = pick_top(ch);
        let bottom = h - 2 * ch - 40;
        ui.bevel(b, 6, top - 4, w - 12, (bottom - top + 8).max(8), false, pal::PAPER);
        if v.is_empty() {
            ui.text(b, 16, top + 4, pal::SHADE, pal::PAPER, "No worlds yet. Type an address below.");
        }
        for (i, (addr, name)) in v.iter().enumerate().take(((bottom - top) / (ch + 8)).max(0) as usize) {
            let y = top + i as i32 * (ch + 8);
            let (bg, fg) = if i == *sel && typed.is_empty() { (ui.theme.title, 0xffffff) } else { (pal::PAPER, pal::BLACK) };
            ui.fill(b, bg, 9, y, w - 18, ch + 8);
            let at = dtnet::short_addr(addr);
            ui.text(b, 16, y + 4, fg, bg, &dtui::Ui::cut(name, ((w - 60 - ui.text_w(&at)) / ui.cw as i32).max(4) as usize));
            ui.text(b, w - 18 - ui.text_w(&at), y + 4, if bg == pal::PAPER { pal::SHADE } else { fg }, bg, &at);
        }
        let y = bottom + 12;
        ui.text(b, 12, y + 5, pal::BLACK, pal::FACE, "Address:");
        let fx = 12 + ui.text_w("Address: ");
        ui.bevel(b, fx, y, w - fx - 6, ch + 10, false, pal::FIELD);
        let room = ((w - fx - 20) / ui.cw as i32).max(4) as usize;
        let t: Vec<char> = format!("{typed}_").chars().collect();
        ui.text(b, fx + 7, y + 5, pal::BLACK, pal::FIELD, &t[t.len().saturating_sub(room)..].iter().collect::<String>());
        ui.text(b, 12, h - ch - 5, pal::SHADE, pal::FACE, &dtui::hints(&["Enter: join", "Ctrl+V: paste", "Esc: back"], ((w - 24) / ui.cw as i32) as usize));
    }

    fn draw_talk(&mut self) {
        let (b, w, h) = (self.buf, self.w, self.h);
        let (ch, cw) = (self.ui.ch as i32, self.ui.cw as i32);
        let (chips, bar) = (self.chips(), self.below());
        if let Some(t) = self.tabs.get(self.at) {
            for (i, (x, y, cw)) in chips.iter().enumerate() {
                let (name, on, new) = if i == 0 { ("Nearby".to_string(), t.chan.is_none(), false) } else { let r = &t.chans[i - 1]; (format!("#{}", r.is.name), t.chan.as_ref() == Some(&r.is.name), t.unread(r)) };
                let bg = if on { pal::PAPER } else { pal::FACE };
                self.ui.bevel(b, *x, *y, *cw, ch + 6, !on, bg);
                self.ui.text(b, x + 6, y + 3, if new { pal::HOT } else { pal::BLACK }, bg, &name);
            }
        }
        let per = ((w - 28) / cw).max(8) as usize;
        let Some(t) = self.tabs.get_mut(self.at) else {
            self.ui.text(b, 12, BAR + 8, pal::SHADE, pal::FACE, "Looking for a world...");
            return;
        };
        let who = match &t.from {
            From::Coming => format!("Going to {}...", t.name),
            From::Lost => "Not connected.".into(),
            _ => "Here:".into(),
        };
        // names one by one, in two rows at most, so that files can be let go
        // on them
        let mut faces: Vec<(i32, i32, i32, String, String)> = vec![];
        let mut here = vec![(12, bar + 4, who)];
        let mut x = 12 + 6 * cw;
        let mut row = 0;
        for (i, (n, k)) in t.people.iter().enumerate() {
            let more = format!("and {} more", t.people.len() - i);
            let nw = (n.chars().count() as i32 + 1) * cw;
            if x + nw + (row * (more.len() as i32 + 1) * cw) > w - 12 {
                if row == 1 {
                    here.push((x, bar + 4 + ch + 2, more));
                    break;
                }
                (x, row) = (12, 1);
            }
            let y = bar + 4 + row * (ch + 2);
            here.push((x, y, format!("{n}{}", if i + 1 < t.people.len() { "," } else { "" })));
            faces.push((x, y, nw - cw, k.clone(), dtnet::true_name(n.trim_end_matches(" (chat)"), k)));
            x += nw + cw;
        }
        // the line being typed may wrap; show its last three rows
        let typed = dtui::wrap(&format!("{}_", t.typed), per);
        let typed = &typed[typed.len().saturating_sub(3)..];
        let in_h = typed.len() as i32 * (ch + 2) + 8;
        if let Some(r) = t.room() {
            let topic = if r.is.topic.is_empty() { format!("#{}", r.is.name) } else { r.is.topic.clone() };
            let topic = if r.is.write { topic } else { format!("{topic} (only to read)") };
            (faces, here, row) = (vec![], vec![(12, bar + 4, dtui::Ui::cut(&topic, per))], 0);
        }
        let top = bar + 4 + (row + 1) * (ch + 2) + 4;
        let log_h = (h - top - in_h - 14).max(ch + 10);
        let rows = ((log_h - 10) / (ch + 2)).max(1) as usize;
        let mut lines: Vec<Line> = vec![];
        let ignored = &self.ignored;
        let mut back = t.back;
        let said: Vec<(u32, String, Option<Word>)> = match t.room() {
            None => t.log.iter().map(|(c, l)| (*c, l.clone(), None)).collect(),
            Some(r) => {
                back = r.back;
                r.rows.iter().filter_map(|r| match r {
                    Row::Word(w) if ignored.contains_key(&w.key) => None,
                    Row::Word(w) => Some((pal::BLACK, talk::word(w), Some(w.clone()))),
                    Row::Note(c, t) => Some((*c, t.clone(), None)),
                }).collect()
            }
        };
        for (col, text, word) in said {
            let (text, mut badge) = talk::split_badge(&text);
            let n = word.as_ref().map(|w| w.n);
            lines.extend(dtui::wrap(text, per).into_iter().map(|text| Line { col, text, badge: badge.take(), n, marks: vec![] }));
            if let Some(w) = word.filter(|w| !w.marks.is_empty()) {
                lines.push(Line { col, text: String::new(), badge: None, n, marks: w.marks });
            }
        }
        if lines.is_empty() && t.chan.is_some() {
            lines.push(Line { col: pal::SHADE, text: "Nothing was said here yet.".into(), badge: None, n: None, marks: vec![] });
        }
        back = back.min(lines.len().saturating_sub(rows));
        match t.room() {
            Some(r) => r.back = back,
            None => t.back = back,
        }
        let end = lines.len() - back;
        let start = end.saturating_sub(rows);

        let self_people = t.people.clone();
        let me = self.ident.public_hex();
        let ui = &self.ui;
        for (x, y, l) in &here {
            ui.text(b, *x, *y, pal::BLACK, pal::FACE, l);
        }
        ui.bevel(b, 6, top, w - 12, log_h, false, pal::PAPER);
        let mut spots: Vec<Spot> = vec![];
        let mytag = format!("#{}", tag(&me));
        for (i, Line { col, text, badge, n, marks }) in lines[start..end].iter().enumerate() {
            let y = top + 5 + i as i32 * (ch + 2);
            let mut x = 30;
            for (what, by) in marks.iter().take(MARKS.len()).filter(|m| (m.0 as usize) < MARKS.len()) {
                let count = by.len().to_string();
                let cw = 22 + ui.text_w(&count);
                let mine = by.iter().any(|b| b.trim_end_matches(" (bot)").ends_with(&mytag));
                ui.bevel(b, x, y, cw, ch + 1, !mine, if mine { pal::ACCENT } else { pal::FACE });
                draw_mark(ui, b, *what, x + 4, y + (ch - 10) / 2);
                ui.text(b, x + 18, y, pal::BLACK, if mine { pal::ACCENT } else { pal::FACE }, &count);
                spots.push(Spot { x, y, w: cw, n: n.unwrap_or(0), what: Some(*what) });
                x += cw + 5;
            }
            // who that was, while the choice for it is open
            if !marks.is_empty() && self.marking.is_some_and(|m| Some(m) == *n) {
                let who: Vec<String> = marks.iter().flat_map(|m| m.1.iter()).map(|w| clean_text(w.split('#').next().unwrap_or(""), 20)).collect();
                ui.text(b, x + 4, y, pal::SHADE, pal::PAPER, &dtui::Ui::cut(&who.join(", "), ((w - x - 24) / cw).max(3) as usize));
            }
            if let Some(n) = n.filter(|_| marks.is_empty()) {
                spots.push(Spot { x: 8, y, w: w - 16, n, what: None });
            }
            ui.text(b, 14, y, *col, pal::PAPER, text);
            if let Some((n, col)) = badge {
                ui.text(b, 14, y, *col, pal::PAPER, &text.chars().take(*n).collect::<String>());
            }
            // who said it: found by the part of the name that is from the key
            if let Some((from, to)) = text.find('<').zip(text.find('>')).filter(|(a, b)| a < b) {
                let name = &text[from + 1..to];
                if let Some((_, k)) = name.split_once('#').and_then(|(_, t)| self_people.iter().find(|p| !p.1.is_empty() && tag(&p.1) == t)) {
                    faces.push((14 + text[..from].chars().count() as i32 * cw, y, (name.chars().count() as i32 + 2) * cw, k.clone(), name.into()));
                }
            }
        }
        if back > 0 {
            let more = format!(" {back} newer below ");
            ui.text(b, w - 14 - ui.text_w(&more), top + log_h - ch - 4, pal::BLACK, ui.theme.accent, &more);
        }
        // what one can put under a line, just below it
        if let Some(s) = self.marking.and_then(|n| spots.iter().rfind(|s| s.n == n)).map(|s| (s.n, s.y)) {
            let y = (s.1 + ch + 2).min(top + log_h - 28);
            ui.bevel(b, 24, y, MARKS.len() as i32 * 28 + 8, 26, true, pal::FACE);
            for i in 0..MARKS.len() as i32 {
                draw_mark(ui, b, i as u8, 24 + 12 + i * 28, y + 8);
                spots.insert(0, Spot { x: 28 + i * 28, y: y + 2, w: 28, n: s.0, what: Some(i as u8) });
            }
        }
        self.spots = spots;
        // nobody gives themselves anything
        faces.retain(|f| !f.3.is_empty() && f.3 != me);
        if let Some(f) = self.taker.over().and_then(|(x, y)| face_at(&faces, ch + 2, x, y)).map(|i| &faces[i]) {
            for (x, y, w, h) in [(f.0 - 3, f.1 - 2, f.2 + 6, 2), (f.0 - 3, f.1 + ch, f.2 + 6, 2), (f.0 - 3, f.1 - 2, 2, ch + 4), (f.0 + f.2 + 1, f.1 - 2, 2, ch + 4)] {
                ui.fill(b, pal::ACCENT, x, y, w, h);
            }
        }
        self.faces = faces;
        let ui = &self.ui;
        let iy = top + log_h + 6;
        ui.bevel(b, 6, iy, w - 12, in_h, false, pal::FIELD);
        for (i, l) in typed.iter().enumerate() {
            ui.text(b, 14, iy + 4 + i as i32 * (ch + 2), pal::BLACK, pal::FIELD, l);
        }
    }
}

/// A row of what was said.
struct Line {
    col: u32,
    text: String,
    badge: Option<(usize, u32)>,
    /// which line of a channel it is of
    n: Option<u64>,
    marks: Vec<(u8, Vec<String>)>,
}
/// Where a click means a line, or a mark for one.
struct Spot {
    x: i32,
    y: i32,
    w: i32,
    n: u64,
    what: Option<u8>,
}
impl App {
    fn press_mark(&mut self, x: i32, y: i32) -> bool {
        let h = self.ui.ch as i32 + 2;
        let hit = self.spots.iter().find(|s| (s.x..s.x + s.w).contains(&x) && (s.y..s.y + h).contains(&y)).map(|s| (s.n, s.what));
        let was = self.marking.take();
        match hit {
            Some((n, Some(what))) => {
                if let Some(t) = self.tabs.get_mut(self.at) {
                    if let Some(channel) = t.chan.clone() {
                        t.send(&mut self.browsers, C2S::Mark { channel, n, what });
                    }
                }
                true
            }
            // an older world would hang up on us
            Some((_, None)) if self.tabs.get(self.at).is_none_or(|t| t.speaks() < 13) => was.is_some(),
            Some((n, None)) => {
                self.marking = Some(n).filter(|_| was != Some(n));
                true
            }
            None => was.is_some(),
        }
    }
}
/// A sign of ten points each way.
fn draw_mark(ui: &Ui, d: Drawable, what: u8, x: i32, y: i32) {
    let f = |c: u32, dx: i32, dy: i32, w: i32, h: i32| ui.fill(d, c, x + dx, y + dy, w, h);
    match what {
        0 => {
            for k in 0..4 { f(0x208030, k, 4 + k, 2, 3); }
            for k in 0..6 { f(0x208030, 4 + k, 7 - k, 2, 3); }
        }
        1 => for k in 0..9 {
            f(0xb02828, k, k, 2, 2);
            f(0xb02828, 8 - k, k, 2, 2);
        },
        2 => {
            for (dx, dy, w, h) in [(0, 1, 4, 5), (6, 1, 4, 5), (1, 0, 3, 7), (6, 0, 3, 7), (0, 2, 10, 3), (1, 5, 8, 2), (2, 7, 6, 1), (3, 8, 4, 1), (4, 9, 2, 1)] {
                f(0xd82850, dx, dy, w, h);
            }
        }
        _ => {
            f(0x1c1a18, 2, 0, 6, 10);
            f(0x1c1a18, 0, 2, 10, 6);
            f(0x1c1a18, 1, 1, 8, 8);
            f(0xf2c230, 2, 1, 6, 8);
            f(0xf2c230, 1, 2, 8, 6);
            f(0x1c1a18, 3, 3, 1, 2);
            f(0x1c1a18, 6, 3, 1, 2);
            match what {
                3 => {
                    f(0x1c1a18, 2, 6, 6, 1);
                    f(0xffffff, 3, 6, 4, 1);
                    f(0x1c1a18, 3, 7, 4, 1);
                }
                4 => f(0x1c1a18, 4, 6, 2, 2),
                _ => {
                    f(0x1c1a18, 3, 6, 4, 1);
                    f(0x1c1a18, 2, 7, 1, 1);
                    f(0x1c1a18, 7, 7, 1, 1);
                    f(0x3080e0, 7, 4, 1, 2);
                }
            }
        }
    }
}

/// Whose name is there?
fn face_at(faces: &[(i32, i32, i32, String, String)], h: i32, x: i32, y: i32) -> Option<usize> {
    faces.iter().position(|f| (f.0 - 3..f.0 + f.2 + 3).contains(&x) && (f.1..f.1 + h).contains(&y))
}

fn pick_top(ch: i32) -> i32 {
    BAR + ch + 20
}
