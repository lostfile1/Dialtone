//! Storage, with a real world and real people.

use dtnet::store::*;
use proto::*;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct World {
    child: Child,
    dir: PathBuf,
    addr: String,
}
impl World {
    fn start(dir: &std::path::Path, port: u16, owner: &str) -> Child {
        let c = Command::new(env!("CARGO_BIN_EXE_dialtoned")).current_dir(dir).args(["--listen", &format!("127.0.0.1:{port}"), "--name", "Keep", "--no-backups", "--owner", owner]).stdout(Stdio::null()).spawn().unwrap();
        for _ in 0..200 {
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return c;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("no answer");
    }
}
impl Drop for World {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Someone, who can be in two places at once.
fn someone() -> (Identity, Identity) {
    let p = std::env::temp_dir().join(format!("dt-keep-{}.key", nonce()));
    let two = (Identity::load_or_create(&p).unwrap(), Identity::load_or_create(&p).unwrap());
    let _ = std::fs::remove_file(p);
    two
}
#[track_caller]
fn command(addr: &str, id: Identity, text: &str) {
    let mut w = dtnet::dial(addr, None, Duration::from_secs(5)).unwrap();
    dtnet::login(&mut w, addr, &id, &dtnet::Me { nick: "boss".into(), ..Default::default() }, false).unwrap();
    w.send(&C2S::Chat { text: text.into() }).unwrap();
    let mut said = vec![];
    for _ in 0..200 {
        if let S2C::Info { text } = w.recv().map_err(|e| format!("{e} {said:?}")).unwrap() {
            said.push(text.clone());
            if text.contains("now") || text.contains("no longer") {
                return;
            }
        }
    }
    panic!("never said it was done");
}
fn enter(addr: &str, id: Identity) -> dtnet::Wire {
    let mut w = dtnet::dial(addr, None, Duration::from_secs(5)).unwrap();
    dtnet::login(&mut w, addr, &id, &dtnet::Me { nick: "guest".into(), ..Default::default() }, false).unwrap();
    w
}
fn hear<T>(w: &mut dtnet::Wire, f: impl Fn(S2C) -> Option<T>) -> T {
    for _ in 0..300 {
        if let Some(t) = f(w.recv().unwrap()) {
            return t;
        }
    }
    panic!("never came");
}
fn m2(s: &mut Store) -> Vec<Kept> {
    s.shelf().ok().unwrap().mine
}
fn e2(s: &mut Store, name: &str) -> Kept {
    s.shelf().ok().unwrap().given.into_iter().find(|k| k.meta.name == name).unwrap()
}
fn not<T>(r: Result<T, Fail>) -> String {
    match r { Err(e) => e.words(), Ok(_) => panic!("that should not have worked") }
}

#[test]
fn keeping_and_sharing() {
    let base = std::env::temp_dir().join(format!("dt-keep-{}", nonce()));
    std::env::set_var("XDG_CONFIG_HOME", base.join("config"));
    let dir = base.join("srv");
    std::fs::create_dir_all(&dir).unwrap();
    let port = (0..).map(|i| 12_000 + ((std::process::id() * 41 + i) % 20_000) as u16).find(|p| std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok()).unwrap();
    let boss = base.join("boss.key");
    let owner = Identity::load_or_create(&boss).unwrap().public_hex();
    let mut w = World { child: World::start(&dir, port, &owner), dir: base.clone(), addr: format!("127.0.0.1:{port}") };
    let ((me, me_too), (ann, _), (eve, eve_too)) = (someone(), someone(), someone());
    let ann_key = ann.public_hex();
    let me_key = me.public_hex();
    let open = |id: Identity| Store::open_as(&w.addr, id).unwrap();
    let mut m = open(me);

    // a file longer than a few parts, that is nothing like itself elsewhere
    let data: Vec<u8> = (0..3_000_017u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    let file = base.join("a.bin");
    std::fs::write(&file, &data).unwrap();
    let say = &mut |_| true;

    // nobody without a rank can, until the owner says so
    assert!(!m.shelf().ok().unwrap().room.may);
    assert!(not(m.put(&[], &file, "a.bin", None, say)).contains("hasn't given you"));
    command(&w.addr, Identity::load_or_create(&boss).unwrap(), "/storage all");
    m.put(&[], &file, "Secret/Trip/a.bin", None, say).ok().unwrap();
    let s = m.shelf().ok().unwrap();
    assert!(s.room.may && s.room.used == proto::store::locked(data.len() as u64) && s.mine.len() == 1 && s.mine[0].whole());

    // the server has nothing of it that can be read
    let on_disk = std::fs::read(dir.join("world.storage").join(&me_key).join(&s.mine[0].meta.id)).unwrap();
    assert!(!on_disk.windows(32).any(|x| x == &data[..32]));
    let list = std::fs::read_to_string(dir.join("world.storage").join(&me_key).join("list.json")).unwrap();
    assert!(!list.contains("Trip") && !list.contains(&s.mine[0].meta.key));

    let out = base.join("out");
    let fetch = |st: &mut Store, k: &Kept| -> Result<Vec<u8>, Fail> {
        let mut f = std::fs::OpenOptions::new().create(true).write(true).truncate(true).open(&out).unwrap();
        st.get(k, &mut f, &mut |_| true)?;
        Ok(std::fs::read(&out).unwrap())
    };
    assert!(fetch(&mut m, &s.mine[0]).ok().unwrap() == data);

    // others see nothing, and can't have it by asking for it
    let (mut a, mut e) = (open(ann), open(eve));
    assert!(a.shelf().ok().unwrap().given.is_empty() && a.shelf().ok().unwrap().everyone.is_empty());
    assert!(not(fetch(&mut e, &s.mine[0])).contains("gone"));

    // a folder for Ann: she sees it from there on, and what comes later too
    m.share("Secret/Trip", true, &[(ann_key.clone(), "Ann".into())]).ok().unwrap();
    let s = m.shelf().ok().unwrap();
    std::fs::write(base.join("b.txt"), "").unwrap();
    m.put(&s.mine, &base.join("b.txt"), "Secret/Trip/b.txt", None, say).ok().unwrap();
    let hers = a.shelf().ok().unwrap().given;
    let mut names: Vec<&str> = hers.iter().map(|k| k.meta.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["Trip", "Trip/a.bin", "Trip/b.txt"]);
    let big = hers.iter().find(|k| k.meta.name == "Trip/a.bin").unwrap().clone();
    assert!(fetch(&mut a, &big).ok().unwrap() == data);
    assert!(fetch(&mut a, hers.iter().find(|k| k.meta.name == "Trip/b.txt").unwrap()).ok().unwrap().is_empty());
    assert!(e.shelf().ok().unwrap().given.is_empty());
    assert!(not(fetch(&mut e, &big)).contains("gone"));
    // she can't change it, or remove it
    a.remove(vec![big.meta.id.clone()]).ok().unwrap();
    assert!(not(a.share("Trip/a.bin", false, &[])).contains("gone"));
    assert!(not(e.take_down(&me_key, &big.meta.id, None)).contains("rank"));
    assert_eq!(m.shelf().ok().unwrap().mine.len(), 3);

    // another name goes to her as well
    m.rename("Secret/Trip", "Holiday").ok().unwrap();
    assert!(a.shelf().ok().unwrap().given.iter().any(|k| k.meta.name == "Holiday/a.bin"));
    assert!(not(m.rename("Holiday", "Holiday/x")).contains("itself"));

    // in Public it is for everyone, and for nobody else; back in Private,
    // for nobody
    m.rename("Holiday", "@public/Holiday").ok().unwrap();
    assert!(a.shelf().ok().unwrap().given.is_empty());
    let all = e.shelf().ok().unwrap().everyone;
    assert!(fetch(&mut e, all.iter().find(|k| k.meta.name == "Holiday/a.bin").unwrap()).ok().unwrap() == data);
    assert!(not(m.share("@public/Holiday", true, &[(ann_key.clone(), "Ann".into())])).contains("Private"));
    let all = m2(&mut m);
    m.put(&all, &base.join("b.txt"), "@public/c.txt", None, say).ok().unwrap();
    assert!(e.shelf().ok().unwrap().everyone.iter().any(|k| k.meta.name == "c.txt"));
    // the owner can take it down, without reading what isn't for everyone
    open(Identity::load_or_create(&boss).unwrap()).take_down(&me_key, &big.meta.id, None).ok().unwrap();
    assert!(!e.shelf().ok().unwrap().everyone.iter().any(|k| k.meta.name == "Holiday/a.bin"));
    m.rename("@public/Holiday", "Holiday").ok().unwrap();
    assert_eq!(e.shelf().ok().unwrap().everyone.len(), 1);
    assert!(not(fetch(&mut a, &big)).contains("gone") && not(fetch(&mut e, &big)).contains("gone"));

    // Friends: for those who are friends now
    let friend = |k: &str, n: &str| dtnet::Friend { key: k.into(), name: n.into() };
    let eve_key = e.me.public_hex();
    dtnet::change_friends(|v| *v = vec![friend(&ann_key, "Ann")]);
    m.rename("Holiday", "@friends/Holiday").ok().unwrap();
    assert!(a.shelf().ok().unwrap().given.iter().any(|k| k.meta.name == "Holiday/a.bin") && e.shelf().ok().unwrap().given.is_empty());
    dtnet::change_friends(|v| *v = vec![friend(&eve_key, "Eve")]);
    for first in [true, false] {
        let all = m2(&mut m);
        assert_eq!(m.mind_friends(&all).ok().unwrap(), first);
    }
    assert!(a.shelf().ok().unwrap().given.is_empty() && not(fetch(&mut a, &big)).contains("gone"));
    let hers = e2(&mut e, "Holiday/a.bin");
    assert!(fetch(&mut e, &hers).ok().unwrap() == data);
    m.rename("@friends/Holiday", "Holiday").ok().unwrap();
    assert!(e.shelf().ok().unwrap().given.is_empty());

    // a shelf in the world: for who has opened it there
    let mut boss_in = enter(&w.addr, Identity::load_or_create(&boss).unwrap());
    for y in 3..9 {
        boss_in.send(&C2S::Place { kind: "fileshelf".into(), x: 3, y, flip: false }).unwrap();
    }
    let piece = hear(&mut boss_in, |m| match m { S2C::Placed { piece } if piece.kind == "fileshelf" => Some(piece.id), _ => None });
    let look = |id: Identity| {
        let mut w = enter(&w.addr, id);
        w.send(&C2S::Files { piece }).unwrap();
        hear(&mut w, |m| match m { S2C::Files { shelf, .. } => Some(shelf), _ => None })
    };
    boss_in.send(&C2S::Files { piece }).unwrap();
    let shelf = hear(&mut boss_in, |m| match m { S2C::Files { shelf, place } => { assert_eq!(place, "outside"); Some(shelf) } _ => None });
    let mut o = open(Identity::load_or_create(&boss).unwrap());
    o.put(&[], &base.join("a.bin"), &format!("{}/film.bin", shelf_dir(&shelf)), None, say).ok().unwrap();
    assert!(not(e.on_shelf(&shelf)).contains("first"));
    let film = o.on_shelf(&shelf).ok().unwrap();
    assert!(film.1 && film.0.len() == 1 && film.0[0].meta.name == "film.bin");
    assert!(not(fetch(&mut e, &film.0[0])).contains("gone"));
    assert_eq!(look(eve_too), shelf);
    let on = e.on_shelf(&shelf).ok().unwrap();
    assert!(!on.1 && fetch(&mut e, &on.0[0]).ok().unwrap() == data);
    // who doesn't build there can't add, and what they tried isn't kept
    let mut me_in = enter(&w.addr, me_too);
    me_in.send(&C2S::Files { piece }).unwrap();
    hear(&mut me_in, |m| matches!(m, S2C::Files { .. }).then_some(()));
    let n = m2(&mut m).len();
    assert!(not(m.put(&[], &base.join("b.txt"), &format!("{}/x.txt", shelf_dir(&shelf)), None, say)).contains("build"));
    assert_eq!(m2(&mut m).len(), n);
    // the shelf is gone, and so is the way to it
    boss_in.send(&C2S::Unplace { id: piece }).unwrap();
    hear(&mut boss_in, |m| matches!(m, S2C::Unplaced { .. }).then_some(()));
    assert!(not(e.on_shelf(&shelf)).contains("first"));

    // a club has one of its own, for whoever is in it and as long as they are
    boss_in.send(&C2S::Chat { text: "/club new owls".into() }).unwrap();
    boss_in.send(&C2S::Clubs).unwrap();
    let shelf = hear(&mut boss_in, |m| match m { S2C::Clubs { list, .. } => list.first().and_then(|c| c.shelf.clone()), _ => None });
    o.put(&[], &base.join("a.bin"), &format!("{}/plan.bin", shelf_dir(&shelf)), None, say).ok().unwrap();
    assert!(not(m.on_shelf(&shelf)).contains("first") && not(m.put(&[], &base.join("b.txt"), &format!("{}/x.txt", shelf_dir(&shelf)), None, say)).contains("build"));
    command(&w.addr, Identity::load_or_create(&boss).unwrap(), "/club open owls");
    me_in.send(&C2S::Chat { text: "/club join owls".into() }).unwrap();
    hear(&mut me_in, |m| matches!(m, S2C::Info { text } if text.contains("You are in owls")).then_some(()));
    let on = m.on_shelf(&shelf).ok().unwrap();
    assert!(on.1 && on.0.len() == 1 && fetch(&mut m, &on.0[0]).ok().unwrap() == data);
    assert!(m.shelf().ok().unwrap().room.shelves.contains(&(shelf.clone(), "club owls".into())));
    m.put(&[], &base.join("b.txt"), &format!("{}/x.txt", shelf_dir(&shelf)), None, say).ok().unwrap();
    assert_eq!(o.on_shelf(&shelf).ok().unwrap().0.len(), 2);
    let theirs = on.0[0].clone();
    assert!(not(m.take_down(&theirs.by, &theirs.meta.id, Some(shelf.clone()))).contains("officers"));
    command(&w.addr, Identity::load_or_create(&boss).unwrap(), &format!("/club remove owls guest#{}", tag(&me_key)));
    assert!(not(m.on_shelf(&shelf)).contains("first") && not(fetch(&mut m, &theirs)).contains("gone"));
    assert_eq!(o.on_shelf(&shelf).ok().unwrap().0.len(), 1);
    // it stays with whoever put it there
    let ids = m2(&mut m).iter().filter(|k| k.meta.name.ends_with("x.txt")).map(|k| k.meta.id.clone()).collect();
    m.remove(ids).ok().unwrap();

    // stopped half way: the rest goes later, also after the server started anew
    let mut n = 0;
    let s = m.shelf().ok().unwrap();
    assert!(matches!(m.put(&s.mine, &file, "half.bin", None, &mut |_| { n += 1; n < 6 }), Err(Fail::Stopped)));
    std::thread::sleep(Duration::from_millis(300));
    let half = |s: &Shelf| s.mine.iter().find(|k| k.meta.name == "half.bin").unwrap().clone();
    let s = m.shelf().ok().unwrap();
    assert!((1..99).contains(&half(&s).got), "{}", half(&s).got);
    let _ = w.child.kill();
    let _ = w.child.wait();
    w.child = World::start(&dir, port, &owner);
    let mut first = None;
    let mut m = Store::open_as(&w.addr, m.me).unwrap();
    m.put(&s.mine, &file, "half.bin", None, &mut |at| { first.get_or_insert(at); true }).ok().unwrap();
    assert!(first.unwrap() > 1_000_000, "it began again from the start");
    let s = m.shelf().ok().unwrap();
    assert!(half(&s).whole() && fetch(&mut m, &half(&s)).ok().unwrap() == data);

    // a new version in place of the old one
    std::fs::write(&file, "new").unwrap();
    m.put(&s.mine, &file, "half.bin", Some(&half(&s)), say).ok().unwrap();
    let s = m.shelf().ok().unwrap();
    assert_eq!(s.mine.iter().filter(|k| k.meta.name == "half.bin").count(), 1);
    assert_eq!(fetch(&mut m, &half(&s)).ok().unwrap(), b"new");

    // one byte changed on the server is noticed
    let p = dir.join("world.storage").join(&me_key).join(&half(&s).meta.id);
    let mut b = std::fs::read(&p).unwrap();
    b[1] ^= 1;
    std::fs::write(&p, b).unwrap();
    assert!(not(fetch(&mut m, &half(&s))).contains("damaged"));

    // no more than one may have
    command(&w.addr, Identity::load_or_create(&boss).unwrap(), "/storage each 4MB");
    std::fs::write(&file, &data).unwrap();
    assert!(not(m.put(&s.mine, &file, "more.bin", None, say)).contains("you can have 4 MB"));
    let ids = s.mine.iter().map(|k| k.meta.id.clone()).collect();
    m.remove(ids).ok().unwrap();
    assert_eq!(m.shelf().ok().unwrap().room.used, 0);
    assert_eq!(std::fs::read_dir(dir.join("world.storage").join(&me_key)).unwrap().count(), 1);
}
