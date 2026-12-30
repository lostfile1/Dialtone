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

fn someone() -> Identity {
    let p = std::env::temp_dir().join(format!("dt-keep-{}.key", nonce()));
    let id = Identity::load_or_create(&p).unwrap();
    let _ = std::fs::remove_file(p);
    id
}
fn command(addr: &str, id: Identity, text: &str) {
    let mut w = dtnet::dial(addr, None, Duration::from_secs(5)).unwrap();
    dtnet::login(&mut w, addr, &id, &dtnet::Me { nick: "boss".into(), ..Default::default() }, false).unwrap();
    w.send(&C2S::Chat { text: text.into() }).unwrap();
    for _ in 0..200 {
        if let S2C::Info { text } = w.recv().unwrap() {
            if text.contains("now") {
                return;
            }
        }
    }
    panic!("never said it was done");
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
    let (me, ann, eve) = (someone(), someone(), someone());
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
    m.share("Secret/Trip", true, &[(ann_key.clone(), "Ann".into())], false).ok().unwrap();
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
    assert!(not(a.share("Trip/a.bin", false, &[], true)).contains("gone"));
    assert!(not(e.take_down(&me_key, &big.meta.id)).contains("rank"));
    assert_eq!(m.shelf().ok().unwrap().mine.len(), 3);

    // another name goes to her as well
    m.rename("Secret/Trip", "Holiday").ok().unwrap();
    assert!(a.shelf().ok().unwrap().given.iter().any(|k| k.meta.name == "Holiday/a.bin"));
    assert!(not(m.rename("Holiday", "Holiday/x")).contains("itself"));

    // taken back, then for everyone, then for nobody again
    m.share("Holiday", true, &[], true).ok().unwrap();
    assert!(a.shelf().ok().unwrap().given.is_empty());
    let all = e.shelf().ok().unwrap().everyone;
    assert!(fetch(&mut e, all.iter().find(|k| k.meta.name == "Holiday/a.bin").unwrap()).ok().unwrap() == data);
    // the owner can take it down, without reading what isn't for everyone
    open(Identity::load_or_create(&boss).unwrap()).take_down(&me_key, &big.meta.id).ok().unwrap();
    assert_eq!(e.shelf().ok().unwrap().everyone.len(), 2);
    m.share("Holiday", true, &[], false).ok().unwrap();
    assert!(e.shelf().ok().unwrap().everyone.is_empty());
    assert!(not(fetch(&mut a, &big)).contains("gone") && not(fetch(&mut e, &big)).contains("gone"));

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
