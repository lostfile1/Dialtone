//! dtworld - the Dialtone world browser.
//!
//! Start screen: your key identity and your bookmarked worlds (there is no
//! directory; you keep your own list). In a world: walk, chat, build if you
//! may, pick up and hold items, and step on portals to travel to other
//! people's worlds. Tab opens the wardrobe, I your things.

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

/// Everything we are allowed to say to a world, encrypted on the way out.
struct Link {
    out: TcpStream,
    sealer: Sealer,
}

impl Link {
    fn send(&mut self, m: &C2S) {
        let _ = self.sealer.send(&mut self.out, m);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Overlay {
    None,
    Wardrobe(usize),
    Things(usize),
}

struct Session {
    link: Link,
    rx: Receiver<Option<S2C>>,
    you: u32,
    #[allow(dead_code)]
    owner: bool,
    can_build: bool,
    items: Vec<WorldItem>,
    /// per player: which way they face (0 down, 1 left, 2 right, 3 up) and
    /// the animation frame they last stepped on
    motion: HashMap<u32, (u8, u32)>,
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
    look: Look,
    things: Vec<Item>,
    holding: Option<usize>,
    overlay: Overlay,
    /// a /send, /accept or /decline typed in chat, run on the next tick
    pending: Option<String>,
    outgoing: Option<Outgoing>,
    incoming: Option<Incoming>,
}

/// A file we are sending. Chunks are sealed with a key only we and the
/// receiver have, so the world that relays them cannot read the file.
struct Outgoing {
    xfer: Option<u32>,
    to_key: String,
    to_name: String,
    name: String,
    data: Vec<u8>,
    pos: usize,
    eph: Option<EphKey>,
    my_eph: String,
    sealer: Option<Sealer>,
}

struct Incoming {
    xfer: u32,
    from_key: String,
    from_name: String,
    name: String,
    size: u64,
    their_eph: String,
    /// set once we accept
    sink: Option<(Opener, std::fs::File, PathBuf, u64)>,
}

fn human(n: u64) -> String {
    match n {
        0..=999 => format!("{n} B"),
        1000..=999_999 => format!("{:.1} KB", n as f64 / 1e3),
        _ => format!("{:.1} MB", n as f64 / 1e6),
    }
}

/// Where a received file goes: ~/Downloads, under a safe name that never
/// overwrites anything and can't escape the folder.
fn download_path(name: &str) -> PathBuf {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("file");
    let mut safe: String = base.chars().map(|c| if c.is_ascii_alphanumeric() || "._- ()".contains(c) { c } else { '_' }).take(80).collect();
    let trimmed = safe.trim_start_matches('.').trim().to_string();
    safe = if trimmed.is_empty() { "file".into() } else { trimmed };
    let dir = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join("Downloads");
    let _ = std::fs::create_dir_all(&dir);
    let mut p = dir.join(&safe);
    let mut n = 1;
    while p.exists() {
        n += 1;
        p = dir.join(format!("{n}-{safe}"));
    }
    p
}

fn look_path() -> PathBuf {
    config_dir().join("look")
}
fn things_path() -> PathBuf {
    config_dir().join("items.json")
}

const SKIN: [u32; 6] = [0xf6d3b0, 0xe8b98a, 0xc68e5e, 0x9a6740, 0x6e4628, 0x4a2e1a];
const DYE: [u32; 8] = [0x2a2420, 0x6b4526, 0xd8b040, 0xb8402c, 0xe0408a, 0x4b2a8c, 0x18a0a0, 0xe8e8e8];
const HAIR_NAMES: [&str; 5] = ["none", "short", "long", "spiky", "bob"];
const HAT_NAMES: [&str; 5] = ["none", "cap", "top hat", "beanie", "crown"];
const DYE_NAMES: [&str; 8] = ["black", "brown", "gold", "red", "pink", "violet", "teal", "white"];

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

fn connect(addr: &str, ident: &Identity, nick: &str, look: Look) -> Result<Session, String> {
    let e = |x: std::io::Error| x.to_string();
    let sock = addr.to_socket_addrs().map_err(e)?.next().ok_or("address not found")?;
    let stream = TcpStream::connect_timeout(&sock, Duration::from_secs(5)).map_err(e)?;
    stream.set_nodelay(true).ok();
    stream.set_read_timeout(Some(Duration::from_secs(8))).map_err(e)?;
    let mut out = stream.try_clone().map_err(e)?;
    let mut rd = BufReader::new(stream.try_clone().map_err(e)?);
    let my_nonce = nonce();
    let eph = EphKey::new();
    let my_eph = eph.public_hex();
    write_msg(&mut out, &C2S::Hello { nonce: my_nonce.clone(), eph: my_eph.clone() }).map_err(e)?;
    let S2C::Hello { world_key, nonce: their_nonce, eph: world_eph, sig } = read_msg(&mut rd).map_err(e)? else { return Err("unexpected reply".into()) };
    if !verify(&world_key, &world_msg(&my_nonce, &my_eph, &world_eph), &sig) {
        return Err("the world could not prove it holds its key".into());
    }
    check_known(addr, &world_key)?;
    let (sealer, mut opener) = eph.session(&my_eph, &world_eph, true).ok_or("could not agree on session keys")?;
    let mut link = Link { out, sealer };
    link.send(&C2S::Login { key: ident.public_hex(), nick: nick.into(), sig: ident.sign(&login_msg(&their_nonce, &world_key, &my_eph, &world_eph)), look });
    let (you, owner, can_build, name, w, h, tiles, players, portals, items) = match opener.recv::<S2C>(&mut rd).map_err(e)? {
        S2C::Welcome { you, owner, can_build, name, w, h, tiles, players, portals, items } => (you, owner, can_build, name, w, h, tiles, players, portals, items),
        S2C::Error { text } => return Err(text),
        _ => return Err("unexpected reply".into()),
    };
    let tiles = unhex(&tiles).filter(|t| w > 0 && h > 0 && t.len() == (w as usize) * (h as usize)).ok_or("bad map from world")?;
    stream.set_read_timeout(None).ok();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        while let Ok(m) = opener.recv::<S2C>(&mut rd) {
            if tx.send(Some(m)).is_err() {
                return;
            }
        }
        let _ = tx.send(None);
    });
    let mut log = vec![(pal::TITLE, format!("Arrived in {name}. Arrows move, Enter chats, Tab wardrobe, I things, Esc leaves."))];
    if owner {
        log.push((pal::TITLE, "This is your world: press B to build, /help for commands.".into()));
    }
    Ok(Session { link, rx, you, owner, can_build, items, motion: HashMap::new(), name, w, h, tiles, players: players.into_iter().map(|p| (p.id, p)).collect(), portals, log, chat: None, build: false, brush: T_WALL })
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
    let mut app = App { ui, win, buf, w, h, ident, nick, screen: Screen::Menu, bookmarks, sel: 0, input: String::new(), msg: String::new(), frame: 0, look: Look::default(), things: vec![], holding: None, overlay: Overlay::None, pending: None, outgoing: None, incoming: None };
    app.look = std::fs::read_to_string(look_path()).ok().and_then(|s| serde_json::from_str::<Look>(&s).ok()).unwrap_or_default().clamped();
    // keep only items whose world signature is good and that are really ours
    let me = app.ident.public_hex();
    app.things = std::fs::read_to_string(things_path()).ok().and_then(|s| serde_json::from_str::<Vec<Item>>(&s).ok()).unwrap_or_default().into_iter().filter(|i| item_valid(i) && i.owner == me).collect();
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
        match connect(&addr, &self.ident, &self.nick, self.look) {
            Ok(mut s) => {
                if let Some(it) = self.holding.and_then(|i| self.things.get(i)) {
                    s.link.send(&C2S::Hold { item: Some(it.clone()) });
                }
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
                self.drop_transfers();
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

    fn say(&mut self, col: u32, text: String) {
        if let Screen::World(s) = &mut self.screen {
            s.log.push((col, text));
        }
    }

    /// /send NAME FILE, /accept, /decline - handled here, not by the world.
    fn file_cmd(&mut self, cmd: &str) {
        let me = self.ident.public_hex();
        let mut parts = cmd.trim().splitn(3, ' ');
        match parts.next().unwrap_or("") {
            "/send" => {
                let (who, path) = (parts.next().unwrap_or("").to_lowercase(), parts.next().unwrap_or("").trim().to_string());
                let Screen::World(s) = &self.screen else { return };
                let hits: Vec<&Player> = s.players.values().filter(|p| p.id != s.you && !who.is_empty() && p.name.to_lowercase().starts_with(&who)).collect();
                if path.is_empty() || hits.len() != 1 {
                    return self.say(pal::HOT, "Usage: /send NAME FILE - NAME must match exactly one other person here.".into());
                }
                let (to, to_key, to_name) = (hits[0].id, hits[0].key.clone(), hits[0].name.clone());
                if self.outgoing.is_some() {
                    return self.say(pal::HOT, "You are already sending a file; wait for it to finish.".into());
                }
                let path = match path.strip_prefix("~/") {
                    Some(rest) => PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(rest),
                    None => PathBuf::from(&path),
                };
                let data = match std::fs::metadata(&path) {
                    Ok(m) if m.is_file() && m.len() > 0 && m.len() <= FILE_MAX => std::fs::read(&path).unwrap_or_default(),
                    Ok(_) => return self.say(pal::HOT, format!("Files must be between 1 byte and {}.", human(FILE_MAX))),
                    Err(e) => return self.say(pal::HOT, format!("Can't read {}: {e}", path.display())),
                };
                if data.is_empty() {
                    return self.say(pal::HOT, "That file could not be read.".into());
                }
                let name: String = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into()).chars().take(100).collect();
                let eph = EphKey::new();
                let my_eph = eph.public_hex();
                let sig = self.ident.sign(&file_offer_msg(&my_eph, &name, data.len() as u64, &me, &to_key));
                self.send(C2S::FileOffer { to, name: name.clone(), size: data.len() as u64, eph: my_eph.clone(), sig });
                self.say(pal::TITLE, format!("Offered {name} ({}) to {to_name}. Waiting for them to accept.", human(data.len() as u64)));
                self.outgoing = Some(Outgoing { xfer: None, to_key, to_name, name, data, pos: 0, eph: Some(eph), my_eph, sealer: None });
            }
            "/accept" => {
                let Some(inc) = self.incoming.as_mut().filter(|i| i.sink.is_none()) else {
                    return self.say(pal::HOT, "Nobody is offering you a file right now.".into());
                };
                let eph = EphKey::new();
                let my_eph = eph.public_hex();
                let path = download_path(&inc.name);
                let file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path);
                let (Some((_, opener)), Ok(file)) = (eph.session(&inc.their_eph, &my_eph, false), file) else {
                    let xfer = inc.xfer;
                    self.incoming = None;
                    self.send(C2S::FileAnswer { xfer, accept: false, eph: String::new(), sig: String::new() });
                    return self.say(pal::HOT, "Could not start the transfer.".into());
                };
                let sig = self.ident.sign(&file_accept_msg(&my_eph, &inc.their_eph, &inc.from_key, &me));
                inc.sink = Some((opener, file, path, 0));
                let xfer = inc.xfer;
                self.send(C2S::FileAnswer { xfer, accept: true, eph: my_eph, sig });
                self.say(pal::TITLE, "Receiving...".into());
            }
            "/decline" => {
                if let Some(inc) = self.incoming.take() {
                    if let Some((_, _, path, _)) = &inc.sink {
                        let _ = std::fs::remove_file(path);
                    }
                    self.send(C2S::FileAnswer { xfer: inc.xfer, accept: false, eph: String::new(), sig: String::new() });
                    self.say(pal::TITLE, "Declined.".into());
                }
            }
            _ => {}
        }
    }

    /// File-transfer messages from the world.
    fn file_msg(&mut self, m: S2C) {
        let me = self.ident.public_hex();
        match m {
            S2C::FileOffer { xfer, from, name, size, eph, sig } => {
                let Screen::World(s) = &self.screen else { return };
                let Some(p) = s.players.get(&from) else { return };
                let (from_key, from_name) = (p.key.clone(), p.name.clone());
                // the offer must be signed by the sender's identity key, for us
                let good = size > 0 && size <= FILE_MAX && verify(&from_key, &file_offer_msg(&eph, &name, size, &from_key, &me), &sig);
                if !good || self.incoming.is_some() {
                    self.send(C2S::FileAnswer { xfer, accept: false, eph: String::new(), sig: String::new() });
                    if !good {
                        self.say(pal::HOT, format!("Ignored a file offer from {from_name}: its signature was wrong."));
                    }
                    return;
                }
                let shown = clean_text(&name, 60);
                self.say(pal::HOT, format!("{from_name} wants to send you \"{shown}\" ({}). Type /accept or /decline.", human(size)));
                self.incoming = Some(Incoming { xfer, from_key, from_name, name, size, their_eph: eph, sink: None });
            }
            S2C::FileSent { xfer } => {
                if let Some(o) = self.outgoing.as_mut().filter(|o| o.xfer.is_none()) {
                    o.xfer = Some(xfer);
                }
            }
            S2C::FileAnswer { xfer, accept, eph, sig } => {
                let Some(o) = self.outgoing.as_mut().filter(|o| o.xfer == Some(xfer) && o.sealer.is_none()) else { return };
                let to_name = o.to_name.clone();
                let ok = accept && verify(&o.to_key, &file_accept_msg(&eph, &o.my_eph, &me, &o.to_key), &sig);
                let session = if ok { o.eph.take().and_then(|e| e.session(&o.my_eph, &eph, true)) } else { None };
                match session {
                    Some((sealer, _)) => {
                        o.sealer = Some(sealer);
                        self.say(pal::TITLE, format!("{to_name} accepted. Sending..."));
                    }
                    None => {
                        self.outgoing = None;
                        self.say(pal::TITLE, format!("{to_name} did not accept the file."));
                    }
                }
            }
            S2C::FileChunk { xfer, data, last } => {
                use std::io::Write;
                let Some(inc) = self.incoming.as_mut().filter(|i| i.xfer == xfer) else { return };
                let size = inc.size;
                let Some((opener, file, path, got)) = inc.sink.as_mut() else { return };
                let plain = unhex(&data).and_then(|ct| opener.open(&ct));
                let ok = match plain {
                    Some(p) if *got + p.len() as u64 <= size => {
                        *got += p.len() as u64;
                        file.write_all(&p).is_ok()
                    }
                    _ => false,
                };
                let (path, got) = (path.clone(), *got);
                if !ok || (last && got != size) {
                    let _ = std::fs::remove_file(&path);
                    self.incoming = None;
                    self.say(pal::HOT, "The file arrived damaged and was thrown away.".into());
                } else if last {
                    let from = self.incoming.take().map(|i| i.from_name).unwrap_or_default();
                    self.say(pal::TITLE, format!("Saved {} from {from} ({}).", path.display(), human(got)));
                }
            }
            S2C::FileEnd { xfer, why } => {
                if self.outgoing.as_ref().is_some_and(|o| o.xfer == Some(xfer)) {
                    self.outgoing = None;
                    self.say(pal::HOT, format!("File transfer stopped: {why}."));
                }
                if self.incoming.as_ref().is_some_and(|i| i.xfer == xfer) {
                    if let Some((_, _, path, _)) = self.incoming.take().and_then(|i| i.sink) {
                        let _ = std::fs::remove_file(path);
                    }
                    self.say(pal::HOT, format!("File transfer stopped: {why}."));
                }
            }
            _ => {}
        }
    }

    /// Push the next few chunks of an accepted outgoing file.
    fn pump_file(&mut self) -> bool {
        let Some(o) = self.outgoing.as_mut() else { return false };
        let (Some(xfer), Some(sealer)) = (o.xfer, o.sealer.as_mut()) else { return false };
        let mut msgs = vec![];
        for _ in 0..4 {
            let end = (o.pos + FILE_CHUNK).min(o.data.len());
            let Some(ct) = sealer.seal(&o.data[o.pos..end]) else { break };
            o.pos = end;
            msgs.push(C2S::FileChunk { xfer, data: hex(&ct), last: end == o.data.len() });
            if end == o.data.len() {
                break;
            }
        }
        let done = o.pos == o.data.len();
        let note = format!("Sent {} to {}.", o.name, o.to_name);
        for m in msgs {
            self.send(m);
        }
        if done {
            self.outgoing = None;
            self.say(pal::TITLE, note);
        }
        true
    }

    fn drop_transfers(&mut self) {
        self.outgoing = None;
        if let Some((_, _, path, _)) = self.incoming.take().and_then(|i| i.sink) {
            let _ = std::fs::remove_file(path);
        }
    }

    fn leave(&mut self, why: &str) {
        self.drop_transfers();
        self.screen = Screen::Menu;
        self.msg = why.into();
        self.ui.set_title(self.win, "Dialtone World Browser");
    }

    /// Apply messages from the world. Returns true if anything changed.
    fn pump(&mut self) -> bool {
        let mut travel: Option<String> = None;
        let mut lost = false;
        let mut changed = false;
        let mut granted: Vec<Item> = vec![];
        let mut files: Vec<S2C> = vec![];
        if let Some(c) = self.pending.take() {
            self.file_cmd(&c);
            changed = true;
        }
        if self.pump_file() {
            changed = true;
        }
        let frame = self.frame;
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
                            let dir = if x < p.x { 1 } else if x > p.x { 2 } else if y < p.y { 3 } else { 0 };
                            s.motion.insert(id, (dir, frame));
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
                    Some(m @ (S2C::FileOffer { .. } | S2C::FileSent { .. } | S2C::FileAnswer { .. } | S2C::FileChunk { .. } | S2C::FileEnd { .. })) => files.push(m),
                    Some(S2C::Portals { portals }) => s.portals = portals,
                    Some(S2C::Items { items }) => s.items = items,
                    Some(S2C::Whisper { from, to, text }) => s.log.push((pal::HOT, format!("[{from} -> {to}] {text}"))),
                    Some(S2C::Look { id, look }) => {
                        if let Some(p) = s.players.get_mut(&id) {
                            p.look = look;
                        }
                    }
                    Some(S2C::Held { id, held }) => {
                        if let Some(p) = s.players.get_mut(&id) {
                            p.held = held;
                        }
                    }
                    Some(S2C::Role { can_build }) => {
                        s.can_build = can_build;
                        s.build &= can_build;
                        s.log.push((pal::TITLE, if can_build { "You can build here now: press B.".into() } else { "You can no longer build here.".into() }));
                    }
                    Some(S2C::Grant { item }) => {
                        s.log.push((pal::TITLE, format!("You took: {} ({}). Press I to see your things.", item.name, ITEM_NAMES.get(item.kind as usize).unwrap_or(&"thing"))));
                        granted.push(item);
                    }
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
        for m in files {
            self.file_msg(m);
        }
        let me = self.ident.public_hex();
        for item in granted {
            // never trust a grant blindly: check the world's signature
            let dup = self.things.iter().any(|t| t.world == item.world && t.name == item.name && t.kind == item.kind);
            if item_valid(&item) && item.owner == me && !dup {
                self.things.push(item);
                if let Ok(s) = serde_json::to_string(&self.things) {
                    let _ = std::fs::write(things_path(), s);
                }
            }
        }
        if lost {
            self.leave("The connection to that world was lost.");
        } else if let Some(addr) = travel {
            self.go(&addr);
        }
        changed
    }

    fn send(&mut self, m: C2S) {
        if let Screen::World(s) = &mut self.screen {
            s.link.send(&m);
        }
    }

    /// Keys while the wardrobe or the things list is open.
    fn overlay_key(&mut self, k: Key) {
        match self.overlay {
            Overlay::Wardrobe(row) => {
                let step = |v: &mut u8, n: u8, d: i32| *v = ((*v as i32 + d).rem_euclid(n as i32)) as u8;
                let mut change = |d: i32| {
                    let l = &mut self.look;
                    match row {
                        0 => step(&mut l.skin, SKINS, d),
                        1 => step(&mut l.hair, HAIRS, d),
                        2 => step(&mut l.hair_col, COLORS, d),
                        3 => step(&mut l.shirt, COLORS + 1, d),
                        4 => step(&mut l.pants, COLORS, d),
                        _ => step(&mut l.hat, HATS, d),
                    }
                };
                match k {
                    Key::Up => self.overlay = Overlay::Wardrobe(row.saturating_sub(1)),
                    Key::Down => self.overlay = Overlay::Wardrobe((row + 1).min(5)),
                    Key::Left | Key::Right => {
                        change(if k == Key::Left { -1 } else { 1 });
                        if let Ok(s) = serde_json::to_string(&self.look) {
                            let _ = std::fs::create_dir_all(config_dir());
                            let _ = std::fs::write(look_path(), s);
                        }
                        self.send(C2S::SetLook { look: self.look });
                    }
                    Key::Escape | Key::Enter | Key::Tab => self.overlay = Overlay::None,
                    _ => {}
                }
            }
            Overlay::Things(sel) => match k {
                Key::Up => self.overlay = Overlay::Things(sel.saturating_sub(1)),
                Key::Down => self.overlay = Overlay::Things((sel + 1).min(self.things.len().saturating_sub(1))),
                Key::Enter if sel < self.things.len() => {
                    self.holding = if self.holding == Some(sel) { None } else { Some(sel) };
                    let item = self.holding.map(|i| self.things[i].clone());
                    self.send(C2S::Hold { item });
                    self.overlay = Overlay::None;
                }
                Key::Escape | Key::Char('i') | Key::Char('I') => self.overlay = Overlay::None,
                _ => {}
            },
            Overlay::None => {}
        }
    }

    fn key(&mut self, k: Key) {
        if self.overlay != Overlay::None {
            return self.overlay_key(k);
        }
        if k == Key::Tab {
            self.overlay = Overlay::Wardrobe(0);
            return;
        }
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
                            let verb = text.split(' ').next().unwrap_or("");
                            if ["/send", "/accept", "/decline"].contains(&verb) {
                                self.pending = Some(text);
                            } else if !text.trim().is_empty() {
                                s.link.send(&C2S::Chat { text });
                            }
                        }
                        _ => {}
                    }
                    return;
                }
                let step = |s: &mut Session, dx: i32, dy: i32| {
                    if let Some(p) = s.players.get(&s.you) {
                        let m = C2S::Move { x: p.x + dx, y: p.y + dy };
                        s.link.send(&m);
                    }
                };
                match k {
                    Key::Left => step(s, -1, 0),
                    Key::Right => step(s, 1, 0),
                    Key::Up => step(s, 0, -1),
                    Key::Down => step(s, 0, 1),
                    Key::Enter => s.chat = Some(String::new()),
                    Key::Char('/') => s.chat = Some("/".into()),
                    Key::Char('b') | Key::Char('B') if s.can_build => s.build = !s.build,
                    Key::Char(' ') | Key::Char('g') | Key::Char('G') => s.link.send(&C2S::Take),
                    Key::Char('i') | Key::Char('I') => self.overlay = Overlay::Things(self.holding.unwrap_or(0)),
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
            Screen::World(_) if self.overlay != Overlay::None => {}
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
                self.send(C2S::SetTile { x: tx, y: ty, tile: brush });
            }
        }
    }

    fn draw(&self) {
        match &self.screen {
            Screen::Menu => self.draw_menu(),
            Screen::World(s) => self.draw_world(s),
        }
        match self.overlay {
            Overlay::Wardrobe(row) => self.draw_wardrobe(row),
            Overlay::Things(sel) => self.draw_things(sel),
            Overlay::None => {}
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
        ui.text(b, 16, y + ch + 24, pal::SHADE, pal::FACE, "Enter: connect   Up/Down: pick a world   Tab: wardrobe   or type host[:port]");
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

    /// A 12x12 item icon.
    fn draw_icon(&self, kind: u8, x: i32, y: i32) {
        let (ui, b) = (&self.ui, self.buf);
        let f = |c: u32, dx: i32, dy: i32, w: i32, h: i32| ui.fill(b, c, x + dx, y + dy, w, h);
        match kind {
            0 => {
                f(pal::DARK, 0, 2, 7, 7);
                f(pal::ACCENT, 1, 3, 5, 5);
                f(pal::DARK, 3, 5, 1, 1);
                f(pal::DARK, 6, 4, 6, 3);
                f(pal::ACCENT, 6, 5, 5, 1);
                f(pal::DARK, 9, 6, 1, 3);
                f(pal::DARK, 11, 6, 1, 2);
            }
            1 => {
                f(0x1e5f2a, 5, 6, 2, 6);
                f(pal::HOT, 3, 0, 6, 6);
                f(pal::HOT, 2, 1, 8, 4);
                f(pal::ACCENT, 5, 2, 2, 2);
            }
            2 => {
                f(pal::DARK, 2, 1, 8, 1);
                for r in 0..5 {
                    f(pal::DARK, r, 2 + r * 2, 12 - 2 * r, 2);
                    f(if r == 0 { 0xa0f0f0 } else { 0x30c8d0 }, r + 1, 2 + r * 2, 10 - 2 * r, 2);
                }
            }
            3 => {
                f(pal::DARK, 4, 0, 4, 12);
                f(pal::DARK, 0, 4, 12, 4);
                f(pal::DARK, 2, 2, 8, 8);
                f(pal::ACCENT, 5, 1, 2, 10);
                f(pal::ACCENT, 1, 5, 10, 2);
                f(pal::ACCENT, 3, 3, 6, 6);
            }
            4 => {
                f(pal::DARK, 1, 2, 8, 9);
                f(pal::WHITE, 2, 3, 6, 7);
                f(0x6b4526, 2, 3, 6, 2);
                f(pal::DARK, 9, 4, 3, 1);
                f(pal::DARK, 11, 4, 1, 4);
                f(pal::DARK, 9, 8, 3, 1);
            }
            5 => {
                f(pal::DARK, 1, 1, 10, 11);
                f(pal::TITLE, 2, 2, 8, 9);
                f(pal::WHITE, 9, 2, 1, 9);
                f(pal::ACCENT, 4, 4, 4, 2);
            }
            6 => {
                f(pal::DARK, 0, 0, 12, 12);
                f(0x3a4658, 1, 1, 10, 10);
                f(0xc8ccd0, 3, 1, 6, 4);
                f(pal::DARK, 6, 2, 2, 2);
                f(pal::WHITE, 2, 7, 8, 4);
            }
            _ => {
                f(pal::DARK, 3, 1, 6, 10);
                f(pal::DARK, 1, 3, 10, 6);
                f(pal::ACCENT, 3, 2, 6, 8);
                f(pal::ACCENT, 2, 3, 8, 6);
                f(0xb08810, 5, 4, 2, 4);
            }
        }
    }

    /// An avatar standing on the tile whose top-left corner is (x, y).
    fn draw_avatar(&self, x: i32, y: i32, look: Look, key: &str, dir: u8, stride: bool) {
        let (ui, b) = (&self.ui, self.buf);
        let f = |c: u32, dx: i32, dy: i32, w: i32, h: i32| ui.fill(b, c, x + dx, y + dy, w, h);
        let look = look.clamped();
        let skin = SKIN[look.skin as usize];
        let shirt = if look.shirt == 0 { key_color(key) } else { DYE[look.shirt as usize - 1] };
        let pants = DYE[look.pants as usize];
        let hair = DYE[look.hair_col as usize];
        f(0x1a3a22, 7, 28, 18, 3);
        // legs: one lifts while walking
        let (l, r) = if stride { (5, 8) } else { (8, 8) };
        f(pal::DARK, 10, 21, 5, l + 1);
        f(pants, 11, 21, 3, l);
        f(pal::DARK, 17, 21, 5, r + 1);
        f(pants, 18, 21, 3, r);
        // body and hands
        f(pal::DARK, 8, 10, 16, 12);
        f(shirt, 9, 11, 14, 10);
        f(skin, 7, 14, 2, 5);
        f(skin, 23, 14, 2, 5);
        // head
        f(pal::DARK, 9, -2, 14, 13);
        f(skin, 10, -1, 12, 11);
        match dir {
            0 => {
                f(pal::DARK, 13, 4, 2, 2);
                f(pal::DARK, 18, 4, 2, 2);
            }
            1 => f(pal::DARK, 11, 4, 2, 2),
            2 => f(pal::DARK, 19, 4, 2, 2),
            _ => {}
        }
        if look.hair > 0 {
            if dir == 3 {
                f(hair, 10, -1, 12, 9);
            }
            match look.hair {
                1 => f(hair, 10, -1, 12, 3),
                2 => {
                    f(hair, 10, -1, 12, 3);
                    f(hair, 9, 0, 2, 12);
                    f(hair, 21, 0, 2, 12);
                }
                3 => {
                    f(hair, 10, -1, 12, 2);
                    for k in 0..3 {
                        f(hair, 10 + k * 4, -4, 3, 3);
                    }
                }
                _ => {
                    f(hair, 10, -1, 12, 4);
                    f(hair, 9, 0, 3, 8);
                    f(hair, 20, 0, 3, 8);
                }
            }
        }
        match look.hat {
            1 => {
                f(pal::DARK, 9, -4, 14, 5);
                f(pal::HOT, 10, -3, 12, 3);
                let bx = if dir == 1 { 5 } else if dir == 2 { 21 } else { 10 };
                f(pal::DARK, bx, 0, if dir == 0 || dir == 3 { 12 } else { 6 }, 2);
            }
            2 => {
                f(pal::DARK, 11, -10, 10, 9);
                f(pal::HOT, 11, -4, 10, 2);
                f(pal::DARK, 7, -2, 18, 2);
            }
            3 => {
                f(pal::DARK, 9, -5, 14, 6);
                f(pal::TITLE2, 10, -4, 12, 4);
                f(pal::WHITE, 14, -7, 4, 3);
            }
            4 => {
                f(pal::ACCENT, 10, -4, 12, 4);
                for k in 0..3 {
                    f(pal::ACCENT, 10 + k * 5, -7, 2, 3);
                }
                f(pal::HOT, 15, -3, 2, 2);
            }
            _ => {}
        }
    }

    /// A small dialog box in the middle of the window; returns its corner.
    fn dialog(&self, w: i32, h: i32, title: &str) -> (i32, i32) {
        let (ui, b) = (&self.ui, self.buf);
        let (x, y) = ((self.w - w) / 2, (self.h - h) / 2);
        ui.fill(b, pal::DARK, x + 4, y + 4, w, h);
        ui.bevel(b, x, y, w, h, true, pal::FACE);
        ui.fill(b, pal::TITLE, x + 4, y + 4, w - 8, ui.ch as i32 + 6);
        ui.text(b, x + 10, y + 7, pal::WHITE, pal::TITLE, title);
        (x, y + ui.ch as i32 + 14)
    }

    fn draw_wardrobe(&self, row: usize) {
        let (ui, b) = (&self.ui, self.buf);
        let ch = ui.ch as i32;
        let rh = ch + 10;
        let (x, y) = self.dialog(380, 6 * rh + ch + 60, "Wardrobe");
        // preview on a patch of grass
        ui.bevel(b, x + 14, y + 6, 76, 76, false, 0x3c9a44);
        self.draw_avatar(x + 36, y + 34, self.look, &self.ident.public_hex(), 0, false);
        let l = self.look;
        let shirt = if l.shirt == 0 { "your key's colour" } else { DYE_NAMES[l.shirt as usize - 1] };
        let skin = format!("tone {}", l.skin + 1);
        let rows: [(&str, &str); 6] = [("Skin", &skin), ("Hair", HAIR_NAMES[l.hair as usize]), ("Hair colour", DYE_NAMES[l.hair_col as usize]), ("Shirt", shirt), ("Trousers", DYE_NAMES[l.pants as usize]), ("Hat", HAT_NAMES[l.hat as usize])];
        for (i, (name, val)) in rows.iter().enumerate() {
            let ry = y + 4 + i as i32 * rh;
            let (fg, bg) = if i == row { (pal::WHITE, pal::TITLE) } else { (pal::BLACK, pal::FACE) };
            ui.fill(b, bg, x + 104, ry, 262, rh - 2);
            ui.text(b, x + 110, ry + 4, fg, bg, name);
            ui.text(b, x + 110 + 13 * ui.cw as i32, ry + 4, fg, bg, &format!("< {val} >"));
        }
        ui.text(b, x + 14, y + 6 * rh + 16, pal::SHADE, pal::FACE, "Up/Down: choose   Left/Right: change   Esc: done");
    }

    fn draw_things(&self, sel: usize) {
        let (ui, b) = (&self.ui, self.buf);
        let ch = ui.ch as i32;
        let rh = ch + 10;
        let n = self.things.len().clamp(3, 9) as i32;
        let (x, y) = self.dialog(460, n * rh + ch + 50, "Your things");
        ui.bevel(b, x + 10, y, 440, n * rh + 6, false, pal::PAPER);
        if self.things.is_empty() {
            ui.text(b, x + 20, y + 10, pal::SHADE, pal::PAPER, "Nothing yet. Stand on an item and press Space.");
        }
        let top = sel.saturating_sub(8);
        for (row, (i, it)) in self.things.iter().enumerate().skip(top).take(9).enumerate() {
            let ry = y + 3 + row as i32 * rh;
            let (fg, bg) = if i == sel { (pal::WHITE, pal::TITLE) } else { (pal::BLACK, pal::PAPER) };
            if i == sel {
                ui.fill(b, bg, x + 12, ry, 436, rh);
            }
            self.draw_icon(it.kind, x + 18, ry + (rh - 12) / 2);
            let held = if self.holding == Some(i) { " (holding)" } else { "" };
            let line: String = format!("{}{held}  from {}", it.name, it.world_name).chars().take(44).collect();
            ui.text(b, x + 38, ry + 5, fg, bg, &line);
        }
        ui.text(b, x + 10, y + n * rh + 14, pal::SHADE, pal::FACE, "Enter: hold / put away   Esc: close");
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
        // items lying around, bobbing a little
        for it in &s.items {
            let (x, y) = (it.x * TS - cx, it.y * TS - cy);
            let bob = ((self.frame / 2 + hash(it.x, it.y)) % 2) as i32;
            ui.fill(b, 0x1a3a22, x + 10, y + 25, 12, 3);
            self.draw_icon(it.kind, x + 10, y + 9 - bob);
            if s.players.get(&s.you).is_some_and(|p| p.x == it.x && p.y == it.y) {
                let label = format!("{} - Space to take", it.name);
                ui.text(b, x + TS / 2 - ui.text_w(&label) / 2, y + TS + 2, pal::BLACK, pal::ACCENT, &label);
            }
        }
        // people, drawn back to front
        let mut people: Vec<&Player> = s.players.values().collect();
        people.sort_by_key(|p| (p.y, p.id));
        for p in people {
            let (x, y) = (p.x * TS - cx, p.y * TS - cy);
            let (dir, at) = s.motion.get(&p.id).copied().unwrap_or((0, u32::MAX));
            let walking = self.frame.wrapping_sub(at) < 2;
            self.draw_avatar(x, y, p.look, &p.key, dir, walking && self.frame % 2 == 0);
            if let Some(hd) = &p.held {
                self.draw_icon(hd.kind, x + 21, y + 13);
            }
            let lw = ui.text_w(&p.name);
            let (fg, bg) = if p.id == s.you { (pal::BLACK, pal::ACCENT) } else { (pal::WHITE, pal::DARK) };
            ui.text(b, x + TS / 2 - lw / 2, y - ch - 11, fg, bg, &p.name);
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
                let hint = if s.build { "BUILD: click the map to paint, 1-8 or the strip picks a tile, B to stop" } else if s.can_build { "Enter: chat   B: build   Tab: wardrobe   I: things   Esc: your worlds" } else { "Enter: chat   Tab: wardrobe   I: things   /msg NAME TEXT   Esc: your worlds" };
                ui.text(b, 10, iy + 3, pal::SHADE, pal::FACE, hint);
            }
        }
    }
}
