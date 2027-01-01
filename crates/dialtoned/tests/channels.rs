//! Channels, the chat page for phones, and what waits for those who are out.

use proto::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct World(Child, PathBuf, String);
impl World {
    fn new(owner: &Identity) -> World {
        // each test its own, below those given to outgoing calls
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let port = loop {
            let n = std::process::id() * 31 + NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let port = 12_000 + (n % 20_000) as u16;
            if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
                break port;
            }
        };
        let dir = std::env::temp_dir().join(format!("dt-chan-{}", nonce()));
        std::fs::create_dir_all(&dir).unwrap();
        let addr = format!("127.0.0.1:{port}");
        let c = Command::new(env!("CARGO_BIN_EXE_dialtoned")).current_dir(&dir).args(["--listen", &addr, "--name", "c", "--no-backups", "--owner", &owner.public_hex()]).stdout(Stdio::null()).spawn().unwrap();
        let t = Instant::now();
        while TcpStream::connect(&addr).is_err() {
            assert!(t.elapsed() < Duration::from_secs(15));
            std::thread::sleep(Duration::from_millis(50));
        }
        World(c, dir, addr)
    }
    /// Stop it, change its file, and start it again.
    fn changed(&mut self, owner: &Identity, f: impl Fn(&mut serde_json::Value)) {
        // stopped in its first moments it has not written anything yet
        let t = Instant::now();
        while !self.1.join("world.json").exists() {
            assert!(t.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = Command::new("kill").arg(self.0.id().to_string()).status();
        let _ = self.0.wait();
        let p = self.1.join("world.json");
        let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        f(&mut v);
        std::fs::write(&p, v.to_string()).unwrap();
        self.0 = Command::new(env!("CARGO_BIN_EXE_dialtoned")).current_dir(&self.1).args(["--listen", &self.2, "--name", "c", "--no-backups", "--owner", &owner.public_hex()]).stdout(Stdio::null()).spawn().unwrap();
        let t = Instant::now();
        while TcpStream::connect(&self.2).is_err() {
            assert!(t.elapsed() < Duration::from_secs(15));
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    fn post(&self, path: &str, body: &str, more: &str) -> TcpStream {
        let mut s = TcpStream::connect(&self.2).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
        write!(s, "POST {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n{more}Content-Length: {}\r\n\r\n{body}", self.2, body.len()).unwrap();
        s
    }
    fn page(&self, path: &str, body: &str) -> String {
        let mut t = String::new();
        self.post(path, body, "").read_to_string(&mut t).unwrap();
        t
    }
}
impl Drop for World {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        let _ = std::fs::remove_dir_all(&self.1);
    }
}
fn someone() -> Identity {
    std::env::set_var("XDG_CONFIG_HOME", std::env::temp_dir().join(format!("dt-chan-config-{}", std::process::id())));
    Identity::load_or_create(&std::env::temp_dir().join(format!("dt-chan-{}.key", nonce()))).unwrap()
}
struct Me(dtnet::Wire);
impl Me {
    fn new(w: &World, who: &Identity, nick: &str, chat: bool) -> Me {
        let mut c = dtnet::dial(&w.2, None, Duration::from_secs(10)).unwrap();
        let me = dtnet::Me { nick: nick.into(), ..Default::default() };
        if chat { dtnet::login_chat(&mut c, &w.2, who, &me) } else { dtnet::login(&mut c, &w.2, who, &me, false) }.unwrap();
        c.stream.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
        Me(c)
    }
    fn send(&mut self, m: C2S) {
        self.0.send(&m).unwrap();
    }
    fn say(&mut self, t: &str) {
        std::thread::sleep(Duration::from_millis(500));
        self.send(C2S::Chat { text: t.into() });
    }
    #[track_caller]
    fn hear<T>(&mut self, f: impl Fn(&S2C) -> Option<T>) -> T {
        let mut said = vec![];
        loop {
            let m = self.0.recv().map_err(|e| format!("{e}; {said:?}")).unwrap();
            if let Some(t) = f(&m) {
                return t;
            }
            if let S2C::Info { text } = m {
                said.push(text);
            }
        }
    }
    #[track_caller]
    fn told(&mut self, part: &str) {
        self.hear(|m| matches!(m, S2C::Info { text } if text.contains(part)).then_some(()));
    }
    #[track_caller]
    fn word(&mut self) -> (String, Word) {
        self.hear(|m| match m { S2C::Word { channel, line } => Some((channel.clone(), line.clone())), _ => None })
    }
    #[track_caller]
    fn list(&mut self) -> Vec<Chan> {
        self.hear(|m| match m { S2C::Channels { list, .. } => Some(list.clone()), _ => None })
    }
}

#[test]
fn channels_and_phones() {
    let (boss, ann) = (someone(), someone());
    let w = World::new(&boss);
    let (mut b, mut a) = (Me::new(&w, &boss, "boss", false), Me::new(&w, &ann, "ann", true));
    assert_eq!(a.list().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["general", "help", "trading"]);
    // they reach everyone, in a room or only in the chat
    a.send(C2S::Say { channel: "general".into(), text: "hello boss".into() });
    let (c, l) = b.word();
    assert_eq!((c.as_str(), l.text.as_str()), ("general", "hello boss"));
    assert!(l.from.starts_with("ann#"));
    a.say("/channel new spam");
    a.told("doesn't allow");
    b.say("/channel new news What is new here");
    b.told("#news is there");
    b.say("/channel write news builder");
    b.told("builder can write there");
    b.say("/channel new secret");
    b.say("/channel read secret helper");
    b.told("helper can see it");
    a.send(C2S::Say { channel: "news".into(), text: "me first".into() });
    a.told("only builder can write");
    a.send(C2S::Say { channel: "secret".into(), text: "what is this".into() });
    a.told("no channel called");
    b.send(C2S::Say { channel: "news".into(), text: "we are open".into() });
    assert_eq!(a.word().1.text, "we are open");
    b.send(C2S::Say { channel: "secret".into(), text: "psst".into() });
    b.send(C2S::Say { channel: "general".into(), text: "ANN, come here".into() });
    // not the secret one
    let (c, l) = a.word();
    assert_eq!(c, "general");
    a.send(C2S::Unsay { channel: "general".into(), n: l.n });
    a.told("only take back what you said");
    a.send(C2S::Channels);
    assert!(a.list().iter().all(|c| c.name != "secret"));
    // while someone is out
    let news = |w: &World, id: &Identity, since: u64| {
        let mut q = dtnet::dial(&w.2, None, Duration::from_secs(5)).unwrap();
        dtnet::login(&mut q, &w.2, id, &dtnet::Me { nick: "ann".into(), ..Default::default() }, true).unwrap();
        q.send(&C2S::News { since }).unwrap();
        q.recv().unwrap()
    };
    let S2C::News { inside, named, .. } = news(&w, &ann, 0) else { panic!() };
    assert!(inside && named.len() == 1 && named[0].1.text == "ANN, come here", "{named:?}");
    let S2C::News { named, .. } = news(&w, &ann, now() + 5) else { panic!() };
    assert!(named.is_empty());

    // the page for phones is off until the owner wants it
    let secret = "0123456789abcdef0123456789abcdef";
    let ask = |m: &str| format!("{{\"s\":\"{secret}\",\"nick\":\"tom\"{m}}}");
    assert!(w.page("/listen", &ask("")).starts_with("HTTP/1.1 404"));
    a.say("/phones on");
    a.told("Only the world's owner");
    b.say("/phones on");
    b.told("Anyone can chat");
    let mut t = String::new();
    let mut s = TcpStream::connect(&w.2).unwrap();
    s.write_all(b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").unwrap();
    s.read_to_string(&mut t).unwrap();
    assert!(t.contains("Dialtone chat") && t.contains("Content-Security-Policy"));
    // two on one line, as browsers do
    let mut s = TcpStream::connect(&w.2).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    s.write_all(b"GET /a HTTP/1.1\r\nHost: x\r\n\r\nGET /b HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").unwrap();
    t.clear();
    s.read_to_string(&mut t).unwrap();
    assert_eq!(t.matches("HTTP/1.1 404").count(), 2);
    assert!(w.post("/listen", &ask(""), "Origin: http://elsewhere.example\r\n").bytes().take(12).map(|b| b.unwrap() as char).collect::<String>().ends_with("403"));
    let mut p = BufReader::new(w.post("/listen", &ask(""), "")).lines().map(|l| l.unwrap());
    let mut next = |t: &str| p.find(|l| l.contains(t)).unwrap();
    assert!(next("\"You\"").contains("tom#"));
    next("\"Channels\"");
    b.hear(|m| matches!(m, S2C::Join { player } if player.phone && player.away).then_some(()));
    assert!(w.page("/say", &ask(",\"m\":{\"t\":\"Say\",\"channel\":\"general\",\"text\":\"from the bus\"}")).ends_with("ok"));
    let (_, l) = a.word();
    assert!(l.text == "from the bus" && l.from.ends_with(" (phone)"), "{l:?}");
    next("from the bus");
    // nothing but talk
    for m in ["{\"t\":\"Chat\",\"text\":\" /who\"}", "{\"t\":\"SetTile\",\"x\":1,\"y\":1,\"tile\":1}"] {
        assert!(w.page("/say", &ask(&format!(",\"m\":{m}"))).starts_with("HTTP/1.1 403"));
    }
    assert!(w.page("/link", &ask(",\"code\":\"1234567890\"")).starts_with("HTTP/1.1 403"));
    // linked, it speaks for its owner, and may write where they may
    b.say("/phone");
    let code = b.hear(|m| match m { S2C::PhoneCode { code } => Some(code.clone()), _ => None });
    assert!(w.page("/link", &ask(&format!(",\"code\":\"{code}\""))).ends_with("ok"));
    assert!(w.page("/link", &ask(&format!(",\"code\":\"{code}\""))).starts_with("HTTP/1.1 403"));
    let mut p = BufReader::new(w.post("/listen", &ask(""), "")).lines().map(|l| l.unwrap());
    let mut next = |t: &str| p.find(|l| l.contains(t)).unwrap();
    assert!(next("\"You\"").contains(&format!("boss#{}", tag(&boss.public_hex()))));
    assert!(w.page("/say", &ask(",\"m\":{\"t\":\"Say\",\"channel\":\"news\",\"text\":\"still me\"}")).ends_with("ok"));
    assert_eq!(a.hear(|m| match m { S2C::Word { line, .. } if line.text == "still me" => Some(line.key.clone()), _ => None }), boss.public_hex());
    assert!(w.page("/say", &ask(",\"m\":{\"t\":\"Chat\",\"text\":\"/phones off\"}")).starts_with("HTTP/1.1 403"));
    b.say("/phones off");
    assert!(p.find(|l| l.contains("never")).is_none());
}

#[test]
fn big_screens() {
    use proto::cast::{Ask, Reply};
    let (boss, ann) = (someone(), someone());
    let w = World::new(&boss);
    let (mut b, mut a) = (Me::new(&w, &boss, "boss", false), Me::new(&w, &ann, "ann", false));
    b.send(C2S::Paint { spots: (500..505).map(|x| (x, 500)).collect(), tile: T_FLOOR });
    b.send(C2S::Place { kind: "bigscreen".into(), x: 500, y: 500, flip: false });
    let piece = b.hear(|m| match m { S2C::Placed { piece } => Some(piece.id), _ => None });
    let pass = |m: &mut Me| {
        m.send(C2S::Screen { piece });
        m.hear(|m| match m { S2C::Screen { pass, .. } => Some(pass.clone()), _ => None })
    };
    let (pb, pa) = (pass(&mut b), pass(&mut a));
    let line = |id: &Identity| {
        let mut q = dtnet::dial(&w.2, None, Duration::from_secs(5)).unwrap();
        dtnet::login_sync(&mut q, &w.2, id, &dtnet::Me { nick: "x".into(), ..Default::default() }).unwrap();
        q
    };
    let ask = |q: &mut dtnet::Wire, ask: Ask| {
        q.send(&C2S::Cast { ask }).unwrap();
        let S2C::Cast { reply } = q.recv().unwrap() else { panic!() };
        reply
    };
    let no = |r: Reply, part: &str| assert!(matches!(&r, Reply::No { why } if why.contains(part)), "{r:?}");
    let (mut qb, mut qa) = (line(&boss), line(&ann));
    let show = |pass: &str, fresh: bool, tiles: Vec<(u16, String)>| Ask::Show { pass: pass.into(), w: 320, h: 90, fresh, tiles };
    // somebody else's pass is worth nothing
    no(ask(&mut qa, show(&pb, true, vec![])), "no longer where");
    no(ask(&mut qa, show(&pa, true, vec![])), "Only those who build");
    no(ask(&mut qa, Ask::Open { pass: pa.clone(), on: true }), "Only those who build");
    no(ask(&mut qb, show(&pb, true, vec![(2, "00".into())])), "doesn't fit");
    no(ask(&mut qb, show(&pb, false, vec![])), "stopped");
    assert!(matches!(ask(&mut qb, show(&pb, true, vec![(0, "aa".into()), (1, "bb".into())])), Reply::Shown { watch: 0 }));
    let by = a.hear(|m| match m { S2C::Showing { list } if !list.is_empty() => Some(list[0].1.clone()), _ => None });
    assert!(by.starts_with("x#"), "{by}");
    let watch = |q: &mut dtnet::Wire, id: u64, after: u64| match ask(q, Ask::Watch { pass: pa.clone(), id, after }) { Reply::Now { by, id, upto, tiles, .. } => (by, id, upto, tiles), r => panic!("{r:?}") };
    let (_, id, upto, t) = watch(&mut qa, u64::MAX, 0);
    assert_eq!(t, [(0, "aa".to_string()), (1, "bb".into())]);
    assert!(matches!(ask(&mut qb, show(&pb, false, vec![(1, "cc".into())])), Reply::Shown { watch: 1 }));
    // only what is new
    let (_, _, upto, t) = watch(&mut qa, id, upto);
    assert_eq!(t, [(1, "cc".to_string())]);
    assert!(watch(&mut qa, id, upto).3.is_empty());
    no(ask(&mut qa, Ask::Open { pass: pa.clone(), on: true }), "Only those who build");
    assert!(matches!(ask(&mut qb, Ask::Open { pass: pb.clone(), on: true }), Reply::Done));
    no(ask(&mut qa, show(&pa, true, vec![])), "Wait until that ends");
    // it ends when the one who shows it goes
    drop(b);
    let gone = a.hear(|m| match m { S2C::Showing { list } => Some(list.is_empty()), _ => None });
    assert!(gone);
    assert!(watch(&mut qa, id, upto).0.is_none());
    assert!(matches!(ask(&mut qa, show(&pa, true, vec![(0, "dd".into())])), Reply::Shown { .. }));
    a.say("/home");
}

#[test]
fn clubs() {
    let (boss, ann, tom, eve) = (someone(), someone(), someone(), someone());
    let w = World::new(&boss);
    let (mut b, mut a) = (Me::new(&w, &boss, "boss", false), Me::new(&w, &ann, "ann", false));
    let (mut t, mut e) = (Me::new(&w, &tom, "tom", true), Me::new(&w, &eve, "eve", false));
    let cards = |m: &mut Me| {
        m.send(C2S::Clubs);
        m.hear(|m| match m { S2C::Clubs { list, .. } => Some(list.clone()), _ => None })
    };
    let has = |m: &mut Me| {
        m.send(C2S::Channels);
        m.hear(|m| match m { S2C::Channels { list, .. } => Some(list.iter().any(|c| c.name == "owls")), _ => None })
    };
    // starting one, and the names it can't have
    a.say("/club new general");
    a.told("already something called");
    a.say("/club new Owls Out at night");
    a.told("you lead it");
    e.say("/club new owls");
    e.told("already something called");
    assert!(cards(&mut e)[0].people.is_empty() && cards(&mut e)[0].shelf.is_none());
    // by asking, and by being asked; the owner sees no more than others
    assert!(has(&mut a) && !has(&mut b) && !has(&mut t));
    t.say("/club join owls");
    t.told("You asked");
    a.told("tom#");
    t.say("/club accept owls tom");
    t.told("Only officers");
    a.say("/club accept tom");
    a.told("is in owls now");
    t.told("You are in owls now");
    assert!(has(&mut t));
    e.send(C2S::Say { channel: "owls".into(), text: "let me in".into() });
    e.told("no channel called");
    t.send(C2S::Say { channel: "owls".into(), text: "hoo".into() });
    let (c, l) = a.word();
    assert_eq!((c.as_str(), l.text.as_str()), ("owls", "hoo"));
    b.send(C2S::Read { channel: "owls".into() });
    b.say("/channel remove owls");
    b.told("belongs to the club");
    // its home: only made by builders, open to its people and to no others
    a.say("/club home");
    a.told("Builders can make a home here");
    b.say("/builder ann");
    b.told("ann");
    a.say("/club home");
    a.told("This is the home of owls");
    e.say("/go owls");
    e.told("only open to people");
    a.say("/club invite eve");
    e.told("invites you");
    e.say("/club join owls");
    e.told("You are in owls now");
    e.say("/go owls");
    // every member builds there
    assert!(e.hear(|m| match m { S2C::Room { room, can_build, .. } if room == "owls" => Some(*can_build), _ => None }));
    let card = cards(&mut e).remove(0);
    assert!(card.home.as_deref() == Some("owls") && card.people.len() == 3 && card.mine == 1, "{card:?}");
    e.send(C2S::SetTile { x: 2, y: 2, tile: 2 });
    a.hear(|m| matches!(m, S2C::Tile { x: 2, y: 2, .. }).then_some(()));
    assert!(card.shelf.is_some());
    // the leader can have a home of her own beside it
    a.say("/home new");
    a.hear(|m| matches!(m, S2C::HomePlan { new: true, .. }).then_some(()));
    // out again: no channel, no home, no building
    e.say("/club remove owls tom");
    e.told("Only officers");
    a.say("/club officer eve");
    a.told("is an officer");
    e.say("/club remove owls ann");
    e.told("isn't below you");
    a.say("/club member eve");
    a.told("is a member");
    a.say("/club remove eve");
    a.told("no longer in owls");
    e.told("no longer in owls");
    assert!(!has(&mut e));
    e.say("/go owls");
    e.told("only open to people");
    // handing it over, and the end
    a.say("/club leave owls");
    a.told("You lead owls");
    a.say("/club leader tom");
    a.told("leads owls now");
    a.say("/home remove");
    a.told("no home here yet");
    t.say("/club close owls");
    t.told("for good");
    t.say("/club close owls yes");
    t.told("owls is closed");
    a.told("has been closed");
    assert!(cards(&mut a).is_empty() && !has(&mut a));
    b.say("/club start ranks");
    b.told("Only ranks");
    e.say("/club new more");
    e.told("doesn't allow");
}

#[test]
fn marks_emotes_coins_and_the_day() {
    use proto::furniture::{FurnDef, Kind, Made};
    use proto::shop::{Ask, News};
    let (boss, ann) = (someone(), someone());
    let mut w = World::new(&boss);
    w.changed(&boss, |v| {
        v["purses"][ann.public_hex()] = serde_json::json!({ "coins": 50 });
        // yesterday, for the letter
        v["day"] = serde_json::json!({ "day": 20_000, "came": { ann.public_hex(): ["ann#1", true] }, "wrong": { "It rained in": 2 } });
    });
    let (mut b, mut a) = (Me::new(&w, &boss, "boss", false), Me::new(&w, &ann, "ann", false));
    // yesterday is told in a letter, which nobody else can read
    let letter = |c: &mut Me, who: &Identity| c.hear(|m| if let S2C::Mail { mails } = m { mails.iter().find_map(|l| pm_open(who, &l.from_key, &l.data)).map(|l| l.1) } else { None });
    let t = letter(&mut b, &boss);
    assert!(t.contains("For the first time: ann#1") && t.contains("It rained in (2 times)") && !t.contains("late"), "{t}");
    let purse = |m: &S2C| if let S2C::Shop { news: News::Purse { coins } } = m { Some(*coins) } else { None };
    assert_eq!(a.hear(purse), 50);

    // under what somebody said
    a.send(C2S::Say { channel: "general".into(), text: "look at this".into() });
    let n = b.word().1.n;
    let marked = |m: &S2C| if let S2C::Marked { marks, .. } = m { Some(marks.iter().map(|m| (m.0, m.1.len())).collect::<Vec<_>>()) } else { None };
    b.send(C2S::Mark { channel: "general".into(), n, what: 2 });
    assert_eq!(a.hear(marked), [(2, 1)]);
    a.send(C2S::Mark { channel: "general".into(), n, what: 2 });
    a.send(C2S::Mark { channel: "general".into(), n, what: 3 });
    a.send(C2S::Mark { channel: "general".into(), n, what: 99 });
    b.hear(marked);
    assert_eq!((b.hear(marked), b.hear(marked)), (vec![(2, 2)], vec![(2, 2), (3, 1)]));
    // the same again takes it back
    a.send(C2S::Mark { channel: "general".into(), n, what: 3 });
    assert_eq!(b.hear(marked), [(2, 2)]);
    a.send(C2S::Read { channel: "general".into() });
    a.hear(|m| if let S2C::Heard { lines, .. } = m { assert_eq!(lines[0].marks[0].1.len(), 2); Some(()) } else { None });

    // what lasts is seen by those who come later, until one walks
    let pose = |m: &S2C| if let S2C::Emote { what, .. } = m { Some(*what) } else { None };
    b.send(C2S::Emote { what: 3 });
    assert_eq!(a.hear(pose), 3);
    b.send(C2S::Emote { what: 200 });
    let late = {
        let mut c = dtnet::dial(&w.2, None, Duration::from_secs(10)).unwrap();
        let who = someone();
        let S2C::Welcome { players, .. } = dtnet::login(&mut c, &w.2, &who, &dtnet::Me { nick: "late".into(), ..Default::default() }, false).unwrap() else { panic!() };
        players
    };
    assert_eq!(late.iter().find(|p| p.name.starts_with("boss")).unwrap().pose, 3);

    // something that costs has to be bought
    let made = Made { def: FurnDef { name: "Gold chair".into(), w: 1, h: 1, up: 0, is: Kind::Seat }, pixels: "ffcc00".repeat(256) };
    let kind = made.id();
    b.send(C2S::Upload { made: made.clone() });
    b.hear(|m| matches!(m, S2C::Uploaded { .. }).then_some(()));
    b.send(C2S::Shop { ask: Ask::Price { kind: kind.clone(), coins: 30 } });
    b.told("costs 30 coins");
    a.send(C2S::Shop { ask: Ask::Price { kind: kind.clone(), coins: 0 } });
    a.told("Only whoever made it");
    b.say("/admin ann");
    a.told("");
    // on the paved square, where nothing grows
    let (x, y) = late.iter().find(|p| p.name.starts_with("boss")).map(|p| (p.x + 3, p.y)).unwrap();
    a.send(C2S::Place { kind: kind.clone(), x, y, flip: false });
    a.told("for sale here");
    a.send(C2S::Upload { made: Made { def: FurnDef { name: "Mine now".into(), ..made.def.clone() }, ..made.clone() } });
    a.told("looks just like it");
    a.send(C2S::Shop { ask: Ask::Buy { kind: kind.clone() } });
    assert_eq!(a.hear(purse), 20);
    b.told("bought your Gold chair for 30 coins");
    a.send(C2S::Shop { ask: Ask::Buy { kind: kind.clone() } });
    a.told("already");
    a.send(C2S::Place { kind: kind.clone(), x, y, flip: false });
    a.hear(|m| if let S2C::Placed { piece } = m { (piece.kind == kind).then_some(()) } else { None });
    b.send(C2S::Discard { kind: kind.clone() });
    a.hear(|m| matches!(m, S2C::Discarded { .. }).then_some(()));

    // coins from hand to hand, and never more than there are
    let you = late.iter().find(|p| p.name.starts_with("boss")).unwrap().id;
    a.send(C2S::Shop { ask: Ask::Pay { to: you, coins: 21 } });
    a.told("You have 20 coins");
    a.send(C2S::Shop { ask: Ask::Pay { to: you, coins: 5 } });
    assert_eq!(a.hear(purse), 15);
    b.told("gave you 5 coins");
    // the owner hands them out, also to whoever is out, and nobody else does
    a.say("/coins");
    a.told("You have 15 coins");
    a.say("/coins give ann 500");
    a.told("Only the world's owner");
    b.say("/coins give ann 500");
    assert_eq!(a.hear(purse), 515);
    a.told("The owner gave you 500 coins");
    b.told("That makes 515");
    b.say("/coins take ann 5000");
    assert_eq!(a.hear(purse), 0);
    a.told("took 515 coins");
    // so much writing at once is held back
    std::thread::sleep(Duration::from_secs(4));
    b.say("/coins give everyone 15");
    assert_eq!(a.hear(purse), 15);
    b.told("everyone here (1)");
    b.say("/coins ann");
    b.told("has 15 coins");
    b.say("/coins give ann -3");
    b.told("Usage");
    b.say("/coins give nobodyatall 3");
    b.told("Nobody");
    a.send(C2S::Shop { ask: Ask::Sell { what: 0, n: 1000 } });
    a.told("none of those left");

    // the same for today
    b.say("/daily now");
    let t = letter(&mut b, &boss);
    assert!(t.contains("New furniture: Gold chair by boss") && t.contains("1 piece") && t.contains("made ann"), "{t}");
    a.say("/daily now");
    a.told("Only the world's owner");
    // to someone who is out
    drop(a);
    std::thread::sleep(Duration::from_secs(1));
    b.say("/coins give ann 5");
    b.told("That makes 20");
    Me::new(&w, &ann, "ann", false).told("While you were out: The owner gave you 5 coins");
}

#[test]
fn trades_wear_rides_and_contests() {
    use proto::shop::{Ask, News};
    use proto::trade;
    let (boss, ann) = (someone(), someone());
    let mut w = World::new(&boss);
    w.changed(&boss, |v| {
        v["purses"][ann.public_hex()] = serde_json::json!({ "coins": 500 });
        v["purses"][boss.public_hex()] = serde_json::json!({ "coins": 40 });
    });
    let (mut b, mut a) = (Me::new(&w, &boss, "boss", false), Me::new(&w, &ann, "ann", false));
    let purse = |m: &S2C| if let S2C::Shop { news: News::Purse { coins } } = m { Some(*coins) } else { None };
    let table = |m: &S2C| if let S2C::Trade { news: trade::News::Table { rev, mine, theirs, .. } } = m { Some((*rev, mine.clone(), theirs.clone())) } else { None };
    let over = |m: &S2C| if let S2C::Trade { news: trade::News::Over { done, .. } } = m { Some(*done) } else { None };
    let put = |coins: u32| C2S::Trade { ask: trade::Ask::Put { coins, finds: vec![(0, 5)], items: vec![] } };

    // one asks, the other says yes, and then there is a table
    a.say("/trade boss");
    b.told("would like to trade");
    b.say("/trade ann");
    assert_eq!((a.hear(table).0, b.hear(table).0), (1, 1));
    // never more than one has, and nothing one hasn't
    a.send(put(9_999));
    let (_, mine, _) = a.hear(table);
    assert_eq!((mine.coins, mine.finds.len()), (500, 0));
    a.send(put(120));
    b.send(put(10));
    let rev = loop {
        let (rev, mine, theirs) = a.hear(table);
        if (mine.coins, theirs.coins) == (120, 10) {
            break rev;
        }
    };
    // yes to an older table is no yes
    a.send(C2S::Trade { ask: trade::Ask::Agree { rev: rev - 1 } });
    a.send(C2S::Trade { ask: trade::Ask::Agree { rev } });
    b.send(C2S::Trade { ask: trade::Ask::Agree { rev } });
    assert!(a.hear(over) && b.hear(over));
    a.send(C2S::Shop { ask: Ask::Purse });
    b.send(C2S::Shop { ask: Ask::Purse });
    assert_eq!((a.hear(purse), b.hear(purse)), (390, 150));
    // whoever walks off ends it
    a.say("/trade boss");
    b.say("/trade ann");
    a.hear(table);
    a.send(C2S::Trade { ask: trade::Ask::Leave });
    assert!(!a.hear(over) && !b.hear(over));

    // what costs coins is not worn before it is bought; the owner has it all
    // one hears one's own too
    let sees = |c: &mut Me, fancy: u8, outfit: u8| c.hear(|m| matches!(m, S2C::Look { look, .. } if (look.fancy, look.outfit) == (fancy, outfit)).then_some(()));
    let wear = |fancy: u8, outfit: u8| C2S::SetLook { look: Look { fancy, outfit, ..Look::default() }, sprite: None };
    std::thread::sleep(Duration::from_secs(3));
    a.send(wear(1, 2));
    sees(&mut b, 0, 0);
    a.say("/buy crown");
    a.told("crown is yours");
    a.send(wear(1, 2));
    sees(&mut b, 1, 0);
    b.send(wear(2, 3));
    sees(&mut a, 2, 3);
    // the owner says what things cost, and how many there are
    b.say("/price armour 0");
    b.told("is free now");
    a.send(wear(1, 2));
    sees(&mut b, 1, 2);
    b.say("/price armour 900");
    sees(&mut b, 1, 0);
    a.say("/price armour 1");
    a.told("Only the world's owner");
    b.say("/price bike 50 1");
    b.told("only 1 can be had");
    a.send(C2S::Ride { on: true });
    a.told("A bike costs 50 coins");
    a.say("/buy bike");
    a.told("G gets on");
    a.send(C2S::Shop { ask: Ask::Purse });
    assert_eq!(a.hear(purse), 390 - 200 - 50);
    a.send(C2S::Ride { on: true });
    assert!(b.hear(|m| if let S2C::Ride { on, .. } = m { Some(*on) } else { None }));
    let late = someone();
    let mut l = Me::new(&w, &late, "late", false);
    l.say("/buy bike");
    l.told("sold out");
    // furniture that comes with Dialtone can cost something too
    let (kind, name) = (proto::furniture::BUILTIN[0].0, proto::furniture::BUILTIN[0].1);
    std::thread::sleep(Duration::from_secs(3));
    b.say(&format!("/price {name} 30"));
    b.told("costs 30 coins now");
    l.send(C2S::Shop { ask: Ask::Goods { piece: None } });
    let g = l.hear(|m| if let S2C::Shop { news: News::Goods { goods, .. } } = m { goods.iter().find(|g| g.kind == kind).cloned() } else { None });
    assert_eq!((g.price, g.have, g.mine), (30, false, false));

    // a contest is announced to everyone, and can be called off
    let contest = |m: &S2C| if let S2C::Contest { now } = m { Some(now.clone()) } else { None };
    a.say("/contest fish 5 100");
    a.told("Only the world's owner");
    b.say("/contest fish 5 100");
    a.told("A fishing contest!");
    let now = a.hear(contest).unwrap();
    assert_eq!((now.kind, now.prize, now.going, now.left > 290), (proto::contest::Kind::Fish, 100, true, true));
    b.say("/contest stop");
    a.told("called off");
    assert!(a.hear(contest).is_none());
    std::thread::sleep(Duration::from_secs(3));
    b.say("/contest race 60");
    b.told("The flag is here");
    b.say("/contest go");
    b.told("Start further");
    b.say("/contest stop");
    a.say("/top");
    a.told("Most coins: boss");
}

#[test]
fn cooking_the_museum_auctions_presents_and_badges() {
    use proto::field::{Act, News as Field};
    use proto::shop::{Ask, News};
    let (boss, ann) = (someone(), someone());
    let mut w = World::new(&boss);
    let dir = w.1.clone();
    w.changed(&boss, |v| {
        // boss has a perch, two minnows, a tomato and a fossil; ann nothing
        std::fs::write(dir.join("world.field"), serde_json::json!({ "plants": [], "books": { boss.public_hex(): { "1": [2, 2, 40], "0": [2, 2, 9], "26": [1, 1, 0], "17": [1, 1, 0] } }, "dug": [], "day": 0 }).to_string()).unwrap();
        v["purses"][ann.public_hex()] = serde_json::json!({ "coins": 300 });
        let r = v["rooms"].as_object_mut().unwrap().values_mut().next().unwrap();
        let (cx, cy) = (r["w"].as_i64().unwrap() / 2, r["h"].as_i64().unwrap() / 2);
        let mut stove = r["furniture"][0].clone();
        stove["id"] = serde_json::json!(90_001);
        stove["kind"] = serde_json::json!("stove");
        stove["x"] = serde_json::json!(cx + 1);
        stove["y"] = serde_json::json!(cy);
        r["furniture"].as_array_mut().unwrap().push(stove);
    });
    let (mut b, mut a) = (Me::new(&w, &boss, "boss", false), Me::new(&w, &ann, "ann", false));
    let book = |c: &mut Me| { c.send(C2S::Field { act: Act::Book }); c.hear(|m| if let S2C::Field { news: Field::Book { finds } } = m { Some(finds.iter().map(|f| (f.what, f.n)).collect::<Vec<_>>()) } else { None }) };
    let purse = |c: &mut Me| { c.send(C2S::Shop { ask: Ask::Purse }); c.hear(|m| if let S2C::Shop { news: News::Purse { coins } } = m { Some(*coins) } else { None }) };

    // a meal takes what it takes, beside a stove
    b.send(C2S::Field { act: Act::Cook { meal: 39 } });
    b.told("Fish pie takes 1 x cod");
    b.send(C2S::Field { act: Act::Cook { meal: 37 } });
    b.told("You cooked: Fish soup");
    b.told("You earned a badge: Cook");
    assert_eq!(book(&mut b), [(0, 0), (1, 2), (17, 1), (26, 0), (37, 1)]);

    // the museum takes the first of a kind, once, and thanks for it
    b.send(C2S::Shop { ask: Ask::Donate { what: 17 } });
    a.told("gave the museum its fossil");
    b.send(C2S::Shop { ask: Ask::Donate { what: 37 } });
    b.told("what swims and what is dug up");
    b.send(C2S::Shop { ask: Ask::Donate { what: 1 } });
    b.send(C2S::Shop { ask: Ask::Donate { what: 1 } });
    b.told("has a perch already, from boss");
    b.send(C2S::Shop { ask: Ask::Museum });
    assert_eq!(b.hear(|m| if let S2C::Shop { news: News::Museum { has } } = m { Some(has.iter().map(|h| h.0).collect::<Vec<_>>()) } else { None }), [1, 17]);
    let had = purse(&mut b);
    assert!(had > 0);

    // an item goes up for auction; bids are held, and given back to whoever is outbid
    std::thread::sleep(Duration::from_secs(4));
    b.send(C2S::Field { act: Act::Take { what: 1 } });
    let item = b.hear(|m| if let S2C::Grant { item } = m { Some(item.clone()) } else { None });
    b.send(C2S::Shop { ask: Ask::Auction { item: item.clone(), least: 20, hours: 1 } });
    a.told("up for auction, from 20 coins");
    b.send(C2S::Shop { ask: Ask::Auction { item: item.clone(), least: 20, hours: 1 } });
    b.told("Only things from this world, that are yours");
    let lots = |m: &S2C| if let S2C::Shop { news: News::Lots { lots } } = m { Some(lots.clone()) } else { None };
    a.send(C2S::Shop { ask: Ask::Auctions });
    let lot = a.hear(lots)[0].clone();
    assert_eq!((lot.bid, lot.mine, proto::shop::next_bid(&lot)), (20, false, 20));
    a.send(C2S::Shop { ask: Ask::Bid { lot: lot.id, coins: 10 } });
    a.told("The next bid is 20 coins or more");
    a.send(C2S::Shop { ask: Ask::Bid { lot: lot.id, coins: 50 } });
    a.told("You bid 50 coins");
    b.send(C2S::Shop { ask: Ask::Bid { lot: lot.id, coins: 90 } });
    b.told("That one is yours");
    assert_eq!(purse(&mut a), 250);
    // raising one's own bid only costs the difference
    a.send(C2S::Shop { ask: Ask::Bid { lot: lot.id, coins: 280 } });
    a.told("You bid 280 coins");
    assert_eq!(purse(&mut a), 20);

    // a present waits for whoever is out, and is opened when they like
    std::thread::sleep(Duration::from_secs(4));
    drop(a);
    std::thread::sleep(Duration::from_secs(1));
    b.say("/gift ann 7 for the road");
    b.told("is wrapped: 7 coins. It waits until they come.");
    b.told("You earned a badge: Generous");
    b.say("/gift boss 7");
    b.told("for someone else");
    let mut a = Me::new(&w, &ann, "ann", false);
    assert_eq!(a.hear(|m| if let S2C::Shop { news: News::Presents { n, from } } = m { Some((*n, from.clone())) } else { None }).0, 1);
    a.send(C2S::Shop { ask: Ask::Open });
    let (what, note) = a.hear(|m| if let S2C::Shop { news: News::Opened { what, note, .. } } = m { Some((what.clone(), note.clone())) } else { None });
    assert_eq!((what.as_str(), note.as_str()), ("7 coins", "for the road"));
    assert_eq!(purse(&mut a), 27);
    a.send(C2S::Shop { ask: Ask::Open });
    // badges are seen by others, and kept
    b.say("/badges");
    b.told("Your badges, 3 of 14");
    let seen = std::cell::Cell::new((0, 0));
    w.changed(&boss, |v| seen.set((v["badges"][boss.public_hex()].as_array().unwrap().len(), v["lots"][0]["best"][2].as_u64().unwrap())));
    assert_eq!(seen.get(), (3, 280));
}
