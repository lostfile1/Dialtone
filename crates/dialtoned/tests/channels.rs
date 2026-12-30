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
    let mut pass = |m: &mut Me| {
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
