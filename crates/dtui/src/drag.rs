//! Dragging files between windows, in the way that all X programs share
//! (XDND). Places here are in real points, as other programs count.

use crate::{pal, Ui};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::*;
use x11rb::wrapper::ConnectionExt as _;

#[derive(Clone, Copy)]
pub struct Atoms {
    aware: Atom,
    pub enter: Atom,
    pub position: Atom,
    pub status: Atom,
    pub leave: Atom,
    pub drop: Atom,
    pub finished: Atom,
    pub selection: Atom,
    types: Atom,
    pub copy: Atom,
    pub moved: Atom,
    pub uris: Atom,
    /// on one of our own windows that is dragged from: what the keys say
    how: Atom,
    pub landed: Atom,
}
impl Atoms {
    pub fn new(ui: &Ui, win: Window) -> Atoms {
        let a = |n: &str| ui.atom(n);
        let t = Atoms { aware: a("XdndAware"), enter: a("XdndEnter"), position: a("XdndPosition"), status: a("XdndStatus"), leave: a("XdndLeave"), drop: a("XdndDrop"), finished: a("XdndFinished"), selection: a("XdndSelection"), types: a("XdndTypeList"), copy: a("XdndActionCopy"), moved: a("XdndActionMove"), uris: a("text/uri-list"), how: a("_DT_DRAG"), landed: a("_DT_DROP") };
        let _ = ui.conn.change_property32(PropMode::REPLACE, win, t.aware, AtomEnum::ATOM, &[5]);
        t
    }
}

/// What the keys say is to be done.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How {
    /// move within a drive, copy to another
    Auto,
    Copy,
    Move,
}

fn prop(ui: &Ui, win: Window, a: Atom) -> Option<Vec<u32>> {
    let r = ui.conn.raw().get_property(false, win, a, AtomEnum::ANY, 0, 64).ok()?.reply().ok()?;
    (r.format == 32 && r.value_len > 0).then(|| r.value32().map(|v| v.collect()).unwrap_or_default())
}
fn say(ui: &Ui, to: Window, kind: Atom, d: [u32; 5]) {
    let c = ui.conn.raw();
    let _ = c.send_event(false, to, EventMask::NO_EVENT, ClientMessageEvent::new(32, to, kind, d));
    let _ = c.flush();
}

/// Files on their way from here.
pub struct Out {
    pub files: Vec<PathBuf>,
    /// the window under the mouse, if it takes such things
    over: Window,
    takes: bool,
    sign: Window,
    label: String,
    /// let go, and waiting for the other end to have fetched them
    pub gone: Option<Instant>,
}

impl Out {
    pub fn new(ui: &Ui, a: &Atoms, win: Window, files: Vec<PathBuf>, name: &str, time: u32) -> Option<Out> {
        let label = match &files[..] {
            [_] => Ui::cut(name, 24),
            v => format!("{} things", v.len()),
        };
        let _ = ui.conn.set_selection_owner(win, a.selection, time);
        let sign = ui.window(-200, 0, (ui.text_w(&label) + 16) as u16, ui.ch as u16 + 8, pal::PAPER, EventMask::NO_EVENT, true).ok()?;
        let _ = ui.conn.map_window(sign);
        Some(Out { files, over: 0, takes: false, sign, label, gone: None })
    }

    /// The first window under a place that knows of this.
    fn under(&self, ui: &Ui, a: &Atoms, x: i16, y: i16) -> Window {
        let mut w = ui.root;
        for _ in 0..24 {
            let Some(t) = ui.conn.raw().translate_coordinates(ui.root, w, x, y).ok().and_then(|r| r.reply().ok()) else { return 0 };
            if t.child == 0 {
                return 0;
            }
            w = t.child;
            if prop(ui, w, a.aware).is_some_and(|v| v[0] >= 3) {
                return w;
            }
        }
        0
    }

    pub fn step(&mut self, ui: &Ui, a: &Atoms, win: Window, how: How, time: u32) {
        let c = ui.conn.raw();
        let Some(p) = c.query_pointer(ui.root).ok().and_then(|r| r.reply().ok()) else { return };
        let k = ui.conn.size();
        let _ = ui.conn.configure_window(self.sign, &ConfigureWindowAux::new().x(p.root_x as i32 / k + 14).y(p.root_y as i32 / k + 12).stack_mode(StackMode::ABOVE));
        let sign = match how { How::Copy => "+ ", _ => "" };
        ui.bevel(self.sign, 0, 0, ui.text_w(&self.label) + 16, ui.ch as i32 + 8, true, pal::PAPER);
        ui.text(self.sign, 8, 4, pal::BLACK, pal::PAPER, &Ui::cut(&format!("{sign}{}", self.label), self.label.chars().count()));
        let _ = ui.conn.change_property32(PropMode::REPLACE, win, a.how, AtomEnum::CARDINAL, &[how as u32]);
        let to = self.under(ui, a, p.root_x, p.root_y);
        if to != self.over {
            if self.over != 0 {
                say(ui, self.over, a.leave, [win, 0, 0, 0, 0]);
            }
            (self.over, self.takes) = (to, false);
            if to != 0 {
                say(ui, to, a.enter, [win, 5 << 24, a.uris, 0, 0]);
            }
        }
        if to != 0 {
            let at = (p.root_x as u16 as u32) << 16 | p.root_y as u16 as u32;
            say(ui, to, a.position, [win, 0, at, time, if how == How::Move { a.moved } else { a.copy }]);
        }
    }
    pub fn status(&mut self, d: &[u32; 5]) {
        if d[0] == self.over {
            self.takes = d[1] & 1 != 0;
        }
    }
    /// The button was let go. True if the other end has something to do.
    pub fn let_go(&mut self, ui: &Ui, a: &Atoms, win: Window, time: u32) -> bool {
        let _ = ui.conn.unmap_window(self.sign);
        if self.over != 0 && self.takes {
            say(ui, self.over, a.drop, [win, 0, time, 0, 0]);
            self.gone = Some(Instant::now());
            return true;
        }
        if self.over != 0 {
            say(ui, self.over, a.leave, [win, 0, 0, 0, 0]);
        }
        false
    }
    pub fn cancel(&mut self, ui: &Ui, a: &Atoms, win: Window) {
        self.takes = false;
        self.let_go(ui, a, win, 0);
    }
    /// The other end never said that it was done.
    pub fn stale(&self) -> bool {
        self.gone.is_some_and(|t| t.elapsed() > Duration::from_secs(20))
    }
    pub fn end(self, ui: &Ui, a: &Atoms, win: Window) {
        let _ = ui.conn.destroy_window(self.sign);
        let _ = ui.conn.delete_property(win, a.how);
    }
}

/// Files that somebody drags over us.
pub struct In {
    from: Window,
    /// among what they offer is a list of files
    files: bool,
    action: Atom,
    /// where the mouse is, in our window and our points
    pub at: (i32, i32),
}
impl In {
    pub fn new(ui: &Ui, a: &Atoms, d: &[u32; 5]) -> In {
        let more = if d[1] & 1 != 0 { prop(ui, d[0], a.types).unwrap_or_default() } else { vec![] };
        In { from: d[0], files: d[2..5].contains(&a.uris) || more.contains(&a.uris), action: 0, at: (-1, -1) }
    }
    pub fn is_from(&self, w: Window) -> bool {
        self.from == w
    }
    pub fn moved(&mut self, ui: &Ui, win: Window, d: &[u32; 5]) {
        let (x, y) = ((d[2] >> 16) as i16, d[2] as u16 as i16);
        let k = ui.conn.size();
        if let Some(t) = ui.conn.raw().translate_coordinates(ui.root, win, x, y).ok().and_then(|r| r.reply().ok()) {
            self.at = (t.dst_x as i32 / k, t.dst_y as i32 / k);
        }
        self.action = d[4];
    }
    pub fn answer(&self, ui: &Ui, a: &Atoms, win: Window, takes: bool) {
        let ok = takes && self.files;
        let what = if self.action == a.moved { a.moved } else { a.copy };
        // 2: tell us of every step, since each row is a place of its own
        say(ui, self.from, a.status, [win, ok as u32 | 2, 0, 0, if ok { what } else { 0 }]);
    }
    /// What is wanted: by the keys, if it comes from a window of ours.
    pub fn how(&self, ui: &Ui, a: &Atoms) -> How {
        match prop(ui, self.from, a.how).map(|v| v[0]) {
            Some(0) => How::Auto,
            Some(1) => How::Copy,
            Some(2) => How::Move,
            _ if self.action == a.moved => How::Auto,
            _ => How::Copy,
        }
    }
    pub fn fetch(&self, ui: &Ui, a: &Atoms, win: Window, time: u32) {
        let _ = ui.conn.convert_selection(win, a.selection, a.uris, a.landed, time);
    }
    pub fn done(self, ui: &Ui, a: &Atoms, win: Window, ok: bool) {
        say(ui, self.from, a.finished, [win, ok as u32, if ok { a.copy } else { 0 }, 0, 0]);
    }
}

/// What begins the name of something that a world keeps for us.
pub const SCHEME: &str = "dialtone:";
pub fn is_stored(p: &Path) -> bool {
    p.to_str().is_some_and(|p| p.starts_with(SCHEME))
}

// ---- lists of files as programs hand them to each other ----

pub fn to_uris(v: &[PathBuf]) -> String {
    v.iter().map(|p| {
        let t: String = p.as_os_str().as_bytes().iter().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(b) { (*b as char).to_string() } else { format!("%{b:02X}") }).collect();
        if is_stored(p) { format!("{}{}\r\n", SCHEME, &t[SCHEME.len() + 2..]) } else { format!("file://{t}\r\n") }
    }).collect()
}
/// The files of this computer among them.
pub fn from_uris(t: &str) -> Vec<PathBuf> {
    t.lines().map(str::trim).filter_map(|l| {
        let (l, mut out) = match l.strip_prefix(SCHEME) {
            Some(l) => (l, SCHEME.as_bytes().to_vec()),
            None => {
                let l = l.strip_prefix("file://")?;
                // there may be the name of a computer first
                (&l[l.find('/')?..], vec![])
            }
        };
        let (b, mut i) = (l.as_bytes(), 0);
        while i < b.len() {
            let n = (b[i] == b'%').then(|| l.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
            out.push(n.unwrap_or(b[i]));
            i += if n.is_some() { 3 } else { 1 };
        }
        Some(std::ffi::OsString::from_vec(out).into())
    }).collect()
}

/// Have Files do something with files: `--give` or `--put`, and to whom or
/// where. It shows itself only if that takes a while.
pub fn errand(what: &[&str], files: &[PathBuf]) {
    let quote = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
    let words: Vec<String> = what.iter().map(|w| quote(w)).chain(files.iter().map(|f| quote(&f.to_string_lossy()))).collect();
    crate::spawn(&format!("dtfiles {}", words.join(" ")));
}

/// For a window that only takes files.
pub struct Taker {
    a: Atoms,
    coming: Option<In>,
}
impl Taker {
    pub fn new(ui: &Ui, win: Window) -> Taker {
        Taker { a: Atoms::new(ui, win), coming: None }
    }
    /// To ask others while a message is looked at.
    pub fn take(&mut self) -> Taker {
        Taker { a: self.a, coming: self.coming.take() }
    }
    /// Where in the window files are held now.
    pub fn over(&self) -> Option<(i32, i32)> {
        self.coming.as_ref().map(|c| c.at)
    }
    /// True if the message was about this. `takes` says whether a place does.
    pub fn message(&mut self, ui: &Ui, win: Window, e: &ClientMessageEvent, takes: impl Fn(i32, i32) -> bool) -> bool {
        let (d, a) = (e.data.as_data32(), &self.a);
        match e.type_ {
            k if k == a.enter => self.coming = Some(In::new(ui, a, &d)),
            k if k == a.position => {
                if let Some(c) = self.coming.as_mut().filter(|c| c.is_from(d[0])) {
                    c.moved(ui, win, &d);
                    c.answer(ui, a, win, takes(c.at.0, c.at.1));
                }
            }
            k if k == a.leave => self.coming = None,
            k if k == a.drop => {
                if let Some(c) = &self.coming {
                    c.fetch(ui, a, win, d[2]);
                }
            }
            _ => return false,
        }
        true
    }
    /// What was let go here, and where. None if it is something else.
    pub fn landed(&mut self, ui: &Ui, win: Window, e: &SelectionNotifyEvent) -> Option<(i32, i32, Vec<PathBuf>)> {
        if e.selection != self.a.selection {
            return None;
        }
        let v = crate::Clip::answer(ui, e).map(|t| from_uris(&t)).unwrap_or_default();
        let Some(c) = self.coming.take() else { return Some((-1, -1, vec![])) };
        let at = c.at;
        c.done(ui, &self.a, win, !v.is_empty());
        Some((at.0, at.1, v))
    }
}
