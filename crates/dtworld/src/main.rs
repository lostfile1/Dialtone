//! dtworld - the Dialtone world browser.
//!
//! Start screen: your key identity and your bookmarked worlds (there is no
//! directory; you keep your own list). In a world: walk, chat, build if you
//! own it, and step on portals to travel to other people's worlds.

use dtui::{pal, Key, Res, Ui};
use proto::*;
use std::collections::HashMap;
use std::io::BufReader;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const TS: i32 = 32; // tile size in pixels
const CHAT_LINES: i32 = 5;

struct Session {
    out: TcpStream,
    rx: Receiver<Option<S2C>>,
    you: u32,
    owner: bool,
    name: String,
    w: i32,
    h: i32,
    tiles: Vec<u8>,
    players: HashMap<u32, Player>,
    portals: Vec<Portal>,
    log: Vec<(u32, String)>,
    chat: Option<String>,
    build: bool,
    brush: u8,
}

enum Screen {
    Menu,
    World(Box<Session>),
}

struct App {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    ident: Identity,
    nick: String,
    screen: Screen,
    bookmarks: Vec<(String, String)>,
    sel: usize,
    input: String,
    msg: String,
    frame: u32,
}

fn with_port(addr: &str) -> String {
    if addr.contains(':') { addr.to_string() } else { format!("{addr}:{DEFAULT_PORT}") }
}

fn known_path() -> PathBuf {
    config_dir().join("known_worlds")
}
fn bookmarks_path() -> PathBuf {
    config_dir().join("worlds")
}

/// Trust on first use: remember each world's key, refuse if it ever changes.
fn check_known(addr: &str, key: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(known_path()).unwrap_or_default();
    for line in text.lines() {
        if let Some((a, k)) = line.split_once(' ') {
            if a == addr {
                return if k == key { Ok(()) } else { Err(format!("{addr} now shows a DIFFERENT world key. Refusing. (Edit known_worlds if this is expected.)")) };
            }
        }
    }
    let _ = std::fs::create_dir_all(config_dir());
    let _ = std::fs::write(known_path(), format!("{text}{addr} {key}\n"));
    Ok(())
}

fn connect(addr: &str, ident: &Identity, nick: &str) -> Result<Session, String> {
    let e = |x: std::io::Error| x.to_string();
    let sock = addr.to_socket_addrs().map_err(e)?.next().ok_or("address not found")?;
    let stream = TcpStream::connect_timeout(&sock, Duration::from_secs(5)).map_err(e)?;
    stream.set_nodelay(true).ok();
    stream.set_read_timeout(Some(Duration::from_secs(8))).map_err(e)?;
    let mut out = stream.try_clone().map_err(e)?;
    let mut rd = BufReader::new(stream.try_clone().map_err(e)?);

    let my_nonce = nonce();
    write_msg(&mut out, &C2S::Hello { nonce: my_nonce.clone() }).map_err(e)?;
    let S2C::Hello { world_key, nonce: their_nonce, sig } = read_msg(&mut rd).map_err(e)? else { return Err("unexpected reply".into()) };
    if !verify(&world_key, &world_msg(&my_nonce), &sig) {
        return Err("the world could not prove it holds its key".into());
    }
    check_known(addr, &world_key)?;
    write_msg(&mut out, &C2S::Login { key: ident.public_hex(), nick: nick.into(), sig: ident.sign(&login_msg(&their_nonce, &world_key)) }).map_err(e)?;
    let (you, owner, name, w, h, tiles, players, portals) = match read_msg::<S2C>(&mut rd).map_err(e)? {
        S2C::Welcome { you, owner, name, w, h, tiles, players, portals } => (you, owner, name, w, h, tiles, players, portals),
        S2C::Error { text } => return Err(text),
        _ => return Err("unexpected reply".into()),
    };
    let tiles = unhex(&tiles).filter(|t| w > 0 && h > 0 && t.len() == (w as usize) * (h as usize)).ok_or("bad map from world")?;
    stream.set_read_timeout(None).ok();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        while let Ok(m) = read_msg::<S2C>(&mut rd) {
            if tx.send(Some(m)).is_err() {
                return;
            }
        }
        let _ = tx.send(None);
    });
    let mut log = vec![(pal::TITLE, format!("Arrived in {name}. Arrows move, Enter chats, Esc leaves."))];
    if owner {
        log.push((pal::TITLE, "This is your world: press B to build, /help for commands.".into()));
    }
    Ok(Session { out, rx, you, owner, name, w, h, tiles, players: players.into_iter().map(|p| (p.id, p)).collect(), portals, log, chat: None, build: false, brush: T_WALL })
}

fn key_color(key: &str) -> u32 {
    let b = unhex(key.get(0..6).unwrap_or("808080")).unwrap_or(vec![128, 128, 128]);
    let f = |v: u8| 70 + (v as u32 * 150 / 255);
    f(b[0]) << 16 | f(b[1]) << 8 | f(b[2])
}

fn hash(x: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h ^ (h >> 16)
}

fn main() -> Res<()> {
    let mut nick = std::fs::read_to_string(config_dir().join("nick")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| std::env::var("USER").unwrap_or_else(|_| "guest".into()));
    let mut start: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--nick" => {
                nick = args.next().unwrap_or(nick);
                let _ = std::fs::create_dir_all(config_dir());
                let _ = std::fs::write(config_dir().join("nick"), &nick);
            }
            "--whoami" => {
                let id = Identity::load_or_create(&config_dir().join("identity.key"))?;
                println!("{nick}#{}\n{}", tag(&id.public_hex()), id.public_hex());
                return Ok(());
            }
            _ => start = Some(a),
        }
    }
    let ident = Identity::load_or_create(&config_dir().join("identity.key"))?;
    let bookmarks = match std::fs::read_to_string(bookmarks_path()) {
        Ok(s) => s.lines().filter_map(|l| l.split_once('\t').map(|(a, n)| (a.to_string(), n.to_string()))).collect(),
        Err(_) => vec![(format!("localhost:{DEFAULT_PORT}"), "World on this computer".to_string())],
    };

    let ui = Ui::new()?;
    let (w, h) = (20 * TS, 13 * TS + CHAT_LINES * (ui.ch as i32 + 2) + ui.ch as i32 + 18);
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Dialtone World Browser");
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    let mut app = App { ui, win, buf, w, h, ident, nick, screen: Screen::Menu, bookmarks, sel: 0, input: String::new(), msg: String::new(), frame: 0 };
    if let Some(a) = start {
        app.go(&a);
    }

    let mut last = Instant::now();
    let mut dirty = true;
    loop {
        while let Some(ev) = app.ui.conn.poll_for_event()? {
            dirty = true;
            match ev {
                Event::KeyPress(e) => app.key(keys.lookup(e.detail, u16::from(e.state) & 1 != 0)),
                Event::ButtonPress(e) => app.click(e.event_x as i32, e.event_y as i32),
                Event::ConfigureNotify(e) => {
                    let (nw, nh) = (e.width as i32, e.height as i32);
                    if (nw, nh) != (app.w, app.h) {
                        (app.w, app.h) = (nw, nh);
                        let _ = app.ui.conn.free_pixmap(app.buf);
                        app.buf = app.ui.conn.generate_id()?;
                        app.ui.conn.create_pixmap(app.ui.depth, app.buf, app.win, nw.max(1) as u16, nh.max(1) as u16)?;
                    }
                }
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
                _ => {}
            }
        }
        if app.pump() {
            dirty = true;
        }
        if matches!(app.screen, Screen::World(_)) && last.elapsed() > Duration::from_millis(150) {
            app.frame = app.frame.wrapping_add(1);
            dirty = true;
        }
        if dirty {
            last = Instant::now();
            app.draw();
            dirty = false;
        }
        app.ui.flush();
        std::thread::sleep(Duration::from_millis(16));
    }
}

impl App {
    fn go(&mut self, addr: &str) {
        let addr = with_port(addr.trim());
        match connect(&addr, &self.ident, &self.nick) {
            Ok(s) => {
                self.ui.set_title(self.win, &format!("{} - Dialtone", s.name));
                if let Some(b) = self.bookmarks.iter_mut().find(|b| b.0 == addr) {
                    b.1 = s.name.clone();
                } else {
                    self.bookmarks.push((addr.clone(), s.name.clone()));
                }
                let text: String = self.bookmarks.iter().map(|(a, n)| format!("{a}\t{n}\n")).collect();
                let _ = std::fs::create_dir_all(config_dir());
                let _ = std::fs::write(bookmarks_path(), text);
                self.msg.clear();
                self.input.clear();
                self.screen = Screen::World(Box::new(s));
            }
            Err(e) => {
                let note = format!("Could not reach {addr}: {e}");
                match &mut self.screen {
                    Screen::World(s) => s.log.push((pal::HOT, note)),
                    Screen::Menu => self.msg = note,
                }
            }
        }
    }

    fn leave(&mut self, why: &str) {
        self.screen = Screen::Menu;
        self.msg = why.into();
        self.ui.set_title(self.win, "Dialtone World Browser");
    }

    /// Apply messages from the world. Returns true if anything changed.
    fn pump(&mut self) -> bool {
        let mut travel: Option<String> = None;
        let mut lost = false;
        let mut changed = false;
        if let Screen::World(s) = &mut self.screen {
            while let Ok(m) = s.rx.try_recv() {
                changed = true;
                match m {
                    None => lost = true,
                    Some(S2C::Join { player }) => {
                        if player.id != s.you {
                            s.log.push((pal::SHADE, format!("{} arrived.", player.name)));
                        }
                        s.players.insert(player.id, player);
                    }
                    Some(S2C::Leave { id }) => {
                        if let Some(p) = s.players.remove(&id) {
                            s.log.push((pal::SHADE, format!("{} left.", p.name)));
                        }
                    }
                    Some(S2C::Move { id, x, y }) => {
                        if let Some(p) = s.players.get_mut(&id) {
                            p.x = x;
                            p.y = y;
                        }
                        if id == s.you {
                            if let Some(p) = s.portals.iter().find(|p| p.x == x && p.y == y) {
                                travel = Some(p.addr.clone());
                            }
                        }
                    }
                    Some(S2C::Chat { from, text }) => s.log.push((pal::BLACK, format!("<{from}> {text}"))),
                    Some(S2C::Tile { x, y, tile }) => {
                        if x >= 0 && y >= 0 && x < s.w && y < s.h {
                            s.tiles[(y * s.w + x) as usize] = tile;
                        }
                    }
                    Some(S2C::Portals { portals }) => s.portals = portals,
                    Some(S2C::Info { text }) => s.log.push((pal::TITLE, text)),
                    Some(S2C::Error { text }) => s.log.push((pal::HOT, text)),
                    Some(_) => {}
                }
            }
            let n = s.log.len();
            if n > 200 {
                s.log.drain(0..n - 200);
            }
        }
        if lost {
            self.leave("The connection to that world was lost.");
        } else if let Some(addr) = travel {
            self.go(&addr);
        }
        changed
    }

    fn key(&mut self, k: Key) {
        match &mut self.screen {
            Screen::Menu => match k {
                Key::Char(c) if self.input.len() < 60 => self.input.push(c),
                Key::Backspace => {
                    self.input.pop();
                }
                Key::Up => self.sel = self.sel.saturating_sub(1),
                Key::Down => self.sel = (self.sel + 1).min(self.bookmarks.len().saturating_sub(1)),
                Key::Enter => {
                    let addr = if self.input.is_empty() { self.bookmarks.get(self.sel).map(|b| b.0.clone()) } else { Some(self.input.clone()) };
                    if let Some(a) = addr {
                        self.go(&a);
                    }
                }
                _ => {}
            },
            Screen::World(s) => {
                if let Some(line) = &mut s.chat {
                    match k {
                        Key::Char(c) if line.len() < 200 => line.push(c),
                        Key::Backspace => {
                            line.pop();
                        }
                        Key::Escape => s.chat = None,
                        Key::Enter => {
                            let text = s.chat.take().unwrap_or_default();
                            if !text.trim().is_empty() {
                                let _ = write_msg(&mut s.out, &C2S::Chat { text });
                            }
                        }
                        _ => {}
                    }
                    return;
                }
                let step = |s: &mut Session, dx: i32, dy: i32| {
                    if let Some(p) = s.players.get(&s.you) {
                        let _ = write_msg(&mut s.out, &C2S::Move { x: p.x + dx, y: p.y + dy });
                    }
                };
                match k {
                    Key::Left => step(s, -1, 0),
                    Key::Right => step(s, 1, 0),
                    Key::Up => step(s, 0, -1),
                    Key::Down => step(s, 0, 1),
                    Key::Enter => s.chat = Some(String::new()),
                    Key::Char('/') => s.chat = Some("/".into()),
                    Key::Char('b') | Key::Char('B') if s.owner => s.build = !s.build,
                    Key::Char(c @ '1'..='8') if s.build => s.brush = c as u8 - b'1',
                    Key::Escape => self.leave(""),
                    _ => {}
                }
            }
        }
    }

    fn map_h(&self) -> i32 {
        self.h - (CHAT_LINES * (self.ui.ch as i32 + 2) + self.ui.ch as i32 + 18)
    }

    fn camera(&self, s: &Session) -> (i32, i32) {
        let (px, py) = s.players.get(&s.you).map(|p| (p.x, p.y)).unwrap_or((s.w / 2, s.h / 2));
        (px * TS + TS / 2 - self.w / 2, py * TS + TS / 2 - self.map_h() / 2)
    }

    fn click(&mut self, x: i32, y: i32) {
        let mh = self.map_h();
        let row_h = self.ui.ch as i32 + 10;
        match &mut self.screen {
            Screen::Menu => {
                let i = (y - 150) / row_h;
                if y >= 150 && (i as usize) < self.bookmarks.len() {
                    self.sel = i as usize;
                    let a = self.bookmarks[self.sel].0.clone();
                    self.go(&a);
                }
            }
            Screen::World(_) => {
                let Screen::World(s) = &self.screen else { return };
                if !s.build || y >= mh {
                    return;
                }
                if y < 30 {
                    // palette strip
                    let i = (x - 8) / 30;
                    if x >= 8 && i < TILE_COUNT as i32 {
                        if let Screen::World(s) = &mut self.screen {
                            s.brush = i as u8;
                        }
                    }
                    return;
                }
                let (cx, cy) = self.camera(s);
                let (tx, ty) = ((x + cx).div_euclid(TS), (y + cy).div_euclid(TS));
                let brush = s.brush;
                if let Screen::World(s) = &mut self.screen {
                    let _ = write_msg(&mut s.out, &C2S::SetTile { x: tx, y: ty, tile: brush });
                }
            }
        }
    }

    fn draw(&self) {
        match &self.screen {
            Screen::Menu => self.draw_menu(),
            Screen::World(s) => self.draw_world(s),
        }
        let _ = self.ui.conn.copy_area(self.buf, self.win, self.ui.gc, 0, 0, 0, 0, self.w.max(1) as u16, self.h.max(1) as u16);
    }

    fn draw_menu(&self) {
        let ui = &self.ui;
        let (b, w, h) = (self.buf, self.w, self.h);
        let ch = ui.ch as i32;
        ui.fill(b, pal::FACE, 0, 0, w, h);
        // banner
        ui.fill(b, pal::TITLE, 0, 0, w, 56);
        for k in 0..24 {
            ui.fill(b, pal::TITLE2, w - 240 + k * 10, 0, 1 + k / 3, 56);
        }
        ui.fill(b, pal::ACCENT, 0, 56, w, 3);
        ui.fill(b, pal::HOT, 0, 59, w, 2);
        ui.text(b, 16, 12, pal::WHITE, pal::TITLE, "D I A L T O N E");
        ui.text(b, 16, 14 + ch, pal::ACCENT, pal::TITLE, "worlds without a centre");
        // identity
        let me = format!("You are {}#{}", self.nick, tag(&self.ident.public_hex()));
        ui.text(b, 16, 72, pal::BLACK, pal::FACE, &me);
        ui.text(b, 16, 74 + ch, pal::SHADE, pal::FACE, &format!("key {}", &self.ident.public_hex()[..48]));
        ui.text(b, 16, 124, pal::BLACK, pal::FACE, "Your worlds");
        // bookmarks
        let row_h = ch + 10;
        let list_h = (self.bookmarks.len().max(4) as i32) * row_h + 4;
        ui.bevel(b, 12, 146, w - 24, list_h + 4, false, pal::PAPER);
        for (i, (addr, name)) in self.bookmarks.iter().enumerate() {
            let y = 150 + i as i32 * row_h;
            let (fg, bg) = if i == self.sel { (pal::WHITE, pal::TITLE) } else { (pal::BLACK, pal::PAPER) };
            if i == self.sel {
                ui.fill(b, bg, 14, y, w - 28, row_h);
            }
            let n: String = name.chars().take(30).collect();
            ui.text(b, 22, y + 5, fg, bg, &n);
            ui.text(b, 22 + 32 * ui.cw as i32, y + 5, if i == self.sel { pal::ACCENT } else { pal::SHADE }, bg, addr);
        }
        // address entry
        let y = 150 + list_h + 18;
        ui.text(b, 16, y + 6, pal::BLACK, pal::FACE, "Go to address:");
        let ix = 16 + 15 * ui.cw as i32;
        ui.bevel(b, ix, y, w - ix - 12, ch + 12, false, pal::WHITE);
        ui.text(b, ix + 6, y + 6, pal::BLACK, pal::WHITE, &format!("{}_", self.input));
        ui.text(b, 16, y + ch + 24, pal::SHADE, pal::FACE, "Enter: connect   Up/Down: pick a world   type host[:port] to visit a new one");
        if !self.msg.is_empty() {
            let mut yy = y + 2 * ch + 34;
            let per = ((w - 32) / ui.cw as i32).max(10) as usize;
            let chars: Vec<char> = self.msg.chars().collect();
            for line in chars.chunks(per).take(3) {
                ui.text(b, 16, yy, pal::HOT, pal::FACE, &line.iter().collect::<String>());
                yy += ch + 2;
            }
        }
    }

    fn draw_tile(&self, t: u8, tx: i32, ty: i32, x: i32, y: i32) {
        let ui = &self.ui;
        let b = self.buf;
        let hsh = hash(tx, ty);
        let grass = |ui: &Ui| {
            ui.fill(b, 0x3c9a44, x, y, TS, TS);
            for k in 0..4 {
                let v = hsh >> (k * 6);
                ui.fill(b, 0x2f8338, x + (v % 28) as i32, y + ((v >> 3) % 28) as i32, 2, 3);
            }
        };
        match t {
            T_WATER => {
                ui.fill(b, 0x2a66c8, x, y, TS, TS);
                let ph = ((self.frame + hsh) % 4) as i32 * 4;
                ui.fill(b, 0x6fa8ee, x + 4 + ph, y + 8, 8, 2);
                ui.fill(b, 0x6fa8ee, x + 18 - ph, y + 22, 8, 2);
            }
            T_WALL => {
                ui.fill(b, 0x9a5a48, x, y, TS, TS);
                for r in 0..4 {
                    ui.fill(b, 0x5e3328, x, y + r * 8 + 7, TS, 1);
                    ui.fill(b, 0x5e3328, x + if r % 2 == 0 { 8 } else { 24 }, y + r * 8, 1, 8);
                }
                ui.fill(b, 0xc07a64, x, y, TS, 2);
            }
            T_FLOOR => {
                ui.fill(b, 0xcaa46c, x, y, TS, TS);
                for r in 1..4 {
                    ui.fill(b, 0xa9844f, x, y + r * 8, TS, 1);
                }
                ui.fill(b, 0xa9844f, x + (hsh % 24) as i32 + 4, y, 1, 8);
            }
            T_PATH => {
                ui.fill(b, 0xb39a70, x, y, TS, TS);
                for k in 0..3 {
                    let v = hsh >> (k * 7);
                    ui.fill(b, 0x94794f, x + (v % 26) as i32, y + ((v >> 4) % 26) as i32, 4, 3);
                }
            }
            T_TREE => {
                grass(ui);
                ui.fill(b, 0x6b4526, x + 13, y + 20, 6, 10);
                ui.fill(b, 0x1e5f2a, x + 4, y + 6, 24, 16);
                ui.fill(b, 0x1e5f2a, x + 8, y + 2, 16, 24);
                ui.fill(b, 0x2f8a3e, x + 8, y + 6, 10, 8);
            }
            T_SAND => {
                ui.fill(b, 0xe4d48c, x, y, TS, TS);
                ui.fill(b, 0xc9b76c, x + (hsh % 26) as i32, y + ((hsh >> 5) % 26) as i32, 3, 2);
            }
            T_FLOWERS => {
                grass(ui);
                for k in 0..3 {
                    let v = hsh >> (k * 8);
                    let col = [pal::HOT, pal::ACCENT, pal::WHITE][(v % 3) as usize];
                    let (fx, fy) = (x + 3 + (v % 22) as i32, y + 3 + ((v >> 4) % 22) as i32);
                    ui.fill(b, col, fx, fy + 1, 5, 3);
                    ui.fill(b, col, fx + 1, fy, 3, 5);
                }
            }
            _ => grass(ui),
        }
    }

    fn draw_world(&self, s: &Session) {
        let ui = &self.ui;
        let (b, w, h) = (self.buf, self.w, self.h);
        let ch = ui.ch as i32;
        let mh = self.map_h();
        let (cx, cy) = self.camera(s);
        ui.fill(b, 0x101820, 0, 0, w, mh);
        let (x0, y0) = (cx.div_euclid(TS), cy.div_euclid(TS));
        for ty in y0..=y0 + mh / TS + 1 {
            for tx in x0..=x0 + w / TS + 1 {
                if tx < 0 || ty < 0 || tx >= s.w || ty >= s.h {
                    continue;
                }
                self.draw_tile(s.tiles[(ty * s.w + tx) as usize], tx, ty, tx * TS - cx, ty * TS - cy);
            }
        }
        // portals: shimmering rings with a label
        for p in &s.portals {
            let (x, y) = (p.x * TS - cx, p.y * TS - cy);
            let cols = [pal::HOT, pal::ACCENT, pal::TITLE2, pal::TITLE];
            for r in 0..4 {
                ui.fill(b, cols[((r + self.frame) % 4) as usize], x + 2 + r as i32 * 4, y + 2 + r as i32 * 4, TS - 4 - r as i32 * 8, TS - 4 - r as i32 * 8);
            }
            let lw = ui.text_w(&p.label);
            ui.text(b, x + TS / 2 - lw / 2, y - ch - 2, pal::WHITE, pal::TITLE, &p.label);
        }
        // people, drawn back to front
        let mut people: Vec<&Player> = s.players.values().collect();
        people.sort_by_key(|p| (p.y, p.id));
        for p in people {
            let (x, y) = (p.x * TS - cx, p.y * TS - cy);
            let col = key_color(&p.key);
            ui.fill(b, 0x1a3a22, x + 7, y + 27, 18, 4);
            ui.fill(b, pal::DARK, x + 8, y + 12, 16, 16);
            ui.fill(b, col, x + 9, y + 13, 14, 14);
            ui.fill(b, pal::DARK, x + 10, y + 1, 12, 12);
            ui.fill(b, 0xf0c8a0, x + 11, y + 2, 10, 10);
            ui.fill(b, pal::DARK, x + 13, y + 6, 2, 2);
            ui.fill(b, pal::DARK, x + 18, y + 6, 2, 2);
            ui.fill(b, pal::DARK, x + 10, y + 27, 5, 3);
            ui.fill(b, pal::DARK, x + 17, y + 27, 5, 3);
            let lw = ui.text_w(&p.name);
            let (fg, bg) = if p.id == s.you { (pal::BLACK, pal::ACCENT) } else { (pal::WHITE, pal::DARK) };
            ui.text(b, x + TS / 2 - lw / 2, y - ch - 3, fg, bg, &p.name);
        }
        // build palette
        if s.build {
            ui.bevel(b, 4, 2, TILE_COUNT as i32 * 30 + 8 + 12 * ui.cw as i32, 30, true, pal::FACE);
            for t in 0..TILE_COUNT {
                let x = 8 + t as i32 * 30;
                ui.fill(b, if t == s.brush { pal::HOT } else { pal::DARK }, x, 4, 28, 26);
                // tiny preview
                let col = [0x3c9a44, 0x2a66c8, 0x9a5a48, 0xcaa46c, 0xb39a70, 0x1e5f2a, 0xe4d48c, 0xe0408a][t as usize];
                ui.fill(b, col, x + 3, 7, 22, 20);
            }
            ui.text(b, 12 + TILE_COUNT as i32 * 30, 2 + (30 - ch) / 2, pal::BLACK, pal::FACE, TILE_NAMES[s.brush as usize]);
        }
        // chat pane
        ui.bevel(b, 0, mh, w, h - mh, true, pal::FACE);
        let log_h = CHAT_LINES * (ch + 2) + 4;
        ui.bevel(b, 4, mh + 4, w - 8, log_h, false, pal::PAPER);
        let per = ((w - 24) / ui.cw as i32).max(10) as usize;
        let mut lines: Vec<(u32, String)> = vec![];
        for (col, text) in s.log.iter().rev().take(CHAT_LINES as usize).rev() {
            let chars: Vec<char> = text.chars().collect();
            for part in chars.chunks(per) {
                lines.push((*col, part.iter().collect()));
            }
        }
        let skip = lines.len().saturating_sub(CHAT_LINES as usize);
        for (i, (col, text)) in lines.iter().skip(skip).enumerate() {
            ui.text(b, 10, mh + 7 + i as i32 * (ch + 2), *col, pal::PAPER, text);
        }
        let iy = mh + 4 + log_h + 3;
        match &s.chat {
            Some(line) => {
                ui.bevel(b, 4, iy, w - 8, ch + 6, false, pal::WHITE);
                let shown: String = line.chars().rev().take(per.saturating_sub(6)).collect::<Vec<_>>().into_iter().rev().collect();
                ui.text(b, 10, iy + 3, pal::BLACK, pal::WHITE, &format!("say: {shown}_"));
            }
            None => {
                let hint = if s.build { "BUILD: click the map to paint, 1-8 or the strip picks a tile, B to stop" } else if s.owner { "Enter: chat   B: build   Esc: back to your worlds" } else { "Enter: chat   Esc: back to your worlds" };
                ui.text(b, 10, iy + 3, pal::SHADE, pal::FACE, hint);
            }
        }
    }
}
