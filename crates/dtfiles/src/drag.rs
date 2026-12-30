//! Dragging files between windows, in the way that all X programs share
//! (XDND). Places here are in real points, as other programs count.

use dtui::{pal, Ui};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::*;
use x11rb::wrapper::ConnectionExt as _;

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
    pub fn new(ui: &Ui, a: &Atoms, win: Window, files: Vec<PathBuf>, time: u32) -> Option<Out> {
        let label = match &files[..] {
            [one] => Ui::cut(&one.file_name()?.to_string_lossy(), 24),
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
