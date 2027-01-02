//! dtworld - the Dialtone world browser.
//!
//! Start screen: your key identity and your own list of worlds. In a world:
//! walk with the arrows or the mouse, talk, build where you may, and use
//! your inventory - which is your real hard drive, with the items worlds
//! gave you kept in it as ordinary files.

mod cabinet;
mod talk;
mod tools;
mod club;
mod desk;
mod draw;
mod files;
mod furnish;
mod games;
mod boards;
mod homes;
mod lists;
mod music;
mod outside;
mod pages;
mod ranks;
mod poses;
mod shelves;
mod shop;
mod fair;
mod market;
mod wires;
mod stored;
mod sky;
mod tour;
mod voice;
mod walk;

use dtnet::{Friend, Me};
use dtui::{pal, Key, Res, Ui};
use lists::*;
use proto::*;
use std::collections::{HashMap, VecDeque};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const TS: i32 = 32; // tile size in pixels
/// how long the latest message shows under the world
const FRESH: Duration = Duration::from_secs(7);

/// Buttons on the start screen, and the function key that does the same.
const MENU_BUTTONS: [(&str, u8); 5] = [("Explore F2", 2), ("Friends F3", 3), ("Mail F4", 4), ("Inventory F5", 5), ("Look F6", 6)];

/// Everything we are allowed to say to a world, encrypted on the way out.
struct Outbox {
    out: TcpStream,
    sealer: Sealer,
}

impl Outbox {
    fn send(&mut self, m: &C2S) {
        let _ = self.sealer.send(&mut self.out, m);
    }
}

impl Drop for Outbox {
    fn drop(&mut self) {
        let _ = self.out.shutdown(std::net::Shutdown::Both);
    }
}

struct Session {
    link: Outbox,
    rx: Receiver<Option<S2C>>,
    you: u32,
    can_build: bool,
    /// may we keep order here?
    staff: bool,
    /// may we ban, and give ranks?
    bans: bool,
    /// this world is ours
    owner: bool,
    /// we have a boat here, and water is no wall
    boat: bool,
    ranks: bool,
    /// may keep files on the server
    storage: bool,
    items: Vec<WorldItem>,
    /// per player: how they get from tile to tile
    motion: HashMap<u32, walk::Motion>,
    name: String,
    world_key: String,
    room: String,
    doors: Vec<Door>,
    tile_hash: Option<String>,
    w: i32,
    h: i32,
    tiles: Vec<u8>,
    players: HashMap<u32, Player>,
    portals: Vec<Portal>,
    furniture: Vec<proto::furniture::Furn>,
    /// tiles that solid furniture stands on
    blocked: std::collections::HashSet<(i32, i32)>,
    build: bool,
    brush: u8,
    tool: tools::Tool,
    drag: Option<tools::Drag>,
    /// what the world speaks; see PROTO
    ver: u32,
    /// where a click told us to walk, nearest step first
    path: VecDeque<(i32, i32)>,
    /// squares of land that has no end, those near us; None in a room
    land: Option<HashMap<(i32, i32), Vec<u8>>>,
    houses: Vec<proto::homes::House>,
    last_step: Instant,
    /// steps we asked for that the world has not told us of yet, and when we asked
    ahead: VecDeque<((i32, i32), Instant)>,
    /// where the world last said that we are
    sure: (i32, i32),
    /// how long the world takes to answer a step, lately
    lag: Option<Duration>,
    /// the time that is drawn: one for all, or they would tremble
    moment: Instant,
}

enum Screen {
    Menu,
    World(Box<Session>),
}

/// What you are holding up for others to see.
#[derive(Clone, PartialEq)]
enum Holding {
    Nothing,
    Item(String),
    File(PathBuf),
}

/// Results from work done in the background.
enum News {
    Found(dtnet::Found),
    ExploreDone,
    Peek(String, dtnet::Peek),
    PeekDone,
    Newer(String),
    Starters,
}

struct App {
    /// the picture and size of our world, as last told to the saver
    view: Option<[u32; 3]>,
    wired: wires::Wired,
    voice: voice::Voice,
    sky: sky::Sky,
    homes: homes::Homes,
    boards: boards::Boards,
    out: outside::Outside,
    shelves: shelves::Shelves,
    poses: poses::Poses,
    shop: shop::Shop,
    fair: fair::Fair,
    market: market::Market,
    pages: pages::Pages,
    /// the version that is out, if it is newer than this
    newer: Option<String>,
    /// the last thing a world told us before hanging up
    bye: Option<(String, Instant)>,
    /// when Esc was pressed with nothing left to close
    leaving: Option<Instant>,
    tour: tour::Tour,
    cab: cabinet::Cab,
    /// where the world we are in is
    addr: String,
    games: games::Games,
    sound: music::Sound,
    /// for noticing that Settings has changed something
    a_reload: Atom,
    furnish: furnish::Furnish,
    talk: talk::Talk,
    /// files that are dragged over us
    taker: dtui::drag::Taker,
    /// what is to go on a shelf, once it is open
    for_shelf: Option<(u32, Vec<PathBuf>, Instant)>,
    /// what was copied last, for other places too
    clip: Option<Clip>,
    shift: bool,
    desk: desk::Desk,
    log: Vec<(u32, String)>,
    ranks: ranks::Ranks,
    /// things to tell the user about even if they are in another window
    alerts: Vec<(String, String, dtui::Go)>,
    /// how much of the log we had seen, and when it last grew
    /// when the lists of friends and of the ignored were last changed
    lists: (Instant, [Option<std::time::SystemTime>; 2]),
    heard: (usize, Instant),
    /// where the world window is on the screen
    pos: (i32, i32),
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    ident: Arc<Identity>,
    /// our own public key
    me: String,
    nick: String,
    screen: Screen,
    bookmarks: Vec<(String, String)>,
    friends: Vec<Friend>,
    /// friend key -> address of the world they are in
    whereabouts: Vec<(String, String)>,
    share: bool,
    sel: usize,
    input: String,
    msg: String,
    frame: u32,
    look: Look,
    sprite: Option<String>,
    picture_error: String,
    tileset: Option<Pixmap>,
    holding: Holding,
    overlay: Overlay,
    bag: Bag,
    found: Vec<dtnet::Found>,
    exploring: bool,
    peeking: bool,
    news_tx: Sender<News>,
    news_rx: Receiver<News>,
    /// the last person who whispered to us, for /r
    last_from: Option<(String, String)>,
    /// commands to run on the next tick
    pending: Vec<String>,
    outgoing: Vec<files::Outgoing>,
    incoming: Vec<files::Incoming>,
    dropping: Option<files::Dropping>,
    ground: Option<files::Ground>,
}

fn human(n: u64) -> String {
    match n {
        0..=999 => format!("{n} B"),
        1000..=999_999 => format!("{:.1} KB", n as f64 / 1e3),
        1_000_000..=999_999_999 => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{:.1} GB", n as f64 / 1e9),
    }
}

fn look_path() -> PathBuf {
    config_dir().join("look")
}

fn avatar_path() -> PathBuf {
    dtnet::home().join("Dialtone").join("avatar.png")
}

fn connect(addr: &str, expect: Option<&str>, ident: &Identity, me: &Me) -> Result<(Session, bool), String> {
    let mut wire = dtnet::dial(addr, expect, Duration::from_secs(5))?;
    let S2C::Welcome { ver, you, owner, can_build, name, w, h, tiles, players, portals, items, room, doors, tileset, furniture } = dtnet::login(&mut wire, addr, ident, me, false)? else {
        return Err("unexpected reply".into());
    };
    let tiles = read_map(w, h, &tiles).ok_or("bad map from world")?;
    wire.stream.set_read_timeout(None).ok();
    let dtnet::Wire { stream, mut rd, sealer, mut opener, world_key, .. } = wire;
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut told = false;
        loop {
            let m = match opener.recv::<S2C>(&mut rd) {
                Ok(m) => m,
                // say so once, and leave out what we can't show
                Err(e) if is_news_to_us(&e) => {
                    if std::mem::replace(&mut told, true) {
                        continue;
                    }
                    S2C::Info { text: if ver > PROTO { "This world runs a newer Dialtone, and some things in it can't be shown. A newer version is on the Releases page." } else { "This world sent something that can't be shown here." }.into() }
                }
                Err(_) => break,
            };
            if tx.send(Some(m)).is_err() {
                return;
            }
        }
        let _ = tx.send(None);
    });
    let name = clean_text(&name, 40);
    let s = Session {
        link: Outbox { out: stream, sealer }, rx, you, ver, tool: tools::Tool::Brush, drag: None, can_build, staff: false, bans: false, owner, boat: false, ranks: false, storage: false, items, motion: HashMap::new(), name, world_key, room, doors, tile_hash: tileset, w, h, tiles,
        players: people(players), portals, furniture, blocked: Default::default(), build: false, brush: T_WALL, path: VecDeque::new(), land: None, houses: vec![], last_step: Instant::now(), ahead: VecDeque::new(), sure: (0, 0), lag: None, moment: Instant::now(),
    };
    Ok((s, owner))
}

fn read_map(w: i32, h: i32, tiles: &str) -> Option<Vec<u8>> {
    unhex(tiles).filter(|t| (1..=500).contains(&w) && (1..=500).contains(&h) && t.len() == (w * h) as usize)
}

fn people(v: Vec<Player>) -> HashMap<u32, Player> {
    v.into_iter().map(|p| (p.id, dtnet::talk::honest(p))).collect()
}

fn usage() -> ! {
    eprintln!("usage: dtworld [--nick NAME] [HOST[:PORT][/KEY]]\n       dtworld --whoami\n       dtworld --backup FILE     (asks for a passphrase)\n       dtworld --restore FILE");
    std::process::exit(2)
}

fn ask(prompt: &str) -> String {
    eprint!("{prompt}: ");
    let mut s = String::new();
    let _ = std::io::stdin().read_line(&mut s);
    s.trim_end_matches(['\n', '\r']).to_string()
}

fn main() -> Res<()> {
    let mut start: Option<String> = None;
    let mut tour = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--nick" => {
                let n = args.next().unwrap_or_else(|| usage());
                dtnet::write_file(&config_dir().join("nick"), &n)?;
            }
            "--tour" => {
                dtui::set_setting("tour", "again");
                tour = true;
            }
            "--whoami" => {
                let id = dtnet::identity()?;
                println!("{}\n{}", dtnet::true_name(&dtnet::nick(), &id.public_hex()), id.public_hex());
                return Ok(());
            }
            "--backup" => {
                let to = PathBuf::from(args.next().unwrap_or_else(|| usage()));
                let pass = ask("Passphrase to lock it with");
                if pass.chars().count() < 8 {
                    return Err("use at least 8 characters".into());
                }
                dtnet::backup(&dtnet::identity()?, &pass, &to)?;
                println!("Saved to {}", to.display());
                return Ok(());
            }
            "--restore" => {
                let from = PathBuf::from(args.next().unwrap_or_else(|| usage()));
                let id = dtnet::restore(&from, &ask("Passphrase"))?;
                println!("You are now {}", dtnet::true_name(&dtnet::nick(), &id.public_hex()));
                return Ok(());
            }
            _ if a.starts_with('-') => usage(),
            _ => start = Some(a),
        }
    }
    // someone who has never been here before
    let new = !config_dir().join("identity.key").exists() && dtui::setting("tour").is_none();
    dtui::add_own_dir_to_path();
    let ident = Arc::new(dtnet::identity()?);
    let me = ident.public_hex();
    // make the folder now, so it is there to find
    let _ = std::fs::create_dir_all(dtnet::items_dir());
    // fish, and what was dug up and grown, have folders of their own
    dtnet::sort_items(&me);

    let ui = Ui::new()?;
    // the tour goes to the world browser that is open, if one is
    let open = ui.atom("_DIALTONE_WORLD");
    let other = ui.conn.get_selection_owner(open)?.reply()?.owner;
    if tour && other != 0 {
        ui.announce_settings();
        let m = ClientMessageEvent::new(32, other, ui.atom("_NET_ACTIVE_WINDOW"), [1, 0, 0, 0, 0]);
        ui.conn.send_event(false, ui.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, m)?;
        ui.conn.get_input_focus()?.reply()?;
        return Ok(());
    }
    let (w, h) = (20 * TS, 13 * TS + ui.ch as i32 + 10);
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::KEY_RELEASE | EventMask::FOCUS_CHANGE | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Dialtone World Browser");
    ui.limits(win, (560, 330), None);
    if other == 0 {
        ui.conn.set_selection_owner(win, open, x11rb::CURRENT_TIME)?;
    }
    let taker = dtui::drag::Taker::new(&ui, win);
    // a friend may have been added or removed while a world couldn't be reached
    dtnet::store::friends_changed();
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    ui.conn.change_window_attributes(ui.root, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;
    let keys = ui.keymap()?;
    let desk = desk::Desk::new(&ui)?;
    let pages = pages::Pages::new(&ui)?;
    let furnish = furnish::Furnish::new(&ui, win)?;
    let (news_tx, news_rx) = channel();
    let mut app = App {
        view: None,
        wired: Default::default(),
        voice: voice::Voice::new(&keys), sky: sky::Sky::new(&ui, win)?, homes: Default::default(), boards: Default::default(), out: Default::default(), shelves: Default::default(), poses: Default::default(), shop: Default::default(), fair: Default::default(), market: Default::default(), pages, newer: None, bye: None, leaving: None, tour: tour::Tour::default(), cab: cabinet::Cab::default(), addr: String::new(),
        games: games::Games::new(&ui, &keys)?, sound: music::Sound::new(), a_reload: ui.atom("_DT_RELOAD"), talk: Default::default(), taker, for_shelf: None, clip: None, shift: false, desk, furnish, ranks: Default::default(), log: vec![], alerts: vec![], lists: (Instant::now(), dtnet::lists_changed()), heard: (0, Instant::now()), pos: (44, 58),
        ui, win, buf, w, h, ident, me, nick: dtnet::nick(), screen: Screen::Menu, bookmarks: dtnet::bookmarks(), friends: dtnet::friends(), whereabouts: vec![],
        share: dtui::setting("share").as_deref() == Some("on"), sel: 0, input: String::new(), msg: String::new(), frame: 0, look: Look::default(), sprite: None,
        picture_error: String::new(), tileset: None, holding: Holding::Nothing, overlay: Overlay::None, bag: Bag::default(), found: vec![], exploring: false, peeking: false,
        news_tx, news_rx, last_from: None, pending: vec![], outgoing: vec![], incoming: vec![], dropping: None, ground: None,
    };
    app.look = std::fs::read_to_string(look_path()).ok().and_then(|s| serde_json::from_str::<Look>(&s).ok()).unwrap_or_default().clamped();
    if dtui::setting("picture").as_deref() == Some("on") {
        app.set_picture(true);
    }
    app.call_pet();
    app.peek();
    app.offer_starters();
    app.ask_news();
    app.tour.resume();
    app.old_world();
    if tour || (new && start.is_none()) {
        app.welcome();
    }
    if let Some(a) = start {
        app.visit(&a);
    }

    let mut last = Instant::now();
    let mut stepped = Instant::now();
    let mut last_peek = Instant::now();
    let mut last_ping = Instant::now();
    let mut dirty = true;
    let mut held = walk::Held::default();
    loop {
        while let Some(ev) = app.ui.conn.poll_for_event()? {
            dirty = true;
            match ev {
                Event::KeyPress(e) => {
                    let st = u16::from(e.state);
                    let k = keys.lookup(e.detail, st);
                    if e.event == app.pages.win {
                        app.page_key(k)
                    } else if e.event == app.games.win {
                        app.game_key(k)
                    } else if e.event == app.desk.win {
                        app.desk_key(k, st & 1 != 0, st & 4 != 0, e.time)
                    } else if e.event == app.win && app.on_foot() && matches!(k, Key::Left | Key::Right | Key::Up | Key::Down) {
                        if held.down(e.detail, k.clone(), Instant::now()) {
                            app.key(k, st & 4 != 0)
                        }
                    } else { app.key(k, st & 4 != 0) }
                }
                Event::KeyRelease(e) if e.event == app.win => held.up(e.detail, Instant::now()),
                Event::FocusOut(e) if e.event == app.win => held.clear(),
                Event::ButtonPress(e) if e.event == app.games.win => {
                    if e.detail == 1 {
                        app.game_click(e.event_x as i32, e.event_y as i32)
                    }
                }
                Event::ButtonPress(e) if e.event == app.pages.win => app.page_press(e.event_x as i32, e.event_y as i32, e.detail),
                Event::Expose(e) if e.window == app.pages.win => app.pages.dirty = true,
                Event::ConfigureNotify(e) if e.window == app.pages.win => app.resize_page(e.width as i32, e.height as i32)?,
                Event::FocusIn(e) if e.event == app.games.win => (app.games.focus, app.games.dirty) = (true, true),
                Event::FocusOut(e) if e.event == app.games.win => (app.games.focus, app.games.dirty) = (false, true),
                Event::Expose(e) if e.window == app.games.win => app.games.dirty = true,
                Event::ConfigureNotify(e) if e.window == app.games.win => {}
                Event::MotionNotify(e) if e.event == app.games.win => app.club_drag(e.event_x as i32, e.event_y as i32),
                Event::ButtonRelease(e) if e.event == app.games.win => app.club_ink(false),
                Event::ButtonPress(e) if e.event == app.desk.win => app.desk_press(e.event_x as i32, e.event_y as i32, e.detail, u16::from(e.state) & 1 != 0, e.time),
                Event::MotionNotify(e) if e.event == app.win => {
                    app.furnish.mouse = (e.event_x as i32, e.event_y as i32);
                    app.shift = u16::from(e.state) & 1 != 0;
                    app.build_drag();
                }
                Event::ButtonRelease(e) if e.event == app.win && e.detail == 1 => {
                    app.shift = u16::from(e.state) & 1 != 0;
                    app.build_up();
                }
                Event::MotionNotify(e) if e.event == app.desk.win => app.desk_drag(e.event_x as i32, e.event_y as i32),
                Event::ButtonRelease(e) if e.event == app.desk.win => app.lift_pen(),
                Event::Expose(e) if e.window == app.desk.win => app.desk.dirty = true,
                Event::PropertyNotify(e) if e.atom == app.a_reload => {
                    app.ui.theme = dtui::Theme::load();
                    app.pages.dirty = true;
                    app.call_pet();
                    app.sound.settings();
                    app.voice_settings();
                    if dtui::setting("tour").as_deref() == Some("again") {
                        app.welcome();
                    }
                    app.tune_in();
                    app.mind_volume();
                }
                Event::SelectionNotify(e) => {
                    if let Some((x, y, files)) = app.taker.landed(&app.ui, app.win, &e) {
                        app.let_go(x, y, files);
                        continue;
                    }
                    if !app.paste_line(e.requestor, e.property) {
                        app.pasted(e.property)
                    }
                }
                Event::SelectionRequest(e) => app.lend_clipboard(e),
                Event::ButtonPress(e) => match e.detail {
                    1 => app.click(e.event_x as i32, e.event_y as i32),
                    3 if app.overlay == Overlay::None => app.lift(e.event_x as i32, e.event_y as i32),
                    4 | 5 if app.overlay != Overlay::None => app.key(if e.detail == 4 { Key::Up } else { Key::Down }, false),
                    _ => {}
                },
                Event::ConfigureNotify(e) if e.window == app.desk.win => app.resize_desk(e.width as i32, e.height as i32)?,
                Event::ConfigureNotify(e) => {
                    // the window manager's own notices carry screen positions
                    if e.response_type & 0x80 != 0 {
                        app.pos = (e.x as i32, e.y as i32);
                    }
                    let (nw, nh) = (e.width as i32, e.height as i32);
                    if (nw, nh) != (app.w, app.h) {
                        (app.w, app.h) = (nw, nh);
                        app.ui.fit_buffer(&mut app.buf, app.win, nw, nh)?;
                    }
                }
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => {
                    if e.window == app.pages.win {
                        app.close_page();
                    } else if e.window == app.games.win {
                        app.close_game();
                    } else if e.window == app.desk.win {
                        app.close_desk();
                    } else {
                        return Ok(());
                    }
                }
                Event::ClientMessage(e) if e.window == app.win => {
                    let mut t = app.taker.take();
                    t.message(&app.ui, app.win, &e, |x, y| app.takes(x, y).is_some());
                    app.taker = t;
                }
                _ => {}
            }
        }
        dirty |= app.mind_chat();
        dirty |= app.pump();
        dirty |= app.hear();
        if !app.on_foot() {
            held.clear();
        } else if let Some(k) = held.step(Instant::now(), if app.riding() { walk::PACE / 2 } else { walk::PACE }) {
            app.key(k, false);
        }
        app.walk();
        app.mind_outside();
        app.mind_page();
        app.draw_page();
        app.raise_alerts();
        app.mind_volume();
        app.mind_lists();
        app.mind_tour();
        dirty |= app.pump_voice();
        app.pump_desk();
        dirty |= app.pump_cabinet();
        app.pump_game();
        app.club_tick();
        app.hear_sky();
        app.draw_game();
        app.draw_desk();
        if app.log.len() != app.heard.0 {
            let n = app.log.len();
            if n > 1000 {
                app.log.drain(0..n - 800);
                app.talk.sent = app.talk.sent.saturating_sub(n - 800);
            }
            // what is only for the chat is nothing new down here
            let new = app.log.iter().skip(app.heard.0.min(n)).any(|l| talk::for_all(&l.1)) || n > 1000;
            app.heard = (app.log.len(), if new { Instant::now() } else { app.heard.1 });
            dirty = true;
        }
        if last_peek.elapsed() > Duration::from_secs(120) {
            last_peek = Instant::now();
            app.peek();
        }
        if last_ping.elapsed() > Duration::from_secs(120) {
            last_ping = Instant::now();
            app.send(C2S::Ping);
        }
        if matches!(app.screen, Screen::World(_)) {
            if stepped.elapsed() > Duration::from_millis(150) {
                stepped = Instant::now();
                app.frame = app.frame.wrapping_add(1);
                dirty = true;
            }
            dirty |= app.anyone_going() && last.elapsed() > Duration::from_millis(25);
            dirty |= app.falling() && last.elapsed() > Duration::from_millis(60);
        }
        if dirty {
            last = Instant::now();
            if let Screen::World(s) = &mut app.screen {
                s.moment = last;
            }
            app.prepare_furniture();
            app.prepare_pictures();
            app.draw();
            app.show_view();
            dirty = false;
        }
        app.ui.flush();
        std::thread::sleep(Duration::from_millis(16));
    }
}

impl App {
    /// Go to an address as typed: `host[:port][/key][/home[/room]]`.
    fn visit(&mut self, typed: &str) {
        let (world, place) = dtnet::split_place(typed);
        let (addr, key) = dtnet::parse_addr(&world);
        self.go_to(&addr, key.as_deref(), place.as_deref());
    }

    fn go(&mut self, addr: &str, expect: Option<&str>) {
        self.go_to(addr, expect, None);
    }
    fn go_to(&mut self, addr: &str, expect: Option<&str>, place: Option<&str>) {
        if matches!(self.screen, Screen::Menu) {
            dtchime::play(dtchime::On::Join);
        }
        self.nick = dtnet::nick();
        let me = Me { nick: self.nick.clone(), look: self.look, sprite: self.sprite.clone(), visible_to: if self.share { self.friends.iter().map(|f| f.key.clone()).collect() } else { vec![] }, bot: false };
        let met = connect(addr, expect, &self.ident, &me);
        match met {
            Ok((s, owner)) => {
                self.ui.set_title(self.win, &format!("{} - Dialtone", s.name));
                self.log.push((pal::TITLE, format!("Arrived in {}.", s.name)));
                if owner {
                    self.log.push((pal::TITLE, "You own this world. /help lists what you can do in it.".into()));
                }
                // re-read: another window may have added some
                self.bookmarks = dtnet::change_bookmarks(|v| match v.iter_mut().find(|b| b.0 == addr) {
                    Some(b) => b.1 = s.name.clone(),
                    None => v.push((addr.to_string(), s.name.clone())),
                });
                self.msg.clear();
                self.input.clear();
                self.overlay = Overlay::None;
                self.close_desk();
                self.close_game();
                self.drop_transfers();
                self.voice_moved_on();
                self.sky_gone();
                self.cab.moved_on();
                self.addr = addr.to_string();
                dtnet::shared::found_at(&s.world_key, addr);
                self.sound.moved_on();
                if matches!(self.screen, Screen::World(_)) {
                    self.sound_here(dtsound::Fx::Portal, 0.5);
                }
                self.screen = Screen::World(Box::new(s));
                self.dress_world();
                self.voice_arrived();
                self.furniture_moved_on();
                self.shop_moved_on();
                self.fair_moved_on();
                self.market_moved_on();
                self.homes_arrived(place);
                self.boards_moved_on();
                self.outside_moved_on();
                self.shelves_moved_on();
                self.poses_moved_on();
                self.left_shop();
                self.wires_moved_on();
                self.pages_moved_on();
                let h = self.holding.clone();
                self.hold(h);
            }
            Err(e) => {
                let note = format!("Could not go to {}: {e}.", dtnet::short_addr(addr)).replace("..", ".");
                self.say(pal::HOT, note);
            }
        }
    }

    fn say(&mut self, col: u32, text: String) {
        match &self.screen {
            Screen::World(_) => self.log.push((col, if self.talk.answers() { talk::only(text) } else { text })),
            Screen::Menu => self.msg = text,
        }
    }
    /// Something between people: for the chat, not for the line below.
    fn say_chat(&mut self, col: u32, text: String) {
        let in_world = matches!(self.screen, Screen::World(_));
        self.say(col, if in_world { talk::only(text) } else { text });
    }

    fn send(&mut self, m: C2S) {
        if let Screen::World(s) = &mut self.screen {
            s.link.send(&m);
        }
    }

    fn leave(&mut self, why: &str) {
        self.voice_moved_on();
        self.outside_moved_on();
        self.shelves_moved_on();
        self.poses_moved_on();
        self.left_shop();
        self.pages_moved_on();
        self.leaving = None;
        self.close_game();
        self.close_desk();
        self.drop_transfers();
        self.screen = Screen::Menu;
        self.overlay = Overlay::None;
        self.sound.moved_on();
        self.msg = why.into();
        self.set_tiles(None);
        self.ui.set_title(self.win, "Dialtone World Browser");
    }

    // ---- looks ----
    fn set_picture(&mut self, on: bool) {
        self.sprite = None;
        self.picture_error.clear();
        if on {
            match dtnet::load_sprite(&avatar_path()) {
                Ok(s) => self.sprite = Some(s),
                Err(e) => self.picture_error = format!("avatar.png: {e}"),
            }
        }
        dtui::set_setting("picture", if self.sprite.is_some() { "on" } else { "off" });
    }

    /// Use the world's own tile sheet, fetching it if we don't have it yet.
    fn dress_world(&mut self) {
        let hash = match &self.screen {
            Screen::World(s) => s.tile_hash.clone(),
            Screen::Menu => None,
        };
        match hash {
            None => self.set_tiles(None),
            Some(h) => match dtnet::cached_tiles(&h) {
                Some(px) => self.set_tiles(Some(&px)),
                None => {
                    self.set_tiles(None);
                    self.send(C2S::GetTiles);
                }
            },
        }
    }

    /// Turn a tile sheet into a server-side picture at drawing size.
    fn set_tiles(&mut self, rgb: Option<&[u8]>) {
        if let Some(p) = self.tileset.take() {
            let _ = self.ui.conn.free_pixmap(p);
        }
        let Some(rgb) = rgb.filter(|r| r.len() == TILESET_BYTES) else { return };
        let setup = self.ui.conn.setup();
        let plain = self.ui.depth >= 24 && setup.image_byte_order == ImageOrder::LSB_FIRST && setup.pixmap_formats.iter().any(|f| f.depth == self.ui.depth && f.bits_per_pixel == 32);
        if !plain {
            return;
        }
        let (w, h) = (8 * TS as usize, TS as usize);
        let mut px = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let i = ((y / 2) * 128 + x / 2) * 3;
                px.extend_from_slice(&[rgb[i + 2], rgb[i + 1], rgb[i], 0]);
            }
        }
        let Ok(p) = self.ui.conn.generate_id() else { return };
        let _ = self.ui.conn.create_pixmap(self.ui.depth, p, self.win, w as u16, h as u16);
        let _ = self.ui.conn.put_image(ImageFormat::Z_PIXMAP, p, self.ui.gc, w as u16, h as u16, 0, 0, 0, self.ui.depth, &px);
        self.tileset = Some(p);
    }

    /// Hand our alerts to the panel, unless they are about something the
    /// user is already looking at.
    fn raise_alerts(&mut self) {
        if self.alerts.is_empty() {
            return;
        }
        let at = self.ui.active_window();
        let looking = at == self.win || self.talk.win == Some(at);
        for (title, text, go) in std::mem::take(&mut self.alerts) {
            // a game only raises one when its own window is out of mind
            if go == dtui::Go::Mail || go == dtui::Go::Window(self.games.win) || !looking {
                self.ui.notify(&title, &text, go);
            }
        }
    }

    /// Where a notice about chat should lead.
    fn talk_window(&self) -> dtui::Go {
        dtui::Go::Window(self.talk.win.unwrap_or(self.win))
    }

    // ---- background work ----

    /// Worlds a newcomer can begin with go in the list once. Who takes one
    /// out again doesn't get it back.
    fn offer_starters(&mut self) {
        let told = dtui::setting("offered").unwrap_or_default();
        let new: Vec<_> = dtnet::news::starters().into_iter().filter(|s| !told.split(',').any(|k| k == &s.key[..16])).collect();
        if new.is_empty() {
            return;
        }
        for s in &new {
            dtnet::expect_key(&s.addr, &s.key);
        }
        let all: Vec<String> = told.split(',').filter(|k| !k.is_empty()).map(String::from).chain(new.iter().map(|s| s.key[..16].to_string())).collect();
        dtui::set_setting("offered", &all.join(","));
        self.bookmarks = dtnet::change_bookmarks(|v| for s in &new {
            if !v.iter().any(|b| b.0 == s.addr) {
                v.push((s.addr.clone(), s.name.clone()));
            }
        });
    }
    /// Has a newer Dialtone come out?
    fn ask_news(&mut self) {
        if dtui::setting("news").as_deref() == Some("off") {
            return;
        }
        let tx = self.news_tx.clone();
        std::thread::spawn(move || {
            if let Some(v) = dtnet::news::check() {
                let _ = tx.send(News::Newer(v));
            }
            let _ = tx.send(News::Starters);
        });
    }
    /// The first version kept a world of one's own on this computer. It is
    /// still there, but has to move to a server; say so, once.
    fn old_world(&mut self) {
        let at = dtnet::home().join(".local/share/dialtone/world");
        if at.join("world.json").exists() && dtui::setting("oldworld").is_none() {
            dtui::set_setting("oldworld", "told");
            self.bookmarks = dtnet::change_bookmarks(|v| v.retain(|b| b.0 != format!("localhost:{DEFAULT_PORT}")));
            self.msg = "Worlds are on servers now. Yours is safe in ~/.local/share/dialtone/world: \"dialtone-world adopt\" puts it on a server.".into();
        }
    }

    /// Look in on every bookmarked world: collect mail, see who is there.
    fn peek(&mut self) {
        if self.peeking {
            return;
        }
        self.peeking = true;
        let (tx, id, worlds) = (self.news_tx.clone(), self.ident.clone(), self.bookmarks.clone());
        std::thread::spawn(move || {
            for (addr, _) in worlds.into_iter().take(30) {
                // only worlds we have been to: a first visit is the user's choice
                if dtnet::known_key(&addr).is_none() {
                    continue;
                }
                if let Ok(p) = dtnet::lobby(&addr, &id, None) {
                    if tx.send(News::Peek(addr, p)).is_err() {
                        return;
                    }
                }
            }
            let _ = tx.send(News::PeekDone);
        });
    }

    fn explore(&mut self) {
        self.overlay = Overlay::Explore(0);
        if self.exploring {
            return;
        }
        self.exploring = true;
        self.found.clear();
        let tx = self.news_tx.clone();
        std::thread::spawn(move || {
            let (ftx, frx) = channel();
            let t = std::thread::spawn(move || dtnet::explore(ftx));
            for f in frx {
                if tx.send(News::Found(f)).is_err() {
                    return;
                }
            }
            let _ = t.join();
            let _ = tx.send(News::ExploreDone);
        });
    }

    /// Take in what background work has found. True if anything changed.
    fn hear(&mut self) -> bool {
        let mut any = false;
        while let Ok(n) = self.news_rx.try_recv() {
            any = true;
            match n {
                News::Found(f) => self.found.push(f),
                News::ExploreDone => self.exploring = false,
                News::PeekDone => {
                    self.peeking = false;
                    self.write_about();
                }
                News::Newer(v) => self.newer = Some(v),
                News::Starters => self.offer_starters(),
                News::Peek(addr, p) => {
                    // friends who have turned up since we last looked
                    for k in p.friends.iter().filter(|k| !self.whereabouts.iter().any(|(o, _)| o == *k)) {
                        if let Some(f) = self.friends.iter().find(|f| f.key == *k) {
                            self.alerts.push((format!("{} is about", f.name), format!("In {} now.", p.name), dtui::Go::Window(self.win)));
                        }
                    }
                    self.whereabouts.retain(|(_, a)| *a != addr);
                    self.whereabouts.extend(p.friends.into_iter().map(|k| (k, addr.clone())));
                    self.mail_note(&p.new_mail);
                }
            }
        }
        any
    }

    /// Leave a note of which friends are where, for the widget.
    fn write_about(&self) {
        let one = |s: &str| s.replace(['\t', '\n'], " ");
        let t: String = self.whereabouts.iter().filter_map(|(k, a)| {
            let f = self.friends.iter().find(|f| f.key == *k)?;
            let w = self.bookmarks.iter().find(|b| b.0 == *a).map_or(a.as_str(), |b| b.1.as_str());
            Some(format!("{}\t{}\n", one(f.name.split('#').next().unwrap_or("")), one(w)))
        }).collect();
        let dir = dtnet::home().join(".cache/dialtone");
        let _ = std::fs::create_dir_all(&dir).and_then(|_| dtnet::write_file(&dir.join("about"), &t));
    }

    fn mail_note(&mut self, from: &[String]) {
        if !from.is_empty() {
            self.alerts.push(("New mail".into(), format!("From {}", from.join(", ")), dtui::Go::Mail));
            let key = if matches!(self.screen, Screen::Menu) { "F4" } else { "M" };
            self.say_chat(pal::HOT, format!("You have mail from {}. {key} opens it.", from.join(", ")));
        }
    }

    // ---- messages from the world ----

    /// Apply messages from the world. Returns true if anything changed.
    fn pump(&mut self) -> bool {
        let mut changed = false;
        for c in std::mem::take(&mut self.pending) {
            // what a command brings back belongs where it was typed
            if c.trim_start().starts_with('/') {
                self.talk.asked = Some(Instant::now());
            }
            self.run(&c);
            changed = true;
        }
        changed |= self.pump_files();
        let mut msgs = vec![];
        if let Screen::World(s) = &self.screen {
            while let Ok(m) = s.rx.try_recv() {
                msgs.push(m);
                if msgs.len() > 400 {
                    break;
                }
            }
        }
        for m in msgs {
            changed = true;
            match m {
                None => {
                    let why = self.bye.take().filter(|b| b.1.elapsed() < Duration::from_secs(5)).map(|b| b.0);
                    self.leave(&why.unwrap_or_else(|| "The connection to that world was lost.".into()));
                    break;
                }
                Some(m) => {
                    if let Some(p) = self.take_in(m) {
                        // a portal: arrive only at the world its maker meant
                        let (world, place) = dtnet::split_place(&p.addr);
                        self.go_to(&dtnet::parse_addr(&world).0, p.key.as_deref(), place.as_deref());
                        break;
                    }
                }
            }
        }
        changed
    }

    /// One message. Returns a portal if we just stepped on it.
    fn take_in(&mut self, m: S2C) -> Option<Portal> {
        let talk = self.talk_window();
        let Screen::World(s) = &mut self.screen else { return None };
        match m {
            S2C::Join { player } => {
                let player = dtnet::talk::honest(player);
                // we may be in the chat as well
                if player.id != s.you && player.key != self.me {
                    self.log.push((pal::SHADE, talk::only(format!("{} {}", player.name, if player.away { "is in the chat." } else { "arrived." }))));
                }
                s.players.insert(player.id, player);
            }
            S2C::Leave { id } if id != s.you => {
                if let Some(p) = s.players.remove(&id).filter(|p| p.key != self.me) {
                    self.log.push((pal::SHADE, talk::only(format!("{} left{}.", p.name, if p.away { " the chat" } else { "" }))));
                }
            }
            S2C::Move { id, x, y } => {
                let mine = id == s.you;
                // a step of ours that we took already, or one that is news
                let mut news = true;
                if mine {
                    match s.ahead.iter().position(|a| a.0 == (x, y)) {
                        Some(i) => {
                            let took = s.ahead[i].1.elapsed();
                            s.lag = Some(s.lag.map_or(took, |l| (l * 3 + took) / 4));
                            s.ahead.drain(..=i);
                            news = false;
                        }
                        None => s.ahead.clear(),
                    }
                    s.sure = (x, y);
                }
                let portal = if mine { s.portals.iter().find(|p| p.x == x && p.y == y).cloned() } else { None };
                if news {
                    self.show_step(id, x, y);
                }
                return portal;
            }
            S2C::Room { room, w, h, tiles, players, portals, items, doors, furniture, can_build } => {
                if let Some(t) = read_map(w, h, &tiles) {
                    self.log.push((pal::SHADE, if room == "main" { format!("Back outside in {}.", s.name) } else { format!("You went into {}.", clean_text(&room, 30)) }));
                    (s.room, s.w, s.h, s.tiles, s.players, s.portals, s.items, s.doors) = (room, w, h, t, people(players), portals, items, doors);
                    s.furniture = furniture;
                    (s.land, s.houses) = (None, vec![]);
                    s.can_build = can_build;
                    s.build &= can_build;
                    s.path.clear();
                    s.drag = None;
                    s.motion.clear();
                    s.ahead.clear();
                    self.furnish.carry = None;
                    self.wired = Default::default();
                    self.furniture_changed();
                    self.sound_here(dtsound::Fx::Door, 0.55);
                    self.games_left_behind();
                    self.cab.moved_on();
                    self.boards_moved_on();
                    self.outside_moved_on();
                    self.shelves_moved_on();
                    self.poses_moved_on();
                    self.left_shop();
                }
            }
            S2C::Chat { from, .. } if s.players.values().any(|p| p.name == from && self.voice.ignores(&p.key)) => {}
            S2C::Chat { from, text, badge } => {
                // someone else saying our name
                let mine = s.players.get(&s.you).is_some_and(|p| p.name == from);
                if !mine && dtnet::talk::names(&text, &self.nick) {
                    self.alerts.push((format!("{} mentioned you", clean_text(&from, 30)), clean_text(&text, 200), talk));
                }
                self.log.push((pal::BLACK, talk::only(dtnet::talk::with_badge(badge.as_ref(), format!("<{}> {}", clean_text(&from, 30), clean_text(&text, 200))))));
            }
            S2C::Tile { x, y, tile } => {
                s.set_tile(x, y, tile);
            }
            S2C::Painted { tiles } => {
                for (x, y, t) in tiles {
                    s.set_tile(x, y, t.min(TILE_COUNT - 1));
                }
            }
            S2C::Past { lines } => {
                for l in lines.iter().rev().take(50).rev().filter(|l| !self.voice.ignores(&l.key)) {
                    self.log.push((pal::SHADE, talk::only(dtnet::talk::earlier(l))));
                }
            }
            S2C::Portals { portals } => s.portals = portals,
            S2C::Items { items } => s.items = items,
            S2C::Doors { doors } => s.doors = doors,
            S2C::Info { text } => {
                let text = clean_text(&text, 400);
                self.log.push((pal::TITLE, if self.talk.answers() { talk::only(text) } else { text }))
            }
            S2C::Error { text } => {
                self.bye = Some((clean_text(&text, 300), Instant::now()));
                self.log.push((pal::HOT, clean_text(&text, 400)))
            }
            S2C::Look { id, look, sprite } => {
                if let Some(p) = s.players.get_mut(&id) {
                    p.look = look;
                    p.sprite = sprite.filter(|x| sprite_ok(x));
                }
            }
            S2C::Held { id, held } => {
                if let Some(p) = s.players.get_mut(&id) {
                    p.held = held;
                }
            }
            S2C::Voice { id, data } => self.voice_msg(id, &data),
            S2C::Badge { id, badge } => {
                if let Some(p) = s.players.get_mut(&id) {
                    p.badge = badge;
                    *p = dtnet::talk::honest(p.clone());
                }
            }
            S2C::Ranks { ranks, edit } => self.ranks_msg(ranks, edit),
            S2C::Role { can_build, staff, bans, ranks, storage } => {
                (s.staff, s.bans, s.ranks, s.storage) = (staff, bans, ranks, storage);
                if s.can_build == can_build {
                    return None;
                }
                s.can_build = can_build;
                s.build &= can_build;
                self.log.push((pal::TITLE, if can_build { "You can build here now: press B.".into() } else { "You can no longer build here.".into() }));
            }
            S2C::Whisper { from_key, .. } if self.voice.ignores(&from_key) => {}
            S2C::Whisper { from_key, from_name, data } => {
                let name = dtnet::true_name(&from_name, &from_key);
                match pm_open(&self.ident, &from_key, &data) {
                    Some((t, text)) => {
                        // a host could hold a message back; say so if it is old
                        let age = now().saturating_sub(t);
                        let late = if age > 600 { format!(" (written {} min ago)", age / 60) } else { String::new() };
                        self.log.push((pal::HOT, talk::only(format!("[from {name}]{late} {}", clean_text(&text, 1000)))));
                        self.alerts.push((format!("Message from {name}"), clean_text(&text, 200), talk));
                        self.last_from = Some((from_key, name));
                    }
                    None => self.log.push((pal::HOT, talk::only(format!("A private message claiming to be from {name} did not check out, so it was ignored.")))),
                }
            }
            S2C::Mail { mails } => {
                let world = s.name.clone();
                match dtnet::keep_mail(&self.ident, &world, &mails) {
                    Ok(new) => {
                        s.link.send(&C2S::MailAck);
                        self.mail_note(&new);
                    }
                    Err(e) => self.say(pal::HOT, format!("Could not save your mail: {e}. The world will keep it.")),
                }
            }
            S2C::Tiles { data } => {
                if let Some(px) = s.tile_hash.as_deref().and_then(|h| dtnet::cache_tiles(h, &data)) {
                    self.set_tiles(Some(&px));
                }
            }
            S2C::Grant { item } => {
                // never trust a grant blindly: check the world's signature
                let have = dtnet::items(&self.me).iter().any(|(_, i)| i.id == item.id);
                if item_valid(&item) && item.owner == self.me && !have {
                    let note = match dtnet::save_item(&item) {
                        Ok(()) => (pal::TITLE, format!("{} is now in your inventory (I).", item.name)),
                        Err(e) => (pal::HOT, format!("Could not save {}: {e}", item.name)),
                    };
                    self.log.push(note);
                    self.sound_here(dtsound::Fx::Take, 0.6);
                }
            }
            S2C::Gave { id } => {
                for (p, _) in dtnet::items(&self.me).iter().filter(|(_, i)| i.id == id) {
                    let _ = std::fs::remove_file(p);
                }
                if self.holding == Holding::Item(id) {
                    self.holding = Holding::Nothing;
                }
            }
            m @ (S2C::Board { .. } | S2C::Drawn { .. } | S2C::Erased { .. } | S2C::Wiped { .. } | S2C::Doc { .. } | S2C::Edited { .. } | S2C::Cursor { .. } | S2C::Seats { .. } | S2C::ThingGone { .. } | S2C::History { .. } | S2C::Version { .. }) => self.desk_msg(m),
            m @ (S2C::Placed { .. } | S2C::Unplaced { .. } | S2C::Catalogue { .. } | S2C::Uploaded { .. } | S2C::Discarded { .. } | S2C::Made { .. }) => self.furn_msg(m),
            m @ (S2C::Pin { .. } | S2C::Porch { .. } | S2C::Ring { .. } | S2C::Missed { .. } | S2C::Soon { .. }) => self.boards_msg(m),
            m @ (S2C::Land | S2C::Chunk { .. } | S2C::Far { .. } | S2C::Houses { .. } | S2C::HouseLit { .. } | S2C::Homes { .. } | S2C::HomePlan { .. }) => self.homes_msg(m),
            m @ (S2C::Lit { .. } | S2C::Rang { .. } | S2C::Wires { .. } | S2C::Areas { .. } | S2C::Showing { .. } | S2C::Screen { .. }) => self.wires_msg(m),
            m @ (S2C::Channels { .. } | S2C::Clubs { .. } | S2C::Heard { .. } | S2C::Word { .. } | S2C::Unsaid { .. } | S2C::Marked { .. } | S2C::PhoneCode { .. }) => {
                if let S2C::Word { channel, line } = &m {
                    if line.key != self.ident.public_hex() && !self.voice.ignores(&line.key) && dtnet::talk::names(&line.text, &self.nick) {
                        self.alerts.push((format!("{} mentioned you in #{}", dtnet::talk::said_by(&line.from, &line.key), clean_text(channel, 20)), clean_text(&line.text, 200), talk));
                    }
                }
                self.talk.passed.push(m);
                if self.talk.passed.len() > 200 {
                    self.talk.passed.drain(..100);
                }
            }
            S2C::Field { news } => self.field_msg(news),
            S2C::Files { shelf, place } => self.shelf_opened(shelf, place),
            S2C::Given { by, name, id, meta } => self.was_given(&by, &name, &id, &meta),
            m @ (S2C::Shelf { .. } | S2C::ShelfThing { .. } | S2C::Hung { .. }) => self.shelf_msg(m),
            S2C::Page { view } => self.page_msg(view),
            S2C::Emote { id, what } => self.emote_msg(id, what),
            S2C::Shop { news } => self.shop_msg(news),
            S2C::Trade { news } => self.trade_msg(news),
            S2C::Ride { id, on } => self.ride_msg(id, on),
            S2C::Badges { id, n } => self.badges_msg(id, n),
            S2C::Contest { now } => self.contest_msg(now),
            S2C::Sky { outdoors, minute, pace, weather, season } => self.sky_msg(outdoors, minute, pace, weather, season),
            m @ (S2C::Club { .. } | S2C::Table { .. } | S2C::TableGone | S2C::Coin { .. } | S2C::Scores { .. }) => self.game_msg(m),
            m @ (S2C::Cabinet { .. } | S2C::CabinetMore { .. } | S2C::CabinetOld { .. }) => self.cabinet_msg(m),
            m @ (S2C::Tracks { .. } | S2C::Music { .. } | S2C::TrackChunk { .. }) => self.music_msg(m),
            m => self.file_msg(m),
        }
        None
    }

    // ---- commands ----

    /// Who do you mean? People in this room first, then friends.
    fn person(&self, pat: &str) -> Result<(String, String), String> {
        let pat = pat.to_lowercase();
        let mut hits: Vec<(String, String)> = vec![];
        if let Screen::World(s) = &self.screen {
            hits.extend(s.players.values().filter(|p| p.id != s.you).map(|p| (p.key.clone(), p.name.clone())));
        }
        hits.extend(self.friends.iter().map(|f| (f.key.clone(), f.name.clone())));
        hits.retain(|(k, n)| !pat.is_empty() && *k != self.me && n.to_lowercase().starts_with(&pat));
        hits.sort();
        hits.dedup_by(|a, b| a.0 == b.0);
        match hits.len() {
            1 => Ok(hits.remove(0)),
            0 => Err(format!("No friend, and nobody in this room, is called \"{pat}\".")),
            _ => Err(format!("Several people match \"{pat}\"; add the #key part.")),
        }
    }

    fn whisper(&mut self, key: String, name: String, text: &str) {
        match pm_seal(&self.ident, &key, text) {
            Some(data) => {
                self.send(C2S::Whisper { to_key: key, data });
                self.say(pal::HOT, format!("[to {name}] {text}"));
            }
            None => self.say(pal::HOT, "That person's key is not usable.".into()),
        }
    }

    /// Commands handled here rather than by the world, because they need our
    /// key or our files. Anything else goes to the world as it is.
    fn run(&mut self, line: &str) {
        let mut parts = line.trim().splitn(3, ' ');
        let (verb, a, b) = (parts.next().unwrap_or(""), parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").trim().to_string());
        let fail = |app: &mut App, e: String| app.say(pal::HOT, e);
        match verb {
            "/msg" if !b.is_empty() => match self.person(&a) {
                Ok((k, n)) => self.whisper(k, n, &b),
                Err(e) => fail(self, e),
            },
            "/r" if !a.is_empty() => match self.last_from.clone() {
                Some((k, n)) => {
                    let text = format!("{a} {b}");
                    self.whisper(k, n, text.trim())
                }
                None => fail(self, "Nobody has written to you yet.".into()),
            },
            "/mail" if !b.is_empty() => match self.person(&a) {
                Ok((key, name)) => {
                    let Some(data) = pm_seal(&self.ident, &key, &b) else { return fail(self, "That person's key is not usable.".into()) };
                    self.send(C2S::MailSend { to_key: key.clone(), data });
                    let world = if let Screen::World(s) = &self.screen { s.name.clone() } else { String::new() };
                    let _ = dtnet::change_letters(|all| all.push(dtnet::Letter { key, name, text: b, time: now(), world, sent: true, read: true }));
                }
                Err(e) => fail(self, e),
            },
            "/msg" | "/mail" => fail(self, format!("Usage: {verb} NAME TEXT")),
            "/r" => fail(self, "Usage: /r TEXT - answers the last private message.".into()),
            "/ignore" => self.ignore_command(&a),
            "/friend" => match self.person(&a) {
                Ok((k, n)) => self.befriend(k, n),
                Err(e) => fail(self, e),
            },
            "/invite" => {
                let Screen::World(s) = &self.screen else { return };
                let to = if dtnet::split_addr(&self.addr).0.is_some() { self.addr.clone() } else { format!("{}/{}", self.addr, s.world_key) };
                let to = self.here_place().map_or(to.clone(), |p| format!("{to}/{p}"));
                self.lend(&to);
                self.tried(tour::INVITE);
                let near = if self.addr.starts_with("localhost:") || self.addr.starts_with("127.") { " It says localhost: put the server's own address there first." } else { "" };
                self.say(pal::TITLE, format!("Copied: {to}  Send it to someone; they paste it at \"Go to address\".{near}"));
            }
            "/portal" if !a.is_empty() => {
                let (world, place) = dtnet::split_place(&a);
                let (addr, typed) = dtnet::parse_addr(&world);
                // pin the far world's key into the portal, so travellers
                // can't be led astray later
                let key = match dtnet::describe(&addr, typed.as_deref()) {
                    Ok(w) => Some(w.key),
                    Err(e) => {
                        self.say(pal::HOT, format!("Could not check that world's key ({e})."));
                        dtnet::known_key(&addr)
                    }
                };
                if key.is_none() {
                    self.say(pal::HOT, "The portal is not tied to a key. Place it again when that world is up.".into());
                }
                let addr = place.map_or(addr.clone(), |p| format!("{addr}/{p}"));
                let label = if b.is_empty() { dtnet::short_addr(&addr) } else { b };
                self.send(C2S::SetPortal { addr, label, key });
            }
            "/portal" => fail(self, "Usage: /portal ADDRESS LABEL - stand where the portal should go.".into()),
            "/send" => {
                let to = match &self.screen {
                    Screen::World(s) => {
                        let who = a.to_lowercase();
                        let hits: Vec<u32> = s.players.values().filter(|p| p.id != s.you && !p.away && !who.is_empty() && p.name.to_lowercase().starts_with(&who)).map(|p| p.id).collect();
                        if hits.len() == 1 { Some(hits[0]) } else { None }
                    }
                    Screen::Menu => None,
                };
                match to {
                    Some(id) if !b.is_empty() => {
                        let path = b.strip_prefix("~/").map(|r| dtnet::home().join(r)).unwrap_or_else(|| PathBuf::from(&b));
                        self.give_to(id, vec![path]);
                    }
                    _ => fail(self, "Usage: /send NAME FILE - NAME must match one other person in this room.".into()),
                }
            }
            "/wear" => self.wear(),
            "/pay" => self.pay(&a, &b),
            "/photo" => {
                self.activate(self.win);
                self.photo_mode();
            }
            v if EMOTES.iter().any(|e| v.strip_prefix('/') == Some(e)) => {
                let n = EMOTES.iter().position(|e| v.strip_prefix('/') == Some(e)).unwrap_or(0);
                self.emote(n as u8 + 1);
            }
            "/page" => {
                let home = if a.is_empty() { self.here_place().map(|p| p.split('/').next().unwrap_or("").to_string()) } else { Some(a) };
                match home {
                    Some(h) => self.look_at_page(&h),
                    None => fail(self, "Usage: /page HOME - reads the page of a home here.".into()),
                }
            }
            "/accept" => self.accept_file(),
            "/decline" => self.decline_file(),
            _ => {
                if !line.starts_with('/') {
                    self.tried(tour::TALK);
                }
                self.send(C2S::Chat { text: line.to_string() })
            }
        }
    }

    /// The chat, or another window of ours, may have changed them.
    fn mind_lists(&mut self) {
        if self.lists.0.elapsed() < Duration::from_secs(2) {
            return;
        }
        let now = dtnet::lists_changed();
        if self.lists.1 != now {
            self.friends = dtnet::friends();
            self.voice.reload();
        }
        self.lists = (Instant::now(), now);
    }
    fn befriend(&mut self, key: String, name: String) {
        let mut new = false;
        self.friends = dtnet::change_friends(|v| if v.iter().all(|f| f.key != key) {
            v.push(Friend { key, name: name.clone() });
            new = true;
        });
        if !new {
            return self.say(pal::TITLE, format!("{name} is already a friend."));
        }
        dtnet::store::friends_changed();
        self.say(pal::TITLE, format!("{name} is now a friend. They are not told."));
    }

    // ---- keys and mouse ----
    fn open_map(&mut self) {
        self.overlay = Overlay::Map;
        if self.endless() {
            self.look_far();
        }
    }
    fn function(&mut self, n: u8) {
        match n {
            2 => self.explore(),
            3 => {
                self.peek();
                self.overlay = Overlay::Friends(0);
            }
            4 => dtui::spawn("dtmail"),
            5 => self.open_bag(),
            6 => {
                self.tried(tour::LOOK);
                self.overlay = Overlay::Wardrobe(0)
            }
            _ => {}
        }
    }

    fn key(&mut self, k: Key, ctrl: bool) {
        if self.overlay == Overlay::Map {
            if self.endless() {
                return self.far_key(k);
            }
            self.overlay = Overlay::None;
            return;
        }
        if let Overlay::Plan(row) = self.overlay {
            return self.plan_key(row, k);
        }
        let ours = match self.overlay {
            Overlay::Pin(sel) => self.board_key(k, sel),
            Overlay::House(sel) => self.porch_key(k, sel),
            _ => false,
        };
        if ours {
            return;
        }
        if let Overlay::Homes(sel) = self.overlay {
            if self.homes_key(k, sel) {
                return;
            }
        }
        if let Overlay::Wardrobe(row) = self.overlay {
            return self.wardrobe_key(row, k);
        }
        if self.overlay == Overlay::Furnish {
            return self.furnish_key(k);
        }
        if self.overlay == Overlay::Welcome {
            return self.welcome_key(k);
        }
        if self.overlay != Overlay::None {
            return self.list_key(k);
        }
        if self.photo_key(k) {
            return;
        }
        if let Key::F(n) = k {
            return self.function(n);
        }
        if let Key::Char(c) = k {
            if matches!(&self.screen, Screen::World(s) if s.build && s.tool == tools::Tool::Wire) && self.wire_key(c.to_ascii_lowercase()) {
                return;
            }
        }
        match &mut self.screen {
            Screen::Menu => match k {
                Key::Char('d') | Key::Char('D') if ctrl => {
                    if self.sel < self.bookmarks.len() {
                        let gone = self.bookmarks[self.sel].0.clone();
                        self.bookmarks = dtnet::change_bookmarks(|v| v.retain(|b| b.0 != gone));
                        self.sel = self.sel.min(self.bookmarks.len().saturating_sub(1));
                    }
                }
                Key::Char('v' | 'V') if ctrl => self.ask_paste(self.win),
                Key::Char(c) if !ctrl && self.input.len() < 200 => self.input.push(c),
                Key::Backspace => {
                    self.input.pop();
                }
                Key::Tab => self.function(6),
                Key::Up => self.sel = self.sel.saturating_sub(1),
                Key::Down => self.sel = (self.sel + 1).min(self.bookmarks.len().saturating_sub(1)),
                Key::Enter => {
                    let addr = if self.input.is_empty() { self.bookmarks.get(self.sel).map(|b| b.0.clone()) } else { Some(self.input.clone()) };
                    if let Some(a) = addr {
                        self.visit(&a);
                    }
                }
                _ => {}
            },
            Screen::World(s) => {
                let go = match k {
                    Key::Left => Some((-1, 0)),
                    Key::Right => Some((1, 0)),
                    Key::Up => Some((0, -1)),
                    Key::Down => Some((0, 1)),
                    _ => None,
                };
                if let Some((dx, dy)) = go {
                    self.wired.toward = None;
                    s.path.clear();
                    let to = s.players.get(&s.you).map(|p| (p.x + dx, p.y + dy));
                    if let Some((x, y)) = to.filter(|to| s.step_to(to.0, to.1)) {
                        let you = s.you;
                        self.show_step(you, x, y);
                    }
                    return;
                }
                match k {
                    Key::Enter => self.open_chat(None),
                    Key::Char('/') => {
                        self.open_chat(Some("/".into()));
                    }
                    // step back one thing at a time: the piece in hand,
                    // then building, then the world
                    Key::Home => self.go_start(),
                    Key::Escape if self.homes.placing.is_some() => self.homes.placing = None,
                    Key::Escape if self.furnish.carry.is_some() => self.furnish.carry = None,
                    Key::Escape if s.build && s.drag.is_some() => s.drag = None,
                    Key::Escape if s.build && s.tool != tools::Tool::Brush => s.tool = tools::Tool::Brush,
                    Key::Escape if s.build => s.build = false,
                    // and that only if it is meant
                    Key::Escape if self.leaving.is_some_and(|l| l.elapsed() < Duration::from_secs(4)) => self.leave(""),
                    Key::Escape => {
                        self.leaving = Some(Instant::now());
                        self.say(pal::TITLE, "Press Esc again to leave this world.".into());
                    }
                    Key::Delete if s.build => self.take_tool(tools::Tool::Erase),
                    Key::Tab => self.function(6),
                    Key::Char(c) => match c.to_ascii_lowercase() {
                        'b' if s.can_build => {
                            s.build = !s.build;
                            s.drag = None;
                            self.furnish.carry = None;
                            s.path.clear();
                        }
                        'b' => {
                            let why = if s.room == "main" { "Only the owner and admins can build outside. H: your home" } else { "You can't build in this room." };
                            self.say(pal::HOT, why.into());
                        }
                        c @ '1'..='8' if s.build => {
                            s.brush = c as u8 - b'1';
                            if !matches!(s.tool, tools::Tool::Brush | tools::Tool::Box | tools::Tool::Fill) {
                                s.tool = tools::Tool::Brush;
                            }
                        }
                        'd' if s.build => {
                            s.tool = tools::Tool::Brush;
                            self.furnish.carry = None;
                        }
                        'o' if s.build => self.take_tool(tools::Tool::Box),
                        'l' if s.build => self.take_tool(tools::Tool::Fill),
                        'c' if s.build => self.take_tool(tools::Tool::Copy),
                        'p' if s.build => self.take_tool(tools::Tool::Paste),
                        'z' if s.build => self.undo(false),
                        'y' if s.build => self.undo(true),
                        'w' if s.build => self.take_tool(tools::Tool::Wire),
                        'x' if s.build => self.take_tool(tools::Tool::Erase),
                        ' ' | 'g' => self.take(),
                        'i' => self.function(5),
                        'r' if self.furnish.carry.is_some() => self.flip_carry(),
                        'f' if s.build => self.open_furnish(),
                        'u' => self.open_furnish(),
                        'v' => self.voice_key(),
                        'j' => self.open_jukebox(),
                        'f' => self.function(3),
                        'm' => self.function(4),
                        'e' => self.function(2),
                        'n' => self.open_map(),
                        'h' => self.open_homes(),
                        'c' => self.open_finds(),
                        'p' => self.open_ranks(None),
                        'q' => self.overlay = Overlay::Emotes(0),
                        's' => self.emote(3),
                        'k' => self.photo_mode(),
                        'r' => self.ride_key(),
                        't' => self.open_top(),
                        c @ ('o' | 'l') => self.market_key(c),
                        _ => {}
                    },
                    _ => {}
                }
            }
        }
    }

    /// Pick up a copy of what we stand on, unless we already have it.
    fn take(&mut self) {
        if let Screen::World(s) = &self.screen {
            let spot = s.players.get(&s.you).map(|p| (p.x, p.y));
            // nothing underfoot, but a game beside us
            if !s.items.iter().any(|i| Some((i.x, i.y)) == spot) {
                if let Some((kind, piece, _, _)) = self.game_near() {
                    return self.open_game(&kind, piece);
                }
                if let Some(piece) = self.cabinet_near() {
                    return self.open_cabinet(piece);
                }
                if let Some(piece) = self.shelf_near() {
                    return self.open_shelf(piece);
                }
                if let Some(p) = self.files_near() {
                    return self.open_files(p);
                }
                if self.safe_near() {
                    return self.open_safe();
                }
                if let Some(piece) = self.screen_near() {
                    return self.send(C2S::Screen { piece });
                }
                if let Some(piece) = self.lever_near() {
                    return self.send(C2S::Pull { piece });
                }
                if let Some(piece) = self.shop_near() {
                    return self.shop_ask(proto::shop::Ask::Goods { piece: Some(piece) });
                }
                if self.market_use(None) {
                    return;
                }
                if !self.field_use() {
                    self.send(C2S::Take);
                }
                return;
            }
            if s.items.iter().any(|i| Some((i.x, i.y)) == spot && i.thing.is_some()) {
                self.desk.asked = true;
                return self.send(C2S::Open);
            }
            if let Some(i) = s.items.iter().find(|i| Some((i.x, i.y)) == spot && i.file.is_none() && i.note.is_none()) {
                if dtnet::items(&self.me).iter().any(|(_, m)| m.world == s.world_key && m.name == i.name && m.kind == i.kind) {
                    return self.say(pal::TITLE, format!("You already have {}.", i.name));
                }
            }
        }
        self.send(C2S::Take);
    }

    fn wardrobe_key(&mut self, row: usize, k: Key) {
        match k {
            Key::Up => self.overlay = Overlay::Wardrobe(row.saturating_sub(1)),
            Key::Down => self.overlay = Overlay::Wardrobe((row + 1).min(11)),
            Key::Enter if (9..12).contains(&row) => self.worn_buy(row - 9),
            Key::Left | Key::Right => {
                let d = if k == Key::Left { -1 } else { 1 };
                let step = |v: &mut u8, n: u8| *v = (*v as i32 + d).rem_euclid(n as i32) as u8;
                let l = &mut self.look;
                match row {
                    0 => step(&mut l.skin, SKINS),
                    1 => step(&mut l.hair, HAIRS),
                    2 => step(&mut l.hair_col, COLORS),
                    3 => step(&mut l.shirt, COLORS + 1),
                    4 => step(&mut l.pants, COLORS),
                    5 => step(&mut l.hat, HATS),
                    6 => step(&mut l.pet, PET_KINDS + 1),
                    7 => step(&mut l.coat, COAT_COLORS),
                    9 => step(&mut l.fancy, proto::wear::FANCY.len() as u8),
                    10 => step(&mut l.outfit, proto::wear::OUTFITS.len() as u8),
                    11 => step(&mut l.shine, proto::wear::SHINES.len() as u8),
                    _ => {
                        let on = self.sprite.is_none();
                        self.set_picture(on);
                    }
                }
                if matches!(row, 6 | 7) {
                    // the same one is on the desktop
                    let pet = if self.look.pet == 0 { "none".into() } else { dtui::PETS[self.look.pet as usize - 1].0.to_lowercase() };
                    dtui::set_setting("pet", &pet);
                    dtui::set_setting("petcoat", dtui::COATS[self.look.coat as usize].0);
                    self.ui.announce_settings();
                }
                // what isn't ours here is only tried on
                let worn = self.worn();
                if let Ok(s) = serde_json::to_string(&worn) {
                    let _ = dtnet::write_file(&look_path(), &s);
                }
                let m = C2S::SetLook { look: worn, sprite: self.sprite.clone() };
                self.send(m);
            }
            Key::Escape | Key::Enter | Key::Tab => {
                self.look = self.worn();
                self.overlay = Overlay::None;
            }
            _ => {}
        }
    }

    fn map_h(&self) -> i32 {
        self.h - self.ui.ch as i32 - 10
    }

    /// Nothing is open that the arrow keys are for.
    fn on_foot(&self) -> bool {
        matches!(self.screen, Screen::World(_)) && self.overlay == Overlay::None
    }
    /// Is somebody we can see between two tiles?
    fn anyone_going(&self) -> bool {
        let Screen::World(s) = &self.screen else { return false };
        let ((cx, cy), now) = (self.camera(s), Instant::now());
        // one more look after they arrive, for them to stand still
        s.motion.iter().filter(|m| m.1.still(now) < Duration::from_millis(60)).any(|m| s.players.get(m.0).is_some_and(|p| !p.away && self.in_view(p.x * TS - cx, p.y * TS - cy, 3 * TS, 3 * TS)))
    }

    fn camera(&self, s: &Session) -> (i32, i32) {
        let (px, py) = s.players.get(&s.you).map(|p| s.at(p)).unwrap_or((s.w / 2 * TS, s.h / 2 * TS));
        // follow us, but don't show what lies beyond the edges; a room that
        // fits sits still in the middle
        let along = |at: i32, size: i32, view: i32| if size <= view { (size - view) / 2 } else { (at + TS / 2 - view / 2).clamp(0, size - view) };
        if s.land.is_some() {
            return (px + TS / 2 - self.w / 2, py + TS / 2 - (self.map_h() - self.tour_room()) / 2);
        }
        (along(px, s.w * TS, self.w), along(py, s.h * TS, self.map_h() - self.tour_room()))
    }

    /// x and width of a start-screen button.
    fn menu_button(&self, i: usize) -> (i32, i32) {
        let w = |i: usize| self.ui.text_w(MENU_BUTTONS[i].0) + 10;
        (14 + (0..i).map(|j| w(j) + 5).sum::<i32>(), w(i))
    }

    /// First row's y, row height, rows shown and first bookmark shown.
    fn menu_list(&self) -> (i32, i32, i32, usize) {
        let row_h = self.ui.ch as i32 + 10;
        let vis = ((self.h - 146 - 5 * self.ui.ch as i32 - 50) / row_h).clamp(3, 12);
        (146, row_h, vis, (self.sel + 1).saturating_sub(vis as usize))
    }

    fn click(&mut self, x: i32, y: i32) {
        match self.overlay {
            Overlay::None => {}
            Overlay::Wardrobe(_) => return,
            Overlay::Map if self.endless() => return self.far_click(x, y),
            Overlay::Map => return self.click_map(x, y),
            Overlay::Plan(_) => return self.click_plan(x, y),
            Overlay::Furnish => return self.furnish_click(x, y),
            Overlay::Welcome => return self.click_welcome(x, y),
            _ => return self.list_click(x, y),
        }
        if matches!(self.screen, Screen::Menu) {
            if (110..134).contains(&y) {
                let hit = (0..MENU_BUTTONS.len()).find(|i| { let (bx, bw) = self.menu_button(*i); x >= bx && x < bx + bw });
                if let Some(i) = hit {
                    self.function(MENU_BUTTONS[i].1);
                }
                return;
            }
            if self.newer.is_some() && y > self.h - self.ui.ch as i32 - 14 {
                return dtui::spawn("dtupdate");
            }
            let (y0, row_h, vis, top) = self.menu_list();
            let i = top + ((y - y0).max(0) / row_h) as usize;
            if y >= y0 && y < y0 + vis * row_h && i < self.bookmarks.len() {
                self.sel = i;
                let a = self.bookmarks[i].0.clone();
                self.visit(&a);
            }
            return;
        }
        if self.click_tour(x, y) || self.place_click(x, y) {
            return;
        }
        let mh = self.map_h();
        let Screen::World(s) = &self.screen else { return };
        let (cx, cy) = self.camera(s);
        let (tx, ty) = ((x + cx).div_euclid(TS), (y + cy).div_euclid(TS));
        if y >= mh {
            return self.open_chat(None);
        }
        if s.build {
            let fx = furniture_button(&self.ui);
            if y < 34 && x >= fx.0 && x < fx.0 + fx.1 {
                return self.open_furnish();
            }
            if let Some(i) = tools::tool_buttons(&self.ui, self.w, self.wired.runs_areas).iter().position(|t| x >= t.0 && x < t.0 + t.2 && y >= t.1 && y < t.1 + 28) {
                return match tools::TOOLS[i].1 { Some(t) => self.take_tool(t), None => self.undo(tools::TOOLS[i].0 == "Redo") };
            }
            if self.furnish.carry.is_some() {
                self.furnish.mouse = (x, y);
                self.put_down();
                return;
            }
            if y < 32 && x < 8 + TILE_COUNT as i32 * 30 {
                let i = ((x - 8).max(0) / 30) as u8;
                if let Screen::World(s) = &mut self.screen {
                    s.brush = i.min(TILE_COUNT - 1);
                    if !matches!(s.tool, tools::Tool::Brush | tools::Tool::Box | tools::Tool::Fill) {
                        s.tool = tools::Tool::Brush;
                    }
                }
                return;
            }
            return self.build_down(x, y);
        }
        let person = self.person_at(s, x, y);
        // someone standing behind a game doesn't get in its way
        let game = self.game_at(tx, ty);
        if let Some(p) = person.filter(|p| game.as_ref().is_none_or(|g| p.y >= g.3)) {
            self.overlay = Overlay::Person(p.id, 0);
            return;
        }
        // a game: walk up to it and sit down to it
        if let Some((kind, piece, gx, gy)) = game {
            let path = route(s, gx, gy);
            if let Screen::World(s) = &mut self.screen {
                s.path = path.into();
            }
            return self.open_game(&kind, piece);
        }
        if let Some((piece, gx, gy)) = self.cabinet_at(tx, ty) {
            let path = route(s, gx, gy);
            if let Screen::World(s) = &mut self.screen {
                s.path = path.into();
            }
            return self.open_cabinet(piece);
        }
        if let Some(piece) = self.shelf_at(tx, ty) {
            return self.open_shelf(piece);
        }
        if let Some(piece) = self.shop_at(tx, ty) {
            return self.shop_ask(proto::shop::Ask::Goods { piece: Some(piece) });
        }
        if self.market_use(Some((tx, ty))) {
            return;
        }
        if let Some(p) = self.files_at(tx, ty) {
            return self.open_files(p);
        }
        if self.safe_at(tx, ty) {
            return self.open_safe();
        }
        if let Some(piece) = self.screen_at(tx, ty) {
            return self.send(C2S::Screen { piece });
        }
        if let Some(l) = self.lever_at(tx, ty) {
            return self.work_lever(l);
        }
        if self.field_click(tx, ty) {
            return;
        }
        let Screen::World(s) = &self.screen else { return };
        if let Some((piece, kind)) = self.board_at(tx, ty) {
            return self.use_board(piece, &kind);
        }
        // a house, anywhere but its door
        if let Some(h) = s.houses.iter().find(|h| h.covers(tx, ty) && (tx, ty) != (h.x + h.door, h.y + h.h - 1)) {
            let n = h.room.clone();
            return self.look_at_home(&n);
        }
        // the boards and phone boxes of the square
        if let Some(f) = s.furniture.iter().find(|f| matches!(f.kind.as_str(), "homeboard" | "mapboard" | "phonebox") && (f.x..f.x + if f.kind == "phonebox" { 1 } else { 2 }).contains(&tx) && (ty == f.y || ty == f.y - 1)) {
            match f.kind.as_str() {
                "homeboard" => self.open_homes(),
                "mapboard" => self.open_map(),
                _ => self.explore(),
            }
            return;
        }
        // the jukebox stands a tile taller than its floor
        if self.jukebox().is_some_and(|(jx, jy)| tx == jx && (ty == jy || ty == jy - 1)) {
            return self.open_jukebox();
        }
        let path = route(s, tx, ty);
        if let Screen::World(s) = &mut self.screen {
            s.path = path.into();
        }
    }

    /// Take the next step of a clicked route.
    fn walk(&mut self) {
        self.at_lever();
        let Screen::World(s) = &mut self.screen else { return };
        if let Some((x, y)) = s.stepped_back() {
            let you = s.you;
            s.path.clear();
            return self.show_step(you, x, y);
        }
        let riding = s.players.get(&s.you).is_some_and(|p| p.ride);
        if s.path.is_empty() || s.last_step.elapsed() < Duration::from_millis(if riding { 50 } else { 90 }) {
            return;
        }
        let Some((x, y)) = s.players.get(&s.you).map(|p| (p.x, p.y)) else { return };
        if let Some(i) = s.path.iter().position(|p| *p == (x, y)) {
            s.path.drain(..=i);
        }
        let Some(&(nx, ny)) = s.path.front() else { return };
        if (nx - x).abs() + (ny - y).abs() != 1 || !s.tile(nx, ny).is_some_and(|t| s.goes(t)) || s.blocked.contains(&(nx, ny)) {
            s.path.clear();
            return;
        }
        s.last_step = Instant::now();
        if s.step_to(nx, ny) {
            let you = s.you;
            self.show_step(you, nx, ny);
        }
    }
}

/// a world that lets steps come early or late, so that we need not wait for each
const AHEAD: u32 = 16;

impl Session {
    /// Ask for a step. True if we take it at once and the world will follow:
    /// walking then is as even over a slow line as over a quick one.
    fn step_to(&mut self, x: i32, y: i32) -> bool {
        let Some(at) = self.players.get(&self.you).map(|p| (p.x, p.y)) else { return false };
        if self.ver < AHEAD {
            self.link.send(&C2S::Move { x, y });
            return false;
        }
        let known = self.tile(x, y).is_some_and(|t| self.goes(t)) && !self.blocked.contains(&(x, y));
        if self.ahead.is_empty() {
            self.sure = at;
        } else {
            // not past a door before we know where it led, and no further
            // than we know the way
            let special = self.doors.iter().any(|d| (d.x, d.y) == at) || self.portals.iter().any(|p| (p.x, p.y) == at);
            if special || self.ahead.len() >= 8 || !known {
                return false;
            }
        }
        self.link.send(&C2S::Move { x, y });
        if known {
            self.ahead.push_back(((x, y), Instant::now()));
        }
        known
    }
    /// A step that the world did not take: where we really are.
    fn stepped_back(&mut self) -> Option<(i32, i32)> {
        // until we know how long the line is, a long time
        let wait = self.lag.map_or(Duration::from_secs(3), |l| (l * 2 + Duration::from_millis(400)).min(Duration::from_secs(3)));
        self.ahead.front().is_some_and(|a| a.1.elapsed() > wait).then(|| {
            self.ahead.clear();
            self.sure
        })
    }
}

impl App {
    /// Someone is on another tile now.
    fn show_step(&mut self, id: u32, x: i32, y: i32) {
        let Screen::World(s) = &mut self.screen else { return };
        if let Some(p) = s.players.get_mut(&id) {
            let m = walk::Motion::step(s.motion.get(&id), (p.x, p.y), (x, y), Instant::now());
            s.motion.insert(id, m);
            p.x = x;
            p.y = y;
            p.pose = 0;
        }
        let mine = id == s.you;
        self.footstep(x, y, mine);
        self.moved_on(id);
        if mine {
            self.tried(tour::WALK);
        }
    }
}

/// Where the Furniture button is on the building strip: x and width.
fn furniture_button(ui: &Ui) -> (i32, i32) {
    (12 + TILE_COUNT as i32 * 30 + 8 * ui.cw as i32, ui.text_w("Furniture") + 18)
}

/// Shortest walk to a tile, never cutting through a door or portal on the
/// way. Clicking something solid walks to the nearest reachable tile by it.
fn route(s: &Session, tx: i32, ty: i32) -> Vec<(i32, i32)> {
    let Some(start) = s.players.get(&s.you).map(|p| (p.x, p.y)) else { return vec![] };
    // no further than we can see
    const SIGHT: i32 = 100;
    let side = 2 * SIGHT + 1;
    let known = |x: i32, y: i32| (x - start.0).abs() <= SIGHT && (y - start.1).abs() <= SIGHT;
    if !known(tx, ty) || s.tile(tx, ty).is_none() {
        return vec![];
    }
    let at = |x: i32, y: i32| ((y - start.1 + SIGHT) * side + x - start.0 + SIGHT) as usize;
    let special = |x: i32, y: i32| s.doors.iter().any(|d| (d.x, d.y) == (x, y)) || s.portals.iter().any(|p| (p.x, p.y) == (x, y));
    let mut from: Vec<Option<(i32, i32)>> = vec![None; (side * side) as usize];
    let mut queue = VecDeque::from([start]);
    from[at(start.0, start.1)] = Some(start);
    let mut best = (start, (start.0 - tx).abs() + (start.1 - ty).abs());
    while let Some((x, y)) = queue.pop_front() {
        let d = (x - tx).abs() + (y - ty).abs();
        if d < best.1 && !(special(x, y) && (x, y) != (tx, ty)) {
            best = ((x, y), d);
        }
        if d == 0 {
            break;
        }
        if special(x, y) && (x, y) != start {
            continue;
        }
        for (nx, ny) in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
            if known(nx, ny) && from[at(nx, ny)].is_none() && s.tile(nx, ny).is_some_and(|t| s.goes(t)) && !s.blocked.contains(&(nx, ny)) {
                from[at(nx, ny)] = Some((x, y));
                queue.push_back((nx, ny));
            }
        }
    }
    // only settle for "near" when it really is next to the target
    if best.1 > 1 {
        return vec![];
    }
    let mut path = vec![];
    let mut p = best.0;
    while p != start {
        path.push(p);
        p = from[at(p.0, p.1)].unwrap_or(start);
    }
    path.reverse();
    path
}
