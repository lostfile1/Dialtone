//! Real worlds talking to real clients: calls passed on from one world to
//! another, and two sides that don't speak quite the same version.

use proto::*;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct World {
    child: Child,
    dir: PathBuf,
    addr: String,
}

impl World {
    fn new(name: &str, args: &[&str]) -> World {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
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
    for _ in 0..60 {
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
