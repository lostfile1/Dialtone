//! dialtoned - a self-hosted Dialtone world.
//!
//! Each world is its own authority: it has its own key, its own map and its
//! own owner. Nothing here talks to any central service.

use proto::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::BufReader;
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize)]
struct World {
    name: String,
    w: i32,
    h: i32,
    tiles: String,
    portals: Vec<Portal>,
    owner: Option<String>,
}

struct Client {
    tx: Sender<String>,
    player: Player,
}

struct State {
    world: World,
    tiles: Vec<u8>,
    clients: HashMap<u32, Client>,
    next_id: u32,
    path: PathBuf,
}

impl State {
    fn tile(&self, x: i32, y: i32) -> Option<u8> {
        if x < 0 || y < 0 || x >= self.world.w || y >= self.world.h {
            return None;
        }
        Some(self.tiles[(y * self.world.w + x) as usize])
    }
    fn broadcast(&self, m: &S2C) {
        let s = serde_json::to_string(m).unwrap();
        for c in self.clients.values() {
            let _ = c.tx.send(s.clone());
        }
    }
    fn tell(&self, id: u32, m: &S2C) {
        if let Some(c) = self.clients.get(&id) {
            let _ = c.tx.send(serde_json::to_string(m).unwrap());
        }
    }
    fn save(&mut self) {
        self.world.tiles = hex(&self.tiles);
        let tmp = self.path.with_extension("tmp");
        if let Ok(s) = serde_json::to_string(&self.world) {
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, &self.path);
            }
        }
    }
    fn spawn_point(&self) -> (i32, i32) {
        let (cx, cy) = (self.world.w / 2, self.world.h / 2);
        for r in 0..self.world.w.max(self.world.h) {
            for y in cy - r..=cy + r {
                for x in cx - r..=cx + r {
                    let free = self.tile(x, y).is_some_and(walkable)
                        && !self.world.portals.iter().any(|p| p.x == x && p.y == y);
                    if free {
                        return (x, y);
                    }
                }
            }
        }
        (cx, cy)
    }
}

fn default_map(w: i32, h: i32) -> Vec<u8> {
    let mut t = vec![T_GRASS; (w * h) as usize];
    let mut set = |x: i32, y: i32, v: u8| {
        if x >= 0 && y >= 0 && x < w && y < h {
            t[(y * w + x) as usize] = v;
        }
    };
    for x in 0..w {
        set(x, 0, T_TREE);
        set(x, h - 1, T_TREE);
    }
    for y in 0..h {
        set(0, y, T_TREE);
        set(w - 1, y, T_TREE);
    }
    // pond with a sandy shore
    for y in 4..10 {
        for x in 5..13 {
            let edge = y == 4 || y == 9 || x == 5 || x == 12;
            set(x, y, if edge { T_SAND } else { T_WATER });
        }
    }
    // a small house
    let (hx, hy) = (w - 14, 5);
    for y in hy..hy + 6 {
        for x in hx..hx + 8 {
            let edge = y == hy || y == hy + 5 || x == hx || x == hx + 7;
            set(x, y, if edge { T_WALL } else { T_FLOOR });
        }
    }
    set(hx + 3, hy + 5, T_FLOOR);
    // paths
    for y in hy + 6..h / 2 + 1 {
        set(hx + 3, y, T_PATH);
    }
    for x in 3..w - 3 {
        set(x, h / 2, T_PATH);
    }
    // scattered trees and flowers
    let mut s: u32 = 0x1995;
    for _ in 0..70 {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        let x = 1 + (s >> 8) as i32 % (w - 2);
        let y = 1 + (s >> 20) as i32 % (h - 2);
        if t[(y * w + x) as usize] == T_GRASS && y != h / 2 {
            t[(y * w + x) as usize] = if s & 1 == 0 { T_TREE } else { T_FLOWERS };
        }
    }
    t
}

fn clean_nick(n: &str) -> String {
    let s: String = n.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').take(16).collect();
    if s.is_empty() { "guest".into() } else { s }
}

fn main() {
    let mut listen = format!("0.0.0.0:{DEFAULT_PORT}");
    let mut data = PathBuf::from("world.json");
    let mut name: Option<String> = None;
    let mut owner: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--listen" => listen = args.next().expect("--listen ADDR"),
            "--data" => data = PathBuf::from(args.next().expect("--data FILE")),
            "--name" => name = args.next(),
            "--owner" => owner = args.next(),
            _ => {
                eprintln!("usage: dialtoned [--listen ADDR:PORT] [--data world.json] [--name NAME] [--owner PUBKEY]");
                std::process::exit(2);
            }
        }
    }

    let mut world = match std::fs::read_to_string(&data) {
        Ok(s) => serde_json::from_str::<World>(&s).expect("world file is not valid"),
        Err(_) => World { name: "A New World".into(), w: 40, h: 30, tiles: hex(&default_map(40, 30)), portals: vec![], owner: None },
    };
    if let Some(n) = name {
        world.name = clean_text(&n, 40);
    }
    if owner.is_some() {
        world.owner = owner;
    }
    let tiles = unhex(&world.tiles).filter(|t| t.len() == (world.w * world.h) as usize).expect("world file has a bad tile map");
    let ident = Arc::new(Identity::load_or_create(&data.with_extension("key")).expect("world key"));

    println!("dialtoned: world \"{}\" on {listen}", world.name);
    println!("world key: {}", ident.public_hex());
    match &world.owner {
        Some(o) => println!("owner:     {o}"),
        None => println!("owner:     unclaimed - the first key to log in becomes the owner"),
    }

    let state = Arc::new(Mutex::new(State { world, tiles, clients: HashMap::new(), next_id: 1, path: data }));
    state.lock().unwrap().save();
    let listener = TcpListener::bind(&listen).expect("cannot listen");
    for s in listener.incoming().flatten() {
        let (state, ident) = (state.clone(), ident.clone());
        std::thread::spawn(move || {
            let _ = serve(s, state, ident);
        });
    }
}

fn serve(stream: TcpStream, state: Arc<Mutex<State>>, ident: Arc<Identity>) -> std::io::Result<()> {
    stream.set_nodelay(true).ok();
    stream.set_read_timeout(Some(Duration::from_secs(15)))?;
    let mut out = stream.try_clone()?;
    let mut rd = BufReader::new(stream.try_clone()?);

    // --- handshake: both sides prove they hold their key ---
    let C2S::Hello { nonce: client_nonce } = read_msg(&mut rd)? else { return Ok(()) };
    if client_nonce.len() > 128 {
        return Ok(());
    }
    let my_nonce = nonce();
    let world_key = ident.public_hex();
    write_msg(&mut out, &S2C::Hello { world_key: world_key.clone(), nonce: my_nonce.clone(), sig: ident.sign(&world_msg(&client_nonce)) })?;
    let C2S::Login { key, nick, sig } = read_msg(&mut rd)? else { return Ok(()) };
    if !verify(&key, &login_msg(&my_nonce, &world_key), &sig) {
        write_msg(&mut out, &S2C::Error { text: "key signature did not verify".into() })?;
        return Ok(());
    }
    stream.set_read_timeout(Some(Duration::from_secs(600)))?;

    // --- join ---
    let (tx, rx) = channel::<String>();
    let id;
    {
        let mut st = state.lock().unwrap();
        id = st.next_id;
        st.next_id += 1;
        if st.world.owner.is_none() {
            st.world.owner = Some(key.clone());
            st.save();
            println!("world claimed by {key}");
        }
        let (x, y) = st.spawn_point();
        let player = Player { id, name: format!("{}#{}", clean_nick(&nick), tag(&key)), key: key.clone(), x, y };
        let mut players: Vec<Player> = st.clients.values().map(|c| c.player.clone()).collect();
        players.push(player.clone());
        let welcome = S2C::Welcome {
            you: id,
            owner: st.world.owner.as_deref() == Some(&key),
            name: st.world.name.clone(),
            w: st.world.w,
            h: st.world.h,
            tiles: hex(&st.tiles),
            players,
            portals: st.world.portals.clone(),
        };
        let _ = tx.send(serde_json::to_string(&welcome).unwrap());
        st.broadcast(&S2C::Join { player: player.clone() });
        println!("+ {}", player.name);
        st.clients.insert(id, Client { tx, player });
    }
    std::thread::spawn(move || {
        use std::io::Write;
        for line in rx {
            if out.write_all(line.as_bytes()).is_err() || out.write_all(b"\n").is_err() {
                break;
            }
        }
        let _ = out.shutdown(std::net::Shutdown::Both);
    });

    // --- main loop ---
    let mut last_move = Instant::now() - Duration::from_secs(1);
    while let Ok(msg) = read_msg::<C2S>(&mut rd) {
        let mut st = state.lock().unwrap();
        let is_owner = st.world.owner.as_deref() == Some(&key);
        match msg {
            C2S::Move { x, y } => {
                let (px, py) = { let p = &st.clients[&id].player; (p.x, p.y) };
                let step = (x - px).abs() + (y - py).abs() == 1;
                if step && last_move.elapsed() >= Duration::from_millis(70) && st.tile(x, y).is_some_and(walkable) {
                    last_move = Instant::now();
                    let p = &mut st.clients.get_mut(&id).unwrap().player;
                    p.x = x;
                    p.y = y;
                    st.broadcast(&S2C::Move { id, x, y });
                }
            }
            C2S::Chat { text } => {
                let text = clean_text(&text, 200);
                if text.is_empty() {
                    continue;
                }
                if let Some(cmd) = text.strip_prefix('/') {
                    command(&mut st, id, is_owner, cmd);
                } else {
                    let from = st.clients[&id].player.name.clone();
                    st.broadcast(&S2C::Chat { from, text });
                }
            }
            C2S::SetTile { x, y, tile } => {
                if !is_owner {
                    st.tell(id, &S2C::Info { text: "Only the world's owner can build here.".into() });
                } else if tile < TILE_COUNT && st.tile(x, y).is_some() {
                    let blocked = !walkable(tile) && st.clients.values().any(|c| c.player.x == x && c.player.y == y);
                    if !blocked {
                        let i = (y * st.world.w + x) as usize;
                        st.tiles[i] = tile;
                        st.save();
                        st.broadcast(&S2C::Tile { x, y, tile });
                    }
                }
            }
            _ => {}
        }
    }

    let mut st = state.lock().unwrap();
    if let Some(c) = st.clients.remove(&id) {
        println!("- {}", c.player.name);
    }
    st.broadcast(&S2C::Leave { id });
    Ok(())
}

fn command(st: &mut State, id: u32, is_owner: bool, cmd: &str) {
    let mut parts = cmd.splitn(2, ' ');
    let verb = parts.next().unwrap_or("");
    let rest = parts.next().unwrap_or("").trim();
    let info = |st: &State, t: &str| st.tell(id, &S2C::Info { text: t.into() });
    let (px, py) = { let p = &st.clients[&id].player; (p.x, p.y) };
    match verb {
        "who" => {
            let names: Vec<String> = st.clients.values().map(|c| c.player.name.clone()).collect();
            info(st, &format!("Here now: {}", names.join(", ")));
        }
        "help" => info(st, "Commands: /who  /portal ADDR[:PORT] LABEL  /unportal  /name NEW NAME"),
        "portal" | "unportal" | "name" if !is_owner => info(st, "Only the world's owner can do that."),
        "portal" => {
            let mut p = rest.splitn(2, ' ');
            let addr = p.next().unwrap_or("");
            if addr.is_empty() || addr.len() > 100 {
                return info(st, "Usage: /portal ADDR[:PORT] LABEL - stand where the portal should go.");
            }
            let label = clean_text(p.next().unwrap_or(addr), 30);
            st.world.portals.retain(|q| !(q.x == px && q.y == py));
            st.world.portals.push(Portal { x: px, y: py, addr: addr.into(), label });
            st.save();
            st.broadcast(&S2C::Portals { portals: st.world.portals.clone() });
            info(st, "Portal placed. Step off and back on to travel.");
        }
        "unportal" => {
            st.world.portals.retain(|q| !(q.x == px && q.y == py));
            st.save();
            st.broadcast(&S2C::Portals { portals: st.world.portals.clone() });
        }
        "name" => {
            if !rest.is_empty() {
                st.world.name = clean_text(rest, 40);
                st.save();
                info(st, "World renamed. Visitors see it when they next arrive.");
            }
        }
        _ => info(st, "Unknown command. Try /help"),
    }
}
