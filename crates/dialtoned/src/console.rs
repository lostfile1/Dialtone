//! Looking after a world from outside it: from a terminal on the same
//! machine, and from a web page.

use super::*;
use std::io::{BufRead, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};

/// Stands for whoever sits at the server. No visitor can have it: theirs
/// are 64 digits.
pub const CONSOLE: &str = "console";

/// What makes sense without standing anywhere.
pub const WORKS: [&str; 47] = ["coins", "price", "contest", "top", "museum", "auctions", "daily", "club", "storage", "phones", "channel", "rollback", "recent", "update", "rank", "ranks", "admin", "admins", "homelist", "unhome", "who", "say", "rooms", "name", "homes", "drops", "builder", "builders", "helper", "helpers", "voices", "backup", "backups", "mute", "unmute", "mutes", "kick", "ban", "unban", "bans", "newcomers", "log", "time", "weather", "season", "bots", "help"];

impl State {
    /// Do what a line says and give back what a person would have read.
    pub fn console(&mut self, line: &str) -> Vec<String> {
        let line = clean_text(line.trim().trim_start_matches('/'), 400);
        let (verb, rest) = line.split_once(' ').map_or((line.as_str(), ""), |(a, b)| (a, b.trim()));
        if !WORKS.contains(&verb) {
            return vec![if verb.is_empty() { "Type help to see what there is.".into() } else { format!("\"{verb}\" can't be done from here. Type help to see what can.") }];
        }
        match verb {
            "help" => {
                return [
                    "who                      everyone here",
                    "say TEXT                 a notice to everyone",
                    "kick, ban NAME WHY       put someone out; unban, bans",
                    "mute NAME MINUTES WHY    also unmute, mutes",
                    "log, log 40, log NAME    who did what",
                    "admin NAME, admins       who may change the world outside, and keep order",
                    "helper NAME, helpers     who may keep order",
                    "ranks, rank             all ranks; how to make and change them",
                    "builder NAME, builders   who may make a home",
                    "rollback NAME 2h         take back what someone changed: 30m, 2h, 3d or all",
                    "newcomers                let in only people who were here before, or all",
                    "homelist, unhome NAME    everyone's homes, the longest unvisited first; remove one",
                    "homes, drops, voices     turn on or off: homes for visitors, dropping files, talking out loud",
                    "channel                  chat channels: new, write, read, topic, remove",
                    "club                     clubs: list them, close one, or say who may start one",
                    "phones on, linked, off   the chat as a web page, for phones",
                    "storage                  who may keep files here, and how much",
                    "daily on, off, now       a letter to the owner about each day; daily shows today so far",
                    "coins give NAME 50       hand out coins; also take, list, or a NAME to see what they have",
                    "price THING COINS        what furniture, hats, the bike and the boat cost; price lists them",
                    "contest fish 10 100      a fishing contest of 10 minutes for 100 coins; contest stop; top",
                    "recent                   show people who come in what was said lately, or not",
                    "update                   look for a newer version and put it in",
                    "name TEXT                call the world something else",
                    "time, weather, season, rooms, bots, backup, backups",
                ].map(String::from).into();
            }
            "say" => {
                if rest.is_empty() {
                    return vec!["Usage: say TEXT".into()];
                }
                let text = format!("Notice: {rest}");
                for id in self.clients.keys().copied().collect::<Vec<_>>() {
                    self.info(id, &text);
                }
                return vec![format!("Told {}.", if self.clients.len() == 1 { "one person".into() } else { format!("{} people", self.clients.len()) })];
            }
            "bots" => {
                let v: Vec<String> = self.world.folk.iter().map(|b| b.line()).collect();
                return if v.is_empty() { vec!["No bots live here. In the world: /bot NAME".into()] } else { v };
            }
            _ => {}
        }
        // stand in the world for a moment, unseen, and listen to the answer
        let (raw, rx) = channel();
        let id = self.next_id;
        self.next_id += 1;
        let player = Player { id, name: "The console".into(), key: CONSOLE.into(), x: 0, y: 0, look: Look::default(), held: None, sprite: None, bot: 0, badge: None, away: false, phone: false, pose: 0, badges: 0, ride: false };
        self.clients.insert(id, Client { ver: PROTO, ..Client::unseen(Queue { tx: raw, waiting: Arc::default() }, player) });
        command(self, id, true, &format!("{verb} {rest}"));
        self.clients.remove(&id);
        rx.try_iter()
            .filter_map(|s| match serde_json::from_str(&s) {
                Ok(S2C::Info { text } | S2C::Error { text }) => Some(text),
                _ => None,
            })
            .collect()
    }

    fn status(&self, began: Instant) -> serde_json::Value {
        let mut people: Vec<&Client> = self.clients.values().collect();
        people.sort_by(|a, b| a.player.name.cmp(&b.player.name));
        let people: Vec<serde_json::Value> = people.iter().map(|c| serde_json::json!({
            "name": c.player.name, "key": c.player.key, "room": if c.room == MAIN { "outside" } else { &c.room }, "bot": c.player.bot != 0,
            "rank": self.rank(&c.player.key), "ranks": self.ranks_of(&c.player.key), "prefix": c.player.badge.as_ref().map(|b| &b.text), "muted": self.muted(&c.player.key).map(|s| s.div_ceil(60)),
        })).collect();
        let backups: Vec<serde_json::Value> = backup::list(&self.backup.root).iter().take(20).map(|(n, m)| serde_json::json!({"name": n, "made": m.made, "mb": m.size().div_ceil(1 << 20)})).collect();
        serde_json::json!({
            "name": self.world.name, "key": self.ident.public_hex(), "version": env!("CARGO_PKG_VERSION"), "up": began.elapsed().as_secs(), "now": now(), "max": self.max_players,
            "people": people, "rooms": self.world.rooms.values().filter(|r| !r.at_home).count(), "bots": self.world.folk.iter().map(|b| b.line()).collect::<Vec<_>>(),
            "homes": self.world.homes, "places": self.homes_status(), "drops": self.world.open_drops, "time": self.time_words(), "weather": self.weather().name(),
            "ranks": self.ranks_status(), "phones": format!("{:?}", self.world.phones.open).to_lowercase(),
        "storage": self.storage_status(), "backups": backups, "backup_trouble": self.backup.failed, "order": self.order_status(),
        })
    }
}

/// Take lines from others on this machine who may write to the world's own
/// folder.
pub fn listen(state: Arc<Mutex<State>>, path: PathBuf) {
    // we hold the world's lock, so one that is there is left over
    let _ = std::fs::remove_file(&path);
    let l = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => return eprintln!("no console: {}: {e}", path.display()),
    };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let state = state.clone();
            std::thread::spawn(move || {
                let Ok(mut out) = s.try_clone() else { return };
                let mut rd = BufReader::new(s).lines();
                while let Some(Ok(line)) = rd.next() {
                    let mut said = vec!["That went wrong. What is above in the server's own window says why.".to_string()];
                    safely(|| said = state.held().console(&line));
                    // an empty line ends each answer
                    let text: String = said.iter().map(|l| format!("{}\n", if l.is_empty() { " " } else { l })).collect();
                    if out.write_all(format!("{text}\n").as_bytes()).is_err() {
                        break;
                    }
                }
            });
        }
    });
}

/// The other end: say one thing, or whatever is typed.
pub fn talk(path: &std::path::Path, one: Option<String>) -> Result<(), String> {
    // one that has only just started, or starts again, takes a moment
    let began = Instant::now();
    let s = loop {
        match UnixStream::connect(path) {
            Ok(s) => break s,
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied || began.elapsed() > Duration::from_secs(3) => return Err(format!("that world isn't running, or isn't yours to look after ({e})")),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    let mut out = s.try_clone().map_err(|e| e.to_string())?;
    let mut rd = BufReader::new(s);
    let mut ask = |line: &str| -> Result<(), String> {
        out.write_all(format!("{}\n", clean_text(line, 1000)).as_bytes()).map_err(|_| "the world has stopped".to_string())?;
        loop {
            let mut l = String::new();
            if rd.read_line(&mut l).map_err(|e| e.to_string())? == 0 {
                return Err("the world has stopped".into());
            }
            if l == "\n" {
                return Ok(());
            }
            print!("{l}");
        }
    };
    if let Some(l) = one {
        return ask(&l);
    }
    println!("Type help to see what there is, and quit to leave. The world runs on.");
    loop {
        print!("> ");
        let _ = std::io::stdout().flush();
        let mut l = String::new();
        if std::io::stdin().read_line(&mut l).map_err(|e| e.to_string())? == 0 || matches!(l.trim(), "quit" | "exit") {
            return Ok(());
        }
        if !l.trim().is_empty() {
            ask(&l)?;
        }
    }
}

// ---- the web page ----

const PAGE: &str = include_str!("console.html");
const HEAD_MAX: usize = 16 << 10;
const BODY_MAX: usize = 4096;

/// The password for the page, made the first time.
pub fn web_key(path: &std::path::Path) -> std::io::Result<String> {
    if let Ok(s) = std::fs::read_to_string(path) {
        if s.trim().len() >= 16 {
            return Ok(s.trim().into());
        }
    }
    let k = nonce()[..24].to_string();
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    f.write_all(format!("{k}\n").as_bytes())?;
    Ok(k)
}

/// Takes the same time wherever the first difference is.
fn alike(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

pub fn web(listener: TcpListener, state: Arc<Mutex<State>>, key: String) {
    let began = Instant::now();
    let busy = Arc::new(AtomicUsize::new(0));
    // when wrong passwords came lately
    let wrong: Arc<Mutex<Vec<Instant>>> = Arc::default();
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            if busy.load(Ordering::Relaxed) >= 24 {
                continue;
            }
            busy.fetch_add(1, Ordering::Relaxed);
            let (state, key, busy, wrong) = (state.clone(), key.clone(), busy.clone(), wrong.clone());
            std::thread::spawn(move || {
                safely(|| drop(answer(s, &state, &key, &wrong, began)));
                busy.fetch_sub(1, Ordering::Relaxed);
            });
        }
    });
}

fn answer(mut s: TcpStream, state: &Mutex<State>, key: &str, wrong: &Mutex<Vec<Instant>>, began: Instant) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.set_write_timeout(Some(Duration::from_secs(10)))?;
    let mut rd = BufReader::new(s.try_clone()?.take((HEAD_MAX + BODY_MAX) as u64));
    let mut first = String::new();
    rd.read_line(&mut first)?;
    let (mut given, mut len) = (String::new(), 0usize);
    loop {
        let mut l = String::new();
        if rd.read_line(&mut l)? == 0 {
            return Ok(());
        }
        let l = l.trim_end();
        if l.is_empty() {
            break;
        }
        if let Some((k, v)) = l.split_once(':') {
            match k.to_ascii_lowercase().as_str() {
                "x-key" => given = v.trim().into(),
                "content-length" => len = v.trim().parse().unwrap_or(usize::MAX),
                _ => {}
            }
        }
    }
    let mut f = first.split_whitespace();
    let (verb, path) = (f.next().unwrap_or(""), f.next().unwrap_or(""));
    let mut send = |code: &str, kind: &str, body: &str| {
        write!(s, "HTTP/1.1 {code}\r\nContent-Type: {kind}; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; img-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{body}", body.len())?;
        s.flush()?;
        s.shutdown(Shutdown::Write)
    };
    if verb == "GET" && path == "/" {
        return send("200 OK", "text/html", PAGE);
    }
    if !matches!((verb, path), ("GET", "/status") | ("POST", "/do")) {
        return send("404 Not Found", "text/plain", "There is nothing here.");
    }
    // the password comes in a header that no other web site can send for us
    let tired = {
        let mut w = wrong.held();
        w.retain(|t| t.elapsed() < Duration::from_secs(60));
        w.len() >= 10
    };
    if tired || !alike(&given, key) {
        if !tired && !given.is_empty() {
            wrong.held().push(Instant::now());
        }
        return send(if tired { "429 Too Many Requests" } else { "401 Unauthorized" }, "text/plain", if tired { "Too many wrong passwords. Wait a minute." } else { "Wrong password." });
    }
    if path == "/status" {
        let v = state.held().status(began);
        return send("200 OK", "application/json", &v.to_string());
    }
    if len > BODY_MAX {
        return send("413 Content Too Large", "text/plain", "Too long.");
    }
    let mut body = vec![0; len];
    rd.read_exact(&mut body)?;
    let said = state.held().console(&String::from_utf8_lossy(&body));
    send("200 OK", "application/json", &serde_json::json!(said).to_string())
}
