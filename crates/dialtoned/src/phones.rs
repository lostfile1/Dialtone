//! The chat as a web page, for phones and any computer without Dialtone. It
//! is on the world's own port: a caller that speaks as browsers do gets the
//! page. Off until the owner turns it on.
//!
//! What goes over it is not encrypted, unless whoever runs the world puts it
//! behind something that is. So a phone can talk and nothing more, also when
//! it is linked to somebody's key.

use super::*;
use std::io::{BufRead, Read, Write};
use std::net::Shutdown;
use std::sync::mpsc::Receiver;

const PAGE: &str = include_str!("phone.html");
const HEAD_MAX: usize = 8 << 10;
const BODY_MAX: usize = 8 << 10;
const PHONES_MAX: usize = 100;
const LINKS_MAX: usize = 1000;
/// how long a code can be used
const CODE: Duration = Duration::from_secs(600);

#[derive(Serialize, Deserialize, Default, Clone, Copy, PartialEq, Debug)]
pub enum Open {
    #[default]
    Off,
    /// only phones that belong to someone with a key
    Linked,
    On,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Phones {
    #[serde(default)]
    pub open: Open,
    /// phone: whose it is
    #[serde(default)]
    links: BTreeMap<String, Link>,
}
#[derive(Serialize, Deserialize)]
struct Link {
    key: String,
    since: u64,
}
#[derive(Default)]
pub struct Codes {
    given: Vec<(String, String, Instant)>,
    tried: Option<Bucket>,
}
/// One that is on the line.
pub struct Phone {
    mark: String,
    pace: Bucket,
}

#[derive(Deserialize)]
struct Ask {
    s: String,
    #[serde(default)]
    nick: String,
    #[serde(default)]
    code: String,
    #[serde(default)]
    m: Option<C2S>,
}

/// Does this caller speak as browsers do?
pub fn is_web(s: &TcpStream) -> bool {
    let mut b = [0u8; 5];
    // our own programs begin with a brace
    matches!(s.peek(&mut b), Ok(n) if n > 0 && b[0] != b'{' && [&b"GET "[..], b"POST ", b"HEAD "].iter().any(|v| v.starts_with(&b[..n.min(v.len())])))
}

fn head(code: &str, kind: &str, more: &str) -> String {
    format!("HTTP/1.1 {code}\r\nContent-Type: {kind}; charset=utf-8\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; img-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\nX-Content-Type-Options: nosniff\r\nX-Accel-Buffering: no\r\nReferrer-Policy: no-referrer\r\n{more}\r\n")
}

/// One request after another, so that saying something doesn't take a new
/// connection each time.
pub fn serve(s: TcpStream, state: &Mutex<State>, ip: IpAddr) -> std::io::Result<()> {
    s.set_write_timeout(Some(Duration::from_secs(20)))?;
    let mut rd = BufReader::new(s.try_clone()?);
    while request(&s, &mut rd, state, ip)? {
        s.set_read_timeout(Some(Duration::from_secs(75)))?;
        if rd.fill_buf()?.is_empty() {
            break;
        }
    }
    s.shutdown(Shutdown::Write)
}

/// True if they may ask for more.
fn request(mut s: &TcpStream, rd: &mut BufReader<TcpStream>, state: &Mutex<State>, ip: IpAddr) -> std::io::Result<bool> {
    s.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut lines = rd.by_ref().take(HEAD_MAX as u64);
    let mut first = String::new();
    lines.read_line(&mut first)?;
    let (mut len, mut host, mut origin, mut last) = (0usize, String::new(), None, !first.trim_end().ends_with("1.1"));
    loop {
        let mut l = String::new();
        if lines.read_line(&mut l)? == 0 {
            return Ok(false);
        }
        let l = l.trim_end();
        if l.is_empty() {
            break;
        }
        if let Some((k, v)) = l.split_once(':') {
            match k.to_ascii_lowercase().as_str() {
                "host" => host = v.trim().to_lowercase(),
                "origin" => origin = Some(v.trim().to_lowercase()),
                "content-length" => len = v.trim().parse().unwrap_or(usize::MAX),
                "transfer-encoding" => len = usize::MAX,
                "connection" => last |= v.trim().eq_ignore_ascii_case("close"),
                _ => {}
            }
        }
    }
    let mut f = first.split_whitespace();
    let (verb, path) = (f.next().unwrap_or("").to_string(), f.next().unwrap_or("").split('?').next().unwrap_or("").to_string());
    let answer = |code: &str, kind: &str, body: &str, more: bool| {
        let mut all = head(code, kind, &format!("Content-Length: {}\r\nConnection: {}\r\n", body.len(), if more { "keep-alive" } else { "close" }));
        if verb != "HEAD" {
            all.push_str(body);
        }
        (&mut { s }).write_all(all.as_bytes()).map(|_| more)
    };
    // whoever sends more than fits has nothing to say to us
    if len > BODY_MAX {
        return answer("413 Payload Too Large", "text/plain", "That is too long.", false);
    }
    let mut b = vec![0; len];
    rd.read_exact(&mut b)?;
    let send = |code: &str, kind: &str, body: &str| answer(code, kind, body, !last);
    if state.held().world.phones.open == Open::Off {
        return send("404 Not Found", "text/plain", "This is a Dialtone world. Its chat page for phones is turned off; the owner can turn it on with /phones on.");
    }
    match (verb.as_str(), path.as_str()) {
        ("GET" | "HEAD", "/") => return send("200 OK", "text/html", PAGE),
        ("POST", "/listen" | "/say" | "/link") => {}
        _ => return send("404 Not Found", "text/plain", "There is nothing here."),
    }
    // no other web site speaks for someone who is looking at it
    if origin.is_some_and(|o| o.split_once("://").map(|o| o.1) != Some(host.as_str())) {
        return send("403 Forbidden", "text/plain", "That came from another page.");
    }
    let Some(ask) = serde_json::from_slice::<Ask>(&b).ok().filter(|a| (32..=128).contains(&a.s.len())) else { return send("400 Bad Request", "text/plain", "That made no sense.") };
    let mut st = state.held();
    let mark = sha256_hex(format!("phone|{}|{}", st.ident.public_hex(), ask.s).as_bytes());
    match path.as_str() {
        "/link" => {
            let r = st.link_phone(&mark, &ask.code);
            drop(st);
            match r {
                Ok(()) => send("200 OK", "text/plain", "ok"),
                Err(e) => send("403 Forbidden", "text/plain", e),
            }
        }
        "/say" => {
            let r = st.phone_says(&mark, ask.m);
            drop(st);
            match r {
                Ok(()) => send("200 OK", "text/plain", "ok"),
                Err((code, e)) => send(code, "text/plain", e),
            }
        }
        _ => {
            let r = st.phone_comes(mark, &ask.nick, ip, s.try_clone()?);
            drop(st);
            let (id, rx, waiting) = match r {
                Ok(r) => r,
                Err(e) => return send("403 Forbidden", "text/plain", &e),
            };
            let r = stay(&mut s, rx, &waiting);
            state.held().phone_goes(id);
            r.map(|_| false)
        }
    }
}

/// Pass on what there is to hear, for as long as they listen.
fn stay(s: &mut &TcpStream, rx: Receiver<String>, waiting: &AtomicUsize) -> std::io::Result<()> {
    s.write_all(head("200 OK", "application/x-ndjson", "Connection: close\r\n").as_bytes())?;
    // some browsers hold back the first bytes
    s.write_all(format!("{}\n", " ".repeat(1024)).as_bytes())?;
    loop {
        match rx.recv_timeout(Duration::from_secs(20)) {
            Ok(l) => {
                let r = s.write_all(l.as_bytes()).and_then(|_| s.write_all(b"\n"));
                waiting.fetch_sub(l.len(), Ordering::Relaxed);
                r?;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => s.write_all(b"\n")?,
            Err(_) => return Ok(()),
        }
    }
}

type Line = (u32, Receiver<String>, Arc<AtomicUsize>);

impl State {
    fn phone_comes(&mut self, mark: String, nick: &str, ip: IpAddr, sock: TcpStream) -> Result<Line, String> {
        let link = self.world.phones.links.get(&mark).map(|l| l.key.clone());
        if link.is_none() && self.world.phones.open == Open::Linked {
            return Err("Only phones that are linked can chat here. In Dialtone, type /phone in this world's chat, and put the code in here.".into());
        }
        let linked = link.is_some();
        let key = link.unwrap_or_else(|| mark.clone());
        if let Some(e) = self.refused(&key, ip) {
            return Err(e);
        }
        if self.clients.len() >= self.max_players || self.clients.values().filter(|c| c.phone.is_some()).count() >= PHONES_MAX {
            return Err("This world is full right now.".into());
        }
        // the page was opened anew: the old line is dead
        for old in self.clients.values().filter(|c| c.phone.as_ref().is_some_and(|p| p.mark == mark)).map(|c| c.player.id).collect::<Vec<_>>() {
            if let Some(s) = self.clients[&old].sock.as_ref() {
                let _ = s.shutdown(Shutdown::Both);
            }
            self.phone_goes(old);
        }
        let nick = if linked { self.world.order.name_of(&key).split('#').next().unwrap_or("").to_string() } else { nick.to_string() };
        let name = format!("{}#{} (phone)", clean_nick(&nick), tag(&key));
        let id = self.next_id;
        self.next_id += 1;
        let (x, y) = NOWHERE;
        let player = Player { id, name: name.clone(), key: key.clone(), x, y, look: Look::default(), held: None, sprite: None, bot: 0, badge: self.badge(&key), away: true, phone: true, pose: 0, badges: 0, ride: false };
        let (raw, rx) = channel::<String>();
        let waiting = Arc::new(AtomicUsize::new(0));
        let tx = Queue { tx: raw, waiting: waiting.clone() };
        tx.send(serde_json::json!({"t": "You", "id": id, "name": name, "world": self.world.name, "linked": linked, "people": self.people_in(MAIN).iter().map(|p| serde_json::json!({"id": p.id, "name": p.name, "away": p.away, "bot": p.bot})).collect::<Vec<_>>()}).to_string());
        self.cast(MAIN, &S2C::Join { player: player.clone() });
        println!("+ {name}");
        self.clients.insert(id, Client { phone: Some(Phone { mark, pace: Bucket::new(1.0, 8.0) }), real: 11, sock: Some(sock), place: ip, ..Client::unseen(tx, player) });
        self.tell_said(id);
        self.came(id);
        self.show_channels(id);
        Ok((id, rx, waiting))
    }
    fn phone_goes(&mut self, id: u32) {
        if let Some(c) = self.clients.remove(&id) {
            println!("- {}", c.player.name);
            self.cast(&c.room, &S2C::Leave { id });
        }
    }
    fn phone_says(&mut self, mark: &str, m: Option<C2S>) -> Result<(), (&'static str, &'static str)> {
        let (Some((id, key)), Some(m)) = (self.clients.values().find(|c| c.phone.as_ref().is_some_and(|p| p.mark == mark)).map(|c| (c.player.id, c.player.key.clone())), m) else { return Err(("409 Conflict", "The connection was lost.")) };
        match &m {
            C2S::Say { .. } | C2S::Read { .. } | C2S::Unsay { .. } => {}
            C2S::Chat { text } if !text.trim_start().starts_with('/') => {}
            _ => return Err(("403 Forbidden", "That can't be done from a phone.")),
        }
        if !self.clients.get_mut(&id).unwrap().phone.as_mut().unwrap().pace.take() {
            return Err(("429 Too Many Requests", "Slow down a little: that was not said."));
        }
        handle(self, id, &key, m, &mut Instant::now());
        Ok(())
    }

    fn link_phone(&mut self, mark: &str, code: &str) -> Result<(), &'static str> {
        let c = &mut self.codes;
        c.given.retain(|g| g.2.elapsed() < CODE);
        // nobody gets far by guessing
        if !c.tried.get_or_insert_with(|| Bucket::new(0.5, 20.0)).take() {
            return Err("Too many codes were tried. Wait a minute.");
        }
        let code: String = code.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let i = c.given.iter().position(|g| g.0 == code).ok_or("That code isn't right, or it is too old. /phone in Dialtone gives a new one.")?;
        let key = c.given.remove(i).1;
        let l = &mut self.world.phones.links;
        if l.len() >= LINKS_MAX {
            let old = l.iter().min_by_key(|l| l.1.since).map(|l| l.0.clone()).unwrap();
            l.remove(&old);
        }
        l.insert(mark.into(), Link { key: key.clone(), since: now() });
        self.save();
        for c in self.clients.values().filter(|c| c.player.key == key && c.phone.is_none()) {
            self.info(c.player.id, "A phone is linked to you here now. /phone off unlinks it.");
        }
        Ok(())
    }
    /// `/phone` gives a code for one's own.
    pub fn phone_command(&mut self, id: u32, key: &str, rest: &str) {
        if rest.trim() == "off" {
            let l = &mut self.world.phones.links;
            let n = l.len();
            l.retain(|_, l| l.key != key);
            let n = n - l.len();
            self.save();
            for c in self.clients.values().filter(|c| c.player.key == key && c.phone.is_some()) {
                if let Some(s) = &c.sock {
                    let _ = s.shutdown(Shutdown::Both);
                }
            }
            return self.info(id, &match n { 0 => "No phone is linked to you here.".to_string(), 1 => "Your phone is no longer linked.".into(), n => format!("{n} phones are no longer linked.") });
        }
        if self.world.phones.open == Open::Off {
            return self.info(id, if self.is_owner(key) { "The chat page for phones is off. /phones on turns it on, /phones linked only for people of this world." } else { "This world has no chat page for phones. Its owner can turn it on." });
        }
        let code = sha256_hex(nonce().as_bytes())[..10].to_string();
        self.codes.given.retain(|g| g.1 != key && g.2.elapsed() < CODE);
        self.codes.given.push((code.clone(), key.into(), Instant::now()));
        if self.clients[&id].real >= 11 {
            self.tell(id, &S2C::PhoneCode { code });
        } else {
            self.info(id, &format!("On your phone, open http://THIS-WORLD'S-ADDRESS/#{code} within ten minutes."));
        }
    }
    /// `/phones on` is for the owner.
    pub fn phones_command(&mut self, id: u32, rest: &str) {
        let open = match rest.trim() {
            "on" => Open::On,
            "linked" => Open::Linked,
            "off" => Open::Off,
            _ => {
                let t = match self.world.phones.open { Open::Off => "off", Open::Linked => "on, for phones that are linked", Open::On => "on, for everyone" };
                return self.info(id, &format!("The chat page for phones is {t}. /phones on, /phones linked or /phones off."));
            }
        };
        self.world.phones.open = open;
        self.note_by(id, format!("set the chat page for phones to {open:?}").to_lowercase());
        for c in self.clients.values().filter(|c| c.phone.as_ref().is_some_and(|p| open == Open::Off || (open == Open::Linked && !self.world.phones.links.contains_key(&p.mark)))) {
            if let Some(s) = &c.sock {
                let _ = s.shutdown(Shutdown::Both);
            }
        }
        self.info(id, match open {
            Open::Off => "The chat page for phones is off.",
            Open::Linked => "People can chat from a phone at this world's address in a browser, once they have linked it with /phone. What goes over it is not encrypted.",
            Open::On => "Anyone can chat from a browser now, at http:// and this world's address with its port. What goes over it is not encrypted. /phone links your own phone to you.",
        });
    }
}
