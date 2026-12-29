//! Fill a world with homes, to see how it copes:
//! `cargo run --release -p dtnet --example neighbours -- ADDRESS HOW_MANY [ROOMS_EACH]`
use proto::homes::{Plan, Who};
use proto::*;
use std::time::Duration;

const NAMES: [&str; 25] = ["ada", "bo", "cleo", "dov", "eli", "fay", "gus", "hana", "ivo", "june", "kit", "lou", "max", "noor", "otto", "pia", "quin", "rosa", "sol", "tess", "uma", "vic", "wren", "yara", "zed"];
const ABOUT: [&str; 9] = ["Radio parts and old maps", "Tea is on", "", "Chess on Fridays", "A library, two floors", "Plants need water", "", "Demo tapes, bring yours", "Workshop"];

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (addr, _) = dtnet::parse_addr(&a[0]);
    let (n, rooms): (usize, usize) = (a[1].parse().unwrap(), a.get(2).map_or(0, |r| r.parse().unwrap()));
    let t = std::time::Instant::now();
    // a world takes only so many at once from one address
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..n.min(6) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= n {
                    break;
                }
                one(&addr, i, rooms);
            });
        }
    });
    println!("{n} homes with {rooms} rooms in {:?}", t.elapsed());
}

fn one(addr: &str, i: usize, rooms: usize) {
    let key = std::env::temp_dir().join(format!("nb-{}-{i}.key", std::process::id()));
    let id = Identity::load_or_create(&key).unwrap();
    let _ = std::fs::remove_file(&key);
    let nick = NAMES[i % NAMES.len()];
    let mut w = dtnet::dial(addr, None, Duration::from_secs(8)).unwrap();
    dtnet::login(&mut w, addr, &id, &dtnet::Me { nick: nick.into(), ..Default::default() }, false).unwrap();
    let name = if i < NAMES.len() { nick.to_string() } else { format!("{nick}-{i}") };
    w.send(&C2S::HomeSet { plan: Plan { name: name.clone(), about: ABOUT[i % ABOUT.len()].into(), who: Who::Public, house: true, walls: (i % 6) as u8, roof: (i / 2 % 6) as u8, like: (i % 7) as u8 }, at: None }).unwrap();
    // the room we came into last, as the world tells of it
    let hear = |w: &mut dtnet::Wire, part: &str| {
        let mut room = None;
        loop {
            match w.recv().unwrap() {
                S2C::Info { text } if text.contains(part) => return room,
                S2C::Info { text } => eprintln!("{name}: {text}"),
                S2C::Room { doors, players, .. } => room = players.iter().find(|p| p.key == id.public_hex()).map(|p| ((p.x, p.y), doors)),
                _ => {}
            }
        }
    };
    let mut at = hear(&mut w, "This is your home");
    // each room leads to the next: two steps along the wall, and a door
    for r in 0..rooms {
        std::thread::sleep(Duration::from_millis(1100));
        let ((x, y), doors) = at.expect("no room was shown");
        let (dx, dy) = doors.iter().map(|d| (d.x - x, d.y - y)).find(|d| d.0.abs() + d.1.abs() == 1).expect("no door beside us");
        for k in 1..=2 {
            w.send(&C2S::Move { x: x + dy * k, y: y + dx * k }).unwrap();
            std::thread::sleep(Duration::from_millis(100));
        }
        w.send(&C2S::Chat { text: format!("/room R{r}") }).unwrap();
        hear(&mut w, "is there, behind");
        w.send(&C2S::Visit { place: format!("{name}/r{r}") }).unwrap();
        at = loop {
            if let S2C::Room { doors, players, .. } = w.recv().unwrap() {
                break players.iter().find(|p| p.key == id.public_hex()).map(|p| ((p.x, p.y), doors));
            }
        };
    }
}
