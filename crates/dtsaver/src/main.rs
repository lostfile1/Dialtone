//! dtsaver - the screensaver, and the lock.
//!
//! dtsaver                waits until nobody has touched anything for a while
//! dtsaver --show [NAME]  shows one now
//! dtsaver --lock         locks the screen now
//!
//! The lock keeps out who passes by. It is a program like any other: who
//! can reach another console of this computer can stop it.

use dtsaver::*;
use dtui::{pal, Key, Keymap, Res, Theme, Ui, SAVER_ON};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::screensaver::ConnectionExt as _;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

/// Whoever waits holds this selection.
const HERE: &str = "_DT_SAVER";

struct Rng(u32);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
    fn to(&mut self, n: i32) -> i32 {
        (self.next() % n.max(1) as u32) as i32
    }
    fn unit(&mut self) -> f32 {
        self.next() as f32 / u32::MAX as f32
    }
}

struct Flyer {
    x: f32,
    y: f32,
    size: i32,
    speed: f32,
    kind: usize,
}

enum Scene {
    Phones(Vec<Flyer>, Vec<Vec<(Pixmap, Pixmap)>>),
    Stars(Vec<[f32; 3]>),
    /// two shapes of four corners, each with where it was before
    Lines(Vec<Vec<[[f32; 4]; 4]>>),
    /// what falls or flies at one time of the year
    Season(usize, Vec<Flyer>),
    World,
    Clock,
    Blank,
}

struct Saver {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    /// off, or since when it is shown
    on: Option<Instant>,
    locked: bool,
    scene: Scene,
    rng: Rng,
    typed: String,
    said: &'static str,
    asked: Option<Instant>,
    wrong: u32,
    mouse: Option<(i16, i16)>,
    /// whom the keyboard belonged to
    had: Window,
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let what = args.first().map_or("", String::as_str);
    if !matches!(what, "" | "--show" | "--lock") {
        eprintln!("usage: dtsaver [--show [NAME] | --lock]");
        std::process::exit(2);
    }
    if what == "--lock" && !has_lock() {
        let ui = Ui::new()?;
        ui.notify("The screen isn't locked", "Choose a passphrase first: Look & Settings, Screen.", dtui::Go::Nowhere);
        ui.conn.get_input_focus()?.reply()?;
        dtui::add_own_dir_to_path();
        dtui::spawn("dtsettings --screen");
        return Ok(());
    }
    let ui = Ui::new()?;
    let here = ui.atom(HERE);
    let other = ui.conn.get_selection_owner(here)?.reply()?.owner;
    if what != "--show" && other != 0 {
        // the one that waits does it
        if what == "--lock" {
            let m = ClientMessageEvent::new(32, other, here, [1, 0, 0, 0, 0]);
            ui.conn.send_event(false, other, EventMask::NO_EVENT, m)?;
            ui.conn.get_input_focus()?.reply()?;
        }
        return Ok(());
    }
    let mask = EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::POINTER_MOTION | EventMask::VISIBILITY_CHANGE | EventMask::EXPOSURE;
    let win = ui.window(0, 0, ui.sw, ui.sh, 0, mask, true)?;
    let buf = ui.conn.generate_id()?;
    // nothing to see in the pointer while it is on
    let bit = ui.conn.generate_id()?;
    ui.conn.create_pixmap(1, bit, ui.root, 1, 1)?;
    let gc = ui.conn.generate_id()?;
    ui.conn.create_gc(gc, bit, &CreateGCAux::new().foreground(0))?;
    ui.conn.poly_fill_rectangle(bit, gc, &[Rectangle { x: 0, y: 0, width: 1, height: 1 }])?;
    let cur = ui.conn.generate_id()?;
    ui.conn.create_cursor(cur, bit, bit, 0, 0, 0, 0, 0, 0, 0, 0)?;
    ui.conn.change_window_attributes(win, &ChangeWindowAttributesAux::new().cursor(cur))?;
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.subsec_nanos()) | 1;
    let keys = ui.keymap()?;
    let once = what != "";
    if !once {
        ui.conn.set_selection_owner(win, here, x11rb::CURRENT_TIME)?;
    }
    ui.watch_screens();
    ui.conn.screensaver_query_version(1, 1)?;
    let mut s = Saver { ui, win, buf, on: None, locked: false, scene: Scene::Blank, rng: Rng(seed), typed: String::new(), said: "", asked: None, wrong: 0, mouse: None, had: 0 };
    if once {
        let name = args.get(1).cloned().unwrap_or_else(saver);
        s.begin(if name == "off" { "phones" } else { &name }, what == "--lock");
        if s.on.is_none() {
            return Err("the keyboard or the mouse is held by another program".into());
        }
    }
    let mut night = dtsaver::night::Night::default();
    loop {
        while !once && night.tick(&s.ui) && s.on.is_none() {
            std::thread::sleep(Duration::from_millis(40));
        }
        while let Some(ev) = s.ui.conn.poll_for_event()? {
            s.event(ev, &keys, here);
        }
        if s.on.is_none() {
            if once {
                return Ok(());
            }
            if s.ui.other_size() {
                dtui::begin_again(&[]);
            }
            let (which, wait) = (saver(), minutes() * 60_000);
            let idle = s.ui.conn.screensaver_query_info(s.ui.root)?.reply()?.ms_since_user_input as u64;
            if which != "off" && idle > wait && !s.watching() {
                let lock = dtui::setting("lock").as_deref() == Some("on") && has_lock();
                s.begin(&which, lock);
            }
            if s.on.is_none() {
                // hearing at once when somebody asks for the lock
                for _ in 0..12 {
                    std::thread::sleep(Duration::from_millis(80));
                    if let Some(ev) = s.ui.conn.poll_for_event()? {
                        s.event(ev, &keys, here);
                        break;
                    }
                }
                continue;
            }
        }
        s.draw();
        s.ui.flush();
        std::thread::sleep(Duration::from_millis(if matches!(s.scene, Scene::World | Scene::Clock) { 120 } else { 33 }));
    }
}

impl Saver {
    /// Is there something over the whole screen, like a film?
    fn watching(&self) -> bool {
        let c = &self.ui.conn;
        let Some(t) = c.query_tree(self.ui.root).ok().and_then(|r| r.reply().ok()) else { return false };
        t.children.iter().rev().take(12).any(|w| {
            let up = c.get_window_attributes(*w).ok().and_then(|r| r.reply().ok()).is_some_and(|a| a.map_state == MapState::VIEWABLE && a.class == WindowClass::INPUT_OUTPUT);
            up && c.get_geometry(*w).ok().and_then(|r| r.reply().ok()).is_some_and(|g| self.ui.screens.iter().any(|s| g.x as i32 <= s.x && g.y as i32 <= s.y && g.x as i32 + g.width as i32 >= s.right() && g.y as i32 + g.height as i32 >= s.bottom()))
        })
    }
    fn begin(&mut self, which: &str, lock: bool) {
        self.ui.theme = Theme::load();
        self.ui.look_at_screens();
        let c = &self.ui.conn;
        self.had = c.get_input_focus().ok().and_then(|r| r.reply().ok()).map_or(0, |f| f.focus);
        let _ = c.configure_window(self.win, &ConfigureWindowAux::new().width(self.ui.sw as u32).height(self.ui.sh as u32).stack_mode(StackMode::ABOVE));
        let _ = c.map_window(self.win);
        // everything that is pressed comes here, or it isn't shown at all
        let mut held = false;
        self.ui.close_menus();
        for _ in 0..40 {
            let k = c.grab_keyboard(true, self.win, x11rb::CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC).ok().and_then(|r| r.reply().ok()).is_some_and(|r| r.status == GrabStatus::SUCCESS);
            let m = c.grab_pointer(true, self.win, EventMask::BUTTON_PRESS | EventMask::POINTER_MOTION, GrabMode::ASYNC, GrabMode::ASYNC, self.win, x11rb::NONE, x11rb::CURRENT_TIME).ok().and_then(|r| r.reply().ok()).is_some_and(|r| r.status == GrabStatus::SUCCESS);
            if k && m {
                held = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        if !held {
            let _ = c.ungrab_keyboard(x11rb::CURRENT_TIME);
            let _ = c.ungrab_pointer(x11rb::CURRENT_TIME);
            let _ = c.unmap_window(self.win);
            if lock {
                self.ui.notify("The screen isn't locked", "Another program holds the keyboard or the mouse. Close its menu and try again.", dtui::Go::Nowhere);
            }
            return;
        }
        // so that nothing else pops up meanwhile
        let _ = c.set_selection_owner(self.win, self.ui.atom(SAVER_ON), x11rb::CURRENT_TIME);
        let _ = c.create_pixmap(self.ui.depth, self.buf, self.win, self.ui.sw, self.ui.sh);
        (self.on, self.locked, self.mouse, self.asked) = (Some(Instant::now()), lock, None, None);
        self.typed.clear();
        self.said = "";
        self.scene = self.build(which);
    }
    fn end(&mut self) {
        let c = &self.ui.conn;
        let _ = c.ungrab_keyboard(x11rb::CURRENT_TIME);
        let _ = c.ungrab_pointer(x11rb::CURRENT_TIME);
        let _ = c.unmap_window(self.win);
        let _ = c.free_pixmap(self.buf);
        let _ = c.set_selection_owner(x11rb::NONE, self.ui.atom(SAVER_ON), x11rb::CURRENT_TIME);
        if let Scene::Phones(_, p) = &self.scene {
            for (a, b) in p.iter().flatten() {
                let _ = c.free_pixmap(*a);
                let _ = c.free_pixmap(*b);
            }
        }
        self.scene = Scene::Blank;
        (self.on, self.locked) = (None, false);
        // give back what had the keyboard, so that typing goes on
        if self.had > 1 {
            let _ = c.set_input_focus(InputFocus::PARENT, self.had, x11rb::CURRENT_TIME);
        }
        let _ = c.get_input_focus().map(|r| r.reply());
    }

    fn event(&mut self, ev: Event, keys: &Keymap, here: Atom) {
        // a screen that comes or grows while we are up has to be covered too
        if self.ui.screens_changed(&ev) && self.on.is_some() {
            let (c, u) = (&self.ui.conn, &self.ui);
            let _ = c.configure_window(self.win, &ConfigureWindowAux::new().x(0).y(0).width(u.sw as u32).height(u.sh as u32).stack_mode(StackMode::ABOVE));
            let _ = c.free_pixmap(self.buf);
            let _ = c.create_pixmap(u.depth, self.buf, self.win, u.sw, u.sh);
        }
        match ev {
            Event::ClientMessage(e) if e.type_ == here => {
                if has_lock() {
                    if self.on.is_some() { self.locked = true } else { self.begin(&Some(saver()).filter(|s| s != "off").unwrap_or("blank".into()), true) }
                }
            }
            Event::SelectionClear(e) if e.selection == here => std::process::exit(0),
            _ if self.on.is_none() => {}
            Event::VisibilityNotify(e) if e.state != Visibility::UNOBSCURED => {
                let _ = self.ui.conn.configure_window(self.win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
            }
            Event::MotionNotify(e) => {
                let (x, y) = *self.mouse.get_or_insert((e.root_x, e.root_y));
                if (e.root_x - x).abs() + (e.root_y - y).abs() > 12 {
                    self.stir(None);
                }
            }
            Event::ButtonPress(_) => self.stir(None),
            Event::KeyPress(e) => self.stir(Some(keys.lookup(e.detail, u16::from(e.state)))),
            _ => {}
        }
    }
    /// Somebody is there.
    fn stir(&mut self, k: Option<Key>) {
        // whatever began it may still be moving
        if self.on.is_some_and(|t| t.elapsed() < Duration::from_millis(400)) {
            return;
        }
        if !self.locked {
            return self.end();
        }
        let first = self.asked.is_none();
        self.asked = Some(Instant::now());
        match k {
            Some(Key::Char(c)) if self.typed.chars().count() < 200 => {
                self.typed.push(c);
                self.said = "";
            }
            Some(Key::Backspace) => {
                self.typed.pop();
            }
            Some(Key::Escape) if !first => {
                self.typed.clear();
                self.asked = None;
            }
            Some(Key::Enter) if !self.typed.is_empty() => {
                self.said = "Looking...";
                self.draw();
                self.ui.flush();
                let good = opens(&self.typed);
                self.typed.clear();
                if good {
                    self.wrong = 0;
                    return self.end();
                }
                self.wrong += 1;
                self.said = "That isn't it.";
                self.draw();
                self.ui.flush();
                // guessing gets slower
                std::thread::sleep(Duration::from_millis(500 * self.wrong.min(10) as u64));
                self.asked = Some(Instant::now());
            }
            _ => {}
        }
    }

    // ---- what there is to see ----
    fn build(&mut self, which: &str) -> Scene {
        let (w, h) = (self.ui.sw as i32, self.ui.sh as i32);
        match which {
            "stars" => Scene::Stars((0..260).map(|_| [self.rng.unit() * 2.0 - 1.0, self.rng.unit() * 2.0 - 1.0, self.rng.unit()]).collect()),
            "lines" => Scene::Lines((0..2).map(|_| {
                let four: [[f32; 4]; 4] = std::array::from_fn(|_| [self.rng.unit() * w as f32, self.rng.unit() * h as f32, 3.0 + self.rng.unit() * 5.0, 2.0 + self.rng.unit() * 5.0]);
                vec![four]
            }).collect()),
            "petals" | "fireflies" | "leaves" | "snow" => {
                let k = ["petals", "fireflies", "leaves", "snow"].iter().position(|n| *n == which).unwrap_or(0);
                let n = (w * h / [9_000, 14_000, 14_000, 3_600][k]).clamp(20, 900);
                let mut v: Vec<Flyer> = (0..n).map(|_| {
                    let size = 1 + self.rng.to(3);
                    Flyer { x: self.rng.to(w) as f32, y: self.rng.to(h) as f32, size, speed: 0.5 + size as f32 * 0.35 + self.rng.unit() * 0.5, kind: self.rng.to(1000) as usize }
                }).collect();
                v.sort_by_key(|f| f.size);
                Scene::Season(k, v)
            }
            "world" => Scene::World,
            "clock" => Scene::Clock,
            "blank" => Scene::Blank,
            _ => {
                let mut v: Vec<Flyer> = (0..(w * h / 90_000).clamp(8, 28)).map(|i| {
                    let size = 2 + self.rng.to(3);
                    Flyer { x: self.rng.to(w + 200) as f32, y: self.rng.to(h) as f32 - 60.0, size, speed: 0.6 + size as f32 * 0.45 + self.rng.unit() * 0.5, kind: if i % 5 == 4 { 1 } else { 0 } }
                }).collect();
                // the far ones first, so that near ones pass before them
                v.sort_by_key(|f| f.size);
                Scene::Phones(v, self.pictures())
            }
        }
    }
    /// Telephones with wings at three sizes and four beats, and letters.
    fn pictures(&self) -> Vec<Vec<(Pixmap, Pixmap)>> {
        let t = &self.ui.theme;
        let wing = |beat: usize, x: i32, y: i32| -> bool {
            // two feathers of a wing, up, level and down
            let tip = [-7, -3, 1, -3][beat];
            let dx = x - 14;
            (0..9).contains(&dx) && { let y0 = 6 + tip * dx / 8; y >= y0 && y <= y0 + 4 - dx / 3 }
        };
        let draw = |name: &str, beat: Option<usize>| -> (i32, i32, Vec<u32>) {
            let px = dtui::icon(name, t).unwrap_or([0; 256]);
            let (w, h) = (26, 22);
            let mut out = vec![0u32; (w * h) as usize];
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) as usize;
                    if let Some(b) = beat {
                        if wing(b, x, y - 3) {
                            out[i] = if (x + y) % 4 == 0 { 0xffc8d4e8 } else { 0xffffffff };
                        }
                    }
                    if (0..16).contains(&x) && (5..21).contains(&y) {
                        let p = px[((y - 5) * 16 + x) as usize];
                        if p >> 24 > 0 {
                            out[i] = p;
                        }
                    }
                }
            }
            (w, h, out)
        };
        let mut kinds = vec![(0..4).map(|b| draw("phone", Some(b))).collect::<Vec<_>>(), vec![draw("mail", None)]];
        kinds.iter_mut().map(|k| {
            (2..=4).flat_map(|z| k.iter().map(move |p| (z, p))).filter_map(|(z, (w, h, px))| {
                let c = &self.ui.conn;
                let (sw, sh) = ((w * z) as usize, (h * z) as usize);
                let big: Vec<u32> = (0..sw * sh).map(|i| px[(i / sw) / z as usize * *w as usize + (i % sw) / z as usize]).collect();
                let (a, b) = (c.generate_id().ok()?, c.generate_id().ok()?);
                c.create_pixmap(self.ui.depth, a, self.win, sw as u16, sh as u16).ok()?;
                c.create_pixmap(1, b, self.win, sw as u16, sh as u16).ok()?;
                self.ui.picture(a, 0, 0, sw, &big.iter().map(|p| p & 0xffffff).collect::<Vec<_>>());
                let gc = c.generate_id().ok()?;
                c.create_gc(gc, b, &CreateGCAux::new().foreground(0)).ok()?;
                c.poly_fill_rectangle(b, gc, &[Rectangle { x: 0, y: 0, width: sw as u16, height: sh as u16 }]).ok()?;
                let _ = c.change_gc(gc, &ChangeGCAux::new().foreground(1));
                let r: Vec<Rectangle> = px.iter().enumerate().filter(|(_, p)| **p >> 24 > 0).map(|(i, _)| Rectangle { x: (i as i32 % w * z) as i16, y: (i as i32 / w * z) as i16, width: z as u16, height: z as u16 }).collect();
                let _ = c.poly_fill_rectangle(b, gc, &r);
                let _ = c.free_gc(gc);
                Some((a, b))
            }).collect()
        }).collect()
    }

    fn draw(&mut self) {
        let Some(since) = self.on else { return };
        let ms = since.elapsed().as_millis() as u64;
        let (w, h) = (self.ui.sw as i32, self.ui.sh as i32);
        let b = self.buf;
        let t = self.ui.theme;
        let mut scene = std::mem::replace(&mut self.scene, Scene::Blank);
        let mut stars = false;
        self.ui.fill(b, 0, 0, 0, w, h);
        match &mut scene {
            Scene::Blank => {}
            Scene::Stars(v) => {
                for s in v.iter_mut() {
                    s[2] -= 0.006;
                    if s[2] <= 0.02 {
                        *s = [self.rng.unit() * 2.0 - 1.0, self.rng.unit() * 2.0 - 1.0, 1.0];
                    }
                    let (x, y) = ((s[0] / s[2] + 1.0) * w as f32 / 2.0, (s[1] / s[2] + 1.0) * h as f32 / 2.0);
                    let near = 1.0 - s[2];
                    let z = 1 + (near * near * 6.0) as i32;
                    if x > -9.0 && y > -9.0 && x < w as f32 + 9.0 && y < h as f32 + 9.0 {
                        let tint = if (s[0] * 9e4) as i32 % 6 == 0 { t.accent } else if (s[1] * 9e4) as i32 % 7 == 0 { t.title2 } else { 0xffffff };
                        self.ui.fill(b, dtui::mix(0x101018, tint, 0.4 + near * 0.6), x as i32, y as i32, z, z);
                    }
                }
            }
            Scene::Lines(v) => {
                for (k, tail) in v.iter_mut().enumerate() {
                    let mut now = *tail.last().unwrap();
                    for p in &mut now {
                        for (i, end) in [(0, w as f32), (1, h as f32)] {
                            p[i] += p[i + 2];
                            if p[i] < 0.0 || p[i] > end {
                                p[i + 2] = -p[i + 2];
                                p[i] = p[i].clamp(0.0, end);
                            }
                        }
                    }
                    tail.push(now);
                    if tail.len() > 28 {
                        tail.remove(0);
                    }
                    let n = tail.len();
                    for (i, s) in tail.iter().enumerate().step_by(3) {
                        let c = [t.title2, t.hot][k];
                        let c = dtui::mix(0, dtui::mix(c, t.accent, i as f32 / n as f32), 0.2 + 0.8 * i as f32 / n as f32);
                        let _ = self.ui.conn.change_gc(self.ui.gc, &ChangeGCAux::new().foreground(c).line_width(2));
                        let pts: Vec<Point> = [0, 1, 2, 3, 0].iter().map(|q| Point { x: s[*q][0] as i16, y: s[*q][1] as i16 }).collect();
                        let _ = self.ui.conn.poly_line(CoordMode::ORIGIN, b, self.ui.gc, &pts);
                    }
                }
            }
            Scene::Phones(v, pics) => {
                for f in v.iter_mut() {
                    f.x -= f.speed * 1.6;
                    f.y += f.speed * 0.7;
                    let (pw, ph) = (26 * f.size, 22 * f.size);
                    if f.x < -(pw as f32) || f.y > h as f32 {
                        // in again from the right or from above
                        if self.rng.to(w + h) < w {
                            (f.x, f.y) = (self.rng.to(w + pw) as f32 + pw as f32, -(ph as f32));
                        } else {
                            (f.x, f.y) = (w as f32, self.rng.to(h) as f32 - ph as f32);
                        }
                    }
                    let set = &pics[f.kind];
                    let beats = set.len() / 3;
                    let beat = (ms / (150 - f.size as u64 * 15)) as usize % beats.max(1);
                    let Some((p, m)) = set.get((f.size - 2) as usize * beats + beat) else { continue };
                    let (x, y) = (f.x as i16, f.y as i16);
                    let c = &self.ui.conn;
                    let _ = c.change_gc(self.ui.gc, &ChangeGCAux::new().clip_mask(*m).clip_x_origin(x as i32).clip_y_origin(y as i32));
                    let _ = c.copy_area(*p, b, self.ui.gc, 0, 0, x, y, pw as u16, ph as u16);
                    let _ = c.change_gc(self.ui.gc, &ChangeGCAux::new().clip_mask(x11rb::NONE));
                }
            }
            Scene::Season(k, v) => {
                let at = ms as f32 / 1000.0;
                let (sky, ground) = [(0x1c1428, 0x2c2038), (0x060e18, 0x0a1a16), (0x1c100c, 0x2c1a10), (0x0a1224, 0xc8d4e4)][*k];
                self.ui.fill(b, sky, 0, 0, w, h);
                // low hills, in steps as wide as a point of old
                for x in (0..w).step_by(4) {
                    let f = x as f32 / h as f32;
                    let y = h - h / 12 - (h as f32 * 0.03 * (f * 2.3 + 1.0).sin() + h as f32 * 0.012 * (f * 7.0).sin()) as i32;
                    self.ui.fill(b, ground, x, y / 4 * 4, 4, h - y / 4 * 4);
                }
                for f in v.iter_mut() {
                    let own = f.kind as f32;
                    if *k == 1 {
                        // they wander, and glow for a moment now and then
                        f.x += (at * 0.7 + own).sin() * 0.9 * f.speed;
                        f.y += (at * 0.9 + own * 1.7).cos() * 0.5 * f.speed;
                        let glow = ((at * (0.8 + own % 7.0 * 0.12) + own).sin() - 0.2).max(0.0) / 0.8;
                        let (x, y, s) = ((f.x as i32).rem_euclid(w), h / 4 + (f.y as i32).rem_euclid(h * 3 / 4), f.size + 1);
                        if glow > 0.05 {
                            for (r, by) in [(3, 0.16), (1, 0.45)] {
                                let c = dtui::mix(sky, 0xb8e040, glow * by);
                                self.ui.fill(b, c, x - r * s, y - (r - 1).max(0) * s, (2 * r + 1) * s, (2 * r - 1) * s);
                                self.ui.fill(b, c, x - (r - 1).max(0) * s, y - r * s, (2 * r - 1) * s, (2 * r + 1) * s);
                            }
                        }
                        self.ui.fill(b, dtui::mix(0x1c2818, 0xf4ffa0, glow), x, y, s, s);
                        continue;
                    }
                    f.y += f.speed * [1.0, 0.0, 1.3, 1.1][*k];
                    f.x += (at * [1.1, 0.0, 1.6, 0.6][*k] + own).sin() * f.speed * [1.2, 0.0, 1.8, 0.6][*k] + [0.5, 0.0, 0.4, 0.2][*k];
                    if f.y > h as f32 {
                        (f.x, f.y) = (self.rng.to(w) as f32, -24.0);
                    }
                    let (x, y, s) = ((f.x as i32).rem_euclid(w), f.y as i32, f.size);
                    // turning as it comes down: wide, then narrow
                    let turn = ((at * 2.2 + own) as i32).rem_euclid(4);
                    match *k {
                        0 => {
                            let c = [0xf4a8c4, 0xffd6e2, 0xd6709c][f.kind % 3];
                            let (pw, ph) = [(3, 2), (2, 2), (2, 3), (3, 1)][turn as usize];
                            self.ui.fill(b, c, x, y, pw * (s + 1), ph * (s + 1));
                            self.ui.fill(b, dtui::mix(c, 0xffffff, 0.4), x, y, s + 1, s + 1);
                        }
                        2 => {
                            let c = [0xe87828, 0xb84028, 0xf2b240, 0xc48c1c, 0x9c4c1c][f.kind % 5];
                            // a pointed leaf with a stalk, four ways round
                            const LEAF: [&str; 7] = ["...#...", "..###..", "#.###.#", "#######", ".#####.", "..###..", "...+..."];
                            for (j, r) in LEAF.iter().enumerate() {
                                for (i, p) in r.bytes().enumerate().filter(|p| p.1 != b'.') {
                                    let (i, j) = match turn { 0 => (i, j), 1 => (6 - j, i), 2 => (6 - i, 6 - j), _ => (j, 6 - i) };
                                    self.ui.fill(b, if p == b'+' || i == 3 { dtui::mix(c, 0, 0.3) } else { c }, x + i as i32 * s, y + j as i32 * s, s, s);
                                }
                            }
                        }
                        _ => {
                            let c = dtui::mix(0x8898b8, 0xffffff, s as f32 / 3.0);
                            self.ui.fill(b, c, x, y, s + 1, s + 1);
                            if s == 3 && f.kind % 4 == 0 {
                                self.ui.fill(b, c, x - 3, y + 1, 10, 2);
                                self.ui.fill(b, c, x + 1, y - 3, 2, 10);
                            }
                        }
                    }
                }
            }
            Scene::Clock => self.clock(ms),
            Scene::World => stars = !self.world(w, h),
        }
        if stars {
            // no world to look at
            scene = self.build("stars");
        }
        self.scene = scene;
        if self.locked && self.asked.is_some_and(|a| a.elapsed() < Duration::from_secs(20)) {
            self.door();
        } else if self.locked {
            self.typed.clear();
            self.asked = None;
        }
        let _ = self.ui.conn.copy_area(b, self.win, self.ui.gc, 0, 0, 0, 0, w as u16, h as u16);
    }
    /// The world that the world browser is in, as it goes on there.
    fn world(&self, w: i32, h: i32) -> bool {
        let c = &self.ui.conn;
        let v: Vec<u32> = c.get_property(false, self.ui.root, self.ui.atom("_DIALTONE_VIEW"), AtomEnum::CARDINAL, 0, 3).ok().and_then(|r| r.reply().ok()).and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default();
        let [pix, vw, vh] = v[..] else { return false };
        if !(16..=4000).contains(&vw) || !(16..=4000).contains(&vh) {
            return false;
        }
        let Some(i) = c.get_image(ImageFormat::Z_PIXMAP, pix, 0, 0, vw as u16, vh as u16, !0).ok().and_then(|r| r.reply().ok()).filter(|i| i.data.len() == (vw * vh * 4) as usize) else { return false };
        // it fills the screen; what doesn't fit is cut off
        let (vw, vh) = (vw as i32, vh as i32);
        let k = (w as f32 / vw as f32).max(h as f32 / vh as f32);
        let (ox, oy) = ((vw as f32 - w as f32 / k) / 2.0, (vh as f32 - h as f32 / k) / 2.0);
        let cols: Vec<usize> = (0..w).map(|x| ((ox + x as f32 / k) as i32).clamp(0, vw - 1) as usize * 4).collect();
        let mut px = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            let row = ((oy + y as f32 / k) as i32).clamp(0, vh - 1) as usize * vw as usize * 4;
            px.extend(cols.iter().map(|c| u32::from_le_bytes([i.data[row + c], i.data[row + c + 1], i.data[row + c + 2], 0])));
        }
        self.ui.picture(self.buf, 0, 0, w as usize, &px);
        true
    }
    fn clock(&self, ms: u64) {
        const DIGITS: [[u8; 7]; 11] = [
            [14, 17, 19, 21, 25, 17, 14], [4, 12, 4, 4, 4, 4, 14], [14, 17, 1, 2, 4, 8, 31], [31, 2, 4, 2, 1, 17, 14], [2, 6, 10, 18, 31, 2, 2], [31, 16, 30, 1, 1, 17, 14],
            [6, 8, 16, 30, 17, 17, 14], [31, 1, 2, 4, 8, 8, 8], [14, 17, 17, 14, 17, 17, 14], [14, 17, 17, 15, 1, 2, 12], [0, 4, 4, 0, 4, 4, 0],
        ];
        let tm = unsafe {
            let t = libc::time(std::ptr::null_mut());
            let mut tm: libc::tm = std::mem::zeroed();
            libc::localtime_r(&t, &mut tm);
            tm
        };
        let hour = if self.ui.theme.clock24 { tm.tm_hour } else { (tm.tm_hour + 11) % 12 + 1 };
        let ds = [hour / 10, hour % 10, 10, tm.tm_min / 10, tm.tm_min % 10];
        let z = (self.ui.main().w / 60).max(4);
        let (cw, ch) = (z * 29, z * 7);
        // from one edge to the other and back, so that nothing burns in
        let sway = |span: i32, secs: u64| { let p = (ms % (secs * 2000)) as f32 / (secs * 1000) as f32; ((if p < 1.0 { p } else { 2.0 - p }) * span.max(1) as f32) as i32 };
        let on = self.ui.main();
        let (x0, y0) = (on.x + sway(on.w - cw, 41), on.y + sway(on.h - ch, 29));
        let c = dtui::readable(self.ui.theme.title2, 0);
        for (i, d) in ds.iter().enumerate() {
            if i == 0 && *d == 0 && !self.ui.theme.clock24 || *d == 10 && ms / 500 % 2 == 1 {
                continue;
            }
            for (y, row) in DIGITS[*d as usize].iter().enumerate() {
                for x in 0..5 {
                    if row >> (4 - x) & 1 == 1 {
                        self.ui.fill(self.buf, c, x0 + (i as i32 * 6 + x) * z, y0 + y as i32 * z, z - 1, z - 1);
                    }
                }
            }
        }
    }
    /// Where the passphrase goes.
    fn door(&self) {
        let (ui, b) = (&self.ui, self.buf);
        let (bw, bh) = (360, 132);
        let on = self.ui.main();
        let (x, y) = (on.x + (on.w - bw) / 2, on.y + (on.h - bh) / 2);
        ui.bevel(b, x, y, bw, bh, true, pal::FACE);
        ui.fill(b, ui.theme.title, x + 3, y + 3, bw - 6, 22);
        ui.text(b, x + 12, y + 7, pal::WHITE, ui.theme.title, "Locked");
        let who = std::env::var("USER").unwrap_or_default();
        ui.text(b, x + 16, y + 38, pal::BLACK, pal::FACE, &dtui::Ui::cut(&format!("Passphrase{}", if who.is_empty() { String::new() } else { format!(" of {who}") }), 36));
        ui.bevel(b, x + 16, y + 58, bw - 32, 28, false, pal::FIELD);
        let n = self.typed.chars().count().min(30) as i32;
        for i in 0..n {
            ui.fill(b, pal::BLACK, x + 26 + i * 10, y + 69, 6, 6);
        }
        ui.text(b, x + 24 + n * 10, y + 64, pal::BLACK, pal::FIELD, "_");
        let caps = "Enter: open   Esc: hide this";
        ui.text(b, x + 16, y + 100, if self.said.is_empty() { pal::SHADE } else { pal::HOT }, pal::FACE, &dtui::Ui::cut(&(if self.said.is_empty() { caps } else { self.said }), ((bw - 32) / ui.cw as i32) as usize));
    }
}
