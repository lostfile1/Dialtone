//! Real worlds talking to real clients: calls passed on from one world to
//! another, and two sides that don't speak quite the same version.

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
    fn new(name: &str, args: &[&str]) -> World {
        let port = fresh_port();
        World::at(std::env::temp_dir().join(format!("dt-pass-{name}-{}", nonce())), port, name, args)
    }
    fn at(dir: PathBuf, port: u16, name: &str, args: &[&str]) -> World {
        std::fs::create_dir_all(&dir).unwrap();
        let addr = format!("127.0.0.1:{port}");
        let child = Command::new(env!("CARGO_BIN_EXE_dialtoned")).current_dir(&dir).args(["--listen", &addr, "--name", name, "--no-backups", "--owner", &"00".repeat(32)]).args(args).stdout(Stdio::null()).spawn().unwrap();
        let w = World { child, dir, addr };
        w.until("answer", || std::net::TcpStream::connect(&w.addr).is_ok());
        w
    }
    fn until(&self, what: &str, ok: impl Fn() -> bool) {
        let t = Instant::now();
        while !ok() {
            assert!(t.elapsed() < Duration::from_secs(15), "waited too long: {what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    fn reach(&self) -> String {
        std::fs::read_to_string(self.dir.join("world.reach")).unwrap_or_default()
    }
    fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for World {
    fn drop(&mut self) {
        self.stop();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn someone() -> Identity {
    // keep what the client remembers away from the real person's
    std::env::set_var("XDG_CONFIG_HOME", std::env::temp_dir().join(format!("dt-pass-config-{}", std::process::id())));
    Identity::load_or_create(&std::env::temp_dir().join(format!("dt-pass-{}.key", nonce()))).unwrap()
}

fn enter(addr: &str, who: &Identity) -> Result<dtnet::Wire, String> {
    let mut w = dtnet::dial(addr, None, Duration::from_secs(5))?;
    let me = dtnet::Me { nick: "guest".into(), ..Default::default() };
    match dtnet::login(&mut w, addr, who, &me, false)? {
        S2C::Welcome { .. } => Ok(w),
        _ => Err("no welcome".into()),
    }
}

/// Read until the world says something that fits.
fn hear(w: &mut dtnet::Wire, fits: impl Fn(&S2C) -> bool) {
    for _ in 0..400 {
        let m = w.recv().unwrap();
        if fits(&m) {
            return;
        }
    }
    panic!("it never came");
}

#[test]
fn a_world_behind_another() {
    let me = someone();
    let mut hub = World::new("hub", &["--pass-on", "anyone"]);
    let mut home = World::new("home", &["--through", &hub.addr]);
    home.until("a line", || home.reach().starts_with("yes"));
    let addr = home.reach().split('\t').nth(1).unwrap().to_string();
    assert!(addr.ends_with(&format!("@{}", hub.addr)), "{addr}");

    // it is the world itself that answers, not the one in between
    assert_eq!(dtnet::describe(&addr, None).unwrap().name, "home");
    assert_eq!(dtnet::describe(&hub.addr, None).unwrap().name, "hub");
    let mut a = enter(&addr, &me).unwrap();
    let mut b = enter(&addr, &someone()).unwrap();
    // more than fits in one packet, both ways
    let long = "far away ".repeat(40);
    b.send(&C2S::Chat { text: long.clone() }).unwrap();
    hear(&mut a, |m| matches!(m, S2C::Chat { text, .. } if text.starts_with("far away far")));

    // someone who isn't there
    let nobody = format!("{}@{}", me.public_hex(), hub.addr);
    let e = dtnet::describe(&nobody, None).err().unwrap();
    assert!(e.contains("isn't there"), "{e}");

    // the one in between goes away and comes back: so does the way through
    let port: u16 = hub.addr.rsplit(':').next().unwrap().parse().unwrap();
    hub.stop();
    home.until("notice", || home.reach().starts_with("no"));
    assert!(a.recv().is_err() || a.recv().is_err() || (0..50).any(|_| a.recv().is_err()));
    let again = World::at(hub.dir.clone(), port, "hub", &["--pass-on", "anyone"]);
    home.until("a new line", || home.reach().starts_with("yes"));
    assert!(enter(&addr, &me).is_ok());

    home.stop();
    again.until("notice that home is gone", || dtnet::describe(&addr, None).is_err());
}

#[test]
fn only_for_those_it_chose() {
    someone();
    let shut = World::new("shut", &[]);
    let home = World::new("home", &["--through", &shut.addr]);
    home.until("a no", || home.reach().contains("doesn't pass calls on"));
    let picky = World::new("picky", &["--pass-on", &"ab".repeat(32)]);
    let home = World::new("home", &["--through", &picky.addr]);
    home.until("a no", || home.reach().contains("worlds its owner chose"));
}

#[test]
fn a_ban_holds_through_another_world() {
    let (boss, bad, new) = (someone(), someone(), someone());
    let hub = World::new("hub", &["--pass-on", "anyone"]);
    let key = boss.public_hex();
    let home = World::new("home", &["--through", &hub.addr, "--owner", &key]);
    home.until("a line", || home.reach().starts_with("yes"));
    let addr = home.reach().split('\t').nth(1).unwrap().to_string();
    let mut b = enter(&home.addr, &boss).unwrap();
    let _x = enter(&addr, &bad).unwrap();
    hear(&mut b, |m| matches!(m, S2C::Join { .. }));
    b.send(&C2S::Chat { text: format!("/ban #{} noise", tag(&bad.public_hex())) }).unwrap();
    hear(&mut b, |m| matches!(m, S2C::Leave { .. }));
    assert!(enter(&addr, &bad).is_err());
    // a new key from the same place doesn't help
    let e = enter(&addr, &new).err().unwrap();
    assert!(e.contains("from where you are"), "{e}");
}

#[test]
fn one_side_is_newer() {
    let me = someone();
    let w = World::new("old", &[]);
    let mut a = enter(&w.addr, &me).unwrap();
    a.sealer.send_raw(&mut a.stream, br#"{"t":"Juggle","balls":3}"#).unwrap();
    hear(&mut a, |m| matches!(m, S2C::Info { text } if text.contains("older Dialtone")));
    a.sealer.send_raw(&mut a.stream, br#"{"t":"Chat","text":"still here","mood":"blue"}"#).unwrap();
    hear(&mut a, |m| matches!(m, S2C::Chat { text, .. } if text == "still here"));

    // a world saved by a newer version is left alone
    let dir = std::env::temp_dir().join(format!("dt-newer-{}", nonce()));
    std::fs::create_dir_all(&dir).unwrap();
    let text = r#"{"format":99,"name":"x","owner":null}"#;
    std::fs::write(dir.join("world.json"), text).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_dialtoned")).current_dir(&dir).args(["--listen", "127.0.0.1:0"]).output().unwrap();
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("newer version"));
    assert_eq!(std::fs::read_to_string(dir.join("world.json")).unwrap(), text);
    let _ = std::fs::remove_dir_all(dir);
}

// ---- living in a world ----

fn say(w: &mut dtnet::Wire, text: &str) {
    w.send(&C2S::Chat { text: text.into() }).unwrap();
}
/// The next thing said by someone whose name starts so.
fn hear_from(w: &mut dtnet::Wire, who: &str) -> String {
    for _ in 0..80 {
        if let S2C::Chat { from, text, .. } = w.recv().unwrap() {
            if from.starts_with(who) {
                return text;
            }
        }
    }
    panic!("{who} said nothing");
}
fn told(w: &World, line: &str) -> String {
    let o = Command::new(env!("CARGO_BIN_EXE_dialtoned")).current_dir(&w.dir).args(["--tell", line]).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn a_bot_greets_gives_swaps_and_asks() {
    let (boss, guest) = (someone(), someone());
    let w = World::new("bots", &["--owner", &boss.public_hex()]);
    let mut b = enter(&w.addr, &boss).unwrap();
    for l in ["/bot Rosa", "/bot Rosa greet Hello {name}!", "/bot Rosa say way out, lost = It's up the path, {name}.", "/bot Rosa give cake = gem Red gem", "/bot Rosa swap gem = key Tower key", "/bot Rosa quiz What has a trunk? = elephant"] {
        say(&mut b, l);
        hear(&mut b, |m| matches!(m, S2C::Info { text } if !text.contains("/bot Rosa -")));
    }
    // she is where people arrive, and greets them there
    let mut rosa = 0;
    let (mut x, mut y) = (0, 0);
    say(&mut b, "/kick nobody");
    let mut wire = dtnet::dial(&w.addr, None, Duration::from_secs(5)).unwrap();
    let me = dtnet::Me { nick: "guest".into(), ..Default::default() };
    if let S2C::Welcome { you, players, .. } = dtnet::login(&mut wire, &w.addr, &guest, &me, false).unwrap() {
        for p in &players {
            if p.bot == 2 {
                rosa = p.id;
                assert_eq!(p.name, "Rosa (bot)");
            }
            if p.id == you {
                (x, y) = (p.x, p.y);
            }
        }
    }
    assert!(rosa > 0);
    let mut g = wire;
    assert_eq!(hear_from(&mut g, "Rosa"), "Hello guest!");
    g.send(&C2S::Move { x: x + 1, y }).unwrap();
    say(&mut g, "which is the WAY OUT?");
    assert_eq!(hear_from(&mut g, "Rosa"), "It's up the path, guest.");
    say(&mut g, "cake please");
    let mut gem = None;
    for _ in 0..40 {
        if let S2C::Grant { item } = g.recv().unwrap() {
            gem = Some(item);
            break;
        }
    }
    let gem = gem.unwrap();
    assert!(item_valid(&gem) && gem.owner == guest.public_hex() && gem.name == "Red gem");
    g.send(&C2S::Give { to: rosa, item: gem.clone() }).unwrap();
    hear(&mut g, |m| matches!(m, S2C::Gave { id } if *id == gem.id));
    hear(&mut g, |m| matches!(m, S2C::Grant { item } if item.name == "Tower key"));
    assert!(hear_from(&mut g, "Rosa").starts_with("Thank you"));
    // the same gem can't be used twice
    g.send(&C2S::Give { to: rosa, item: gem }).unwrap();
    assert!(hear_from(&mut g, "Rosa").contains("only take what"));
    say(&mut g, "quiz");
    assert_eq!(hear_from(&mut g, "Rosa"), "What has a trunk?");
    say(&mut g, "an Elephant!");
    assert!(hear_from(&mut g, "Rosa").starts_with("That's right"));
    // a visitor can't change her
    say(&mut g, "/bot Rosa remove");
    hear(&mut g, |m| matches!(m, S2C::Info { text } if text.contains("Only those who build")));
}

#[test]
fn nobody_sees_what_is_hidden_in_a_game() {
    use proto::club::{Ask, Phase, View};
    let (boss, other) = (someone(), someone());
    let w = World::new("games", &["--owner", &boss.public_hex()]);
    let mut wire = dtnet::dial(&w.addr, None, Duration::from_secs(5)).unwrap();
    let S2C::Welcome { you, players, .. } = dtnet::login(&mut wire, &w.addr, &boss, &dtnet::Me { nick: "boss".into(), ..Default::default() }, false).unwrap() else { panic!() };
    let (x, y) = players.iter().find(|p| p.id == you).map(|p| (p.x, p.y)).unwrap();
    let mut a = wire;
    let mut place = |kind: &str, dx: i32| {
        a.send(&C2S::Place { kind: kind.into(), x: x + dx, y: y + 1, flip: false }).unwrap();
        loop {
            match a.recv().unwrap() {
                S2C::Placed { piece } => return piece.id,
                S2C::Info { text } => panic!("{text}"),
                _ => {}
            }
        }
    };
    let (easel, table) = (place("easel", 0), place("cards", 1));
    let mut b = enter(&w.addr, &other).unwrap();
    let view = |w: &mut dtnet::Wire, fits: &dyn Fn(&View) -> bool| -> View {
        for _ in 0..200 {
            if let S2C::Club { view, .. } = w.recv().unwrap() {
                if fits(&view) {
                    return view;
                }
            }
        }
        panic!("no such view")
    };
    let ask = |w: &mut dtnet::Wire, ask: Ask| w.send(&C2S::Club { ask }).unwrap();
    for w in [&mut a, &mut b] {
        ask(w, Ask::Look { piece: easel });
        ask(w, Ask::Sit { seat: 0 });
        // one after the other, as the first to sit down draws first
        view(w, &|v| matches!(v, View::Sketch { you: Some(_), .. }));
    }
    view(&mut a, &|v| matches!(v, View::Sketch { people, .. } if people.len() == 2));
    ask(&mut a, Ask::Again);
    let drawing = |v: &View| matches!(v, View::Sketch { phase: Phase::Drawing, .. });
    let View::Sketch { word, you, drawer, .. } = view(&mut a, &drawing) else { panic!() };
    let View::Sketch { word: gaps, .. } = view(&mut b, &drawing) else { panic!() };
    assert!(you == drawer && proto::club::WORDS.contains(&word.as_str()));
    assert!(gaps.chars().all(|c| c == '_' || c == ' ') && gaps.matches('_').count() == word.chars().filter(|c| *c != ' ').count());
    // the one who draws can't guess, and those who guess can't draw
    ask(&mut a, Ask::Guess { text: word.clone() });
    ask(&mut b, Ask::Stroke { stroke: Stroke { id: 0, by: String::new(), color: 0, width: 4, pts: vec![(1, 1)], text: None } });
    ask(&mut b, Ask::Guess { text: word.to_uppercase() });
    let View::Sketch { people, word: out, .. } = view(&mut b, &|v| matches!(v, View::Sketch { phase: Phase::Between, .. })) else { panic!() };
    assert!(out == word && people[1].got && people[1].score > people[0].score && people[0].score == 5);

    for w in [&mut a, &mut b] {
        ask(w, Ask::Look { piece: table });
    }
    ask(&mut a, Ask::Sit { seat: 0 });
    ask(&mut a, Ask::Computer { seat: 1 });
    ask(&mut a, Ask::Again);
    let dealt = |v: &View| matches!(v, View::Cards { table: Some(_), .. });
    let View::Cards { table: Some(mine), .. } = view(&mut a, &dealt) else { panic!() };
    let View::Cards { table: Some(theirs), .. } = view(&mut b, &dealt) else { panic!() };
    assert!(mine.hand.len() == 7 && theirs.hand.is_empty() && theirs.counts[0] == Some(7));
}

#[test]
fn looked_after_from_outside() {
    use std::io::{Read, Write};
    let (boss, bad) = (someone(), someone());
    let web = { let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); l.local_addr().unwrap().to_string() };
    let w = World::new("admin", &["--owner", &boss.public_hex(), "--web", &web]);
    let mut b = enter(&w.addr, &bad).unwrap();
    assert!(told(&w, "who").contains("guest#"));
    assert!(told(&w, "say tea is ready").contains("one person"));
    hear(&mut b, |m| matches!(m, S2C::Info { text } if text == "Notice: tea is ready"));
    // what the console does, it does as the owner, and is never seen
    assert!(!told(&w, "who").contains("console"));
    assert!(told(&w, "door Cellar").contains("can't be done from here"));
    assert!(told(&w, &format!("ban #{} noise", tag(&bad.public_hex()))).contains("banned"));
    assert!(enter(&w.addr, &bad).is_err());

    let ask = |head: &str, body: &str| {
        let mut s = std::net::TcpStream::connect(&web).unwrap();
        s.write_all(format!("{head}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).unwrap();
        let mut t = String::new();
        s.read_to_string(&mut t).unwrap();
        t
    };
    let key = std::fs::read_to_string(w.dir.join("world.webkey")).unwrap();
    let key = key.trim();
    assert!(ask("GET / HTTP/1.1", "").starts_with("HTTP/1.1 200") && !ask("GET / HTTP/1.1", "").contains(key));
    assert!(ask("GET /status HTTP/1.1", "").starts_with("HTTP/1.1 401"));
    assert!(ask("POST /do HTTP/1.1\r\nX-Key: guess", "unban guest").starts_with("HTTP/1.1 401"));
    assert!(ask(&format!("GET /status HTTP/1.1\r\nX-Key: {key}"), "").contains("\"bans\":[{"));
    assert!(ask(&format!("POST /do HTTP/1.1\r\nX-Key: {key}"), "unban guest").contains("can come in again"));
    assert!(ask("GET /../world.key HTTP/1.1", "").starts_with("HTTP/1.1 404"));
    // guessing gets slow
    for _ in 0..12 {
        ask("GET /status HTTP/1.1\r\nX-Key: guess", "");
    }
    assert!(ask("GET /status HTTP/1.1\r\nX-Key: guess", "").starts_with("HTTP/1.1 429"));
    assert!(enter(&w.addr, &bad).is_ok());
}

#[test]
fn the_first_version_is_told_nothing_it_would_choke_on() {
    let me = someone();
    let w = World::new("sky", &["--owner", &me.public_hex()]);
    let mut a = enter(&w.addr, &me).unwrap();
    hear(&mut a, |m| matches!(m, S2C::Sky { outdoors: true, .. }));
    // log in the way 0.1.0 does
    let mut old = dtnet::dial(&w.addr, None, Duration::from_secs(5)).unwrap();
    dtnet::login_like_the_first(&mut old, &someone()).unwrap();
    say(&mut a, "/weather snow");
    hear(&mut a, |m| matches!(m, S2C::Sky { weather: proto::sky::Weather::Snow, .. }));
    say(&mut a, "that's all");
    for _ in 0..60 {
        match old.recv().unwrap() {
            S2C::Sky { .. } | S2C::Club { .. } => panic!("0.1.0 would hang up"),
            S2C::Chat { text, .. } if text == "that's all" => return,
            _ => {}
        }
    }
    panic!("heard nothing");
}

// ---- homes ----

fn named(w: &World, id: &Identity, nick: &str) -> (dtnet::Wire, u32, (i32, i32)) {
    let mut wire = dtnet::dial(&w.addr, None, Duration::from_secs(5)).unwrap();
    let me = dtnet::Me { nick: nick.into(), ..Default::default() };
    match dtnet::login(&mut wire, &w.addr, id, &me, false).unwrap() {
        S2C::Welcome { you, players, .. } => {
            let p = players.iter().find(|p| p.id == you).unwrap();
            let at = (p.x, p.y);
            (wire, you, at)
        }
        m => panic!("{m:?}"),
    }
}
fn news(w: &mut dtnet::Wire, part: &str) -> String {
    for _ in 0..400 {
        if let S2C::Info { text } = w.recv().unwrap() {
            if text.contains(part) {
                return text;
            }
        }
    }
    panic!("never heard \"{part}\"");
}
fn room_of(w: &mut dtnet::Wire) -> String {
    for _ in 0..400 {
        if let S2C::Room { room, .. } = w.recv().unwrap() {
            return room;
        }
    }
    panic!("went nowhere");
}
fn homes(w: &mut dtnet::Wire) -> Vec<proto::homes::Card> {
    w.send(&C2S::Homes).unwrap();
    for _ in 0..400 {
        if let S2C::Homes { homes, .. } = w.recv().unwrap() {
            return homes;
        }
    }
    panic!("no list");
}
fn plan(name: &str, who: proto::homes::Who) -> C2S {
    C2S::HomeSet { plan: proto::homes::Plan { name: name.into(), about: "A place".into(), who, house: true, walls: 1, roof: 2, like: 0 }, at: None }
}

#[test]
fn homes_and_who_may_come_in() {
    use proto::homes::Who;
    let (boss, mira, sam, eve) = (someone(), someone(), someone(), someone());
    let mut w = World::new("homes", &["--owner", &boss.public_hex()]);
    let (mut b, ..) = named(&w, &boss, "boss");
    let (mut m, ..) = named(&w, &mira, "mira");
    let (mut s, ..) = named(&w, &sam, "sam");
    // only builders make homes, unless the owner says otherwise
    m.send(&plan("mira", Who::Public)).unwrap();
    news(&mut m, "Builders can make a home");
    say(&mut b, "/builder mira");
    news(&mut b, "has the rank builder now");
    m.send(&plan("mira", Who::Public)).unwrap();
    assert_eq!(room_of(&mut m), "mira");
    news(&mut m, "Its house is on the map, on a path");
    // a second one changes the first
    m.send(&plan("other", Who::Friends)).unwrap();
    news(&mut m, "is changed");

    // friends only: not in the list of others, and not to be entered
    assert!(homes(&mut s).iter().all(|h| h.name != "mira"));
    s.send(&C2S::Visit { place: "mira".into() }).unwrap();
    news(&mut s, "only open to people its owner chose");
    say(&mut m, "/guest sam");
    news(&mut m, "on your list");
    s.send(&C2S::Visit { place: "Mira".into() }).unwrap();
    assert_eq!(room_of(&mut s), "mira");
    // a guest can't build there or make rooms, until allowed to
    say(&mut s, "/room Attic");
    news(&mut s, "/roommate");
    say(&mut m, "/roommate sam");
    news(&mut s, "You can make rooms in mira now");
    // people come in at the bottom; a door needs a wall that has room for it
    walk_to(&mut s, (8, 9), (5, 9));
    say(&mut s, "/room Sam's Attic");
    news(&mut s, "Sam's Attic is there");
    say(&mut s, "/room Second");
    news(&mut s, "next to another door");
    walk_to(&mut s, (5, 9), (3, 9));
    walk_to(&mut s, (3, 9), (3, 5));
    say(&mut s, "/room Middle");
    news(&mut s, "A door goes in a wall");
    say(&mut s, "/stairs up");
    news(&mut s, "The stairs lead to Level 2");
    say(&mut s, "/stairs up");
    news(&mut s, "stairs up in this room already");
    s.send(&C2S::Visit { place: "mira/sams-attic".into() }).unwrap();
    assert_eq!(room_of(&mut s), "mira/Sam's Attic");
    s.send(&C2S::Place { kind: "lamp".into(), x: 3, y: 3, flip: false }).unwrap();
    hear(&mut s, |m| matches!(m, S2C::Placed { .. }));
    let card = homes(&mut m).into_iter().find(|h| h.name == "mira").unwrap();
    assert_eq!((card.here, card.rooms, card.mine), (2, vec!["Level 2 (sam)".to_string(), "Sam's Attic (sam)".to_string()], true));

    // hidden: not listed, but there for whoever has the address
    m.send(&plan("mira", Who::Hidden)).unwrap();
    news(&mut m, "is changed");
    let (mut e, ..) = named(&w, &eve, "eve");
    assert!(homes(&mut e).iter().all(|h| h.name != "mira"));
    e.send(&C2S::Visit { place: "mira".into() }).unwrap();
    assert_eq!(room_of(&mut e), "mira");
    // shutting the door puts out those who aren't on the list
    m.send(&plan("mira", Who::Friends)).unwrap();
    assert_eq!(room_of(&mut e), "main");

    // all of it is still there after the world starts again
    drop((b, m, s, e));
    let port: u16 = w.addr.rsplit(':').next().unwrap().parse().unwrap();
    unsafe_term(&mut w);
    let w = World::at(w.dir.clone(), port, "homes", &["--owner", &boss.public_hex()]);
    let (mut s, ..) = named(&w, &sam, "sam");
    s.send(&C2S::Visit { place: "mira/sams-attic".into() }).unwrap();
    for _ in 0..400 {
        if let S2C::Room { room, furniture, .. } = s.recv().unwrap() {
            assert_eq!(room, "mira/Sam's Attic");
            assert!(furniture.iter().any(|f| f.kind == "lamp"));
            let world = std::fs::read_to_string(w.dir.join("world.json")).unwrap();
            assert!(!world.contains("Attic"), "rooms of homes have files of their own");
            return;
        }
    }
    panic!("the attic is gone");
}
/// In a straight line, waiting for each step.
fn walk_to(w: &mut dtnet::Wire, from: (i32, i32), to: (i32, i32)) {
    let (mut x, mut y) = from;
    while (x, y) != to {
        x += (to.0 - x).signum();
        y += (to.1 - y).signum();
        std::thread::sleep(Duration::from_millis(80));
        w.send(&C2S::Move { x, y }).unwrap();
        hear(w, |m| matches!(m, S2C::Move { x: a, y: b, .. } if (*a, *b) == (x, y)));
    }
}
fn unsafe_term(w: &mut World) {
    let _ = Command::new("kill").arg(w.child.id().to_string()).status();
    let _ = w.child.wait();
}

/// The tiles someone has been sent, as a client keeps them.
#[derive(Default)]
struct Ground(std::collections::HashMap<(i32, i32), Vec<u8>>);
impl Ground {
    fn take(&mut self, m: &S2C) {
        if let S2C::Chunk { cx, cy, tiles } = m {
            self.0.insert((*cx, *cy), unhex(tiles).unwrap());
        }
    }
    fn at(&self, x: i32, y: i32) -> Option<u8> {
        let c = proto::land::CHUNK;
        self.0.get(&(x.div_euclid(c), y.div_euclid(c))).map(|t| t[(y.rem_euclid(c) * c + x.rem_euclid(c)) as usize])
    }
}

#[test]
fn a_village_grows_and_shrinks() {
    use proto::homes::Who;
    let boss = someone();
    let w = World::new("village", &["--owner", &boss.public_hex()]);
    let land = || std::fs::read_to_string(w.dir.join("world.land")).unwrap();
    let (mut b, _, start) = named(&w, &boss, "boss");
    say(&mut b, "/homes");
    news(&mut b, "Everyone can make a home");
    let before = land();
    let people: Vec<Identity> = (0..14).map(|_| someone()).collect();
    for (i, p) in people.iter().enumerate() {
        let (mut p, ..) = named(&w, p, "neighbour");
        p.send(&plan(&format!("home-no-{i}"), if i % 2 == 0 { Who::Public } else { Who::Hidden })).unwrap();
        news(&mut p, "on a path from the start");
    }
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(w.dir.join("world.json")).unwrap()).unwrap();
    let houses: Vec<(i32, i32)> = v["houses"].as_array().unwrap().iter().filter(|h| h["house"]["room"] != "house").map(|h| (h["house"]["x"].as_i64().unwrap() as i32, h["house"]["y"].as_i64().unwrap() as i32)).collect();
    assert_eq!(houses.len(), 14);
    for (i, a) in houses.iter().enumerate() {
        assert!(houses[..i].iter().all(|b| (a.0 - b.0).abs() > 7 || (a.1 - b.1).abs() > 5), "{houses:?}");
    }
    // walk the paths from the start: each door can be reached on them
    let mut g = Ground::default();
    drop(b);
    let (mut b, ..) = named(&w, &boss, "boss");
    for (x, y) in &houses {
        say(&mut b, &format!("/warp {} {}", x + 3, y + 5));
        // no faster than a person could type
        std::thread::sleep(Duration::from_millis(1050));
    }
    say(&mut b, "that is all");
    loop {
        let m = b.recv().unwrap();
        g.take(&m);
        if matches!(&m, S2C::Chat { text, .. } if text == "that is all") {
            break;
        }
    }
    let mut seen = std::collections::HashSet::from([start]);
    let mut q = vec![start];
    while let Some((x, y)) = q.pop() {
        for n in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
            if g.at(n.0, n.1) == Some(T_PATH) && seen.insert(n) {
                q.push(n);
            }
        }
    }
    for (x, y) in &houses {
        assert!(seen.contains(&(x + 3, y + 5)), "no path to the door at {x},{y}");
    }
    // take all of them away again, in another order: the land is as it was
    for i in [3, 9, 0, 12, 7, 1, 13, 5, 2, 11, 4, 10, 6, 8] {
        assert!(told(&w, &format!("unhome home-no-{i} yes")).contains("is gone."));
    }
    w.until("saved", || std::fs::read_to_string(w.dir.join("world.homes/list.json")).unwrap() == "{}");
    assert_eq!(land(), before);
    assert_eq!(std::fs::read_dir(w.dir.join("world.homes")).unwrap().count(), 1);
}

/// The square everyone arrives on: no house of its own, a board of homes,
/// and roads out to all four sides.
#[test]
fn the_square() {
    let boss = someone();
    let w = World::new("square", &["--owner", &boss.public_hex()]);
    let mut b = dtnet::dial(&w.addr, None, Duration::from_secs(5)).unwrap();
    let S2C::Welcome { w: rw, h: rh, tiles, doors, furniture, items, players, .. } = dtnet::login(&mut b, &w.addr, &boss, &dtnet::Me { nick: "boss".into(), ..Default::default() }, false).unwrap() else { panic!() };
    assert!(doors.is_empty());
    let t = unhex(&tiles).unwrap();
    let at = |x: i32, y: i32| t[(y * rw + x) as usize];
    assert_eq!((players[0].x, players[0].y), (rw / 2, rh / 2));
    for (x, y) in [(0, rh / 2), (rw - 1, rh / 2), (rw / 2, 0), (rw / 2, rh - 1)] {
        assert_eq!(at(x, y), T_PATH);
    }
    assert!(!t.contains(&T_WALL));
    for k in ["dial", "homeboard", "mapboard", "phonebox", "chess", "jukebox"] {
        assert!(furniture.iter().any(|f| f.kind == k), "{k}");
    }
    // nothing solid in the way of the roads, and nothing on top of anything
    let mut taken = std::collections::HashSet::new();
    for f in furniture.iter() {
        let d = furniture::builtin(&f.kind).unwrap();
        for (x, y) in (0..d.h).flat_map(|y| (0..d.w).map(move |x| (f.x + x, f.y + y))).filter(|_| d.is != furniture::Kind::Rug) {
            assert!((x - rw / 2).abs() > 1 && (y - rh / 2).abs() > 1, "{} blocks a road", f.kind);
            assert!(taken.insert((x, y)), "{} stands in something", f.kind);
        }
    }
    assert!(items.iter().all(|i| !taken.contains(&(i.x, i.y))));
    say(&mut b, "/square");
    news(&mut b, "has its square already");
}

#[test]
fn walking_far_and_to_the_very_end() {
    let (boss, old) = (someone(), someone());
    let w = World::new("far", &["--owner", &boss.public_hex()]);
    let (mut b, you, _) = named(&w, &boss, "boss");
    let edge = proto::land::EDGE;
    let mut g = Ground::default();
    for x in [1_000_000, -30_000_000, 49_999_900] {
        let mut x: i32 = x;
        let y = -x;
        say(&mut b, &format!("/warp {x} {y}"));
        let mut at = None;
        for _ in 0..200 {
            match b.recv().unwrap() {
                S2C::Room { players, .. } => at = players.iter().find(|p| p.id == you).map(|p| (p.x, p.y)),
                // open sea: a little nearer to the middle there will be land
                S2C::Info { text } if text.contains("only water") => {
                    x -= x.signum() * 700;
                    say(&mut b, &format!("/warp {x} {y}"));
                }
                m @ S2C::Chunk { .. } => {
                    g.take(&m);
                    if at.is_some_and(|(x, y)| g.at(x + 60, y + 60).is_some() && g.at(x - 60, y - 60).is_some()) {
                        break;
                    }
                }
                _ => {}
            }
        }
        let (px, py) = at.unwrap();
        assert!((px - x).abs() < 80, "{px} for {x}");
        assert!(g.at(px, py).is_some_and(walkable));
        // what is painted out there stays, and costs next to nothing
        b.send(&C2S::SetTile { x: px + 1, y: py, tile: T_WALL }).unwrap();
        hear(&mut b, |m| matches!(m, S2C::Tile { x, tile: T_WALL, .. } if *x == px + 1));
    }
    assert!(std::fs::metadata(w.dir.join("world.land")).unwrap().len() < 60_000);
    say(&mut b, &format!("/warp {} 0", edge + 5000));
    news(&mut b, "Usage");
    // 0.1.0 can't show it, and must never be led there
    let mut o = dtnet::dial(&w.addr, None, Duration::from_secs(5)).unwrap();
    let S2C::Welcome { you, players, w: rw, .. } = dtnet::login_like_the_first(&mut o, &old).unwrap() else { panic!() };
    let (mut x, y) = players.iter().find(|p| p.id == you).map(|p| (p.x, p.y)).unwrap();
    let t = Instant::now();
    loop {
        assert!(t.elapsed() < Duration::from_secs(20));
        o.send(&C2S::Move { x: x - 1, y }).unwrap();
        std::thread::sleep(Duration::from_millis(80));
        match o.recv().unwrap() {
            S2C::Move { id, x: nx, .. } if id == you => x = nx,
            S2C::Info { text } if text.contains("The land goes on") => break,
            S2C::Chunk { .. } | S2C::Land | S2C::Houses { .. } => panic!("0.1.0 would hang up"),
            _ => {}
        }
        assert!((0..rw).contains(&x));
    }
}

/// Whatever a visitor sends, the world goes on. The program under test checks
/// its sums, so a number too big for it would end it here.
#[test]
fn nonsense() {
    let boss = someone();
    let w = World::new("nonsense", &["--owner", &boss.public_hex()]);
    let (mut b, ..) = named(&w, &boss, "boss");
    say(&mut b, "/homes");
    news(&mut b, "Everyone can make a home");
    let far = [i32::MIN, i32::MIN + 1, -50_000_001, -50_000_000, -1, 0, 7, 40, 49_999_999, 50_000_000, i32::MAX - 1, i32::MAX];
    let odd = ["", "/", "//", "a/b/c", "../../etc", "MAIN", "main/x", "\u{202e}x", "héé/ü", &"x".repeat(500)];
    for boss_too in [true, false] {
        let other = someone();
        let who = if boss_too { &boss } else { &other };
        let send = |m: Vec<C2S>| {
            // it may well put us out for this
            if let Ok(mut c) = enter(&w.addr, who) {
                for m in m {
                    if c.send(&m).is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                let _ = c.send(&C2S::Ping);
                std::thread::sleep(Duration::from_millis(150));
            }
        };
        let places = || far.iter().flat_map(|x| far.iter().map(move |y| (*x, *y)));
        send(places().map(|(x, y)| C2S::SetTile { x, y, tile: (x & 15) as u8 }).collect());
        send(places().map(|(x, y)| C2S::Move { x, y }).collect());
        send(places().map(|(x, y)| C2S::Place { kind: if x & 1 == 0 { "dial" } else { "nothing" }.into(), x, y, flip: true }).collect());
        send((0..40).map(|p| C2S::Pin { piece: p, act: proto::pins::Act::Add { text: "x".repeat(999), when: if p & 1 == 0 { u64::MAX } else { now() + 60 } } }).collect());
        send((0..60).map(|p| C2S::Pin { piece: p, act: proto::pins::Act::Mark { id: p.wrapping_sub(1) } }).collect());
        send(odd.iter().map(|o| C2S::Door { home: o.to_string(), ask: proto::pins::Ask::Answer { key: o.to_string(), yes: true } }).collect());
        for part in far.chunks(4) {
            send(part.iter().map(|s| C2S::Far { step: *s }).chain([C2S::Homes]).collect());
            send(part.iter().map(|x| C2S::HomeSet { plan: proto::homes::Plan { name: "x-y".into(), about: "z".repeat(900), house: true, walls: 255, roof: 255, ..Default::default() }, at: Some((*x, *x)) }).collect());
        }
        for part in odd.chunks(4) {
            send(part.iter().map(|o| C2S::Visit { place: o.to_string() }).collect());
            send(part.iter().map(|o| C2S::HomeSet { plan: proto::homes::Plan { name: o.to_string(), ..Default::default() }, at: None }).collect());
        }
    }
    drop(b);
    let mut c = enter(&w.addr, &someone()).unwrap();
    c.send(&C2S::Homes).unwrap();
    hear(&mut c, |m| matches!(m, S2C::Homes { .. }));
}

fn pin(w: &mut dtnet::Wire, piece: u32, act: proto::pins::Act) {
    w.send(&C2S::Pin { piece, act }).unwrap();
}
/// The next state of the board we are looking at.
fn board(w: &mut dtnet::Wire) -> proto::pins::View {
    loop {
        if let S2C::Pin { view } = w.recv().unwrap() {
            return view;
        }
    }
}
fn porch(w: &mut dtnet::Wire) -> proto::pins::Porch {
    loop {
        if let S2C::Porch { porch } = w.recv().unwrap() {
            return porch;
        }
    }
}

#[test]
fn boards_that_do_something() {
    use proto::pins::{Act, Kind};
    let (boss, sam) = (someone(), someone());
    let mut w = World::new("boards", &["--owner", &boss.public_hex()]);
    let (mut b, ..) = named(&w, &boss, "boss");
    let mut s = dtnet::dial(&w.addr, None, Duration::from_secs(5)).unwrap();
    let S2C::Welcome { furniture, .. } = dtnet::login(&mut s, &w.addr, &sam, &dtnet::Me { nick: "sam".into(), ..Default::default() }, false).unwrap() else { panic!() };
    let id = |k: &str| furniture.iter().find(|f| f.kind == k).unwrap().id;
    let (on, notes) = (id("eventboard"), id("noticeboard"));

    // anyone can put up a notice, and take down only their own
    pin(&mut b, notes, Act::Look);
    assert_eq!((board(&mut b).kind, on == notes), (Kind::Notices, false));
    pin(&mut s, notes, Act::Look);
    assert!(board(&mut s).can);
    pin(&mut s, notes, Act::Add { text: "lost: one cat".into(), when: 0 });
    let v = board(&mut b);
    assert_eq!((v.lines[0].text.as_str(), v.lines[0].mine), ("lost: one cat", true));
    assert!(v.lines[0].by.starts_with("sam#"));
    board(&mut s);
    pin(&mut b, notes, Act::Add { text: "found him".into(), when: 0 });
    let v = board(&mut s);
    assert_eq!((v.lines[0].text.as_str(), v.lines[0].mine, v.lines[1].mine), ("found him", false, true));
    pin(&mut s, notes, Act::Remove { id: v.lines[0].id });
    news(&mut s, "Only who wrote it");
    pin(&mut s, notes, Act::Open { on: false });
    news(&mut s, "Only those who build here");
    // closed to all but builders
    pin(&mut b, notes, Act::Open { on: false });
    assert!(!board(&mut s).can);
    pin(&mut s, notes, Act::Add { text: "more".into(), when: 0 });
    news(&mut s, "can write on this one");

    // what is on: only for builders to put up, for anyone to come to
    let at = now() + 300;
    pin(&mut s, on, Act::Add { text: "party".into(), when: at });
    news(&mut s, "can write on this one");
    pin(&mut b, on, Act::Look);
    board(&mut b);
    pin(&mut b, on, Act::Add { text: "long gone".into(), when: 5 });
    news(&mut b, "still to come");
    pin(&mut b, on, Act::Add { text: "chess".into(), when: now() + 2 });
    pin(&mut b, on, Act::Add { text: "tea".into(), when: at });
    pin(&mut s, on, Act::Look);
    // both may not be up yet when we look
    let v = loop {
        let v = board(&mut s);
        if v.lines.len() == 2 {
            break v;
        }
    };
    assert_eq!(v.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["chess", "tea"]);
    pin(&mut s, on, Act::Mark { id: v.lines[1].id });
    let v = board(&mut s);
    assert_eq!((v.lines[1].n, v.lines[1].me), (2, true));
    // it begins, and everyone here is told
    hear(&mut s, |m| matches!(m, S2C::Soon { text, .. } if text == "chess"));

    // a poll: one vote each, which can be moved
    b.send(&C2S::Place { kind: "poll".into(), x: 5, y: 20, flip: false }).unwrap();
    let mut poll = 0;
    while poll == 0 {
        if let S2C::Placed { piece } = b.recv().unwrap() {
            poll = piece.id;
        }
    }
    pin(&mut b, poll, Act::Look);
    pin(&mut b, poll, Act::Title { text: "Tea or coffee?".into() });
    pin(&mut b, poll, Act::Add { text: "tea".into(), when: 0 });
    pin(&mut b, poll, Act::Add { text: "coffee".into(), when: 0 });
    pin(&mut s, poll, Act::Look);
    let v = loop {
        let v = board(&mut s);
        if v.piece == poll && v.lines.len() == 2 {
            break v;
        }
    };
    assert_eq!(v.title, "Tea or coffee?");
    pin(&mut s, poll, Act::Mark { id: v.lines[0].id });
    assert_eq!(board(&mut s).lines.iter().map(|l| l.n).collect::<Vec<_>>(), [1, 0]);
    pin(&mut s, poll, Act::Mark { id: v.lines[1].id });
    assert_eq!(board(&mut s).lines.iter().map(|l| l.n).collect::<Vec<_>>(), [0, 1]);

    // carried elsewhere with all that is on it
    b.send(&C2S::Unplace { id: poll }).unwrap();
    b.send(&C2S::Place { kind: "poll".into(), x: 8, y: 20, flip: false }).unwrap();
    let mut moved = 0;
    while moved == 0 {
        if let S2C::Placed { piece } = b.recv().unwrap() {
            moved = piece.id;
        }
    }
    pin(&mut b, moved, Act::Look);
    let v = loop {
        let v = board(&mut b);
        if v.piece == moved {
            break v;
        }
    };
    assert_eq!((v.title.as_str(), v.lines[1].n), ("Tea or coffee?", 1));

    // and still there after a restart
    std::thread::sleep(Duration::from_millis(3300));
    let port: u16 = w.addr.rsplit(':').next().unwrap().parse().unwrap();
    w.stop();
    let w2 = World::at(w.dir.clone(), port, "boards", &["--owner", &boss.public_hex()]);
    let (mut s, ..) = named(&w2, &sam, "sam");
    pin(&mut s, moved, Act::Look);
    assert_eq!(board(&mut s).lines[1].n, 1);
}

#[test]
fn ring_and_write_in_the_book() {
    use proto::homes::Who;
    use proto::pins::Ask;
    let (mira, sam) = (someone(), someone());
    let w = World::new("bell", &["--owner", &mira.public_hex()]);
    let (mut m, ..) = named(&w, &mira, "mira");
    m.send(&plan("mira", Who::Friends)).unwrap();
    assert_eq!(room_of(&mut m), "mira");
    let (mut s, ..) = named(&w, &sam, "sam");
    let door = |c: &mut dtnet::Wire, ask| c.send(&C2S::Door { home: "mira".into(), ask }).unwrap();

    // the door stays shut, but there is a bell
    s.send(&C2S::Visit { place: "mira".into() }).unwrap();
    let p = porch(&mut s);
    assert!(!p.open && !p.reads && p.answers && !p.mine);
    door(&mut s, Ask::Ring);
    let mut key = String::new();
    while key.is_empty() {
        if let S2C::Ring { key: k, home, .. } = m.recv().unwrap() {
            assert_eq!(home, "mira");
            key = k;
        }
    }
    assert_eq!(key, sam.public_hex());
    door(&mut s, Ask::Ring);
    news(&mut s, "You rang a moment ago");
    // nobody opens a door that isn't theirs
    door(&mut s, Ask::Answer { key: key.clone(), yes: true });
    door(&mut m, Ask::Answer { key: key.clone(), yes: true });
    assert_eq!(room_of(&mut s), "mira");
    // it was answered, so it can't be again
    door(&mut m, Ask::Answer { key, yes: true });
    news(&mut m, "Nobody is at the door");

    // when nobody is in, what happened waits for them
    drop(m);
    std::thread::sleep(Duration::from_millis(400));
    door(&mut s, Ask::Sign { text: "  nice rug\u{7}  ".into() });
    let p = porch(&mut s);
    assert_eq!((p.book[0].text.trim(), p.book[0].mine, p.answers), ("nice rug", true, false));
    let eve = someone();
    let (mut e, ..) = named(&w, &eve, "eve");
    door(&mut e, Ask::Look);
    // outsiders can write in it, and see only that
    assert!(porch(&mut e).book.is_empty());
    door(&mut e, Ask::Sign { text: "hello?".into() });
    assert_eq!(porch(&mut e).book.len(), 1);
    door(&mut e, Ask::Ring);
    news(&mut e, "Nobody is in");
    door(&mut e, Ask::Remove { id: 1 });
    porch(&mut e);
    let (mut m, ..) = named(&w, &mira, "mira");
    let mut news_of = vec![];
    while news_of.is_empty() {
        if let S2C::Missed { news } = m.recv().unwrap() {
            news_of = news.into_iter().map(|n| n.1).collect();
        }
    }
    assert_eq!(news_of.len(), 3, "{news_of:?}");
    assert!(news_of[2].starts_with("eve#") && news_of[2].ends_with("rang the bell."));
    door(&mut m, Ask::Look);
    let p = porch(&mut m);
    assert_eq!(p.book.len(), 2);
    door(&mut m, Ask::Remove { id: p.book[0].id });
    assert_eq!(porch(&mut m).book.len(), 1);
}

#[test]
fn a_world_to_show() {
    let boss = someone();
    let w = World::new("demo", &["--owner", &boss.public_hex(), "--demo"]);
    // the very first to come is greeted, and not mistaken for the guide
    let (mut c, you, _) = named(&w, &someone(), "new");
    assert!(hear_from(&mut c, "Pip").contains("Hello new"));
    let (mut d, ..) = named(&w, &someone(), "next");
    assert!(hear_from(&mut d, "Pip").contains("Hello next"));
    c.send(&C2S::Visit { place: String::new() }).unwrap();
    hear(&mut c, |m| matches!(m, S2C::Room { players, .. } if players.len() == 3 && players.iter().filter(|p| p.id == you).count() == 1));
    let h = homes(&mut c);
    assert_eq!(h.len(), 6);
    assert!(h.iter().all(|h| h.by == "Dialtone"));
    for (n, piece) in [("arcade", "arcade"), ("office", "todo"), ("library", "bookshelf")] {
        c.send(&C2S::Visit { place: n.into() }).unwrap();
        hear(&mut c, |m| matches!(m, S2C::Room { room, furniture, .. } if room == n && furniture.iter().any(|f| f.kind == piece)));
    }
    // newcomers make their own there, as whatever they like
    c.send(&C2S::HomeSet { plan: proto::homes::Plan { name: "mine".into(), house: true, like: 3, ..Default::default() }, at: None }).unwrap();
    hear(&mut c, |m| matches!(m, S2C::Room { room, furniture, .. } if room == "mine" && furniture.iter().filter(|f| f.kind == "bookshelf").count() == 7));
}

#[test]
fn the_owner_has_more_homes() {
    use proto::homes::Who;
    let (boss, mira) = (someone(), someone());
    let w = World::new("more-homes", &["--owner", &boss.public_hex()]);
    let (mut b, ..) = named(&w, &boss, "boss");
    let (mut m, ..) = named(&w, &mira, "mira");
    let say = |c: &mut dtnet::Wire, t: &str| {
        std::thread::sleep(Duration::from_millis(600));
        c.send(&C2S::Chat { text: t.into() }).unwrap();
    };
    let told = |c: &mut dtnet::Wire, part: &str| hear(c, |m| matches!(m, S2C::Info { text } if text.contains(part)));
    say(&mut b, "/homes");
    for n in ["manor", "shop", "attic"] {
        say(&mut b, "/home new");
        hear(&mut b, |m| matches!(m, S2C::HomePlan { new: true, .. }));
        b.send(&plan(n, Who::Public)).unwrap();
        hear(&mut b, |m| matches!(m, S2C::Room { room, .. } if room == n));
    }
    // the one that is named is changed, and no other
    b.send(&plan("shop", Who::Friends)).unwrap();
    told(&mut b, "Your home shop is changed");
    // inside one it is clear which is meant
    say(&mut b, "/home");
    hear(&mut b, |m| matches!(m, S2C::HomePlan { new: false, plan, .. } if plan.name == "attic"));
    say(&mut b, "/home manor");
    hear(&mut b, |m| matches!(m, S2C::HomePlan { new: false, plan, .. } if plan.name == "manor"));
    b.send(&C2S::Visit { place: String::new() }).unwrap();
    say(&mut b, "/home remove yes");
    told(&mut b, "Go into the one you mean");
    b.send(&C2S::Visit { place: "attic".into() }).unwrap();
    say(&mut b, "/home remove yes");
    told(&mut b, "attic is gone");
    // everyone else has one, whatever they send
    m.send(&plan("cot", Who::Public)).unwrap();
    hear(&mut m, |m| matches!(m, S2C::Room { room, .. } if room == "cot"));
    say(&mut m, "/home new");
    told(&mut m, "Everyone can have one home");
    m.send(&plan("second", Who::Hidden)).unwrap();
    told(&mut m, "Your home cot is changed");
    m.send(&plan("manor", Who::Hidden)).unwrap();
    told(&mut m, "Your home cot is changed");
    b.send(&C2S::Homes).unwrap();
    hear(&mut b, |m| matches!(m, S2C::Homes { homes, more: true, .. } if homes.iter().filter(|h| h.mine).count() == 2 && homes.len() == 3));
    m.send(&C2S::Homes).unwrap();
    hear(&mut m, |m| matches!(m, S2C::Homes { more: false, .. }));
}

/// A world has seasons: anyone may ask which, those who have the sky say which.
#[test]
fn seasons() {
    use proto::sky::{Season, Weather};
    let me = someone();
    let w = World::new("year", &["--owner", &me.public_hex()]);
    let mut a = enter(&w.addr, &me).unwrap();
    hear(&mut a, |m| matches!(m, S2C::Sky { season: Some(_), .. }));
    say(&mut a, "/season winter");
    hear(&mut a, |m| matches!(m, S2C::Info { text } if text.starts_with("It is winter. In season: trout, cod.") && text.contains("half as fast")));
    hear(&mut a, |m| matches!(m, S2C::Sky { season: Some(Season::Winter), .. }));
    // and what falls by itself in winter is snow, never rain
    std::thread::sleep(Duration::from_millis(1200));
    say(&mut a, "/weather auto");
    hear(&mut a, |m| matches!(m, S2C::Info { text } if text.starts_with("The weather:") && !text.contains("rain")));
    // a guest hears of it, and changes nothing
    let mut b = enter(&w.addr, &someone()).unwrap();
    say(&mut b, "/season summer");
    hear(&mut b, |m| matches!(m, S2C::Info { text } if text.starts_with("It is winter.") && text.contains("It stays so here.") && !text.contains("/season spring")));
    std::thread::sleep(Duration::from_millis(1200));
    say(&mut a, "/weather fog");
    std::thread::sleep(Duration::from_millis(1200));
    say(&mut a, "/season real");
    hear(&mut a, |m| matches!(m, S2C::Info { text } if text.starts_with("It is ") && text.contains("rare fish bite twice as often")));
    let _ = Weather::Fog;
}
