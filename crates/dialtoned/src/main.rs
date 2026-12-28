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
    /// keys allowed to build besides the owner
    #[serde(default)]
    builders: Vec<String>,
    /// keys refused at the door
    #[serde(default)]
    bans: Vec<String>,
    #[serde(default)]
    items: Vec<WorldItem>,
}

struct Client {
    tx: Sender<String>,
    player: Player,
    /// kept so an owner can kick: closing it ends the session
    sock: TcpStream,
}

struct State {
    world: World,
    tiles: Vec<u8>,
    clients: HashMap<u32, Client>,
    next_id: u32,
    path: PathBuf,
    ident: Arc<Identity>,
    xfers: HashMap<u32, Xfer>,
    next_xfer: u32,
}

/// A file being relayed between two players. The world only sees sealed
/// chunks; it enforces consent and the size the sender promised.
struct Xfer {
    from: u32,
    to: u32,
    budget: u64,
    accepted: bool,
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
    fn can_build(&self, key: &str) -> bool {
        self.world.owner.as_deref() == Some(key) || self.world.builders.iter().any(|b| b == key)
    }
    /// Find one online player by the start of their name (case-insensitive).
    fn find(&self, pat: &str) -> Result<u32, String> {
        let pat = pat.to_lowercase();
        if pat.is_empty() {
            return Err("Who? Give the start of their name.".into());
        }
        let hits: Vec<u32> = self.clients.values().filter(|c| c.player.name.to_lowercase().starts_with(&pat)).map(|c| c.player.id).collect();
        match hits.len() {
            1 => Ok(hits[0]),
            0 => Err(format!("Nobody here is called {pat}.")),
            _ => Err(format!("More than one person matches {pat}; add the #key part.")),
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
        Err(_) => World { name: "A New World".into(), w: 40, h: 30, tiles: hex(&default_map(40, 30)), portals: vec![], owner: None, builders: vec![], bans: vec![], items: vec![] },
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

    let state = Arc::new(Mutex::new(State { world, tiles, clients: HashMap::new(), next_id: 1, path: data, ident: ident.clone(), xfers: HashMap::new(), next_xfer: 1 }));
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

    // --- handshake: both sides prove they hold their key, and agree on
    // session keys; everything after the two Hello lines is encrypted ---
    let C2S::Hello { nonce: client_nonce, eph: client_eph } = read_msg(&mut rd)? else { return Ok(()) };
    if client_nonce.len() > 128 || client_eph.len() != 64 {
        return Ok(());
    }
    let my_nonce = nonce();
    let world_key = ident.public_hex();
    let eph = EphKey::new();
    let world_eph = eph.public_hex();
    write_msg(&mut out, &S2C::Hello { world_key: world_key.clone(), nonce: my_nonce.clone(), eph: world_eph.clone(), sig: ident.sign(&world_msg(&client_nonce, &client_eph, &world_eph)) })?;
    let Some((mut sealer, mut opener)) = eph.session(&client_eph, &world_eph, false) else { return Ok(()) };
    let C2S::Login { key, nick, sig, look } = opener.recv(&mut rd)? else { return Ok(()) };
    if !verify(&key, &login_msg(&my_nonce, &world_key, &client_eph, &world_eph), &sig) {
        sealer.send(&mut out, &S2C::Error { text: "key signature did not verify".into() })?;
        return Ok(());
    }
    if state.lock().unwrap().world.bans.contains(&key) {
        sealer.send(&mut out, &S2C::Error { text: "This world's owner has banned your key.".into() })?;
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
        let player = Player { id, name: format!("{}#{}", clean_nick(&nick), tag(&key)), key: key.clone(), x, y, look: look.clamped(), held: None };
        let mut players: Vec<Player> = st.clients.values().map(|c| c.player.clone()).collect();
        players.push(player.clone());
        let welcome = S2C::Welcome {
            you: id,
            owner: st.world.owner.as_deref() == Some(&key),
            can_build: st.can_build(&key),
            items: st.world.items.clone(),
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
        st.clients.insert(id, Client { tx, player, sock: stream.try_clone()? });
    }
    std::thread::spawn(move || {
        for line in rx {
            if sealer.send_raw(&mut out, line.as_bytes()).is_err() {
                break;
            }
        }
        let _ = out.shutdown(std::net::Shutdown::Both);
    });

    // --- main loop ---
    let mut last_move = Instant::now() - Duration::from_secs(1);
    while let Ok(msg) = opener.recv::<C2S>(&mut rd) {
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
                if !st.can_build(&key) {
                    st.tell(id, &S2C::Info { text: "You are not a builder in this world.".into() });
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
            C2S::FileOffer { to, name, size, eph, sig } => {
                let busy = st.xfers.values().filter(|x| x.from == id).count() >= 2;
                if size == 0 || size > FILE_MAX || to == id || !st.clients.contains_key(&to) || busy || eph.len() != 64 || sig.len() != 128 {
                    st.tell(id, &S2C::Info { text: "That file can't be offered (too big, nobody to send to, or too many at once).".into() });
                    continue;
                }
                let xfer = st.next_xfer;
                st.next_xfer += 1;
                // allow for the 16-byte tag on every chunk
                let budget = size + 16 * (size / FILE_CHUNK as u64 + 2);
                st.xfers.insert(xfer, Xfer { from: id, to, budget, accepted: false });
                // the name must reach the receiver exactly as signed
                st.tell(to, &S2C::FileOffer { xfer, from: id, name, size, eph, sig });
                st.tell(id, &S2C::FileSent { xfer });
            }
            C2S::FileAnswer { xfer, accept, eph, sig } => {
                let Some(x) = st.xfers.get_mut(&xfer).filter(|x| x.to == id && !x.accepted) else { continue };
                x.accepted = accept;
                let from = x.from;
                if !accept {
                    st.xfers.remove(&xfer);
                }
                st.tell(from, &S2C::FileAnswer { xfer, accept, eph, sig });
            }
            C2S::FileChunk { xfer, data, last } => {
                let Some(x) = st.xfers.get_mut(&xfer).filter(|x| x.from == id && x.accepted) else { continue };
                let n = data.len() as u64 / 2;
                let to = x.to;
                if n > x.budget || data.len() > 2 * (FILE_CHUNK + 16) {
                    st.xfers.remove(&xfer);
                    let end = S2C::FileEnd { xfer, why: "it was larger than offered".into() };
                    st.tell(to, &end);
                    st.tell(id, &end);
                    continue;
                }
                x.budget -= n;
                if last {
                    st.xfers.remove(&xfer);
                }
                st.tell(to, &S2C::FileChunk { xfer, data, last });
            }
            C2S::SetLook { look } => {
                let look = look.clamped();
                st.clients.get_mut(&id).unwrap().player.look = look;
                st.broadcast(&S2C::Look { id, look });
            }
            C2S::Take => {
                let (px, py) = { let p = &st.clients[&id].player; (p.x, p.y) };
                match st.world.items.iter().find(|i| i.x == px && i.y == py).cloned() {
                    Some(wi) => {
                        let (wk, wn) = (st.ident.public_hex(), st.world.name.clone());
                        let sig = st.ident.sign(&item_msg(wi.kind, &wi.name, &wk, &wn, &key));
                        st.tell(id, &S2C::Grant { item: Item { kind: wi.kind, name: wi.name, world: wk, world_name: wn, owner: key.clone(), sig } });
                    }
                    None => st.tell(id, &S2C::Info { text: "There is nothing here to take.".into() }),
                }
            }
            C2S::Hold { item } => {
                // an item from any world is fine, as long as that world's
                // signature checks out and it was issued to this player's key
                let held = match item {
                    Some(i) if item_valid(&i) && i.owner == key => Some(Held { kind: i.kind, name: clean_text(&i.name, 40), from: clean_text(&i.world_name, 40) }),
                    Some(_) => {
                        st.tell(id, &S2C::Info { text: "That item's signature does not check out.".into() });
                        continue;
                    }
                    None => None,
                };
                st.clients.get_mut(&id).unwrap().player.held = held.clone();
                st.broadcast(&S2C::Held { id, held });
            }
            _ => {}
        }
    }

    let mut st = state.lock().unwrap();
    if let Some(c) = st.clients.remove(&id) {
        println!("- {}", c.player.name);
    }
    st.broadcast(&S2C::Leave { id });
    // drop any file transfers this player was part of, and tell the other side
    let dead: Vec<(u32, u32)> = st.xfers.iter().filter(|(_, x)| x.from == id || x.to == id).map(|(k, x)| (*k, if x.from == id { x.to } else { x.from })).collect();
    for (xfer, other) in dead {
        st.xfers.remove(&xfer);
        st.tell(other, &S2C::FileEnd { xfer, why: "the other person left".into() });
    }
    Ok(())
}

fn command(st: &mut State, id: u32, is_owner: bool, cmd: &str) {
    let mut parts = cmd.splitn(2, ' ');
    let verb = parts.next().unwrap_or("");
    let rest = parts.next().unwrap_or("").trim();
    let info = |st: &State, t: &str| st.tell(id, &S2C::Info { text: t.into() });
    let (px, py) = { let p = &st.clients[&id].player; (p.x, p.y) };
    const OWNER_ONLY: [&str; 11] = ["portal", "unportal", "name", "builder", "builders", "kick", "ban", "unban", "bans", "item", "unitem"];
    if OWNER_ONLY.contains(&verb) && !is_owner {
        return info(st, "Only the world's owner can do that.");
    }
    match verb {
        "who" => {
            let names: Vec<String> = st.clients.values().map(|c| c.player.name.clone()).collect();
            info(st, &format!("Here now: {}", names.join(", ")));
        }
        "help" => {
            info(st, "Anyone: /who  /msg NAME TEXT  /send NAME FILE  /accept  /decline");
            if is_owner {
                info(st, "Owner: /portal ADDR LABEL  /unportal  /name NAME  /item KIND NAME  /unitem");
                info(st, "Owner: /builder NAME  /builders  /kick NAME  /ban NAME  /unban KEY  /bans");
            }
        }
        "msg" => {
            let mut p = rest.splitn(2, ' ');
            let (who, text) = (p.next().unwrap_or(""), p.next().unwrap_or("").trim());
            if text.is_empty() {
                return info(st, "Usage: /msg NAME TEXT");
            }
            match st.find(who) {
                Ok(to) => {
                    let m = S2C::Whisper { from: st.clients[&id].player.name.clone(), to: st.clients[&to].player.name.clone(), text: text.into() };
                    st.tell(to, &m);
                    if to != id {
                        st.tell(id, &m);
                    }
                }
                Err(e) => info(st, &e),
            }
        }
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
        "item" => {
            let mut p = rest.splitn(2, ' ');
            let want = p.next().unwrap_or("");
            let kind = ITEM_NAMES.iter().position(|k| *k == want);
            let name = clean_text(p.next().unwrap_or("").trim(), 30);
            let (Some(kind), false) = (kind, name.is_empty()) else {
                return info(st, &format!("Usage: /item KIND NAME - kinds: {}", ITEM_NAMES.join(" ")));
            };
            st.world.items.retain(|i| !(i.x == px && i.y == py));
            st.world.items.push(WorldItem { x: px, y: py, kind: kind as u8, name });
            st.save();
            st.broadcast(&S2C::Items { items: st.world.items.clone() });
        }
        "unitem" => {
            st.world.items.retain(|i| !(i.x == px && i.y == py));
            st.save();
            st.broadcast(&S2C::Items { items: st.world.items.clone() });
        }
        "builder" => match st.find(rest) {
            Ok(who) => {
                let (k, n) = { let p = &st.clients[&who].player; (p.key.clone(), p.name.clone()) };
                let now = if st.world.builders.contains(&k) {
                    st.world.builders.retain(|b| *b != k);
                    false
                } else {
                    st.world.builders.push(k.clone());
                    true
                };
                st.save();
                st.tell(who, &S2C::Role { can_build: st.can_build(&k) });
                info(st, &format!("{n} {} build here.", if now { "can now" } else { "can no longer" }));
            }
            Err(e) => info(st, &e),
        },
        "builders" => {
            let l: Vec<String> = st.world.builders.iter().map(|k| tag(k)).collect();
            info(st, &format!("Builder keys: {}", if l.is_empty() { "none".into() } else { l.join(" ") }));
        }
        "kick" | "ban" => match st.find(rest) {
            Ok(who) if who == id => info(st, "That's you."),
            Ok(who) => {
                let (k, n) = { let p = &st.clients[&who].player; (p.key.clone(), p.name.clone()) };
                if verb == "ban" && !st.world.bans.contains(&k) {
                    st.world.bans.push(k.clone());
                    st.world.builders.retain(|b| *b != k);
                    st.save();
                }
                // a ban is on the key, so close every session that key has open
                for c in st.clients.values().filter(|c| c.player.key == k || c.player.id == who) {
                    let _ = c.sock.shutdown(std::net::Shutdown::Both);
                }
                info(st, &format!("{n} was {}.", if verb == "ban" { "banned" } else { "kicked" }));
            }
            Err(e) => info(st, &e),
        },
        "unban" => {
            let before = st.world.bans.len();
            if !rest.is_empty() {
                st.world.bans.retain(|b| !b.starts_with(rest));
            }
            st.save();
            info(st, &format!("Removed {} ban(s).", before - st.world.bans.len()));
        }
        "bans" => {
            let l: Vec<String> = st.world.bans.iter().map(|k| tag(k)).collect();
            info(st, &format!("Banned keys: {}", if l.is_empty() { "none".into() } else { l.join(" ") }));
        }
        _ => info(st, "Unknown command. Try /help"),
    }
}
