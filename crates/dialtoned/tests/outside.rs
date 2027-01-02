//! What there is to do on the land, shelves, frames and pages: a real world
//! and real visitors.

use proto::field::{self, Act, News, CROPS, SEEDS};
use proto::shelf::{self, Kind};
use proto::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// A port that no world here has been on: a visitor remembers the key at an
/// address, and rightly refuses another one there. They are below those that
/// the system gives to outgoing calls, or one of those could take it first.
fn fresh_port() -> u16 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    loop {
        let n = std::process::id() * 37 + NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let port = 12_000 + (n % 20_000) as u16;
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
}

struct World {
    child: Child,
    dir: PathBuf,
    addr: String,
    owner: String,
}
impl World {
    fn start(dir: PathBuf, owner: &str) -> World {
        let port = fresh_port();
        std::fs::create_dir_all(&dir).unwrap();
        let addr = format!("127.0.0.1:{port}");
        let child = Command::new(env!("CARGO_BIN_EXE_dialtoned")).current_dir(&dir).args(["--listen", &addr, "--name", "field", "--no-backups", "--owner", owner]).stdout(Stdio::null()).spawn().unwrap();
        let t = Instant::now();
        while std::net::TcpStream::connect(&addr).is_err() {
            assert!(t.elapsed() < Duration::from_secs(15));
            std::thread::sleep(Duration::from_millis(40));
        }
        World { child, dir, addr, owner: owner.into() }
    }
    fn new(owner: &str) -> World {
        World::start(std::env::temp_dir().join(format!("dt-field-{}", nonce())), owner)
    }
    /// Stop it the polite way, so that it saves, and start it again.
    fn again(mut self) -> World {
        let _ = Command::new("kill").arg(self.child.id().to_string()).status();
        let _ = self.child.wait();
        let (dir, owner) = (std::mem::take(&mut self.dir), self.owner.clone());
        World::start(dir, &owner)
    }
}
impl Drop for World {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if !self.dir.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

fn someone() -> Identity {
    std::env::set_var("XDG_CONFIG_HOME", std::env::temp_dir().join(format!("dt-field-config-{}", std::process::id())));
    Identity::load_or_create(&std::env::temp_dir().join(format!("dt-field-{}.key", nonce()))).unwrap()
}

/// A visitor, with what they know of the land.
struct Me {
    w: dtnet::Wire,
    id: u32,
    at: (i32, i32),
    land: HashMap<(i32, i32), Vec<u8>>,
    marks: Vec<(i32, i32)>,
    said: Vec<String>,
}
impl Me {
    fn new(world: &World, who: &Identity) -> Me {
        let mut w = dtnet::dial(&world.addr, None, Duration::from_secs(20)).unwrap();
        let me = dtnet::Me { nick: "guest".into(), ..Default::default() };
        let S2C::Welcome { you, players, .. } = dtnet::login(&mut w, &world.addr, who, &me, false).unwrap() else { panic!() };
        let p = players.iter().find(|p| p.id == you).unwrap();
        Me { w, id: you, at: (p.x, p.y), land: HashMap::new(), marks: vec![], said: vec![] }
    }
    fn send(&mut self, m: C2S) {
        self.w.send(&m).unwrap();
    }
    fn act(&mut self, act: Act) {
        self.send(C2S::Field { act });
    }
    fn next_for(&mut self, what: &str) -> S2C {
        let m = self.w.recv().unwrap_or_else(|e| panic!("waiting for {what}, at {:?}: {e}; {:?}", self.at, self.said));
        match &m {
            S2C::Chunk { cx, cy, tiles } => {
                self.land.insert((*cx, *cy), unhex(tiles).unwrap());
            }
            S2C::Move { id, x, y } if *id == self.id => self.at = (*x, *y),
            S2C::Field { news: News::Near { marks, .. } } => self.marks = marks.clone(),
            S2C::Info { text } => self.said.push(text.clone()),
            S2C::Tile { x, y, tile } => {
                if let Some(c) = self.land.get_mut(&(x.div_euclid(32), y.div_euclid(32))) {
                    c[(y.rem_euclid(32) * 32 + x.rem_euclid(32)) as usize] = *tile;
                }
            }
            _ => {}
        }
        m
    }
    fn hear<T>(&mut self, what: &str, f: impl Fn(&S2C) -> Option<T>) -> T {
        for _ in 0..400 {
            let m = self.next_for(what);
            if let Some(t) = f(&m) {
                return t;
            }
        }
        panic!("it never came: {what}; {:?}", self.said);
    }
    fn news<T>(&mut self, what: &str, f: impl Fn(&News) -> Option<T>) -> T {
        self.hear(what, |m| match m { S2C::Field { news } => f(news), _ => None })
    }
    fn told(&mut self, part: &str) {
        let p = part.to_string();
        self.hear(part, move |m| matches!(m, S2C::Info { text } if text.contains(&p)).then_some(()));
    }
    fn tile(&self, x: i32, y: i32) -> u8 {
        self.land.get(&(x.div_euclid(32), y.div_euclid(32))).map_or(T_WATER, |c| c[(y.rem_euclid(32) * 32 + x.rem_euclid(32)) as usize])
    }
    /// Walk to one of these, or beside it. True if there was a way.
    fn go(&mut self, to: &[(i32, i32)], blocked: &HashSet<(i32, i32)>) -> bool {
        let goal: HashSet<(i32, i32)> = to.iter().copied().collect();
        let mut from: HashMap<(i32, i32), (i32, i32)> = HashMap::from([(self.at, self.at)]);
        let mut q = VecDeque::from([self.at]);
        while let Some(p) = q.pop_front() {
            if goal.contains(&p) {
                let mut way = vec![p];
                while from[way.last().unwrap()] != *way.last().unwrap() {
                    way.push(from[way.last().unwrap()]);
                }
                for s in way.iter().rev().skip(1) {
                    std::thread::sleep(Duration::from_millis(74));
                    self.send(C2S::Move { x: s.0, y: s.1 });
                    let (id, s) = (self.id, *s);
                    self.hear("a step", |m| matches!(m, S2C::Move { id: i, x, y } if *i == id && (*x, *y) == s).then_some(()));
                }
                return true;
            }
            for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let n = (p.0 + a, p.1 + b);
                if walkable(self.tile(n.0, n.1)) && !blocked.contains(&n) && !from.contains_key(&n) {
                    from.insert(n, p);
                    q.push_back(n);
                }
            }
        }
        false
    }
}

#[test]
fn fishing_digging_and_growing() {
    let who = someone();
    // now and then a world has nothing to dig up near its start
    let (world, mut me) = (0..8).find_map(|_| {
        let world = World::new(&who.public_hex());
        let mut me = Me::new(&world, &who);
        me.news("what is near", |n| matches!(n, News::Near { .. }).then_some(()));
        (!me.marks.is_empty()).then_some((world, me))
    }).expect("a world with something to dig up");
    // nothing to be had for nothing
    me.act(Act::Cast);
    me.told("beside water");
    me.act(Act::Dig);
    me.told("nothing to dig");
    me.act(Act::Plant { what: SEEDS });
    me.told("");
    me.act(Act::Plant { what: 200 });
    me.act(Act::Take { what: 3 });
    me.told("none of those");

    // the pieces of the square are in the way; go round by its roads
    let (cx, cy) = me.at;
    let square: HashSet<(i32, i32)> = (-9..=9).flat_map(|x| (-6..=6).map(move |y| (cx + x, cy + y))).filter(|(x, _)| (x - cx).abs() > 1)
        // and the fire with the jukebox, to the south-east
        .chain((9..=19).flat_map(|x| (4..=11).map(move |y| (cx + x, cy + y)))).collect();
    let marks = me.marks.clone();
    assert!(me.go(&marks, &square), "no way to any of {marks:?}");
    me.act(Act::Dig);
    let (what, first) = me.news("a find", |n| match n { News::Got { what, first, .. } => Some((*what, *first)), _ => None });
    assert!(first && matches!(field::group(what), Some(field::Group::Dug | field::Group::Seed)));
    // each place only once
    me.act(Act::Dig);
    me.told("nothing to dig");

    // no rain in this world: it would water what is planted further down, and
    // the world remembers the weather when it is started again
    me.send(C2S::Chat { text: "/weather clear".into() });
    me.told("The weather: clear.");
    // a pond of our own to fish in
    let (x, y) = me.at;
    let side = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().map(|(a, b)| (x + a, y + b)).find(|(a, b)| me.tile(*a, *b) != T_WATER).unwrap();
    me.send(C2S::SetTile { x: side.0, y: side.1, tile: T_WATER });
    me.act(Act::Cast);
    let id = me.id;
    // in ours, or in a lake that was beside us already
    let at = me.news("the line", |n| match n { News::Line { id: i, at } if *i == id => Some(*at), _ => None }).expect("a line in the water");
    assert!((at.0 - x).abs() <= 2 && (at.1 - y).abs() <= 2 && me.tile(at.0, at.1) == T_WATER, "{at:?} from {:?}", (x, y));
    // too early
    me.act(Act::Reel);
    me.told("Nothing had bitten");
    me.act(Act::Cast);
    me.news("a bite", |n| matches!(n, News::Bite).then_some(()));
    me.act(Act::Reel);
    let (fish, size) = me.news("a fish", |n| match n { News::Got { what, size, .. } => Some((*what, *size)), _ => None });
    assert!(field::group(fish) == Some(field::Group::Fish) && size >= field::THINGS[fish as usize].4 .0 && size <= field::THINGS[fish as usize].4 .1);
    // as an item, signed by the world, and out of the book
    me.act(Act::Take { what: fish });
    let item = me.hear("an item", |m| match m { S2C::Grant { item } => Some(item.clone()), _ => None });
    assert!(item_valid(&item) && item.kind == KIND_FISH && item.owner == who.public_hex() && item.name.ends_with(" cm"));
    me.act(Act::Take { what: fish });
    me.told("none of those");

    // a bag of seeds, put in while the world is off, and a plant that is ripe
    drop(me);
    std::thread::sleep(Duration::from_millis(300));
    let world = world.again();
    let mut me = Me::new(&world, &who);
    me.act(Act::Book);
    let finds = me.news("the book", |n| match n { News::Book { finds } => Some(finds.clone()), _ => None });
    assert!(finds.iter().any(|f| f.what == fish && f.n == 0 && f.ever == 1 && f.best == size) && finds.iter().any(|f| f.what == what), "{finds:?}");
    drop(me);
    std::thread::sleep(Duration::from_millis(300));
    let file = world.dir.join("world.field");
    let old = now() - 30 * 86_400;
    let (px, py) = (cx, cy + 13);
    let friend = someone();
    std::fs::write(world.dir.join("seeded"), format!(r#"{{"plants":[{{"x":{px},"y":{py},"what":{},"by":"guest#1","key":"{}","at":{old}}},{{"x":{},"y":{py},"what":{},"by":"guest#1","key":"{}","at":{}}}],"books":{{"{}":{{"{SEEDS}":[2,2,0]}}}},"dug":[],"day":0}}"#, CROPS + 1, who.public_hex(), px + 1, CROPS + 4, who.public_hex(), now(), who.public_hex())).unwrap();
    let dir = world.dir.clone();
    let mut world = world;
    let _ = Command::new("kill").arg(world.child.id().to_string()).status();
    let _ = world.child.wait();
    std::fs::rename(dir.join("seeded"), &file).unwrap();
    world.dir = PathBuf::new();
    let world = World::start(dir, &who.public_hex());
    let mut me = Me::new(&world, &who);
    let plants = me.news("what grows", |n| match n { News::Near { plants, .. } => Some(plants.clone()), _ => None });
    assert_eq!(plants.iter().map(|p| (p.what, p.stage, p.mine)).collect::<Vec<_>>(), [(CROPS + 1, field::RIPE, true), (CROPS + 4, 0, true)]);
    // the road south leads there
    let mut other = Me::new(&world, &friend);
    other.news("what is near", |n| matches!(n, News::Near { .. }).then_some(()));
    assert!(other.go(&[(px + 1, py + 1), (px + 1, py), (px + 2, py)], &square));
    other.act(Act::Tend);
    other.told("water guest's");
    // once is enough for now
    other.act(Act::Tend);
    other.told("has had water");
    assert!(me.go(&[(px, py)], &square));
    me.act(Act::Tend);
    let crop = me.news("a crop", |n| match n { News::Got { what, .. } if *what < SEEDS => Some(*what), _ => None });
    assert_eq!(crop, CROPS + 1);
    // a seed goes in the grass, further out than the square
    let grass: Vec<(i32, i32)> = (-26..26).flat_map(|a| (-24..24).map(move |b| (cx + a, cy + b))).filter(|(x, y)| ((x - cx).abs() > 17 || (y - cy).abs() > 14) && me.tile(*x, *y) == T_GRASS).collect();
    assert!(me.go(&grass, &square));
    me.act(Act::Plant { what: SEEDS });
    let at = me.at;
    let p = me.news("a plant", |n| match n { News::Plant { plant } if (plant.x, plant.y) == at => Some(plant.clone()), _ => None });
    assert_eq!((p.what, p.stage, p.mine), (CROPS, 0, true));
    me.act(Act::Plant { what: SEEDS });
    me.told("something here already");
}

fn small_png(c: u8) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend([c; 60]);
    out
}

#[test]
fn shelves_frames_and_pages() {
    let (who, friend) = (someone(), someone());
    let world = World::new(&who.public_hex());
    let mut me = Me::new(&world, &who);
    me.send(C2S::Chat { text: "/homes open".into() });
    me.send(C2S::HomeSet { plan: homes::Plan { name: "mira".into(), house: true, ..Default::default() }, at: None });
    me.send(C2S::Visit { place: "mira".into() });
    me.hear("the room", |m| matches!(m, S2C::Room { room, .. } if room == "mira").then_some(()));
    let put = |me: &mut Me, kind: &str, x: i32, y: i32| -> u32 {
        me.send(C2S::Place { kind: kind.into(), x, y, flip: false });
        me.hear("the piece", |m| match m { S2C::Placed { piece } if piece.kind == kind => Some(piece.id), _ => None })
    };
    let shelf = put(&mut me, "swapshelf", 4, 7);
    let frame = put(&mut me, "frame", 4, 1);

    let mut you = Me::new(&world, &friend);
    you.send(C2S::Visit { place: "mira".into() });
    you.hear("the room", |m| matches!(m, S2C::Room { room, .. } if room == "mira").then_some(()));
    // anyone leaves something on the shelf, but only what it is for
    let theme = b"desk=#101010\ntitle=#202020\npaper=#fafafa\nink=#000000\n".to_vec();
    let send = |me: &mut Me, piece: u32, name: &str, kind: Kind, d: &[u8]| me.send(C2S::Shelf { piece, act: shelf::Act::Put { name: name.into(), kind, data: hex(d), tint: vec![0x101010] } });
    you.send(C2S::Shelf { piece: shelf, act: shelf::Act::Look });
    send(&mut you, shelf, "../../Night.theme", Kind::Theme, &theme);
    let v = you.hear("the shelf", |m| match m { S2C::Shelf { view } if !view.things.is_empty() => Some(view.clone()), _ => None });
    assert_eq!((v.things[0].name.as_str(), v.things[0].mine, v.frame), ("Night.theme", true, false));
    send(&mut you, shelf, "x.png", Kind::Picture, &small_png(1));
    you.told("go in a frame");
    send(&mut you, shelf, "x.theme", Kind::Theme, b"nothing");
    you.told("can't be left here");
    send(&mut you, frame, "x.png", Kind::Picture, &small_png(1));
    you.told("Only those who build");
    // and somebody else takes it
    let id = v.things[0].id.clone();
    me.send(C2S::Shelf { piece: shelf, act: shelf::Act::Take { id: id.clone() } });
    let got = me.hear("the theme", |m| match m { S2C::ShelfThing { data, kind: Kind::Theme, .. } => Some(unhex(data).unwrap()), _ => None });
    assert_eq!(got, theme);
    you.hear("that it was taken", |m| matches!(m, S2C::Shelf { view } if view.things[0].taken == 1).then_some(()));

    // a picture in the frame, seen by all who are there and all who come
    send(&mut me, frame, "sea.png", Kind::Picture, &small_png(2));
    let h = you.hear("the picture", |m| match m { S2C::Hung { hung } if !hung.is_empty() => Some(hung.clone()), _ => None });
    assert_eq!((h.len(), h[0].piece, h[0].name.as_str(), h[0].id.clone()), (1, frame, "sea.png", sha256_hex(&small_png(2))));
    send(&mut me, frame, "hill.png", Kind::Picture, &small_png(3));
    you.hear("another", |m| matches!(m, S2C::Hung { hung } if hung.len() == 1 && hung[0].name == "hill.png").then_some(()));
    let files = |w: &World| std::fs::read_dir(w.dir.join("world.looks")).unwrap().count();
    assert_eq!(files(&world), 2, "the first picture's file is gone");
    // moved, it keeps what is on it
    me.send(C2S::Unplace { id: shelf });
    let shelf = put(&mut me, "swapshelf", 7, 7);
    me.send(C2S::Shelf { piece: shelf, act: shelf::Act::Look });
    assert_eq!(me.hear("the shelf", |m| match m { S2C::Shelf { view } => Some(view.things.len()), _ => None }), 1);
    // only its owner or a builder takes it off
    let taker = someone();
    let mut third = Me::new(&world, &taker);
    third.send(C2S::Visit { place: "mira".into() });
    third.hear("what hangs", |m| matches!(m, S2C::Hung { hung } if hung.len() == 1).then_some(()));
    third.send(C2S::Shelf { piece: shelf, act: shelf::Act::Remove { id: id.clone() } });
    third.told("Only who left it");
    me.send(C2S::Shelf { piece: shelf, act: shelf::Act::Remove { id } });
    me.hear("an empty shelf", |m| matches!(m, S2C::Shelf { view } if view.things.is_empty()).then_some(()));
    assert_eq!(files(&world), 1);

    // the page: written by the owner, counted once a day for each reader
    let page = |me: &mut Me, home: &str| {
        me.send(C2S::Page { home: home.into(), act: page::Act::Look });
        me.hear("a page", |m| match m { S2C::Page { view } => Some(view.clone()), _ => None })
    };
    assert!(page(&mut you, "mira").text.is_empty());
    me.send(C2S::Page { home: "mira".into(), act: page::Act::Set { text: "# Hi\r\n\u{7}-> finn my friend\n".into() } });
    assert_eq!(me.hear("the page", |m| match m { S2C::Page { view } => Some((view.text.clone(), view.mine)), _ => None }), ("# Hi\n-> finn my friend".into(), true));
    assert_eq!((page(&mut you, "Mira").visits, page(&mut you, "mira").visits, page(&mut me, "mira").visits, page(&mut third, "mira").visits), (1, 1, 1, 2));
    you.send(C2S::Page { home: "mira".into(), act: page::Act::Set { text: "mine now".into() } });
    you.told("Only whose home");
    you.send(C2S::Page { home: "nowhere".into(), act: page::Act::Look });
    you.told("no such home");
    // a picture on it, which others can get, and which goes with its line
    let looks = || std::fs::read_dir(world.dir.join("world.looks")).map_or(0, |d| d.count());
    you.send(C2S::Page { home: "mira".into(), act: page::Act::Photo { data: hex(&small_png(5)) } });
    you.told("Only whose home");
    me.send(C2S::Page { home: "mira".into(), act: page::Act::Photo { data: "00ff".into() } });
    me.told("can't be kept");
    let before = looks();
    me.send(C2S::Page { home: "mira".into(), act: page::Act::Photo { data: hex(&small_png(5)) } });
    let v = me.hear("the page", |m| match m { S2C::Page { view } => Some(view.clone()), _ => None });
    assert!(v.text.ends_with("\n!photo 1") && v.photos.len() == 1 && looks() == before + 1, "{v:?}");
    page(&mut you, "mira");
    you.send(C2S::Page { home: "mira".into(), act: page::Act::Get { id: v.photos[0].1.clone() } });
    assert_eq!(you.hear("the photo", |m| match m { S2C::ShelfThing { data, .. } => unhex(data), _ => None }), small_png(5));
    me.send(C2S::Page { home: "mira".into(), act: page::Act::Set { text: "# Hi\n-> finn my friend".into() } });
    assert!(me.hear("the page", |m| match m { S2C::Page { view } => Some(view.photos.is_empty()), _ => None }) && looks() == before);
    // so much writing at once is held back
    std::thread::sleep(Duration::from_secs(4));
    // friends only: neither the room nor the page
    me.send(C2S::HomeSet { plan: homes::Plan { name: "mira".into(), who: homes::Who::Friends, house: true, ..Default::default() }, at: None });
    let mut fourth = Me::new(&world, &someone());
    std::thread::sleep(Duration::from_millis(200));
    fourth.send(C2S::Page { home: "mira".into(), act: page::Act::Look });
    fourth.told("only for people");

    // all of it is there after a rest
    drop((me, you, third, fourth));
    std::thread::sleep(Duration::from_millis(300));
    let world = world.again();
    let mut me = Me::new(&world, &who);
    assert_eq!(page(&mut me, "mira").visits, 2);
    me.send(C2S::Visit { place: "mira".into() });
    let id = me.hear("what hangs", |m| match m { S2C::Hung { hung } => hung.first().map(|h| h.id.clone()), _ => None });
    me.send(C2S::Shelf { piece: frame, act: shelf::Act::Take { id } });
    assert_eq!(me.hear("the picture", |m| match m { S2C::ShelfThing { data, .. } => unhex(data), _ => None }), small_png(3));
    // the home goes, and its files with it
    me.send(C2S::Chat { text: "/home remove yes".into() });
    me.hear("the way out", |m| matches!(m, S2C::Room { room, .. } if room == "main").then_some(()));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(files(&world), 0);
}
