//! The screens there are, how large things are on them, and noticing when
//! either changes.

use crate::*;
use std::sync::atomic::{AtomicI32, Ordering};
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::protocol::Event;

/// A part of the desktop: one screen, or what is free of one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Area {
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    /// Where something this large would have to go to be inside.
    pub fn hold(&self, x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
        (x.clamp(self.x, self.x + (self.w - w).max(0)), y.clamp(self.y, self.y + (self.h - h).max(0)))
    }
    fn far(&self, x: i32, y: i32) -> i64 {
        let d = |v: i32, a: i32, n: i32| if v < a { a - v } else { (v - (a + n - 1)).max(0) } as i64;
        d(x, self.x, self.w).pow(2) + d(y, self.y, self.h).pow(2)
    }
    fn has(&self, o: &Area) -> bool {
        o.x >= self.x && o.y >= self.y && o.right() <= self.right() && o.bottom() <= self.bottom()
    }
}

/// How large things are in this program, for what it starts.
static SIZE: AtomicI32 = AtomicI32::new(1);
pub fn size_now() -> i32 {
    SIZE.load(Ordering::Relaxed)
}
static WORDS: AtomicI32 = AtomicI32::new(0);
/// How large words are to be: 0 as always, 1 larger, 2 larger still.
pub fn words() -> i32 {
    setting("words").and_then(|v| v.parse().ok()).unwrap_or(0).clamp(0, 2)
}
/// Kept for as long as the program runs.
pub(crate) fn words_from_now() -> i32 {
    let w = words();
    WORDS.store(w, Ordering::Relaxed);
    w
}
pub(crate) fn keep_size(k: i32) {
    SIZE.store(k, Ordering::Relaxed)
}
/// What the settings say, or else what suits the main screen.
pub(crate) fn size_for(w: i32, h: i32, mm: i32) -> i32 {
    let said = std::env::var("DIALTONE_SIZE").ok().or_else(|| setting("size")).and_then(|s| s.parse().ok());
    said.filter(|k| (1..=3).contains(k)).unwrap_or_else(|| scale::fitting(w, h, mm))
}

/// Those that show the same, or a part of another, count once. The main one
/// is first.
fn tidy(mut v: Vec<(bool, Area)>) -> Vec<Area> {
    v.retain(|a| a.1.w > 0 && a.1.h > 0);
    v.sort_by_key(|(main, a)| (!main, a.x, a.y));
    let mut out: Vec<Area> = vec![];
    for (_, a) in v {
        if let Some(o) = out.iter_mut().find(|o| a.has(o)) {
            *o = a;
        } else if !out.iter().any(|o| o.has(&a)) {
            out.push(a);
        }
    }
    out
}

fn root_size(c: &x11rb::rust_connection::RustConnection, root: Window) -> Option<(u16, u16)> {
    let g = c.get_geometry(root).ok()?.reply().ok()?;
    Some((g.width, g.height))
}
/// Give its one screen the size that the desktop has.
fn tell_xephyr(c: &x11rb::rust_connection::RustConnection, root: Window, size: (u16, u16)) -> Option<()> {
    if root_size(c, root)? != size {
        return None; // still changing
    }
    let (w, h) = size;
    let r = c.randr_get_screen_resources_current(root).ok()?.reply().ok()?;
    let (crtc, out) = (*r.crtcs.first()?, *r.outputs.first()?);
    let now = c.randr_get_crtc_info(crtc, r.config_timestamp).ok()?.reply().ok()?;
    if (now.width, now.height) == size {
        return None;
    }
    let mode = match r.modes.iter().find(|m| (m.width, m.height) == size) {
        Some(m) => m.id,
        None => {
            let name = format!("window-{w}x{h}"); // the plain name may be taken by the size it began with
            let m = randr::ModeInfo { width: w, height: h, htotal: w, vtotal: h, dot_clock: w as u32 * h as u32 * 60, name_len: name.len() as u16, ..Default::default() };
            c.randr_create_mode(root, m, name.as_bytes()).ok()?.reply().ok()?.mode
        }
    };
    let _ = c.randr_add_output_mode(out, mode).ok()?.check(); // it may have it already
    c.randr_set_crtc_config(crtc, x11rb::CURRENT_TIME, r.config_timestamp, 0, 0, mode, randr::Rotation::ROTATE0, &[out]).ok()?.reply().ok()?;
    Some(())
}
/// "default" is what a server calls a screen of which it knows no more than
/// that it is there.
fn in_a_window(ui: &Ui) -> bool {
    let ask = || {
        let m = ui.conn.randr_get_monitors(ui.root, true).ok()?.reply().ok()?.monitors;
        let [m] = &m[..] else { return Some(false) };
        Some(m.x == 0 && m.y == 0 && ui.conn.get_atom_name(m.name).ok()?.reply().ok()?.name == b"default")
    };
    ask().unwrap_or(false)
}

impl Ui {
    /// Look again at how large the desktop is and which screens it is on.
    pub fn look_at_screens(&mut self) {
        if let Some(g) = self.conn.get_geometry(self.root).ok().and_then(|r| r.reply().ok()) {
            (self.sw, self.sh) = (g.width, g.height);
        }
        let k = self.conn.size();
        let part = |v: i32| (v + k - 1).div_euclid(k);
        let of = |m: &randr::MonitorInfo| {
            let (x, y) = (m.x as i32 / k, m.y as i32 / k);
            (m.primary, Area { x, y, w: part(m.x as i32 + m.width as i32) - x, h: part(m.y as i32 + m.height as i32) - y })
        };
        let known = self.conn.extension_information("RANDR").ok().flatten().and_then(|_| self.conn.randr_query_version(1, 5).ok()?.reply().ok()).is_some_and(|v| (v.major_version, v.minor_version) >= (1, 5));
        let v = if known { self.conn.randr_get_monitors(self.root, true).ok().and_then(|r| r.reply().ok()).map(|r| tidy(r.monitors.iter().map(of).collect())) } else { None };
        // Xephyr, which the desktop in a window is on, goes on telling of the
        // size it began with. Its one screen is always all there is.
        let v = v.filter(|_| !in_a_window(self));
        self.screens = v.filter(|v| !v.is_empty()).unwrap_or_else(|| vec![Area { x: 0, y: 0, w: self.sw as i32, h: self.sh as i32 }]);
    }
    /// In a window whose size was changed, the mouse can't leave the part
    /// that Xephyr thinks is its screen until it is told. Once the size has
    /// settled, that is: being told also sets the size of the window. For
    /// the window manager to do.
    pub fn fill_the_window(&self) {
        let (true, Some(size)) = (in_a_window(self), root_size(self.conn.raw(), self.root)) else { return };
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            if let Ok((c, n)) = x11rb::rust_connection::RustConnection::connect(None) {
                let _ = tell_xephyr(&c, c.setup().roots[n].root, size);
            }
        });
    }
    /// The one with the panel and the icons.
    pub fn main(&self) -> Area {
        self.screens[0]
    }
    /// The one that a place is on, or nearest to.
    pub fn screen_at(&self, x: i32, y: i32) -> Area {
        self.screens.iter().copied().min_by_key(|a| a.far(x, y)).unwrap_or(self.screens[0])
    }
    /// The one with the mouse on it.
    pub fn screen_in_use(&self) -> Area {
        self.conn.query_pointer(self.root).ok().and_then(|r| r.reply().ok()).map_or(self.main(), |p| self.screen_at(p.root_x as i32, p.root_y as i32))
    }
    /// What the panel leaves of a screen.
    pub fn free(&self, a: Area) -> Area {
        if a != self.main() {
            return a;
        }
        let (top, h) = self.theme.room(a.h);
        Area { y: a.y + top, h, ..a }
    }

    /// Hear of it when screens come, go or change.
    pub fn watch_screens(&self) {
        if self.conn.extension_information("RANDR").ok().flatten().is_some() {
            let _ = self.conn.randr_select_input(self.root, randr::NotifyMask::SCREEN_CHANGE | randr::NotifyMask::CRTC_CHANGE);
        }
    }
    /// Take it in, if this event says so. True if anything is different.
    pub fn screens_changed(&mut self, e: &Event) -> bool {
        if !matches!(e, Event::RandrScreenChangeNotify(_) | Event::RandrNotify(_)) {
            return false;
        }
        let was = (self.sw, self.sh, self.screens.clone());
        self.look_at_screens();
        was != (self.sw, self.sh, self.screens.clone())
    }
    /// Should everything be of another size than it is now?
    pub fn other_size(&self) -> bool {
        self.conn.best(size_for) != self.conn.size() || words() != WORDS.load(Ordering::Relaxed)
    }
}

/// Begin again as the same program, for what is settled at the start. Only
/// comes back if that is not possible.
pub fn begin_again(args: &[&str]) {
    use std::os::unix::process::CommandExt;
    if let Ok(me) = std::env::current_exe() {
        let _ = std::process::Command::new(me).args(args).env("DIALTONE_AGAIN", "1").exec();
    }
}
/// Did the program just do that? Asked once, since what it starts is new.
pub fn began_again() -> bool {
    let yes = std::env::var_os("DIALTONE_AGAIN").is_some();
    std::env::remove_var("DIALTONE_AGAIN");
    yes
}

/// Programs that aren't ours are told how large to be in the ways they know,
/// unless whoever set this computer up has done so.
pub(crate) fn tell_others(c: &mut std::process::Command) {
    const WAYS: [&str; 2] = ["GDK_SCALE", "QT_SCALE_FACTOR"];
    let ours = std::env::var_os("DIALTONE_TOLD").is_some();
    if !ours && WAYS.iter().any(|w| std::env::var_os(w).is_some()) {
        return;
    }
    let k = size_now();
    if k > 1 {
        WAYS.iter().for_each(|w| { c.env(w, k.to_string()); });
        c.env("DIALTONE_TOLD", "1");
    } else if ours {
        WAYS.iter().for_each(|w| { c.env_remove(w); });
        c.env_remove("DIALTONE_TOLD");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scale::fitting;
    #[test]
    fn a_size_that_suits() {
        // laptops and desktops as they are sold: points and millimetres
        for (w, h, mm, k) in [(1366, 768, 344, 1), (1920, 1080, 309, 1), (1920, 1080, 527, 1), (1920, 1200, 286, 1), (2560, 1440, 597, 1), (3440, 1440, 800, 1), (3840, 1600, 880, 1), (2560, 1600, 286, 2), (2880, 1800, 331, 2), (3840, 2160, 597, 2), (3840, 2160, 708, 2), (3840, 2160, 0, 2), (3840, 2160, 344, 3), (800, 600, 0, 1), (1920, 1080, 120, 1), (1080, 1920, 300, 1), (5120, 2880, 597, 2)] {
            assert_eq!(fitting(w, h, mm), k, "{w}x{h} {mm}");
        }
    }
    #[test]
    fn screens_side_by_side() {
        let a = |x, y, w, h| Area { x, y, w, h };
        assert_eq!(tidy(vec![(false, a(0, 0, 800, 600)), (true, a(800, 0, 1024, 768))]), [a(800, 0, 1024, 768), a(0, 0, 800, 600)]);
        // one that shows the same as another, or a part of it
        assert_eq!(tidy(vec![(true, a(0, 0, 800, 600)), (false, a(0, 0, 1024, 768)), (false, a(0, 0, 0, 0))]), [a(0, 0, 1024, 768)]);
        assert_eq!(a(100, 0, 200, 100).hold(290, -5, 50, 20), (250, 0));
        assert_eq!(a(100, 0, 200, 100).hold(0, 50, 500, 200), (100, 0));
        assert!(a(0, 0, 10, 10).far(12, 5) == 9 && a(0, 0, 10, 10).far(3, 3) == 0);
    }
}
