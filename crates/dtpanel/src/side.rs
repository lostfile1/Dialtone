//! The right end of the panel, before the clock: tray icons of other
//! programs, network, sound and battery, with what opens from each; the
//! keys for how loud and how bright; and the way out of it all.

use super::*;
use crate::items::{self, Item, Row};
use crate::sound::{self, Sound};
use crate::system::{self, Battery, Way};
use dtlink::Link;
use dtui::Go;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;
use x11rb::wrapper::ConnectionExt as _;

const PART_W: i32 = 26;
const EDGE: i32 = 16;
/// for back, play and on
const TUNES_W: i32 = 66;
const LINE: i32 = 24;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Clock,
    Bell,
    Power,
    Sound,
    Net,
    Blue,
    /// the buttons of the music player
    Tunes,
    /// the screen is being recorded
    Rec,
    /// one that sits in a window of its own
    Docked(usize),
    Item(usize),
}

pub enum Pop {
    Sound,
    Power,
    Leave,
    /// a menu: whose, which part of it, the parts above that one, the rows
    Menu(Item, i32, Vec<i32>, Vec<Row>),
}

struct Shown {
    win: Window,
    until: Instant,
    what: &'static str,
    n: Option<i32>,
}

pub struct Side {
    pub sound: Option<Sound>,
    ask_sound: Sender<sound::Ask>,
    sounds: Receiver<Option<Sound>>,
    ask_system: Sender<system::Ask>,
    system: Receiver<system::Told>,
    pub ask_items: Sender<items::Ask>,
    told_items: Receiver<items::Told>,
    pub battery: Option<Battery>,
    pub bright: Option<i32>,
    link: Link,
    blue: Option<dtblue::Glance>,
    pub can: [bool; 3],
    looked: Option<Instant>,
    /// how empty it was when we last said so
    warned: i32,
    items: Vec<(Item, Picture)>,
    pub docked: Vec<Window>,
    /// those of them that want to be seen just now, and what each is called
    up: Vec<(Window, String)>,
    a_info: Atom,
    /// when to offer a place for icons that are windows
    offer: Option<Instant>,
    a_opcode: Atom,
    a_xembed: Atom,
    pub pop: Option<Pop>,
    pub pop_win: Window,
    size: (i32, i32),
    hot: Option<usize>,
    /// the slider that the mouse holds
    held: Option<usize>,
    /// where the pop-up hangs, by the middle of what opened it
    from: i32,
    shown: Option<Shown>,
    keys: Vec<(u8, Hit)>,
    pub print: Option<u8>,
    /// whether music plays, and what
    tunes: Option<(bool, String)>,
    tunes_at: Option<Instant>,
    /// since when the screen is recorded, as far as we know
    rec: Option<Instant>,
}

#[derive(Clone, Copy)]
enum Hit {
    Loud(i32),
    Mute,
    Mic,
    Bright(i32),
    /// what to tell the music player
    Tune(&'static str),
}

impl Side {
    pub fn new(ui: &Ui, again: bool, km: &dtui::Keymap) -> Res<Side> {
        let mask = EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION | EventMask::KEY_PRESS;
        let pop_win = ui.window(0, 0, 100, 100, pal::FACE, mask, true)?;
        let mut keys = vec![];
        for (sym, h) in [(0x1008_ff13, Hit::Loud(5)), (0x1008_ff11, Hit::Loud(-5)), (0x1008_ff12, Hit::Mute), (0x1008_ffb2, Hit::Mic), (0x1008_ff02, Hit::Bright(10)), (0x1008_ff03, Hit::Bright(-10)), (0x1008_ff14, Hit::Tune("toggle")), (0x1008_ff31, Hit::Tune("toggle")), (0x1008_ff15, Hit::Tune("stop")), (0x1008_ff16, Hit::Tune("before")), (0x1008_ff17, Hit::Tune("next"))] {
            if let Some(code) = km.keycode_for(sym) {
                let _ = ui.conn.grab_key(true, ui.root, ModMask::ANY, code, GrabMode::ASYNC, GrabMode::ASYNC);
                keys.push((code, h));
            }
        }
        let (ask_sound, sounds) = sound::start();
        let (ask_system, system) = system::start();
        let (ask_items, told_items) = items::start();
        Ok(Side {
            sound: None,
            ask_sound,
            sounds,
            ask_system,
            system,
            ask_items,
            told_items,
            battery: system::battery(),
            bright: system::bright(),
            link: Link::Nothing,
            blue: None,
            can: [false; 3],
            looked: None,
            warned: 101,
            items: vec![],
            docked: vec![],
            up: vec![],
            a_info: ui.atom("_XEMBED_INFO"),
            // newer programs fall back to the old kind while the new one is
            // away; when we only began again they are given time to notice
            offer: Some(Instant::now() + Duration::from_millis(if again { 2500 } else { 0 })),
            a_opcode: ui.atom("_NET_SYSTEM_TRAY_OPCODE"),
            a_xembed: ui.atom("_XEMBED"),
            pop: None,
            pop_win,
            size: (100, 100),
            hot: None,
            held: None,
            from: 0,
            shown: None,
            keys,
            print: km.keycode_for(0xff61),
            tunes: ui.plays(),
            tunes_at: None,
            rec: None,
        })
    }
}

/// Small signs of one colour, with `#` for ink and `+` for shade.
const SPEAKER: [&str; 12] = ["     #", "    ##", "   ###", " #####", "######", "######", "######", "######", " #####", "   ###", "    ##", "     #"];
const WAVES: [[&str; 12]; 3] = [
    ["", "", "", "", "#", " #", " #", "#", "", "", "", ""],
    ["", "", "#", " #", "  #", "  #", "  #", "  #", " #", "#", "", ""],
    ["#", " #", "  #", "   #", "   #", "   #", "   #", "   #", "   #", "  #", " #", "#"],
];
const CROSS: [&str; 12] = ["", "", "", "#    #", " #  # ", "  ##  ", "  ##  ", " #  # ", "#    #", "", "", ""];
const BOLT: [&str; 7] = ["   #", "  #", " #", "####", "  #", " #", "#"];
const PLUG: [&str; 13] = ["  ########", "  #      #", "  #      #", "  #      #", "  #      #", "  ########", "     ##", "     ##", " ##########", " #   ##   #", " #   ##   #", "###  ##  ###", "###  ##  ###"];
const SUN: [&str; 13] = ["      #", "  #   #   #", "   #     #", "     ###", "    #####", "   #######", "## ####### ##", "   #######", "    #####", "     ###", "   #     #", "  #   #   #", "      #"];

/// a little radio mast, for what is near
const RUNE: [&str; 15] = ["    #", "    ##", "    ###", "#   # ##", "##  #  ##", " ## # ##", "  #####", "   ###", "  #####", " ## # ##", "##  #  ##", "#   # ##", "    ###", "    ##", "    #"];

fn sign(ui: &Ui, d: Drawable, ink: u32, x: i32, y: i32, rows: &[&str]) {
    for (r, l) in rows.iter().enumerate() {
        let b = l.as_bytes();
        let mut i = 0;
        while i < b.len() {
            let from = i;
            while i < b.len() && b[i] == b'#' {
                i += 1;
            }
            ui.fill(d, ink, x + from as i32, y + r as i32, (i - from) as i32, 1);
            i += 1;
        }
    }
}
fn speaker(ui: &Ui, d: Drawable, x: i32, y: i32, ink: u32, loud: i32, mute: bool) {
    sign(ui, d, ink, x, y, &SPEAKER);
    if mute || loud == 0 {
        return sign(ui, d, if mute { ui.theme.words(pal::HOT, pal::FACE).0 } else { ink }, x + 9, y, &CROSS);
    }
    for (k, w) in WAVES.iter().enumerate() {
        if loud > [0, 33, 66][k] {
            sign(ui, d, ink, x + 8 + 2 * k as i32, y, w);
        }
    }
}
fn cell(ui: &Ui, d: Drawable, x: i32, y: i32, ink: u32, b: &Battery) {
    ui.fill(d, ink, x, y, 17, 10);
    ui.fill(d, ink, x + 17, y + 3, 2, 4);
    ui.fill(d, pal::FACE, x + 1, y + 1, 15, 8);
    let low = b.full <= 15 && !b.charging;
    ui.fill(d, if low { ui.theme.words(pal::HOT, pal::FACE).0 } else { ink }, x + 2, y + 2, (b.full * 13 / 100).max(1), 6);
    if b.charging {
        // cut out, so that it is seen on full and empty alike
        for (dx, dy) in [(-1, 0), (1, 0), (0, 1), (0, -1)] {
            sign(ui, d, pal::FACE, x + 6 + dx, y + 1 + dy, &BOLT);
        }
        sign(ui, d, ui.theme.words(pal::HOT, pal::FACE).0, x + 6, y + 1, &BOLT);
    }
}

/// Tell another program that plays something, in the way that most know.
/// False if there is none.
fn others_play(what: &str) -> bool {
    let Some(mut b) = dtbus::Bus::session() else { return false };
    let Ok(v) = b.call("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "ListNames", vec![]) else { return false };
    let names: Vec<String> = v.first().map_or(vec![], |l| l.items().iter().filter_map(|n| n.str().map(str::to_string)).filter(|n| n.starts_with("org.mpris.MediaPlayer2.")).collect());
    let (at, iface) = ("/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player");
    let state = |b: &mut dtbus::Bus, n: &str| b.prop(n, at, iface, "PlaybackStatus").map(|v| v.open().text()).unwrap_or_default();
    let mut best: Option<(i32, String)> = None;
    for n in names {
        let s = match state(&mut b, &n).as_str() { "Playing" => 2, "Paused" => 1, _ => 0 };
        if best.as_ref().is_none_or(|x| s > x.0) {
            best = Some((s, n));
        }
    }
    let Some((s, n)) = best else { return false };
    // one that has nothing in hand has nothing to go on with
    if s == 0 {
        return false;
    }
    let member = match what { "toggle" => "PlayPause", "next" => "Next", "before" => "Previous", _ => "Stop" };
    b.call(&n, at, iface, member, vec![]).is_ok()
}
fn time(m: i32) -> String {
    match (m / 60, m % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

impl Panel {
    /// What is at the right end: each with where it begins and how wide it is.
    pub fn parts(&self) -> Vec<(Part, i32, i32)> {
        let s = &self.side;
        let mut x = self.ui.main().w - 4;
        let mut v = vec![];
        let mut put = |p: Part, w: i32, gap: i32| {
            x -= w;
            v.push((p, x, w));
            x -= gap;
        };
        put(Part::Clock, self.clock_w(), 4);
        put(Part::Bell, BELL_W, 4);
        if s.battery.is_some() || s.bright.is_some() {
            put(Part::Power, PART_W, 0);
        }
        if s.sound.is_some() {
            put(Part::Sound, PART_W, 0);
        }
        if s.link != Link::Nothing {
            put(Part::Net, PART_W, 0);
        }
        if s.blue.is_some() {
            put(Part::Blue, PART_W, 0);
        }
        if s.rec.is_some() {
            put(Part::Rec, 62, 0);
        }
        if s.tunes.is_some() {
            put(Part::Tunes, if self.ui.main().w >= 900 { TUNES_W } else { PART_W }, 0);
        }
        // the windows keep at least half
        let most = ((self.ui.main().w / 2 - 200) / PART_W).clamp(2, 16) as usize;
        for i in 0..s.items.len().min(most) {
            put(Part::Item(i), PART_W, 0);
        }
        for i in 0..self.old_kind().len().min(most.saturating_sub(s.items.len())) {
            put(Part::Docked(i), PART_W, 0);
        }
        v
    }

    /// The windows with an icon, but for those of programs that have one of
    /// the new kind as well.
    fn old_kind(&self) -> Vec<Window> {
        self.side.up.iter().filter(|u| u.1.is_empty() || !self.side.items.iter().any(|i| i.0.title == u.1)).map(|u| u.0).collect()
    }

    pub fn draw_parts(&self) {
        let seen = self.old_kind();
        for (w, _) in self.side.up.iter().filter(|u| !seen.contains(&u.0)) {
            let _ = self.ui.conn.configure_window(*w, &ConfigureWindowAux::new().x(-100));
        }
        let (ui, s, d, h) = (&self.ui, &self.side, self.win, PANEL_H as i32);
        let ink = ui.theme.words(pal::BLACK, pal::FACE).0;
        for (p, x, _) in self.parts() {
            match p {
                Part::Clock | Part::Bell => {}
                Part::Power => match &s.battery {
                    Some(b) => cell(ui, d, x + 3, (h - 10) / 2, ink, b),
                    None => sign(ui, d, ink, x + 6, (h - 13) / 2, &SUN),
                },
                Part::Sound => {
                    if let Some(l) = &s.sound {
                        speaker(ui, d, x + 4, (h - 12) / 2, ink, l.loud, l.mute);
                    }
                }
                Part::Blue => {
                    let on = s.blue != Some(dtblue::Glance::Off);
                    sign(ui, d, if on { ink } else { pal::SHADE }, x + 8, (h - 15) / 2, &RUNE);
                    if s.blue == Some(dtblue::Glance::Connected) {
                        // a dot at either side
                        ui.fill(d, ink, x + 4, h / 2 - 1, 2, 2);
                        ui.fill(d, ink, x + 20, h / 2 - 1, 2, 2);
                    }
                }
                Part::Rec => if let Some(t) = s.rec {
                    let n = t.elapsed().as_secs();
                    ui.fill(d, if n % 2 == 0 { pal::HOT } else { pal::SHADE }, x + 4, h / 2 - 5, 10, 10);
                    ui.text(d, x + 18, (h - ui.ch as i32) / 2, pal::BLACK, pal::FACE, &format!("{}:{:02}", n / 60, n % 60));
                },
                Part::Tunes => {
                    let on = s.tunes.as_ref().is_some_and(|t| t.0);
                    let wide = self.ui.main().w >= 900;
                    let (m, y) = (x + if wide { TUNES_W / 2 } else { PART_W / 2 }, h / 2);
                    let arrow = |x: i32, dir: i32, n: i32| for k in 0..n {
                        ui.fill(d, ink, x + dir * k, y - (n - 1 - k), 1, 2 * (n - 1 - k) + 1);
                    };
                    if on {
                        ui.fill(d, ink, m - 4, y - 6, 3, 12);
                        ui.fill(d, ink, m + 2, y - 6, 3, 12);
                    } else {
                        arrow(m - 3, 1, 8);
                    }
                    if wide {
                        arrow(x + 15, -1, 6);
                        ui.fill(d, ink, x + 8, y - 5, 2, 11);
                        arrow(x + TUNES_W - 16, 1, 6);
                        ui.fill(d, ink, x + TUNES_W - 10, y - 5, 2, 11);
                    }
                }
                Part::Net => match s.link {
                    Link::Wired => sign(ui, d, ink, x + 7, (h - 13) / 2, &PLUG),
                    l => {
                        let n = if let Link::Wifi(n) = l { n as i32 } else { -1 };
                        for k in 0..4 {
                            let lit = n > k * 25 || n == 0 && k == 0;
                            let tall = 3 * (k + 1);
                            ui.fill(d, if lit { ink } else { pal::SHADE }, x + 5 + k * 4, h / 2 + 6 - tall, 3, tall);
                        }
                        if l == Link::Off {
                            sign(ui, d, ui.theme.words(pal::HOT, pal::FACE).0, x + 4, h / 2 - 9, &CROSS[3..9]);
                        }
                    }
                },
                Part::Item(i) => {
                    let (it, pic) = &s.items[i];
                    pic.draw_small(ui, d, x + (PART_W - EDGE) / 2, (h - EDGE) / 2, pal::FACE, &Shortcut { name: it.title.clone(), ..Shortcut::default() });
                }
                Part::Docked(i) => {
                    let _ = ui.conn.configure_window(self.old_kind()[i], &ConfigureWindowAux::new().x(x + (PART_W - EDGE) / 2).y((h - EDGE) / 2));
                }
            }
        }
    }

    /// See what is new. True if the panel has to be drawn again.
    pub fn tick_side(&mut self) -> bool {
        let mut dirty = false;
        if self.side.offer.is_some_and(|t| t <= Instant::now()) {
            self.side.offer = None;
            self.offer_tray();
        }
        if self.side.tunes_at.is_none_or(|t| t.elapsed() > Duration::from_millis(500)) {
            self.side.tunes_at = Some(Instant::now());
            let r = self.ui.recorder().is_some();
            dirty |= r || self.side.rec.is_some();
            self.side.rec = if r { self.side.rec.or(Some(Instant::now())) } else { None };
            let t = self.ui.plays();
            dirty |= t != self.side.tunes;
            self.side.tunes = t;
        }
        while let Ok(s) = self.side.sounds.try_recv() {
            // what the hand on the slider says counts until it lets go
            if self.side.held.is_none() {
                self.side.sound = s;
                dirty = true;
            }
        }
        while let Ok(t) = self.side.system.try_recv() {
            match t {
                system::Told::Link(l) => {
                    dirty |= l != self.side.link;
                    self.side.link = l;
                }
                system::Told::Blue(b) => {
                    dirty |= b != self.side.blue;
                    self.side.blue = b;
                }
                system::Told::Drive(d) => {
                    let gb = d.size as f64 / 1e9;
                    let size = if gb >= 1.0 { format!("{gb:.0} GB") } else { format!("{:.0} MB", d.size as f64 / 1e6) };
                    self.notice(format!("{} is plugged in", d.name), format!("{size}. Click here to open it."), To::Run(format!("dtfiles --drive {}", dtlaunch::quote(&d.id))));
                }
                system::Told::Can(c) => self.side.can = c,
                system::Told::Failed(w, why) => {
                    let what = match w { Way::Sleep => "It can't sleep", Way::Restart => "It can't restart", Way::Off => "It can't shut down" };
                    self.notice(what.into(), why, To::Go(Go::Nowhere));
                }
            }
        }
        while let Ok(t) = self.side.told_items.try_recv() {
            match t {
                items::Told::Items(v) => {
                    // the pictures that stay the same are kept
                    let mut had = std::mem::take(&mut self.side.items);
                    self.side.items = v.into_iter().map(|i| match had.iter().position(|h| (&h.0.icon, &h.0.dir, &h.0.image) == (&i.icon, &i.dir, &i.image)) {
                        Some(k) => (i, had.swap_remove(k).1),
                        None => {
                            let named = Picture::named_in(&i.icon, &i.dir);
                            let p = match &i.image {
                                Some((w, h, px)) if named.is_none() => Picture::of_points(*w, *h, px),
                                _ => named.unwrap_or_else(Picture::none),
                            };
                            (i, p)
                        }
                    }).collect();
                }
                items::Told::Menu(i, part, rows) => {
                    let up = match &self.side.pop {
                        // further in, or back out
                        Some(Pop::Menu(o, at, up, _)) if o.who == i.who && o.at == i.at => {
                            let mut up = up.clone();
                            if up.last() == Some(&part) { up.pop(); } else if *at != part { up.push(*at); }
                            up
                        }
                        Some(_) => continue,
                        None => vec![],
                    };
                    self.show_pop(Pop::Menu(i, part, up, rows));
                }
            }
            dirty = true;
        }
        if self.side.looked.is_none_or(|t| t.elapsed() > Duration::from_secs(4)) {
            self.side.looked = Some(Instant::now());
            let (b, l) = (system::battery(), system::bright());
            if (b, l) != (self.side.battery, self.side.bright) && self.side.held.is_none() {
                (self.side.battery, self.side.bright) = (b, l);
                dirty = true;
            }
            self.warn();
        }
        if self.side.shown.as_ref().is_some_and(|s| s.until <= Instant::now()) {
            if let Some(s) = self.side.shown.take() {
                let _ = self.ui.conn.destroy_window(s.win);
            }
        }
        if dirty && self.side.pop.is_some() {
            self.draw_pop();
        }
        dirty
    }

    /// Say it when the battery is nearly empty, twice at most.
    fn warn(&mut self) {
        let Some(b) = self.side.battery else { return };
        if b.charging || b.rests || b.full > 20 {
            self.side.warned = 101;
            return;
        }
        let step = if b.full <= 5 { 5 } else if b.full <= 15 { 15 } else { return };
        if self.side.warned <= step {
            return;
        }
        self.side.warned = step;
        let left = b.left.map(|m| format!(", about {}", time(m))).unwrap_or_default();
        self.notice(if step == 5 { "The battery is almost empty" } else { "The battery is low" }.into(), format!("{}% left{left}. Plug it in soon.", b.full), To::Go(Go::Nowhere));
    }

    // ---- the keys for loud and bright ----
    /// True if this was one of them.
    pub fn special_key(&mut self, code: u8) -> bool {
        let Some(h) = self.side.keys.iter().find(|k| k.0 == code).map(|k| k.1) else { return false };
        match h {
            Hit::Loud(by) => self.louder(by),
            Hit::Mute | Hit::Mic => {
                let mic = matches!(h, Hit::Mic);
                let _ = self.side.ask_sound.send(if mic { sound::Ask::MicMute } else { sound::Ask::Mute });
                let Some(s) = &mut self.side.sound else { return true };
                if !mic {
                    s.mute = !s.mute;
                    let (m, n) = (s.mute, s.loud);
                    self.show_level(if m { "Sound is off" } else { "Sound" }, (!m).then_some(n));
                } else if let Some(m) = &mut s.mic {
                    m.1 = !m.1;
                    let (n, off) = *m;
                    self.show_level(if off { "Microphone is off" } else { "Microphone" }, (!off).then_some(n));
                }
            }
            Hit::Bright(by) => {
                let Some(b) = self.side.bright else { return true };
                // small steps where a step is a lot
                let by = if b + by < 10 { by / 5 } else { by };
                let n = (b + by).clamp(1, 100);
                self.set_bright(n);
                self.show_level("Brightness", Some(n));
            }
            Hit::Tune(what) => self.tune(what),
        }
        true
    }
    /// Our own player first, then whatever else plays, then ours again.
    fn tune(&mut self, what: &'static str) {
        self.side.tunes_at = None;
        if self.side.tunes.is_some() && self.ui.tell_player(what) {
            return;
        }
        std::thread::spawn(move || {
            if !others_play(what) && what == "toggle" {
                dtui::spawn("dttunes --toggle");
            }
        });
    }
    pub fn louder(&mut self, by: i32) {
        let Some(s) = &mut self.side.sound else { return };
        // turning it up is wanting to hear it
        if s.mute && by > 0 {
            s.mute = false;
            let _ = self.side.ask_sound.send(sound::Ask::Mute);
        }
        s.loud = (s.loud + by).clamp(0, 100);
        let (n, off) = (s.loud, s.mute);
        let _ = self.side.ask_sound.send(sound::Ask::Step(by));
        self.show_level(if off { "Sound is off" } else { "Sound" }, (!off).then_some(n));
    }
    fn set_bright(&mut self, n: i32) {
        self.side.bright = Some(n);
        self.side.looked = Some(Instant::now());
        let _ = self.side.ask_system.send(system::Ask::Bright(n));
    }

    /// A sign in the middle of the screen, for a moment.
    fn show_level(&mut self, what: &'static str, n: Option<i32>) {
        let (w, h, on) = (240, 62, self.ui.main());
        let until = Instant::now() + Duration::from_millis(1500);
        if let Some(s) = &mut self.side.shown {
            (s.until, s.what, s.n) = (until, what, n);
        } else {
            let Ok(win) = self.ui.window((on.x + (on.w - w) / 2) as i16, (on.y + on.h * 3 / 4 - h / 2) as i16, w as u16, h as u16, pal::FACE, EventMask::EXPOSURE, true) else { return };
            self.side.shown = Some(Shown { win, until, what, n });
        }
        let win = self.side.shown.as_ref().map_or(0, |s| s.win);
        let _ = self.ui.conn.map_window(win);
        let _ = self.ui.conn.configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
        self.draw_level(win);
    }
    /// True if it is that window's.
    pub fn draw_level(&self, win: Window) -> bool {
        let Some(s) = self.side.shown.as_ref().filter(|s| s.win == win) else { return false };
        let ui = &self.ui;
        ui.bevel(win, 0, 0, 240, 62, true, pal::FACE);
        ui.text(win, 16, 12, pal::BLACK, pal::FACE, s.what);
        if let Some(n) = s.n {
            let t = format!("{n}%");
            ui.text(win, 224 - ui.text_w(&t), 12, pal::BLACK, pal::FACE, &t);
        }
        ui.bevel(win, 14, 36, 212, 14, false, pal::PAPER);
        // twenty blocks, as such things used to be
        for k in 0..20 {
            if s.n.is_some_and(|n| n >= (k + 1) * 5 || n > 0 && k == 0) {
                ui.fill(win, ui.theme.title, 17 + k * 10 + k / 4, 39, 8, 8);
            }
        }
        true
    }

    // ---- icons that are windows ----
    /// Programs look for whoever holds this to put their icons with.
    fn offer_tray(&self) {
        let (c, bar) = (&self.ui.conn, self.win);
        let tray = self.ui.atom("_NET_SYSTEM_TRAY_S0");
        if c.get_selection_owner(tray).ok().and_then(|r| r.reply().ok()).is_none_or(|r| r.owner != 0) {
            return;
        }
        let _ = c.change_property32(PropMode::REPLACE, bar, self.ui.atom("_NET_SYSTEM_TRAY_ORIENTATION"), AtomEnum::CARDINAL, &[0]);
        let _ = c.set_selection_owner(bar, tray, x11rb::CURRENT_TIME);
        let m = ClientMessageEvent::new(32, self.ui.root, self.ui.atom("MANAGER"), [x11rb::CURRENT_TIME, tray, bar, 0, 0]);
        let _ = c.send_event(false, self.ui.root, EventMask::STRUCTURE_NOTIFY, m);
    }
    /// What is sent to the panel by a program with an icon to dock.
    pub fn dock(&mut self, e: &ClientMessageEvent) -> bool {
        if e.type_ != self.side.a_opcode {
            return false;
        }
        let d = e.data.as_data32();
        let win = d[2];
        if d[1] != 0 || win == 0 || self.side.docked.contains(&win) || self.side.docked.len() >= 24 {
            return false;
        }
        let c = &self.ui.conn;
        let _ = c.change_window_attributes(win, &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY | EventMask::PROPERTY_CHANGE));
        // it may have gone again already, and then nobody would tell us
        if c.get_window_attributes(win).ok().and_then(|r| r.reply().ok()).is_none() {
            return false;
        }
        let _ = c.change_save_set(SetMode::INSERT, win);
        let _ = c.reparent_window(win, self.win, -100, 0);
        let _ = c.configure_window(win, &ConfigureWindowAux::new().width(EDGE as u32).height(EDGE as u32));
        let hello = ClientMessageEvent::new(32, win, self.side.a_xembed, [x11rb::CURRENT_TIME, 0, 0, self.win, 0]);
        let _ = c.send_event(false, win, EventMask::NO_EVENT, hello);
        self.side.docked.push(win);
        self.look_docked(win, self.side.a_info);
        true
    }
    /// An icon can hide itself and come back. True if this one did.
    pub fn look_docked(&mut self, win: Window, what: Atom) -> bool {
        if what != self.side.a_info || !self.side.docked.contains(&win) {
            return false;
        }
        let c = &self.ui.conn;
        // the second number says so; one that says nothing is to be seen
        let up = c.get_property(false, win, what, AtomEnum::ANY, 0, 2).ok().and_then(|r| r.reply().ok()).and_then(|r| r.value32().and_then(|mut v| v.nth(1))).is_none_or(|f| f & 1 != 0);
        let was = self.side.up.iter().any(|u| u.0 == win);
        if up && !was {
            let _ = c.map_window(win);
            let name = c.get_property(false, win, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 64).ok().and_then(|r| r.reply().ok()).map(|r| String::from_utf8_lossy(&r.value).into_owned());
            self.side.up.push((win, name.unwrap_or_default()));
        } else if !up && was {
            let _ = c.unmap_window(win);
            self.side.up.retain(|u| u.0 != win);
        }
        up != was
    }
    pub fn undock(&mut self, win: Window) -> bool {
        let n = self.side.docked.len();
        self.side.docked.retain(|w| *w != win);
        self.side.up.retain(|u| u.0 != win);
        n != self.side.docked.len()
    }
    /// They are to be no larger than their place, whatever they ask.
    pub fn hold_size(&self, e: &ConfigureNotifyEvent) {
        if self.side.docked.contains(&e.window) && (e.width as i32, e.height as i32) != (EDGE, EDGE) {
            let _ = self.ui.conn.configure_window(e.window, &ConfigureWindowAux::new().width(EDGE as u32).height(EDGE as u32));
        }
    }
    // ---- what opens ----
    /// A press on one of the parts. True if it was for us.
    pub fn press_part(&mut self, e: &ButtonPressEvent) -> bool {
        let x = e.event_x as i32;
        let Some((p, at, w)) = self.parts().into_iter().find(|(_, at, w)| (*at..at + w).contains(&x)) else { return false };
        self.side.from = at + w / 2;
        match (p, e.detail) {
            (Part::Clock | Part::Bell, _) => return false,
            (Part::Sound, 4) => self.louder(5),
            (Part::Sound, 5) => self.louder(-5),
            (Part::Sound, 2) => {
                self.side.keys.iter().find(|k| matches!(k.1, Hit::Mute)).map(|k| k.0).map(|k| self.special_key(k));
            }
            (Part::Sound, _) => self.show_pop(Pop::Sound),
            (Part::Power, 1 | 3) => self.show_pop(Pop::Power),
            (Part::Rec, _) => { self.ui.stop_recorder(); }
            (Part::Tunes, 1) => {
                let third = if w > PART_W { (x - at) * 3 / w } else { 1 };
                self.tune(["before", "toggle", "next"][third.clamp(0, 2) as usize]);
            }
            (Part::Tunes, 2 | 3) => { self.ui.tell_player("show"); }
            (Part::Net | Part::Blue, 1 | 3) => {
                let (title, program) = if p == Part::Net { ("Network", "dtlink") } else { ("Bluetooth", "dtblue") };
                match self.tasks.iter().find(|t| t.title == title).map(|t| t.win) {
                    Some(w) => self.activate(w),
                    None => dtui::spawn(program),
                }
            }
            (Part::Item(i), b) => {
                let it = self.side.items[i].0.clone();
                let k = self.ui.conn.size();
                let ask = if !it.menu.is_empty() && (b == 3 || b == 1 && it.only_menu) { items::Ask::Menu(it, 0) } else { items::Ask::Press(it, b, e.root_x as i32 * k, e.root_y as i32 * k) };
                let _ = self.side.ask_items.send(ask);
            }
            _ => {}
        }
        true
    }

    fn measure(&self, p: &Pop) -> (i32, i32) {
        let ch = self.ui.ch as i32;
        match p {
            Pop::Sound => {
                let s = self.side.sound.clone().unwrap_or_default();
                (320, 14 + 50 + if s.mic.is_some() { 50 } else { 0 } + if s.outs.len() > 1 { ch + 8 + s.outs.len() as i32 * LINE } else { 0 } + 4)
            }
            Pop::Power => (300, 14 + if self.side.battery.is_some() { 2 * ch + 14 } else { 0 } + if self.side.bright.is_some() { 50 } else { 0 }),
            Pop::Leave => (388, 142),
            Pop::Menu(_, _, up, rows) => {
                let long = rows.iter().map(|r| if let Row::Entry { label, .. } = r { label.chars().count() as i32 } else { 0 }).max().unwrap_or(0);
                let h: i32 = rows.iter().map(|r| if *r == Row::Line { 8 } else { LINE }).sum();
                (((long + 6) * self.ui.cw as i32).clamp(120, 420), h + 8 + if up.is_empty() { 0 } else { LINE })
            }
        }
    }
    pub fn show_pop(&mut self, p: Pop) {
        let (w, h) = self.measure(&p);
        let on = self.ui.main();
        let (x, y) = match p {
            Pop::Leave => (on.x + (on.w - w) / 2, on.y + (on.h - h) / 2),
            _ => ((on.x + self.side.from - w / 2).clamp(on.x, (on.right() - w - 4).max(on.x)), if self.ui.theme.top { on.y + PANEL_H as i32 } else { (on.bottom() - PANEL_H as i32 - h).max(on.y) }),
        };
        self.side.size = (w, h);
        self.side.hot = None;
        self.side.held = None;
        self.side.pop = Some(p);
        let win = self.side.pop_win;
        let _ = self.ui.conn.configure_window(win, &ConfigureWindowAux::new().x(x).y(y).width(w as u32).height(h as u32).stack_mode(StackMode::ABOVE));
        let _ = self.ui.conn.map_window(win);
        let mask = EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION;
        let _ = self.ui.conn.grab_pointer(true, win, mask, GrabMode::ASYNC, GrabMode::ASYNC, x11rb::NONE, x11rb::NONE, x11rb::CURRENT_TIME);
        self.ui.hold_keys(win, true);
        self.draw_pop();
    }
    pub fn close_pop(&mut self) {
        if self.side.pop.take().is_some() {
            self.side.held = None;
            self.ui.hold_keys(self.side.pop_win, false);
            let _ = self.ui.conn.ungrab_pointer(x11rb::CURRENT_TIME);
            let _ = self.ui.conn.unmap_window(self.side.pop_win);
        }
    }

    /// The sliders in what is open: which one, from the top; what it says,
    /// how far, and whether it is off.
    fn sliders(&self) -> Vec<(i32, &'static str, i32, Option<bool>)> {
        let top = 12;
        match &self.side.pop {
            Some(Pop::Sound) => {
                let Some(s) = &self.side.sound else { return vec![] };
                let mut v = vec![(top, "Sound", s.loud, Some(s.mute))];
                if let Some((n, off)) = s.mic {
                    v.push((top + 50, "Microphone", n, Some(off)));
                }
                v
            }
            Some(Pop::Power) => self.side.bright.map(|n| (top + if self.side.battery.is_some() { 2 * self.ui.ch as i32 + 14 } else { 0 }, "Brightness", n, None)).into_iter().collect(),
            _ => vec![],
        }
    }
    /// The first row of the outputs to choose from.
    fn outs_at(&self) -> i32 {
        12 + 50 * self.sliders().len() as i32 + self.ui.ch as i32 + 6
    }

    pub fn draw_pop(&self) {
        let Some(p) = &self.side.pop else { return };
        let (ui, s, d) = (&self.ui, &self.side, self.side.pop_win);
        let ((w, h), ch) = (s.size, ui.ch as i32);
        let cols = |px: i32| (px / ui.cw as i32).max(0) as usize;
        ui.bevel(d, 0, 0, w, h, true, pal::FACE);
        if let (Pop::Power, Some(b)) = (p, &s.battery) {
            ui.text(d, 14, 12, pal::BLACK, pal::FACE, &format!("Battery {}%", b.full));
            let t = match b.left {
                _ if b.rests => "Plugged in".into(),
                Some(m) if b.charging => format!("Full in about {}", time(m)),
                None if b.charging => "Charging".into(),
                Some(m) => format!("About {} left", time(m)),
                None => "On battery".into(),
            };
            ui.text(d, 14, 14 + ch, pal::SHADE, pal::FACE, &t);
        }
        for (y, what, n, off) in self.sliders() {
            ui.text(d, 14, y, pal::BLACK, pal::FACE, what);
            let t = if off == Some(true) { "off".into() } else { format!("{n}%") };
            ui.text(d, w - 14 - ui.text_w(&t), y, pal::BLACK, pal::FACE, &t);
            let end = self.track_end(off);
            // a groove, how far it is filled, and the knob
            ui.bevel(d, 14, y + ch + 9, end - 14, 6, false, pal::PAPER);
            let at = 14 + (end - 14 - 12) * n.clamp(0, 100) / 100;
            ui.fill(d, if off == Some(true) { pal::SHADE } else { ui.theme.title }, 16, y + ch + 11, at - 16, 2);
            ui.bevel(d, at, y + ch + 3, 12, 18, true, pal::FACE);
            if let Some(off) = off {
                ui.button(d, w - 74, y + ch + 2, 60, 20, if off { "On" } else { "Mute" }, false);
            }
        }
        match p {
            Pop::Sound => {
                let Some(snd) = s.sound.as_ref().filter(|s| s.outs.len() > 1) else { return };
                let top = self.outs_at();
                ui.text(d, 14, top - ch - 4, pal::SHADE, pal::FACE, "Play through");
                for (i, o) in snd.outs.iter().enumerate() {
                    let (fg, bg) = if i == snd.out { (pal::WHITE, pal::TITLE) } else { (pal::BLACK, pal::FACE) };
                    ui.fill(d, bg, 8, top + i as i32 * LINE, w - 16, LINE - 1);
                    ui.text(d, 16, top + i as i32 * LINE + (LINE - ch) / 2, fg, bg, &Ui::cut(&o.1, cols(w - 32)));
                }
            }
            Pop::Power => {}
            Pop::Leave => {
                ui.fill(d, ui.theme.title, 3, 3, w - 6, ch + 8);
                ui.text(d, 12, 7, pal::WHITE, ui.theme.title, "Shut down");
                ui.text(d, 16, ch + 22, pal::BLACK, pal::FACE, "Programs that are open will be closed.");
                ui.text(d, 16, 2 * ch + 24, pal::BLACK, pal::FACE, "Save your work first.");
                for (i, (x, bw, t)) in self.ways().into_iter().enumerate() {
                    let can = i == 3 || s.can[i];
                    ui.bevel(d, x, h - 42, bw, 28, true, pal::FACE);
                    if s.hot == Some(i) && can {
                        ui.fill(d, ui.theme.title, x + 3, h - 18, bw - 6, 2);
                    }
                    ui.text(d, x + (bw - ui.text_w(t)) / 2, h - 42 + (28 - ch) / 2, if can { pal::BLACK } else { pal::SHADE }, pal::FACE, t);
                }
            }
            Pop::Menu(_, _, up, rows) => {
                let mut y = 4;
                let mut k = 0;
                let mut row = |on: bool, y: i32, label: &str, mark: &str, end: &str| {
                    let lit = s.hot == Some(k) && on;
                    let (fg, bg) = if lit { (pal::WHITE, pal::TITLE) } else { (if on { pal::BLACK } else { pal::SHADE }, pal::FACE) };
                    ui.fill(d, bg, 4, y, w - 8, LINE);
                    ui.text(d, 8, y + (LINE - ch) / 2, fg, bg, mark);
                    ui.text(d, 26, y + (LINE - ch) / 2, fg, bg, &Ui::cut(label, cols(w - 26 - 22)));
                    ui.text(d, w - 18, y + (LINE - ch) / 2, fg, bg, end);
                    k += 1;
                };
                if !up.is_empty() {
                    row(true, y, "Back", "<", "");
                    y += LINE;
                }
                for r in rows {
                    match r {
                        Row::Line => {
                            ui.fill(d, pal::SHADE, 8, y + 3, w - 16, 1);
                            ui.fill(d, pal::LIGHT, 8, y + 4, w - 16, 1);
                            y += 8;
                            row(false, -100, "", "", "");
                        }
                        Row::Entry { label, on, tick, more, .. } => {
                            row(*on, y, label, match tick { Some(true) => "x", _ => "" }, if *more { ">" } else { "" });
                            y += LINE;
                        }
                    }
                }
            }
        }
    }
    fn track_end(&self, off: Option<bool>) -> i32 {
        self.side.size.0 - if off.is_some() { 86 } else { 14 }
    }
    /// The buttons of the way out: where, how wide, what.
    fn ways(&self) -> [(i32, i32, &'static str); 4] {
        [(14, 78, "Sleep"), (98, 88, "Restart"), (192, 98, "Shut down"), (296, 78, "Cancel")]
    }
    /// The row of a menu under the mouse, counted with a "Back" first if
    /// there is one.
    fn menu_row(&self, x: i32, y: i32) -> Option<usize> {
        let Some(Pop::Menu(_, _, up, rows)) = &self.side.pop else { return None };
        let mut at = 4;
        let first = (!up.is_empty()).then_some(LINE);
        for (i, h) in first.into_iter().chain(rows.iter().map(|r| if *r == Row::Line { 8 } else { LINE })).enumerate() {
            if (0..self.side.size.0).contains(&x) && y >= at && y < at + h {
                return Some(i);
            }
            at += h;
        }
        None
    }

    fn slide(&mut self, i: usize, x: i32) {
        let Some((_, what, _, off)) = self.sliders().get(i).copied() else { return };
        let end = self.track_end(off);
        let n = ((x - 20) * 100 / (end - 14 - 12)).clamp(0, 100);
        match what {
            "Brightness" => self.set_bright(n.max(1)),
            "Sound" => {
                if let Some(s) = &mut self.side.sound {
                    s.loud = n;
                }
                let _ = self.side.ask_sound.send(sound::Ask::Set(n));
            }
            _ => {
                if let Some(m) = self.side.sound.as_mut().and_then(|s| s.mic.as_mut()) {
                    m.0 = n;
                }
                let _ = self.side.ask_sound.send(sound::Ask::MicSet(n));
            }
        }
        self.draw_pop();
    }

    pub fn move_pop(&mut self, x: i32, y: i32, down: bool) {
        if let Some(i) = self.side.held {
            if down {
                return self.slide(i, x);
            }
            self.let_go();
        }
        let h = self.side.size.1;
        let hot = match &self.side.pop {
            Some(Pop::Leave) => self.ways().iter().position(|(bx, bw, _)| (*bx..bx + bw).contains(&x) && (h - 42..h - 14).contains(&y)),
            Some(Pop::Menu(..)) => self.menu_row(x, y),
            _ => None,
        };
        if hot != self.side.hot {
            self.side.hot = hot;
            self.draw_pop();
        }
    }
    pub fn let_go(&mut self) {
        if self.side.held.take().is_some() {
            let _ = self.side.ask_sound.send(sound::Ask::Look);
        }
    }

    pub fn click_pop(&mut self, x: i32, y: i32, button: u8) {
        let ((w, h), ch) = (self.side.size, self.ui.ch as i32);
        if x < 0 || y < 0 || x >= w || y >= h {
            return self.close_pop();
        }
        if matches!(self.side.pop, Some(Pop::Sound)) && matches!(button, 4 | 5) {
            let by = if button == 4 { 5 } else { -5 };
            if let Some(s) = &mut self.side.sound {
                s.loud = (s.loud + by).clamp(0, 100);
            }
            let _ = self.side.ask_sound.send(sound::Ask::Step(by));
            return self.draw_pop();
        }
        if matches!(button, 4 | 5) {
            return;
        }
        for (i, (sy, what, _, off)) in self.sliders().into_iter().enumerate() {
            if !(sy + ch..sy + ch + 24).contains(&y) {
                continue;
            }
            if off.is_some() && x >= w - 74 {
                let _ = self.side.ask_sound.send(if what == "Sound" { sound::Ask::Mute } else { sound::Ask::MicMute });
            } else if x < self.track_end(off) + 6 {
                self.side.held = Some(i);
                self.slide(i, x);
            }
            return;
        }
        match &self.side.pop {
            Some(Pop::Sound) => {
                let i = (y - self.outs_at()).div_euclid(LINE);
                let out = self.side.sound.as_ref().filter(|s| s.outs.len() > 1 && i >= 0).and_then(|s| s.outs.get(i as usize)).map(|o| o.0.clone());
                if let Some(o) = out {
                    let _ = self.side.ask_sound.send(sound::Ask::Out(o));
                }
            }
            Some(Pop::Leave) => {
                self.move_pop(x, y, false);
                self.choose_way();
            }
            Some(Pop::Menu(..)) => {
                self.side.hot = self.menu_row(x, y);
                self.choose_row();
            }
            _ => {}
        }
    }
    fn choose_way(&mut self) {
        let Some(i) = self.side.hot else { return };
        if i < 3 && !self.side.can[i] {
            return;
        }
        self.close_pop();
        if let Some(w) = [Way::Sleep, Way::Restart, Way::Off].get(i) {
            if *w != Way::Sleep {
                dtchime::play(dtchime::On::Logout);
            }
            let _ = self.side.ask_system.send(system::Ask::Do(*w));
        }
    }
    fn choose_row(&mut self) {
        let (Some(Pop::Menu(it, _, up, rows)), Some(i)) = (&self.side.pop, self.side.hot) else { return };
        let it = it.clone();
        let i = match (up.last(), i) {
            (Some(back), 0) => {
                let _ = self.side.ask_items.send(items::Ask::Menu(it, *back));
                return;
            }
            (Some(_), i) => i - 1,
            (None, i) => i,
        };
        match rows.get(i) {
            Some(Row::Entry { id, on: true, more: true, .. }) => {
                let _ = self.side.ask_items.send(items::Ask::Menu(it, *id));
            }
            Some(Row::Entry { id, on: true, .. }) => {
                let _ = self.side.ask_items.send(items::Ask::Pick(it, *id));
                self.close_pop();
            }
            _ => {}
        }
    }
    /// The arrows and Enter, in what has rows or buttons.
    pub fn pop_key(&mut self, k: dtui::Key) {
        use dtui::Key;
        let n = match &self.side.pop {
            Some(Pop::Leave) => 4,
            Some(Pop::Menu(_, _, up, rows)) => rows.len() + !up.is_empty() as usize,
            _ => 0,
        } as isize;
        let by = match k {
            Key::Escape => return self.close_pop(),
            Key::Enter if matches!(self.side.pop, Some(Pop::Leave)) => return self.choose_way(),
            Key::Enter => return self.choose_row(),
            Key::Down | Key::Right | Key::Tab => 1,
            Key::Up | Key::Left => -1,
            _ => return,
        };
        let fits = |i: isize| match &self.side.pop {
            Some(Pop::Leave) => i == 3 || self.side.can[i as usize],
            Some(Pop::Menu(_, _, up, rows)) => match i - !up.is_empty() as isize {
                -1 => true,
                r => matches!(rows[r as usize], Row::Entry { on: true, .. }),
            },
            _ => false,
        };
        let from = self.side.hot.map_or(if by > 0 { -1 } else { n }, |i| i as isize);
        self.side.hot = (1..=n).map(|s| (from + by * s).rem_euclid(n)).find(|i| fits(*i)).map(|i| i as usize);
        self.draw_pop();
    }
}
