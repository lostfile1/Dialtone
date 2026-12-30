//! dtbot - lets a program of your own be in a Dialtone world.
//!
//! It does the talking with the world and turns it into plain lines of
//! JSON: what happens comes in on the program's standard input, and what it
//! wants done is read from its output. Everyone sees that it is a bot.

use proto::land::{CHUNK, REACH};
use proto::furniture::{builtin, Furn, Kind};
use proto::*;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

const USAGE: &str = "usage: dtbot [--name NAME] [--key FILE] ADDRESS -- PROGRAM [ARGS...]
       dtbot [--name NAME] [--key FILE] --whoami

Runs PROGRAM and lets it be in the world at ADDRESS. See examples/bots.";

enum Got {
    World(S2C),
    /// the line to the world is gone
    Gone,
    /// something the program wrote
    Line(String),
    /// the program has ended
    Over,
}

/// What we know of where we are.
#[derive(Default)]
struct Here {
    you: u32,
    room: String,
    w: i32,
    h: i32,
    tiles: Vec<u8>,
    /// squares of land that has no end, those near us
    land: Option<HashMap<(i32, i32), Vec<u8>>>,
    people: HashMap<u32, Player>,
    doors: Vec<Door>,
    furniture: Vec<Furn>,
    path: VecDeque<(i32, i32)>,
    stepped: Option<Instant>,
    /// how often we tried for the next tile
    tries: u8,
}

fn person(p: &Player) -> Value {
    json!({"id": p.id, "name": shown(p), "key": p.key, "x": p.x, "y": p.y, "bot": p.bot != 0})
}
/// The tag comes from the key and not from the world, as in dtworld.
fn shown(p: &Player) -> String {
    if p.bot == 2 { clean_text(&p.name, 30) } else { dtnet::true_name(&p.name, &p.key) }
}

impl Here {
    fn at(&self) -> Option<(i32, i32)> {
        self.people.get(&self.you).map(|p| (p.x, p.y))
    }
    fn blocked(&self) -> HashSet<(i32, i32)> {
        let mut b = HashSet::new();
        for f in &self.furniture {
            if let Some(d) = builtin(&f.kind).filter(|d| d.is == Kind::Solid) {
                b.extend((0..d.h).flat_map(|y| (0..d.w).map(move |x| (f.x + x, f.y + y))));
            }
        }
        b
    }
    fn tile(&self, x: i32, y: i32) -> Option<u8> {
        if let Some(c) = self.land.as_ref().and_then(|l| l.get(&(x.div_euclid(CHUNK), y.div_euclid(CHUNK)))) {
            return c.get((y.rem_euclid(CHUNK) * CHUNK + x.rem_euclid(CHUNK)) as usize).copied();
        }
        (x >= 0 && y >= 0 && x < self.w && y < self.h).then(|| self.tiles[(y * self.w + x) as usize])
    }
    /// The shortest way to a tile, not through doors that lead elsewhere.
    fn route(&self, to: (i32, i32)) -> Option<VecDeque<(i32, i32)>> {
        let start = self.at()?;
        let blocked = self.blocked();
        let mut from: HashMap<(i32, i32), (i32, i32)> = HashMap::from([(start, start)]);
        let mut q = VecDeque::from([start]);
        while let Some((x, y)) = q.pop_front() {
            if (x, y) == to {
                let mut path = VecDeque::new();
                let mut p = to;
                while p != start {
                    path.push_front(p);
                    p = from[&p];
                }
                return Some(path);
            }
            if (x, y) != start && self.doors.iter().any(|d| (d.x, d.y) == (x, y)) {
                continue;
            }
            for n in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                let free = self.tile(n.0, n.1).is_some_and(walkable) && !blocked.contains(&n);
                if free && !from.contains_key(&n) {
                    from.insert(n, (x, y));
                    q.push_back(n);
                }
            }
        }
        None
    }
    fn place(&self, event: &str, world: &str) -> Value {
        json!({"event": event, "world": world, "you": self.people.get(&self.you).map(person), "room": self.room, "width": self.w, "height": self.h, "endless": self.land.is_some(),
            "people": self.people.values().filter(|p| p.id != self.you).map(person).collect::<Vec<_>>(), "doors": self.doors.iter().map(|d| json!({"x": d.x, "y": d.y, "to": d.label})).collect::<Vec<_>>()})
    }
}

fn fail(e: impl std::fmt::Display) -> ! {
    eprintln!("dtbot: {e}");
    std::process::exit(1)
}

fn main() {
    let mut args = std::env::args().skip(1).peekable();
    let (mut name, mut key, mut addr, mut whoami) = ("bot".to_string(), None, None, false);
    let mut program: Vec<String> = vec![];
    while let Some(a) = args.next() {
        match a.as_str() {
            "--name" => name = args.next().unwrap_or_else(|| fail(USAGE)),
            "--key" => key = args.next().map(PathBuf::from),
            "--whoami" => whoami = true,
            "--version" => return println!("dtbot {}", env!("CARGO_PKG_VERSION")),
            "--" => {
                program = args.by_ref().collect();
                break;
            }
            a if !a.starts_with('-') && addr.is_none() => addr = Some(a.to_string()),
            _ => {
                eprintln!("{USAGE}");
                std::process::exit(2);
            }
        }
    }
    let file = key.unwrap_or_else(|| config_dir().join("bots").join(format!("{}.key", dtnet::safe_name(&name))));
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let id = Identity::load_or_create(&file).unwrap_or_else(|e| fail(format!("{}: {e}", file.display())));
    if whoami {
        return println!("{}", id.public_hex());
    }
    let (Some(addr), false) = (addr, program.is_empty()) else {
        eprintln!("{USAGE}");
        std::process::exit(2);
    };

    let (tx, rx) = channel();
    let mut child = Command::new(&program[0]).args(&program[1..]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap_or_else(|e| fail(format!("can't run {}: {e}", program[0])));
    let mut to_child = child.stdin.take().unwrap();
    {
        let (tx, out) = (tx.clone(), child.stdout.take().unwrap());
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = tx.send(Got::Line(l));
            }
            let _ = tx.send(Got::Over);
        });
    }
    let mut wait = 2;
    loop {
        let began = Instant::now();
        let why = match visit(&addr, &id, &name, &tx, &rx, &mut to_child) {
            Ok(false) => {
                let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(1);
                std::process::exit(code);
            }
            Ok(true) => "the line went dead".to_string(),
            Err(e) => e,
        };
        eprintln!("dtbot: {why}. Trying again in {wait} s");
        if writeln!(to_child, "{}", json!({"event": "gone", "why": why})).is_err() {
            std::process::exit(0);
        }
        if began.elapsed() > Duration::from_secs(60) {
            wait = 2;
        }
        std::thread::sleep(Duration::from_secs(wait));
        wait = (wait * 2).min(120);
        // whatever was meant for the visit that ended
        while let Ok(g) = rx.try_recv() {
            if matches!(g, Got::Over) {
                std::process::exit(child.wait().ok().and_then(|s| s.code()).unwrap_or(1));
            }
        }
    }
}

/// One visit. True if the world hung up, false if the program is done.
fn visit(addr: &str, id: &Identity, name: &str, tx: &Sender<Got>, rx: &Receiver<Got>, child: &mut impl Write) -> Result<bool, String> {
    let (at, expect) = dtnet::parse_addr(addr);
    let mut w = dtnet::dial(&at, expect.as_deref(), Duration::from_secs(8))?;
    let me = dtnet::Me { nick: name.into(), bot: true, ..Default::default() };
    let S2C::Welcome { you, name: world, w: rw, h: rh, tiles, players, room, doors, furniture, .. } = dtnet::login(&mut w, &at, id, &me, false)? else { return Err("unexpected reply".into()) };
    w.stream.set_read_timeout(None).map_err(|e| e.to_string())?;
    let dtnet::Wire { mut stream, mut rd, mut sealer, mut opener, .. } = w;
    {
        let tx = tx.clone();
        std::thread::spawn(move || {
            loop {
                match opener.recv::<S2C>(&mut rd) {
                    Ok(m) => {
                        if tx.send(Got::World(m)).is_err() {
                            return;
                        }
                    }
                    Err(e) if is_news_to_us(&e) => {}
                    Err(_) => break,
                }
            }
            let _ = tx.send(Got::Gone);
        });
    }
    let world = clean_text(&world, 40);
    let mut here = Here { you, ..Default::default() };
    here.fill(room, rw, rh, &tiles, players, doors, furniture)?;
    let mut tell = |v: Value| writeln!(child, "{v}").and_then(|_| child.flush()).is_ok();
    if !tell(here.place("arrived", &world)) {
        return Ok(false);
    }
    let mut pinged = Instant::now();
    // at most so much at once, so that the world doesn't ignore us
    let mut said: VecDeque<Instant> = VecDeque::new();
    let mut queue: VecDeque<C2S> = VecDeque::new();
    loop {
        let got = rx.recv_timeout(Duration::from_millis(50));
        let mut out: Vec<C2S> = vec![];
        match got {
            Ok(Got::Gone) => return Ok(true),
            Ok(Got::Over) => return Ok(false),
            Ok(Got::Line(l)) if l.trim().is_empty() => {}
            Ok(Got::Line(l)) => match act(&l, &mut here, id) {
                Ok(Some(m)) if queue.len() < 100 => queue.push_back(m),
                Ok(_) => {}
                Err(e) => {
                    eprintln!("dtbot: {e}: {}", l.chars().take(200).collect::<String>());
                    if !tell(json!({"event": "error", "text": e})) {
                        return Ok(false);
                    }
                }
            },
            Ok(Got::World(m)) => {
                if let Some(v) = here.news(m, id, &world)? {
                    if !tell(v) {
                        return Ok(false);
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(_) => return Ok(false),
        }
        while said.front().is_some_and(|t| t.elapsed() > Duration::from_secs(6)) {
            said.pop_front();
        }
        while said.len() < 5 && !queue.is_empty() {
            out.extend(queue.pop_front());
            said.push_back(Instant::now());
        }
        if let Some(v) = here.walk(&mut out) {
            if !tell(v) {
                return Ok(false);
            }
        }
        if pinged.elapsed() > Duration::from_secs(60) {
            pinged = Instant::now();
            out.push(C2S::Ping);
        }
        for m in out {
            if sealer.send(&mut stream, &m).is_err() {
                return Ok(true);
            }
        }
    }
}

/// Something the program wants done.
fn act(line: &str, here: &mut Here, id: &Identity) -> Result<Option<C2S>, String> {
    let v: Value = serde_json::from_str(line).map_err(|e| format!("that isn't JSON ({e})"))?;
    let text = |k: &str| v[k].as_str().map(|s| clean_text(s, 1000)).filter(|s| !s.is_empty()).ok_or(format!("\"{k}\" is missing"));
    match v["do"].as_str().unwrap_or("") {
        "say" => {
            let t = clean_text(&text("text")?, 200);
            // commands have a door of their own, so that a program passing
            // on what others said can't be made to give one
            if t.starts_with('/') { Ok(Some(C2S::Chat { text: format!(" {t}") })) } else { Ok(Some(C2S::Chat { text: t })) }
        }
        "command" => Ok(Some(C2S::Chat { text: format!("/{}", clean_text(text("text")?.trim_start_matches('/'), 199)) })),
        "whisper" => {
            let to = text("to")?;
            let data = pm_seal(id, &to, &text("text")?).ok_or("\"to\" should be a person's key")?;
            Ok(Some(C2S::Whisper { to_key: to, data }))
        }
        "walk" => {
            let (Some(x), Some(y)) = (v["x"].as_i64(), v["y"].as_i64()) else { return Err("\"x\" and \"y\" are missing".into()) };
            here.path = here.route((x as i32, y as i32)).ok_or("there is no way to get there")?;
            Ok(None)
        }
        "stop" => {
            here.path.clear();
            Ok(None)
        }
        d => Err(format!("\"do\" can be say, whisper, walk, stop or command, not \"{d}\"")),
    }
}

impl Here {
    #[allow(clippy::too_many_arguments)]
    fn fill(&mut self, room: String, w: i32, h: i32, tiles: &str, people: Vec<Player>, doors: Vec<Door>, furniture: Vec<Furn>) -> Result<(), String> {
        let t = unhex(tiles).filter(|t| (1..=500).contains(&w) && (1..=500).contains(&h) && t.len() == (w * h) as usize).ok_or("bad map from world")?;
        (self.room, self.w, self.h, self.tiles, self.doors, self.furniture) = (clean_text(&room, 30), w, h, t, doors, furniture);
        self.people = people.into_iter().map(|p| (p.id, p)).collect();
        self.land = None;
        self.path.clear();
        Ok(())
    }

    /// Take the next step, if it is time to. Says so on getting there.
    fn walk(&mut self, out: &mut Vec<C2S>) -> Option<Value> {
        let at = self.at()?;
        if self.path.front() == Some(&at) {
            self.path.pop_front();
            self.tries = 0;
            if self.path.is_empty() {
                return Some(json!({"event": "there", "x": at.0, "y": at.1}));
            }
        }
        let &next = self.path.front()?;
        // a world ignores steps that come too fast, so one may have to be
        // asked for again
        let wait = if self.tries == 0 { 110 } else { 400 };
        if self.stepped.is_some_and(|t| t.elapsed() < Duration::from_millis(wait)) {
            return None;
        }
        if self.tries >= 3 {
            self.path.clear();
            self.tries = 0;
            return Some(json!({"event": "stuck", "x": at.0, "y": at.1}));
        }
        self.tries += 1;
        out.push(C2S::Move { x: next.0, y: next.1 });
        self.stepped = Some(Instant::now());
        None
    }

    fn news(&mut self, m: S2C, id: &Identity, world: &str) -> Result<Option<Value>, String> {
        Ok(match m {
            S2C::Chat { from, text, badge } => {
                let p = self.people.values().find(|p| p.name == from);
                if p.is_some_and(|p| p.id == self.you) {
                    return Ok(None);
                }
                Some(json!({"event": "chat", "from": p.map_or(clean_text(&from, 30), shown), "key": p.map(|p| p.key.clone()), "id": p.map(|p| p.id), "bot": p.is_some_and(|p| p.bot != 0), "rank": badge.map(|b| b.plain()), "text": clean_text(&text, 200)}))
            }
            S2C::Whisper { from_key, from_name, data } => pm_open(id, &from_key, &data).map(|(_, t)| json!({"event": "whisper", "from": dtnet::true_name(&from_name, &from_key), "key": from_key, "text": clean_text(&t, 1000)})),
            S2C::Join { player } => {
                let new = player.id != self.you;
                let v = person(&player);
                self.people.insert(player.id, player);
                new.then(|| json!({"event": "join", "person": v}))
            }
            S2C::Leave { id } if id != self.you => self.people.remove(&id).map(|p| json!({"event": "leave", "person": person(&p)})),
            S2C::Move { id, x, y } => {
                if let Some(p) = self.people.get_mut(&id) {
                    (p.x, p.y) = (x, y);
                }
                (id != self.you).then(|| json!({"event": "move", "id": id, "x": x, "y": y}))
            }
            S2C::Room { room, w, h, tiles, players, doors, furniture, .. } => {
                self.fill(room, w, h, &tiles, players, doors, furniture)?;
                Some(self.place("room", world))
            }
            S2C::Tile { x, y, tile } => {
                if let Some(c) = self.land.as_mut().and_then(|l| l.get_mut(&(x.div_euclid(CHUNK), y.div_euclid(CHUNK)))) {
                    c[(y.rem_euclid(CHUNK) * CHUNK + x.rem_euclid(CHUNK)) as usize] = tile;
                }
                if x >= 0 && y >= 0 && x < self.w && y < self.h {
                    self.tiles[(y * self.w + x) as usize] = tile;
                }
                None
            }
            S2C::Land => {
                self.land = Some(HashMap::new());
                None
            }
            S2C::Chunk { cx, cy, tiles } => {
                let (x, y) = self.at().unwrap_or_default();
                let (mx, my) = (x.div_euclid(CHUNK), y.div_euclid(CHUNK));
                if let (Some(l), Some(t)) = (&mut self.land, unhex(&tiles).filter(|t| t.len() == (CHUNK * CHUNK) as usize)) {
                    // only what is near is kept, however far we walk
                    l.retain(|(a, b), _| (a - mx).abs() <= REACH + 1 && (b - my).abs() <= REACH + 1);
                    l.insert((cx, cy), t);
                }
                None
            }
            S2C::Doors { doors } => {
                self.doors = doors;
                None
            }
            S2C::Placed { piece } => {
                self.furniture.retain(|f| f.id != piece.id);
                self.furniture.push(piece);
                None
            }
            S2C::Unplaced { id } => {
                self.furniture.retain(|f| f.id != id);
                None
            }
            S2C::Info { text } | S2C::Error { text } => Some(json!({"event": "info", "text": clean_text(&text, 400)})),
            _ => None,
        })
    }
}
