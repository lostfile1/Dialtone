//! Who may build where, and taking it back.

use proto::*;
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
}
impl World {
    fn new(owner: &Identity) -> World {
        let port = fresh_port();
        let dir = std::env::temp_dir().join(format!("dt-build-{}", nonce()));
        std::fs::create_dir_all(&dir).unwrap();
        let addr = format!("127.0.0.1:{port}");
        let child = Command::new(env!("CARGO_BIN_EXE_dialtoned")).current_dir(&dir).args(["--listen", &addr, "--name", "b", "--no-backups", "--owner", &owner.public_hex()]).stdout(Stdio::null()).spawn().unwrap();
        let t = Instant::now();
        while std::net::TcpStream::connect(&addr).is_err() {
            assert!(t.elapsed() < Duration::from_secs(15));
            std::thread::sleep(Duration::from_millis(50));
        }
        World { child, dir, addr }
    }
}
impl Drop for World {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn someone() -> Identity {
    std::env::set_var("XDG_CONFIG_HOME", std::env::temp_dir().join(format!("dt-build-config-{}", std::process::id())));
    Identity::load_or_create(&std::env::temp_dir().join(format!("dt-build-{}.key", nonce()))).unwrap()
}

struct Me {
    w: dtnet::Wire,
    can: bool,
    at: (i32, i32),
}
impl Me {
    fn new(world: &World, who: &Identity, nick: &str) -> Me {
        let mut w = dtnet::dial(&world.addr, None, Duration::from_secs(10)).unwrap();
        let S2C::Welcome { you, players, can_build, .. } = dtnet::login(&mut w, &world.addr, who, &dtnet::Me { nick: nick.into(), ..Default::default() }, false).unwrap() else { panic!() };
        let p = players.iter().find(|p| p.id == you).unwrap();
        Me { w, can: can_build, at: (p.x, p.y) }
    }
    fn send(&mut self, m: C2S) {
        self.w.send(&m).unwrap();
    }
    fn say(&mut self, text: &str) {
        // the world doesn't listen to anyone faster than that
        std::thread::sleep(Duration::from_millis(500));
        self.send(C2S::Chat { text: text.into() });
    }
    #[track_caller]
    fn hear<T>(&mut self, what: &str, f: impl Fn(&S2C) -> Option<T>) -> T {
        let mut said = vec![];
        for _ in 0..300 {
            let m = self.w.recv().map_err(|e| format!("waiting for {what}: {e}; {said:?}")).unwrap();
            if let S2C::Role { can_build, .. } | S2C::Room { can_build, .. } = &m {
                self.can = *can_build;
            }
            if let Some(t) = f(&m) {
                return t;
            }
            if let S2C::Info { text } = m {
                said.push(text);
            }
        }
        panic!("it never came: {what}; {said:?}");
    }
    #[track_caller]
    fn told(&mut self, part: &str) {
        self.hear(part, |m| matches!(m, S2C::Info { text } if text.contains(part)).then_some(()));
    }
    fn tile(&mut self) -> (i32, i32, u8) {
        self.hear("a tile", |m| match m { S2C::Tile { x, y, tile } => Some((*x, *y, *tile)), _ => None })
    }
    fn placed(&mut self) -> furniture::Furn {
        self.hear("a piece", |m| match m { S2C::Placed { piece } => Some(piece.clone()), _ => None })
    }
    fn unplaced(&mut self) -> u32 {
        self.hear("a piece going", |m| match m { S2C::Unplaced { id } => Some(*id), _ => None })
    }
    fn put(&mut self, kind: &str, x: i32, y: i32) -> furniture::Furn {
        self.send(C2S::Place { kind: kind.into(), x, y, flip: false });
        self.placed()
    }
    fn undo(&mut self) {
        self.send(C2S::Undo { again: false });
    }
    fn redo(&mut self) {
        self.send(C2S::Undo { again: true });
    }
    fn room(&mut self) -> (String, bool) {
        self.hear("a room", |m| match m { S2C::Room { room, can_build, .. } => Some((room.clone(), *can_build)), _ => None })
    }
}

fn home(name: &str) -> C2S {
    C2S::HomeSet { plan: homes::Plan { name: name.into(), house: true, ..Default::default() }, at: None }
}

#[test]
fn who_may_build_where() {
    let (boss, mira, sam) = (someone(), someone(), someone());
    let w = World::new(&boss);
    let (mut b, mut m, mut s) = (Me::new(&w, &boss, "boss"), Me::new(&w, &mira, "mira"), Me::new(&w, &sam, "sam"));
    assert_eq!((b.can, m.can, s.can), (true, false, false));
    let (x, y) = m.at;
    let (x, y) = (x + 40, y);

    // a builder makes a home, and nothing else out there
    b.say("/builder mira");
    m.told("rank builder here now");
    assert!(!m.can);
    for try_it in [C2S::SetTile { x, y, tile: T_WALL }, C2S::Delete { x, y }, C2S::Place { kind: "lamp".into(), x, y, flip: false }, C2S::Unplace { id: 1 }, C2S::Undo { again: false }] {
        m.send(try_it);
        m.told("owner and admins can change the outside");
    }
    m.say("/note mine");
    m.told("owner and admins can change the outside");
    m.say("/land Park 20 20");
    m.told("rank here doesn't allow");
    m.send(home("mira"));
    assert_eq!(m.room(), ("mira".into(), true));
    let lamp = m.put("lamp", 3, 3);
    // nor in somebody else's, though they may make homes too
    b.say("/builder sam");
    s.told("rank builder here now");
    s.send(C2S::Visit { place: "mira".into() });
    assert_eq!(s.room(), ("mira".into(), false));
    s.send(C2S::Unplace { id: lamp.id });
    s.told("Only they can change it");

    // being let in on one room doesn't reach outside
    b.say("/keeper sam");
    b.told("/admin NAME");

    // an admin may do all that outside, but homes stay their owners'
    b.say("/admin sam");
    s.told("rank admin here now");
    s.say("/roof");
    s.told("Only they can change it");
    s.send(C2S::Delete { x: 3, y: 3 });
    s.told("Only they can change it");
    s.say("/start");
    assert_eq!(s.room(), ("main".into(), true));
    s.send(C2S::SetTile { x, y, tile: T_WALL });
    assert_eq!(s.tile(), (x, y, T_WALL));
    s.say("/endless");
    s.told("Only the world's owner can");
    s.say("/admin mira");
    s.told("only give ranks below your own");
    // and no longer once that ends
    b.say("/admin sam");
    s.told("no longer have the rank admin");
    assert!(!s.can);
    s.undo();
    s.told("owner and admins can change the outside");
}

#[test]
fn undo_and_delete() {
    let boss = someone();
    let w = World::new(&boss);
    let mut b = Me::new(&w, &boss, "boss");
    b.undo();
    b.told("nothing to undo");
    b.send(home("boss"));
    b.room();

    // tiles, one after another and back
    b.send(C2S::SetTile { x: 3, y: 4, tile: T_GRASS });
    let floor = T_FLOOR;
    b.tile();
    b.send(C2S::SetTile { x: 3, y: 4, tile: T_WATER });
    b.tile();
    b.undo();
    assert_eq!(b.tile(), (3, 4, T_GRASS));
    b.redo();
    assert_eq!(b.tile(), (3, 4, T_WATER));
    b.undo();
    b.tile();
    b.undo();
    let was = b.tile().2;
    assert_ne!(was, T_GRASS);
    b.send(C2S::SetTile { x: 3, y: 4, tile: T_WALL });
    b.tile();
    b.redo();
    b.told("nothing to do again");
    b.send(C2S::Delete { x: 3, y: 4 });
    assert_eq!(b.tile(), (3, 4, floor));
    b.undo();
    assert_eq!(b.tile(), (3, 4, T_WALL));
    b.undo();
    b.tile();

    // a rug under a lamp: the lamp goes first, then the rug
    let rug = b.put("rug", 3, 4);
    let lamp = b.put("lamp", 3, 4);
    b.send(C2S::Delete { x: 3, y: 4 });
    assert_eq!(b.unplaced(), lamp.id);
    b.send(C2S::Delete { x: 3, y: 4 });
    assert_eq!(b.unplaced(), rug.id);
    b.undo();
    assert_eq!(b.placed().kind, "rug");
    b.undo();
    assert_eq!(b.placed().kind, "lamp");
    // all the way back and forth
    b.undo();
    b.unplaced();
    b.undo();
    b.unplaced();
    b.redo();
    assert_eq!(b.placed().kind, "rug");
    b.redo();
    assert_eq!(b.placed().kind, "lamp");

    // a poll, deleted and moved, keeps what is on it
    let poll = b.put("poll", 6, 5);
    b.send(C2S::Pin { piece: poll.id, act: pins::Act::Title { text: "Tea?".into() } });
    let title = |b: &mut Me, piece: u32| {
        b.send(C2S::Pin { piece, act: pins::Act::Look });
        b.hear("the poll", |m| match m { S2C::Pin { view } if view.piece == piece => Some(view.title.clone()), _ => None })
    };
    assert_eq!(title(&mut b, poll.id), "Tea?");
    b.send(C2S::Delete { x: 6, y: 5 });
    b.unplaced();
    b.undo();
    let poll = b.placed();
    assert_eq!(title(&mut b, poll.id), "Tea?");
    b.send(C2S::Unplace { id: poll.id });
    b.unplaced();
    let moved = b.put("poll", 8, 5);
    assert_eq!(title(&mut b, moved.id), "Tea?");
    for _ in 0..2 {
        // moving is one step
        b.undo();
        b.unplaced();
        let p = b.placed();
        assert_eq!((p.x, title(&mut b, p.id).as_str()), (6, "Tea?"));
        b.redo();
        b.unplaced();
        let p = b.placed();
        assert_eq!((p.x, title(&mut b, p.id).as_str()), (8, "Tea?"));
    }
    // picked up and let go of: undo brings it back
    b.undo();
    b.unplaced();
    let p = b.placed();
    b.send(C2S::Unplace { id: p.id });
    b.unplaced();
    b.undo();
    let p = b.placed();
    assert_eq!(title(&mut b, p.id), "Tea?");

    // a note
    b.say("/note hello");
    let note = |b: &mut Me| b.hear("the notes", |m| match m { S2C::Items { items } => Some(items.iter().filter(|i| i.note.as_deref() == Some("hello")).map(|i| (i.x, i.y)).collect::<Vec<_>>()), _ => None });
    let at = note(&mut b)[0];
    b.send(C2S::Delete { x: at.0, y: at.1 });
    assert!(note(&mut b).is_empty());
    b.undo();
    assert_eq!(note(&mut b), [at]);
    b.undo();
    assert!(note(&mut b).is_empty());
    // a document can't come back, so it isn't thrown away like that
    b.say("/doc Plans");
    b.told("Space opens it");
    b.send(C2S::Delete { x: at.0, y: at.1 });
    b.told("/pickup");
    // the way out stays
    b.send(C2S::Delete { x: 0, y: 0 });
    b.told("nothing to delete");

    // it still works after coming back, and one place at a time
    drop(b);
    let mut b = Me::new(&w, &boss, "boss");
    b.undo();
    b.told("another room");
    let (x, y) = (b.at.0 + 40, b.at.1);
    b.send(C2S::Delete { x, y });
    b.send(C2S::SetTile { x, y, tile: T_FLOOR });
    b.tile();
    b.send(C2S::Delete { x, y });
    let wild = b.tile().2;
    assert_ne!(wild, T_FLOOR);
    b.undo();
    assert_eq!(b.tile().2, T_FLOOR);
}

/// Walk one step after another, and say where that led.
fn walk(b: &mut Me, steps: &[(i32, i32)]) {
    for (dx, dy) in steps {
        std::thread::sleep(Duration::from_millis(80));
        let to = (b.at.0 + dx, b.at.1 + dy);
        b.send(C2S::Move { x: to.0, y: to.1 });
        b.at = b.hear("a step", |m| match m {
            S2C::Move { x, y, .. } if (*x, *y) == to => Some(to),
            S2C::Room { players, .. } => players.iter().find(|p| p.name.starts_with("boss")).map(|p| (p.x, p.y)),
            _ => None,
        });
    }
}

#[test]
fn nobody_ends_up_in_a_wall() {
    let boss = someone();
    let w = World::new(&boss);
    let mut b = Me::new(&w, &boss, "boss");
    // a hut of our own, with its door at the top
    b.say(&format!("/warp {} {}", 300, 300));
    b.at = b.hear("the way there", |m| match m { S2C::Move { x, y, .. } => Some((*x, *y)), S2C::Room { players, .. } => players.iter().find(|p| p.name.starts_with("boss")).map(|p| (p.x, p.y)), _ => None });
    let (x, y) = b.at;
    for ty in y - 3..y + 8 {
        for tx in x - 4..=x + 4 {
            let wall = (y + 1..=y + 5).contains(&ty) && (x - 2..=x + 2).contains(&tx) && (ty == y + 1 || ty == y + 5 || (tx - x).abs() == 2);
            b.send(C2S::SetTile { x: tx, y: ty, tile: if wall { T_WALL } else { T_SAND } });
        }
    }
    b.say("/door Hut");
    b.told("Built Hut");
    walk(&mut b, &[(0, 1)]);
    let inside = b.at;
    walk(&mut b, &[(0, -1)]);
    assert_eq!(b.at, (x, y), "came out inside the walls");
    // nothing can be put in the only way to a door
    walk(&mut b, &[(0, 1)]);
    assert_eq!(b.at, inside);
    walk(&mut b, &[(0, 1), (0, 1)]);
    for m in [C2S::Place { kind: "lamp".into(), x: inside.0, y: inside.1, flip: false }, C2S::SetTile { x: inside.0, y: inside.1, tile: T_WALL }] {
        b.send(m);
        b.told("in front of a door");
    }
}

#[test]
fn ranks_and_prefixes() {
    let (boss, ann, sam) = (someone(), someone(), someone());
    let w = World::new(&boss);
    let (mut b, mut a, mut s) = (Me::new(&w, &boss, "boss"), Me::new(&w, &ann, "ann"), Me::new(&w, &sam, "sam"));
    let heard = |m: &mut Me, part: &str| m.hear(part, |m| match m { S2C::Chat { text, badge, .. } if text == part => Some(badge.as_ref().map(|b| b.text.clone())), _ => None });
    b.say("one");
    assert_eq!(heard(&mut s, "one").as_deref(), Some("Owner"));
    a.say("two");
    assert_eq!(heard(&mut s, "two"), None);
    // a rank of our own, with a prefix that can't pretend to be more
    a.say("/rank new boss");
    a.told("Only the world's owner");
    b.say("/rank new gardener <[Green]> #1");
    b.told("The rank gardener is there");
    b.say("/rank color gardener green");
    b.told("green now");
    b.say("/rank give ann gardener");
    let badge = s.hear("the badge", |m| match m { S2C::Badge { badge: Some(b), .. } => Some(b.clone()), _ => None });
    assert_eq!((badge.text.as_str(), ranks::COLORS[badge.color as usize].0), ("Green 1", "green"));
    a.told("rank gardener here now");
    a.say("three");
    assert_eq!(heard(&mut s, "three").as_deref(), Some("Green 1"));
    assert!(!a.can);
    // what it allows counts at once
    b.say("/rank allow gardener outside, sky fly");
    b.told("What can be allowed");
    b.say("/rank allow gardener outside, ranks");
    b.told("gardener may now");
    a.hear("the right to build", |m| matches!(m, S2C::Role { can_build: true, ranks: true, .. }).then_some(()));
    a.say("/time night");
    a.told("doesn't allow");
    // nobody gives what is as high as they are, or more than they may
    for (what, why) in [("give sam gardener", "below your own"), ("give sam admin", "below your own"), ("give ann admin", "below your own"), ("give sam owner", "only one owner"), ("allow gardener all", "Only the world's owner")] {
        a.say(&format!("/rank {what}"));
        a.told(why);
    }
    b.say("/rank up gardener");
    b.told("admin, helper, gardener, builder");
    a.say("/builder sam");
    a.told("only give ranks below");
    b.say("/rank allow gardener home storage");
    b.told("make a home");
    a.say("/builder sam");
    s.told("rank builder here now");
    // the highest one with a prefix is shown
    b.say("/helper sam");
    s.told("rank helper here now");
    s.say("four");
    assert_eq!(heard(&mut a, "four").as_deref(), Some("Helper"));
    b.say("/rank prefix helper none");
    b.told("no prefix now");
    s.say("five");
    assert_eq!(heard(&mut a, "five").as_deref(), Some("Builder"));
    // a helper stands above a gardener, and not the other way round
    a.say("/builder sam");
    a.told("as high as you");
    s.say("/mute ann 5");
    s.told("is muted");
    s.say("/mute boss 5");
    s.told("as high as you");
    s.send(C2S::Ranks { on: true });
    let (list, edit) = s.hear("the ranks", |m| match m { S2C::Ranks { ranks, edit } => Some((ranks.clone(), *edit)), _ => None });
    assert_eq!((list.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), edit), (vec!["owner", "admin", "helper", "gardener", "builder"], false));
    assert!(list[3].people[0].1.starts_with("ann#") && !list.iter().any(|r| r.give));
    b.say("/rank delete gardener");
    b.told("is gone");
    a.hear("the end of it", |m| matches!(m, S2C::Role { can_build: false, .. }).then_some(()));
}

#[test]
fn only_for_the_chat() {
    let (boss, ann) = (someone(), someone());
    let w = World::new(&boss);
    let mut b = Me::new(&w, &boss, "boss");
    b.say("/admin ann");
    b.told("Nobody is called ann");
    let mut c = dtnet::dial(&w.addr, None, Duration::from_secs(10)).unwrap();
    let S2C::Welcome { you, players, .. } = dtnet::login_chat(&mut c, &w.addr, &ann, &dtnet::Me { nick: "ann".into(), ..Default::default() }).unwrap() else { panic!() };
    let p = players.iter().find(|p| p.id == you).unwrap();
    assert!(p.away);
    let mut a = Me { w: c, can: false, at: (p.x, p.y) };
    let there = b.hear("ann", |m| match m { S2C::Join { player } => Some((player.x, player.away)), _ => None });
    assert!(there.0 < -1_000_000 && there.1, "she would stand somewhere");
    // she talks and is talked to
    a.say("hello from afar");
    b.hear("her words", |m| matches!(m, S2C::Chat { from, text, .. } if from.starts_with("ann#") && text == "hello from afar").then_some(()));
    b.say("hello ann");
    a.hear("an answer", |m| matches!(m, S2C::Chat { text, .. } if text == "hello ann").then_some(()));
    b.say("/who");
    b.told("(chat)");
    // but does nothing that needs being there, admin or not
    b.say("/admin ann");
    a.told("rank admin here now");
    for m in [C2S::SetTile { x: 300, y: 300, tile: T_WALL }, C2S::Move { x: p.x + 1, y: p.y }, C2S::Visit { place: String::new() }, C2S::Undo { again: false }, home("ann")] {
        a.send(m);
    }
    for l in ["/note here", "/warp 5 5", "/home", "/door Hut", "/start"] {
        a.say(l);
        a.told("with the World Browser");
    }
    a.say("/ranks");
    a.told("owner [Owner]");
    // the same person may be there both ways
    let both = Me::new(&w, &ann, "ann");
    assert!(both.can);
    drop(a);
    b.hear("her going", |m| matches!(m, S2C::Leave { id } if *id == you).then_some(()));
}

fn painted(b: &mut Me) -> Vec<(i32, i32, u8)> {
    b.hear("many tiles", |m| match m { S2C::Painted { tiles } => Some(tiles.clone()), _ => None })
}

#[test]
fn much_at_once() {
    let boss = someone();
    let w = World::new(&boss);
    let mut b = Me::new(&w, &boss, "boss");
    b.send(home("boss"));
    b.room();
    // a room in the room, filled inside, and a floor that is not closed off
    let ring: Vec<(i32, i32)> = (2..7).flat_map(|x| (2..6).map(move |y| (x, y))).filter(|(x, y)| *x == 2 || *x == 6 || *y == 2 || *y == 5).collect();
    b.send(C2S::DeleteAll { spots: (1..15).flat_map(|x| (1..9).map(move |y| (x, y))).collect() });
    b.unplaced();
    b.undo();
    b.placed();
    b.redo();
    std::thread::sleep(Duration::from_millis(300));
    b.send(C2S::Paint { spots: ring.clone(), tile: T_WALL });
    assert_eq!(painted(&mut b).len(), ring.len());
    b.send(C2S::Fill { x: 4, y: 3, tile: T_WATER });
    assert_eq!(painted(&mut b).len(), 6);
    b.undo();
    assert!(painted(&mut b).iter().all(|t| t.2 == T_FLOOR));
    b.redo();
    painted(&mut b);
    // copied to somewhere else, with a lamp
    let mut clip = Clip { w: 3, h: 2, tiles: hex(&[T_WALL, T_GRASS, 255, T_GRASS, T_GRASS, T_WALL]), furniture: vec![("lamp".into(), 1, 1, false), ("nothing".into(), 0, 1, false)] };
    b.send(C2S::Paste { x: 9, y: 4, clip: clip.clone() });
    assert_eq!(painted(&mut b), [(9, 4, T_WALL), (10, 4, T_GRASS), (9, 5, T_GRASS), (10, 5, T_GRASS), (11, 5, T_WALL)]);
    let lamp = b.placed();
    assert_eq!((lamp.x, lamp.y), (10, 5));
    b.undo();
    assert_eq!(b.unplaced(), lamp.id);
    assert_eq!(painted(&mut b).len(), 5);
    b.redo();
    painted(&mut b);
    b.placed();
    // nonsense
    clip.w = 400;
    b.send(C2S::Paste { x: 1, y: 1, clip: clip.clone() });
    clip.w = 3;
    b.send(C2S::Paste { x: i32::MAX, y: i32::MIN, clip });
    b.send(C2S::Fill { x: i32::MAX, y: 1, tile: 1 });
    b.send(C2S::Paint { spots: vec![(i32::MIN, 0), (0, i32::MAX)], tile: 200 });
    // out there: too big to fill, and furniture far from the start
    b.say("/warp 3000 -2000");
    b.at = b.hear("the way", |m| match m { S2C::Room { players, .. } => players.iter().find(|p| p.name.starts_with("boss")).map(|p| (p.x, p.y)), _ => None });
    let (x, y) = b.at;
    for i in 0..8 {
        b.send(C2S::Fill { x: x + i * 61, y: y + 90, tile: T_SAND });
    }
    b.told("isn't closed off");
    b.send(C2S::Paint { spots: vec![(x + 2, y), (x + 3, y)], tile: T_FLOOR });
    b.hear("the floor", |m| matches!(m, S2C::Painted { tiles } if tiles.iter().all(|t| t.2 == T_FLOOR)).then_some(()));
    assert_eq!(b.put("lamp", x + 2, y).x, x + 2);
}

#[test]
fn taking_back_what_someone_did() {
    let (boss, sam) = (someone(), someone());
    let mut w = World::new(&boss);
    let mut b = Me::new(&w, &boss, "boss");
    let mut s = Me::new(&w, &sam, "sam");
    b.say("/admin sam");
    s.told("rank admin here now");
    let (x, y) = (s.at.0 + 40, s.at.1);
    // clear ground first
    let spots: Vec<(i32, i32)> = (0..10).map(|i| (x + i, y)).collect();
    b.send(C2S::Paint { spots: spots.clone(), tile: T_SAND });
    painted(&mut b);
    s.send(C2S::Paint { spots: spots.clone(), tile: T_FLOOR });
    s.hear("mine", |m| matches!(m, S2C::Painted { tiles } if tiles[0].2 == T_FLOOR).then_some(()));
    s.put("lamp", x + 4, y);
    // somebody else has changed one since
    b.send(C2S::SetTile { x, y, tile: T_GRASS });
    b.tile();
    // who did it is still known after a restart
    std::thread::sleep(Duration::from_millis(3400));
    drop((b, s));
    let _ = w.child.kill();
    let _ = w.child.wait();
    w.child = Command::new(env!("CARGO_BIN_EXE_dialtoned")).current_dir(&w.dir).args(["--listen", &w.addr, "--no-backups"]).stdout(Stdio::null()).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    let mut b = Me::new(&w, &boss, "boss");
    let mut s = Me::new(&w, &sam, "sam");
    s.say("/rollback boss 1h");
    s.told("as high as you");
    b.say("/rollback sam soon");
    b.told("Usage");
    b.say("/rollback sam 2h");
    b.told("sam#");
    b.say("/rollback sam 2h yes");
    b.unplaced();
    let back = painted(&mut b);
    assert_eq!(back.len(), 9, "{back:?}");
    assert!(back.iter().all(|t| t.2 == T_SAND && t.0 > x));
    b.told("Taken back");
    b.say("/rollback sam all");
    b.told("changed nothing");
    // and that can be undone as well
    b.undo();
    assert!(painted(&mut b).iter().all(|t| t.2 == T_FLOOR));
    b.placed();
    b.say(&format!("/warp {} {}", x + 2, y));
    b.say("/whodid");
    b.told("boss#");
}

#[test]
fn what_was_said_before() {
    let (boss, ann, eve) = (someone(), someone(), someone());
    let w = World::new(&boss);
    let mut b = Me::new(&w, &boss, "boss");
    let mut e = Me::new(&w, &eve, "eve");
    b.say("first");
    b.say("second");
    e.say("rude");
    b.hear("rude", |m| matches!(m, S2C::Chat { text, .. } if text == "rude").then_some(()));
    let past = |m: &mut Me| m.hear("the past", |m| match m { S2C::Past { lines } => Some(lines.iter().map(|l| l.text.clone()).collect::<Vec<_>>()), _ => None });
    let mut a = Me::new(&w, &ann, "ann");
    assert_eq!(past(&mut a), ["first", "second", "rude"]);
    drop(a);
    // those who are banned take their words with them
    b.say("/ban eve");
    b.told("is banned");
    let mut c = dtnet::dial(&w.addr, None, Duration::from_secs(10)).unwrap();
    dtnet::login_chat(&mut c, &w.addr, &ann, &dtnet::Me { nick: "ann".into(), ..Default::default() }).unwrap();
    let mut a = Me { w: c, can: false, at: (0, 0) };
    assert_eq!(past(&mut a), ["first", "second"]);
    drop(a);
    b.say("/recent");
    b.told("see nothing");
    b.say("third");
    let mut a = Me::new(&w, &ann, "ann");
    a.say("/who");
    let none = a.hear("nothing", |m| match m { S2C::Past { .. } => Some(false), S2C::Info { text } if text.starts_with("Here now") => Some(true), _ => None });
    assert!(none);
}

fn lit(b: &mut Me) -> Vec<u32> {
    b.hear("lights", |m| match m { S2C::Lit { on } => Some(on.clone()), _ => None })
}
fn went(b: &mut Me, nick: &str) {
    b.at = b.hear("the way", |m| match m { S2C::Room { players, .. } => players.iter().find(|p| p.name.starts_with(nick)).map(|p| (p.x, p.y)), S2C::Move { x, y, .. } => Some((*x, *y)), _ => None });
}

#[test]
fn levers_work_things() {
    use proto::wires::How;
    let boss = someone();
    let w = World::new(&boss);
    let mut b = Me::new(&w, &boss, "boss");
    b.say("/warp 300 300");
    went(&mut b, "boss");
    let (x, y) = b.at;
    b.send(C2S::Paint { spots: (-4..6).flat_map(|i| (-3..4).map(move |j| (x + i, y + j))).collect(), tile: T_FLOOR });
    painted(&mut b);
    let lever = b.put("lever", x - 1, y);
    let gate = b.put("gate", x + 1, y);
    let lamp = b.put("signallamp", x - 1, y - 2);
    let bell = b.put("sounder", x - 2, y - 2);
    let plate = b.put("plate", x + 2, y);
    let links = |b: &mut Me| b.hear("wires", |m| match m { S2C::Wires { links, hows } => Some((links.clone(), hows.clone())), _ => None });
    for to in [gate.id, lamp.id, bell.id] {
        b.send(C2S::Link { from: lever.id, to });
        links(&mut b);
    }
    // a lever follows nobody
    b.send(C2S::Link { from: lamp.id, to: lever.id });
    b.told("start things");
    b.send(C2S::How { piece: bell.id, how: How { sound: 3, ..Default::default() } });
    assert_eq!(links(&mut b).0.len(), 3);
    // the gate is shut
    b.send(C2S::Move { x: x + 1, y });
    std::thread::sleep(Duration::from_millis(100));
    b.send(C2S::Pull { piece: lever.id });
    let mut on = lit(&mut b);
    on.sort();
    assert_eq!(on, [lever.id, gate.id, lamp.id, bell.id]);
    assert_eq!(b.hear("the bell", |m| match m { S2C::Rang { piece, sound } => Some((*piece, *sound)), _ => None }), (bell.id, 3));
    walk(&mut b, &[(1, 0)]);
    // it does not close on someone
    b.send(C2S::Pull { piece: lever.id });
    assert_eq!(lit(&mut b), [gate.id]);
    walk(&mut b, &[(1, 0)]);
    assert_eq!(lit(&mut b), [plate.id]);
    // both: the plate and the lever, or the other way round
    b.send(C2S::Link { from: plate.id, to: lamp.id });
    let l = lit(&mut b);
    assert!(l.contains(&lamp.id) && !l.contains(&bell.id));
    b.send(C2S::How { piece: lamp.id, how: How { all: true, ..Default::default() } });
    assert_eq!(lit(&mut b), [plate.id]);
    b.send(C2S::How { piece: lamp.id, how: How { all: true, not: true, ..Default::default() } });
    assert!(lit(&mut b).contains(&lamp.id));
    // taken away and brought back it is still connected
    b.send(C2S::Unplace { id: gate.id });
    b.unplaced();
    let gate = b.put("gate", x + 1, y - 1);
    b.send(C2S::Wires);
    assert!(links(&mut b).0.contains(&(lever.id, gate.id)));
    b.send(C2S::Pull { piece: lever.id });
    b.told("too far away");
    // a ring that never comes to rest does no harm
    b.send(C2S::Link { from: lamp.id, to: bell.id });
    b.send(C2S::Link { from: bell.id, to: lamp.id });
    b.send(C2S::How { piece: bell.id, how: How { not: true, ..Default::default() } });
    b.say("/time");
    // a button goes out by itself
    let button = b.put("pushbutton", x + 3, y);
    b.send(C2S::Pull { piece: button.id });
    b.hear("on", |m| matches!(m, S2C::Lit { on } if on.contains(&button.id)).then_some(()));
    b.hear("off", |m| matches!(m, S2C::Lit { on } if !on.contains(&button.id)).then_some(()));
    // strangers work levers, but connect nothing
    let mut a = Me::new(&w, &someone(), "ann");
    a.send(C2S::Link { from: 1, to: 2 });
    a.send(C2S::Wires);
    a.send(C2S::Pull { piece: lever.id });
    a.told("far away");
}

#[test]
fn a_part_for_builders() {
    let (boss, ann) = (someone(), someone());
    let w = World::new(&boss);
    let (mut b, mut a) = (Me::new(&w, &boss, "boss"), Me::new(&w, &ann, "ann"));
    a.send(C2S::Area { x: 0, y: 0, w: 5, h: 5 });
    a.told("Only those who");
    b.say("/rank new mason");
    b.told("The rank mason is there");
    b.say("/rank give ann mason");
    a.told("rank mason here now");
    b.send(C2S::Area { x: 300, y: 300, w: 10, h: 10 });
    b.told("area1 is made");
    b.say("/area area1 for mason");
    b.told("mason can build in area1");
    a.hear("the right", |m| matches!(m, S2C::Role { can_build: true, .. }).then_some(()));
    let z = a.hear("the area", |m| match m { S2C::Areas { areas, runs: false } if !areas.is_empty() => Some(areas.clone()), _ => None });
    assert_eq!((z[0].x, z[0].w, z[0].name.as_str()), (300, 10, "area1"));
    // half of it is outside: that half is left out
    a.send(C2S::Paint { spots: (295..305).map(|x| (x, 302)).collect(), tile: T_FLOOR });
    assert!(painted(&mut a).iter().all(|t| t.0 >= 300));
    a.send(C2S::SetTile { x: 299, y: 302, tile: T_FLOOR });
    a.told("outside the area");
    a.send(C2S::Place { kind: "lamp".into(), x: 299, y: 302, flip: false });
    a.told("outside the area");
    a.put("lamp", 301, 302);
    a.send(C2S::Paint { spots: (300..310).map(|x| (x, 304)).collect(), tile: T_FLOOR });
    painted(&mut a);
    // nor may a big piece stick out
    a.send(C2S::Place { kind: "fileshelf".into(), x: 309, y: 304, flip: false });
    a.told("outside the area");
    b.send(C2S::SetTile { x: 299, y: 304, tile: T_FLOOR });
    b.send(C2S::Place { kind: "lamp".into(), x: 299, y: 304, flip: false });
    let far = b.hear("the lamp", |m| match m { S2C::Placed { piece } if piece.x == 299 => Some(piece.clone()), _ => None });
    a.send(C2S::Unplace { id: far.id });
    a.told("outside the area");
    for m in [C2S::Delete { x: 299, y: 304 }, C2S::DeleteAll { spots: vec![(299, 304), (298, 304)] }, C2S::Paste { x: 280, y: 302, clip: Clip { w: 2, h: 1, tiles: hex(&[T_FLOOR, T_FLOOR]), furniture: vec![] } }] {
        std::thread::sleep(Duration::from_millis(900));
        a.send(m);
        a.told("outside the area");
    }
    b.say("/area area1 name Market");
    b.told("called Market");
    b.say("/area market remove");
    b.told("no longer an area");
    a.hear("the end of it", |m| matches!(m, S2C::Role { can_build: false, .. }).then_some(()));
    a.send(C2S::SetTile { x: 303, y: 302, tile: T_FLOOR });
    a.told("Only");
}

/// Steps come over lines that hold some back and then let them go together.
/// All of those are taken; but nobody walks faster than anyone may.
#[test]
fn steps_that_come_together() {
    let boss = someone();
    let w = World::new(&boss);
    let mut b = Me::new(&w, &boss, "boss");
    let (x, y) = b.at;
    std::thread::sleep(Duration::from_millis(500));
    let row = [(x + 1, y), (x + 2, y), (x + 1, y), (x, y)];
    for to in row {
        b.send(C2S::Move { x: to.0, y: to.1 });
    }
    for to in row {
        b.hear("each step", |m| matches!(m, S2C::Move { x, y, .. } if (*x, *y) == to).then_some(()));
    }
    // sixty at once are not sixty steps
    std::thread::sleep(Duration::from_millis(500));
    for i in 0..60 {
        b.send(C2S::Move { x: x + 1 - i % 2, y });
    }
    let n = std::cell::Cell::new(0);
    b.say("/who");
    b.hear("who is here", |m| match m {
        S2C::Move { .. } => {
            n.set(n.get() + 1);
            None
        }
        S2C::Info { .. } => Some(()),
        _ => None,
    });
    assert!((4..=16).contains(&n.get()), "{} steps", n.get());
}
