//! dtgreet - the screen where one logs in, for LightDM. It shows who can log
//! in and asks for the password; LightDM checks it, and starts the desktop.
//!
//! dtgreet --try shows it in a window, to look at. sudo dtgreet --on makes
//! LightDM use it, and --off gives back the one it had.

mod wire;

use dtui::{pal, Key, Res, Ui};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::path::Path;
use wire::{In, Out};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const CONF: &str = "/etc/lightdm/lightdm.conf.d/50-dialtone-greeter.conf";
const ENTRY: &str = "/usr/share/xgreeters/dialtone-greeter.desktop";
const BOX_W: i32 = 440;
const ROW: i32 = 26;
const USERS_MAX: usize = 7;

/// Those of /etc/passwd who are people: their name, and what they are called.
fn people(passwd: &str) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = passwd.lines().filter_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        let uid: u32 = f.get(2)?.parse().ok()?;
        let shell = f.get(6).copied().unwrap_or("");
        if !(1000..60_000).contains(&uid) || shell.ends_with("nologin") || shell.ends_with("/false") || f[0].is_empty() {
            return None;
        }
        let full = f.get(4).and_then(|g| g.split(',').next()).unwrap_or("").trim();
        Some((f[0].to_string(), if full.is_empty() { f[0].to_string() } else { full.chars().take(40).collect() }))
    }).collect();
    v.sort();
    v
}
/// The desktops there are to log in to: what LightDM calls each, and its name.
fn sessions() -> Vec<(String, String)> {
    let mut v = vec![];
    for dir in ["/usr/share/xsessions", "/usr/local/share/xsessions", "/usr/share/wayland-sessions"] {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != "desktop") {
                continue;
            }
            let Some(id) = p.file_stem().map(|s| s.to_string_lossy().into_owned()) else { continue };
            let text = std::fs::read_to_string(&p).unwrap_or_default();
            if text.lines().any(|l| l.trim() == "Hidden=true" || l.trim() == "NoDisplay=true") || v.iter().any(|s: &(String, String)| s.0 == id) {
                continue;
            }
            let name = text.lines().find_map(|l| l.strip_prefix("Name=")).unwrap_or(&id).trim().chars().take(30).collect();
            v.push((id, name));
        }
    }
    v.sort_by(|a, b| (a.0 != "dialtone", &a.1).cmp(&(b.0 != "dialtone", &b.1)));
    v
}

#[derive(PartialEq)]
enum Phase {
    /// nothing is being checked
    Idle,
    /// LightDM was asked, and hasn't said anything yet
    Asked,
    /// it wants more than the password: what, and whether to hide it
    More(String, bool),
    Starting,
}

struct Greet {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    back: Vec<u32>,
    /// to LightDM and from it; none when this is only to look at
    link: Option<(File, File)>,
    got: Vec<u8>,
    seq: u32,
    phase: Phase,
    users: Vec<(String, String)>,
    /// which one; past the last it is "someone else", whose name is typed
    who: usize,
    name: String,
    in_name: bool,
    typed: String,
    /// what was typed before LightDM asked for it
    ready: Option<String>,
    /// prompts still to answer in this round, and the answers so far
    asks: Vec<(String, bool)>,
    answers: Vec<String>,
    kinds: Vec<(String, String)>,
    kind: usize,
    says: String,
    bad: bool,
    /// a button that has to be pressed twice, and when it was pressed first
    sure: Option<(usize, std::time::Instant)>,
}

fn wipe(s: &mut String) {
    // the letters are not left lying about in memory
    let n = s.len();
    s.clear();
    s.extend(std::iter::repeat_n('\0', n));
    s.clear();
}

impl Greet {
    fn send(&mut self, m: Vec<u8>) {
        if let Some((to, _)) = &mut self.link {
            if to.write_all(&m).and_then(|_| to.flush()).is_err() {
                self.say("The login service doesn't answer.", true);
            }
        }
    }
    fn say(&mut self, t: &str, bad: bool) {
        (self.says, self.bad) = (t.chars().filter(|c| !c.is_control()).take(120).collect(), bad);
    }
    fn user(&self) -> String {
        match self.users.get(self.who) {
            Some(u) => u.0.clone(),
            None => self.name.trim().to_string(),
        }
    }
    fn others(&self) -> bool {
        self.who >= self.users.len()
    }
    /// Enter: begin, or answer what was asked.
    fn enter(&mut self) {
        match self.phase {
            Phase::Idle => {
                if self.others() && self.in_name {
                    self.in_name = false;
                    return;
                }
                let user = self.user();
                if user.is_empty() {
                    return self.say("Type a name first.", true);
                }
                if self.link.is_none() {
                    wipe(&mut self.typed);
                    return self.say("This is only to look at. Nothing is checked here.", false);
                }
                self.seq += 1;
                self.ready = Some(std::mem::take(&mut self.typed));
                self.phase = Phase::Asked;
                self.say("", false);
                let m = Out::default().int(self.seq).string(&user).message(wire::AUTHENTICATE);
                self.send(m);
            }
            Phase::More(..) => {
                self.answers.push(std::mem::take(&mut self.typed));
                self.ask_on();
            }
            Phase::Asked | Phase::Starting => {}
        }
    }
    /// The next thing to ask, or send all the answers of this round.
    fn ask_on(&mut self) {
        if let Some((text, secret)) = self.asks.get(self.answers.len()).cloned() {
            // the password was typed already
            if secret {
                if let Some(p) = self.ready.take() {
                    self.answers.push(p);
                    return self.ask_on();
                }
            }
            self.phase = Phase::More(text, secret);
            return;
        }
        let mut m = Out::default().int(self.answers.len() as u32);
        for a in &self.answers {
            m = m.string(a);
        }
        let m = m.message(wire::CONTINUE);
        self.send(m);
        self.answers.iter_mut().for_each(wipe);
        self.answers.clear();
        self.asks.clear();
        self.phase = Phase::Asked;
    }
    fn again(&mut self, why: &str) {
        self.phase = Phase::Idle;
        if let Some(mut p) = self.ready.take() {
            wipe(&mut p);
        }
        wipe(&mut self.typed);
        self.asks.clear();
        self.answers.clear();
        self.say(why, true);
    }
    /// What LightDM said. False when the desktop is starting and we are done.
    fn heard(&mut self, id: u32, rest: &[u8]) -> bool {
        let mut r = In(rest);
        match id {
            wire::CONNECTED | wire::CONNECTED_V2 => {
                if id == wire::CONNECTED_V2 {
                    r.int();
                    r.string();
                    r.int();
                } else {
                    r.string();
                }
                // hints: which desktop, and whom to offer first
                while !r.over() {
                    let (k, v) = (r.string(), r.string());
                    match k.as_str() {
                        "default-session" => if let Some(i) = self.kinds.iter().position(|s| s.0 == v) { self.kind = i },
                        "select-user" => if let Some(i) = self.users.iter().position(|u| u.0 == v) { self.who = i },
                        _ => {}
                    }
                }
            }
            wire::PROMPT => {
                if r.int() != self.seq || self.phase == Phase::Idle {
                    return true;
                }
                r.string();
                let n = r.int().min(16);
                self.asks.clear();
                self.answers.clear();
                for _ in 0..n {
                    let (style, text) = (r.int(), r.string());
                    match style {
                        wire::SECRET | wire::SHOWN => self.asks.push((text, style == wire::SECRET)),
                        _ => self.say(&text, style == wire::ERROR),
                    }
                }
                self.ask_on();
            }
            wire::END => {
                if r.int() != self.seq {
                    return true;
                }
                r.string();
                if r.int() == 0 {
                    self.phase = Phase::Starting;
                    self.say("Welcome.", false);
                    let kind = self.kinds.get(self.kind).map(|k| k.0.clone()).unwrap_or_default();
                    let m = Out::default().string(&kind).message(wire::START_SESSION);
                    self.send(m);
                } else {
                    self.again("That didn't work. Check the name and the password.");
                }
            }
            wire::SESSION_RESULT => {
                if r.int() == 0 {
                    return false;
                }
                self.again("The desktop could not be started. Try another one with F1.");
            }
            _ => {}
        }
        true
    }
    /// Take what LightDM has written. False when we are done.
    fn listen(&mut self) -> Option<bool> {
        let (_, from) = self.link.as_mut()?;
        let mut b = [0u8; 2048];
        let mut any = None;
        loop {
            match from.read(&mut b) {
                Ok(0) => return Some(false),
                Ok(n) => self.got.extend(&b[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return Some(false),
            }
        }
        loop {
            match wire::next(&mut self.got) {
                Ok(Some((id, rest))) => {
                    if !self.heard(id, &rest) {
                        return Some(false);
                    }
                    any = Some(true);
                }
                Ok(None) => break,
                Err(()) => return Some(false),
            }
        }
        any
    }

    // ---- what it looks like ----

    fn rows(&self) -> usize {
        self.users.len().min(USERS_MAX) + 1
    }
    /// The box: where, and how high.
    fn frame(&self) -> (i32, i32, i32) {
        // in a window to look at, it is in the middle of that
        let m = if self.link.is_some() { self.ui.main() } else { dtui::Area { x: 0, y: 0, w: self.w, h: self.h } };
        let h = 64 + self.rows() as i32 * ROW + 170;
        (m.x + (m.w - BOX_W) / 2, m.y + ((m.h - h) / 2).max(0), h)
    }
    fn buttons(&self) -> [(i32, i32, &'static str); 3] {
        let (x, _, _) = self.frame();
        [(x + 16, 110, "Log in"), (x + BOX_W - 236, 100, "Restart"), (x + BOX_W - 126, 110, "Shut down")]
    }
    fn draw(&self) {
        let (ui, b) = (&self.ui, self.buf);
        ui.sharp_picture(b, 0, 0, (self.w * ui.conn.size()) as usize, &self.back);
        let (x, y, h) = self.frame();
        let (ch, cw) = (ui.ch as i32, ui.cw as i32);
        ui.fill(b, pal::DARK, x + 5, y + 5, BOX_W, h);
        ui.bevel(b, x, y, BOX_W, h, true, pal::FACE);
        ui.fill(b, ui.theme.title, x + 4, y + 4, BOX_W - 8, 50);
        ui.text(b, x + 16, y + 12, pal::WHITE, ui.theme.title, "D I A L T O N E");
        ui.text(b, x + 16, y + 14 + ch, pal::ACCENT, ui.theme.title, "worlds without a centre");
        let ly = y + 64;
        ui.bevel(b, x + 14, ly - 3, BOX_W - 28, self.rows() as i32 * ROW + 6, false, pal::PAPER);
        let first = self.who.saturating_sub(USERS_MAX - 1).min(self.users.len().saturating_sub(USERS_MAX));
        for r in 0..self.rows() {
            let i = if r + 1 == self.rows() { self.users.len() } else { first + r };
            let on = i == self.who;
            let (fg, bg) = if on { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::PAPER) };
            let ry = ly + r as i32 * ROW;
            if on {
                ui.fill(b, bg, x + 16, ry, BOX_W - 32, ROW);
            }
            let t = match self.users.get(i) {
                Some((n, full)) if n == full => n.clone(),
                Some((n, full)) => format!("{full}  ({n})"),
                None if on => format!("Someone else: {}{}", self.name, if self.in_name { "_" } else { "" }),
                None => "Someone else...".into(),
            };
            ui.text(b, x + 24, ry + (ROW - ch) / 2, fg, bg, &Ui::cut(&t, ((BOX_W - 48) / cw) as usize));
        }
        let py = ly + self.rows() as i32 * ROW + 14;
        let (label, secret) = match &self.phase {
            Phase::More(t, s) => (Ui::cut(t.trim().trim_end_matches(':'), 24), *s),
            _ => ("Password".to_string(), true),
        };
        ui.text(b, x + 16, py + 5, pal::BLACK, pal::FACE, &label);
        let fx = x + 16 + (label.chars().count() as i32 + 2) * cw;
        ui.bevel(b, fx, py, x + BOX_W - 16 - fx, 24, false, pal::PAPER);
        let room = ((x + BOX_W - 28 - fx) / cw).max(1) as usize;
        let n = self.typed.chars().count();
        let shown: String = if secret { "*".repeat(n.min(room - 1)) } else { self.typed.chars().skip(n.saturating_sub(room - 1)).collect() };
        let caret = if self.in_name && self.phase == Phase::Idle { "" } else { "_" };
        ui.text(b, fx + 6, py + 5, pal::BLACK, pal::PAPER, &format!("{shown}{caret}"));
        let says = match self.phase {
            Phase::Asked => "Checking...".to_string(),
            Phase::Starting => "Welcome.".to_string(),
            _ => self.says.clone(),
        };
        for (i, l) in dtui::wrap(&says, ((BOX_W - 32) / cw) as usize).iter().take(2).enumerate() {
            ui.text(b, x + 16, py + 32 + i as i32 * (ch + 2), if self.bad && self.phase != Phase::Asked { pal::HOT } else { pal::BLACK }, pal::FACE, l);
        }
        let sy = py + 36 + 2 * (ch + 2);
        let kind = self.kinds.get(self.kind).map_or("the usual one", |k| k.1.as_str());
        ui.text(b, x + 16, sy, pal::SHADE, pal::FACE, &Ui::cut(&format!("Desktop: {kind}{}", if self.kinds.len() > 1 { "   (F1: another)" } else { "" }), ((BOX_W - 32) / cw) as usize));
        let by = y + h - 40;
        for (i, (bx, w, l)) in self.buttons().into_iter().enumerate() {
            let sure = self.sure.is_some_and(|s| s.0 == i && s.1.elapsed().as_secs() < 4);
            ui.button(b, bx, by, w, 26, if sure { "Sure?" } else { l }, sure);
        }
        let _ = ui.conn.copy_area(b, self.win, ui.gc, 0, 0, 0, 0, self.w as u16, self.h as u16);
    }
    fn power(&mut self, i: usize) {
        if !self.sure.is_some_and(|s| s.0 == i && s.1.elapsed().as_secs() < 4) {
            self.sure = Some((i, std::time::Instant::now()));
            return;
        }
        self.sure = None;
        if self.link.is_none() {
            return self.say("This is only to look at.", false);
        }
        let ok = std::process::Command::new("systemctl").arg(if i == 1 { "reboot" } else { "poweroff" }).status().is_ok_and(|s| s.success());
        if !ok {
            self.say("This computer doesn't let that be done from here.", true);
        }
    }
    fn press(&mut self, px: i32, py: i32) {
        let (x, y, h) = self.frame();
        let ly = y + 64;
        if (x + 14..x + BOX_W - 14).contains(&px) && (ly..ly + self.rows() as i32 * ROW).contains(&py) && self.phase == Phase::Idle {
            let r = ((py - ly) / ROW) as usize;
            let first = self.who.saturating_sub(USERS_MAX - 1).min(self.users.len().saturating_sub(USERS_MAX));
            self.who = if r + 1 == self.rows() { self.users.len() } else { first + r };
            self.in_name = self.others();
            wipe(&mut self.typed);
            return self.say("", false);
        }
        if (y + h - 40..y + h - 14).contains(&py) {
            match self.buttons().iter().position(|(bx, w, _)| (*bx..bx + w).contains(&px)) {
                Some(0) => self.enter(),
                Some(i) => self.power(i),
                None => {}
            }
        }
    }
    /// False to leave, which only the window to look at does.
    fn key(&mut self, k: Key) -> bool {
        let idle = self.phase == Phase::Idle;
        match k {
            Key::Escape if self.link.is_none() => return false,
            Key::Escape => {
                if !idle && self.phase != Phase::Starting {
                    let m = Out::default().message(wire::CANCEL);
                    self.send(m);
                    self.seq += 1;
                }
                if self.phase != Phase::Starting {
                    self.again("");
                }
            }
            Key::Enter => self.enter(),
            Key::Up | Key::Down if idle => {
                let n = self.users.len();
                self.who = if k == Key::Up { self.who.saturating_sub(1) } else { (self.who + 1).min(n) };
                self.in_name = self.others();
                wipe(&mut self.typed);
                self.say("", false);
            }
            Key::Tab if idle && self.others() => self.in_name = !self.in_name,
            Key::F(1) if idle && !self.kinds.is_empty() => self.kind = (self.kind + 1) % self.kinds.len(),
            Key::Backspace if idle && self.in_name => { self.name.pop(); }
            Key::Backspace => { self.typed.pop(); }
            Key::Char(c) if idle && self.in_name => {
                if self.name.chars().count() < 32 && !c.is_control() && c != ':' {
                    self.name.push(c);
                }
            }
            Key::Char(c) if self.phase != Phase::Starting && self.typed.chars().count() < 200 && !c.is_control() => self.typed.push(c),
            _ => {}
        }
        true
    }
}

/// `--on` and `--off`: tell LightDM to use this screen, or not to.
fn switch(on: bool) -> i32 {
    if unsafe { libc::geteuid() } != 0 {
        eprintln!("This changes how the computer starts, so it needs sudo: sudo dtgreet {}", if on { "--on" } else { "--off" });
        return 1;
    }
    if !on {
        return match std::fs::remove_file(CONF) {
            Ok(()) => { println!("LightDM uses the login screen it had before, from the next time it starts."); 0 }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => { println!("Dialtone's login screen wasn't in use."); 0 }
            Err(e) => { eprintln!("{CONF} could not be removed: {e}"); 1 }
        };
    }
    let has_lightdm = ["/usr/sbin/lightdm", "/usr/bin/lightdm", "/sbin/lightdm"].iter().any(|p| Path::new(p).exists());
    if !has_lightdm {
        let now = std::fs::read_link("/etc/systemd/system/display-manager.service").ok().and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()));
        eprintln!("Dialtone's login screen works with LightDM, which isn't installed.{}", now.map(|n| format!(" This computer's login screen is run by {n}.")).unwrap_or_default());
        eprintln!("To change: install lightdm with your system's package manager, then: sudo systemctl enable lightdm --force, and run this again.");
        return 1;
    }
    if !Path::new(ENTRY).exists() {
        eprintln!("{ENTRY} is missing. Install Dialtone again (sudo ./install.sh), then run this again.");
        return 1;
    }
    let made = std::fs::create_dir_all(Path::new(CONF).parent().unwrap_or(Path::new("/"))).and_then(|_| std::fs::write(CONF, "# made by: dtgreet --on. dtgreet --off removes it.\n[Seat:*]\ngreeter-session=dialtone-greeter\n"));
    match made {
        Ok(()) => {
            println!("LightDM shows Dialtone's login screen from the next time it starts (after a restart, or: sudo systemctl restart lightdm, which ends what is open).");
            println!("If it should ever not come up: press Ctrl+Alt+F3, log in there, and type: sudo dtgreet --off");
            0
        }
        Err(e) => { eprintln!("{CONF} could not be written: {e}"); 1 }
    }
}

fn main() -> Res<()> {
    let arg = std::env::args().nth(1).unwrap_or_default();
    match arg.as_str() {
        "--on" | "--off" => std::process::exit(switch(arg == "--on")),
        "" | "--try" => {}
        _ => {
            eprintln!("usage: dtgreet --try (look at it)   sudo dtgreet --on (LightDM uses it)   sudo dtgreet --off");
            std::process::exit(2);
        }
    }
    let fd = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<i32>().ok()).filter(|n| *n > 2);
    let link = match (fd("LIGHTDM_TO_SERVER_FD"), fd("LIGHTDM_FROM_SERVER_FD")) {
        (Some(to), Some(from)) if arg.is_empty() => {
            // SAFETY: LightDM gave us these two for ourselves
            unsafe {
                libc::fcntl(from, libc::F_SETFL, libc::fcntl(from, libc::F_GETFL) | libc::O_NONBLOCK);
                Some((File::from_raw_fd(to), File::from_raw_fd(from)))
            }
        }
        _ if arg.is_empty() => {
            eprintln!("dtgreet is started by LightDM. To look at it: dtgreet --try");
            std::process::exit(2);
        }
        _ => None,
    };
    let ui = Ui::new()?;
    let real = link.is_some();
    let (w, h) = if real { (ui.sw as i32, ui.sh as i32) } else { let m = ui.free(ui.screen_in_use()); ((m.w - 60).min(1000), (m.h - 60).min(700)) };
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, 0x102030, mask, real)?;
    let del = if real { 0 } else { ui.setup_app(win, "Login screen (to look at)") };
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    if real {
        let _ = ui.conn.set_input_focus(InputFocus::POINTER_ROOT, win, x11rb::CURRENT_TIME);
    }
    let keys = ui.keymap()?;
    let k = ui.conn.size();
    // whoever has chosen no background gets a scene, not a plain colour
    let wall = || if dtui::setting("wall").is_some() { dtwall::Wall::load() } else { dtwall::Wall::Scene(0) };
    let back = wall().draw((w * k) as usize, (h * k) as usize, &ui.theme).unwrap_or_else(|_| vec![0x1a3a5a; (w * k * h * k) as usize]);
    let users = people(&std::fs::read_to_string("/etc/passwd").unwrap_or_default());
    let kinds = sessions();
    let in_name = users.is_empty();
    let mut g = Greet { ui, win, buf, w, h, back, link, got: vec![], seq: 0, phase: Phase::Idle, users, who: 0, name: String::new(), in_name, typed: String::new(), ready: None, asks: vec![], answers: vec![], kinds, kind: 0, says: String::new(), bad: false, sure: None };
    if real {
        let m = Out::default().string(env!("CARGO_PKG_VERSION")).int(0).int(1).message(wire::CONNECT);
        g.send(m);
    } else {
        g.say("This is only to look at: Esc closes it. sudo dtgreet --on makes LightDM use it.", false);
    }
    let mut dirty = true;
    loop {
        while let Some(ev) = g.ui.conn.poll_for_event()? {
            match ev {
                Event::KeyPress(e) => {
                    if !g.key(keys.lookup(e.detail, e.state.into())) {
                        return Ok(());
                    }
                    dirty = true;
                }
                Event::ButtonPress(e) if e.detail == 1 => {
                    g.press(e.event_x as i32, e.event_y as i32);
                    dirty = true;
                }
                Event::ConfigureNotify(e) if !real && (e.width as i32, e.height as i32) != (g.w, g.h) => {
                    (g.w, g.h) = (e.width as i32, e.height as i32);
                    g.ui.fit_buffer(&mut g.buf, g.win, g.w, g.h)?;
                    let k = g.ui.conn.size();
                    g.back = wall().draw((g.w * k) as usize, (g.h * k) as usize, &g.ui.theme).unwrap_or_default();
                    dirty = true;
                }
                Event::Expose(_) => dirty = true,
                Event::ClientMessage(e) if !real && e.data.as_data32()[0] == del => return Ok(()),
                _ => {}
            }
        }
        match g.listen() {
            Some(false) => return Ok(()),
            Some(true) => dirty = true,
            None => {}
        }
        if g.sure.is_some_and(|s| s.1.elapsed().as_secs() >= 4) {
            (g.sure, dirty) = (None, true);
        }
        if dirty {
            g.draw();
            g.ui.flush();
            dirty = false;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn who_can_log_in() {
        let p = "root:x:0:0:root:/root:/bin/bash\ndaemon:x:1:1::/:/usr/sbin/nologin\nsam:x:1000:1000:Sam Lee,,,:/home/sam:/bin/bash\nann:x:1001:1001::/home/ann:/bin/zsh\ngit:x:1002:1002::/srv:/usr/bin/nologin\nnobody:x:65534:65534::/:/bin/false\nbroken\n";
        assert_eq!(people(p), [("ann".to_string(), "ann".to_string()), ("sam".into(), "Sam Lee".into())]);
    }
}
