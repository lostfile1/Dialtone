//! What every Dialtone client program shares: connecting to worlds, and the
//! user's own records (known worlds, bookmarks, friends, letters, items).
//! All of it is plain files on the user's disk.

pub mod furniture;
pub mod news;
pub mod shared;
pub mod store;
pub mod talk;

use proto::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::io::BufReader;
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Duration;

pub use dtkeep::{home, write_private as write_file};

/// Change a list that other programs may change too, and give it back.
fn change<T: Clone + PartialEq>(load: fn() -> T, save: fn(&T) -> std::io::Result<()>, f: impl FnOnce(&mut T)) -> std::io::Result<T> {
    let _turn = dtkeep::lock();
    let had = load();
    let mut new = had.clone();
    f(&mut new);
    if new != had {
        save(&new)?;
    }
    Ok(new)
}

pub fn identity() -> std::io::Result<Identity> {
    Identity::load_or_create(&config_dir().join("identity.key"))
}

pub fn nick() -> String {
    std::fs::read_to_string(config_dir().join("nick")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| std::env::var("USER").unwrap_or_else(|_| "guest".into()))
}

/// A name as we show it. The tag always comes from the key itself, so not
/// even a world's host can make one person look like another.
pub fn true_name(name: &str, key: &str) -> String {
    let nick = clean_text(name.split('#').next().unwrap_or(""), 16);
    format!("{}#{}", if nick.is_empty() { "guest" } else { &nick }, tag(key))
}

// ---- addresses ----

/// Split `host[:port][/key]`. The key may be shortened to 16 digits or more.
///
/// `key@host[:port]` is a world that is reached through another one: the
/// host passes calls on to it. The key stays part of such an address, as
/// several worlds can be behind one host.
pub fn parse_addr(s: &str) -> (String, Option<String>) {
    if let Some((k, host)) = s.trim().split_once('@') {
        let k = k.trim().to_lowercase();
        if unhex(&k).is_some_and(|b| b.len() == 32) {
            return (format!("{k}@{}", parse_addr(host).0), Some(k));
        }
    }
    let (a, k) = match s.trim().split_once('/') {
        Some((a, k)) => (a, Some(k.trim().to_lowercase())),
        None => (s.trim(), None),
    };
    let has_port = a.rsplit_once(':').is_some_and(|(h, p)| p.parse::<u16>().is_ok() && (!h.contains(':') || h.ends_with(']')));
    let a = if has_port {
        a.to_string()
    } else if a.contains(':') && !a.starts_with('[') {
        format!("[{a}]:{DEFAULT_PORT}")
    } else {
        format!("{a}:{DEFAULT_PORT}")
    };
    (a, k.filter(|k| !k.is_empty()))
}

/// Take the place inside a world off an address: `host/key/mira/cellar` or
/// `host/mira`. A key is 16 or more digits of 0-9 and a-f, which no home may
/// be called.
pub fn split_place(s: &str) -> (String, Option<String>) {
    let Some((host, rest)) = s.trim().split_once('/') else { return (s.trim().into(), None) };
    let (first, more) = rest.split_once('/').unwrap_or((rest, ""));
    let key = first.len() >= 16 && first.bytes().all(|b| b.is_ascii_hexdigit());
    let (addr, place) = if key || first.is_empty() { (if key { format!("{host}/{first}") } else { host.into() }, more) } else { (host.into(), rest) };
    let place = clean_text(place.trim_matches('/'), 80);
    (addr, (!place.is_empty()).then_some(place))
}

/// The world behind the host, if it is reached that way, and the host.
pub fn split_addr(addr: &str) -> (Option<&str>, &str) {
    addr.split_once('@').map_or((None, addr), |(k, h)| (Some(k), h))
}

/// An address as people want to see it.
pub fn short_addr(addr: &str) -> String {
    match split_addr(addr) {
        (Some(k), h) => format!("{}..@{h}", k.chars().take(8).collect::<String>()),
        (None, h) => h.into(),
    }
}

pub fn known_key(addr: &str) -> Option<String> {
    let text = std::fs::read_to_string(config_dir().join("known_worlds")).unwrap_or_default();
    text.lines().filter_map(|l| l.split_once(' ')).find(|(a, _)| *a == addr).map(|(_, k)| k.trim().to_string())
}

/// Expect this key at an address we haven't been to.
pub fn expect_key(addr: &str, key: &str) {
    if known_key(addr).is_none() {
        remember_key(addr, key);
    }
}

fn remember_key(addr: &str, key: &str) {
    if known_key(addr).is_none() {
        let p = config_dir().join("known_worlds");
        let _turn = dtkeep::lock();
        let text = std::fs::read_to_string(&p).unwrap_or_default();
        let _ = write_file(&p, &format!("{text}{addr} {key}\n"));
    }
}

/// (address, name)
pub fn bookmarks() -> Vec<(String, String)> {
    match std::fs::read_to_string(config_dir().join("worlds")) {
        Ok(s) => s.lines().filter_map(|l| l.split_once('\t').map(|(a, n)| (a.to_string(), n.to_string()))).collect(),
        Err(_) => vec![],
    }
}

pub fn change_bookmarks(f: impl FnOnce(&mut Vec<(String, String)>)) -> Vec<(String, String)> {
    change(bookmarks, |b| save_bookmarks(b), f).unwrap_or_else(|_| bookmarks())
}
fn save_bookmarks(b: &[(String, String)]) -> std::io::Result<()> {
    let text: String = b.iter().map(|(a, n)| format!("{a}\t{n}\n")).collect();
    write_file(&config_dir().join("worlds"), &text)
}

/// When the friends and the ignored were last changed, to see that they were.
pub fn lists_changed() -> [Option<std::time::SystemTime>; 2] {
    ["friends", "ignored"].map(|n| std::fs::metadata(config_dir().join(n)).and_then(|m| m.modified()).ok())
}

// ---- friends ----
#[derive(Clone, PartialEq, Debug)]
pub struct Friend {
    pub key: String,
    pub name: String,
}

pub fn friends() -> Vec<Friend> {
    let s = std::fs::read_to_string(config_dir().join("friends")).unwrap_or_default();
    s.lines().filter_map(|l| l.split_once('\t')).map(|(k, n)| Friend { key: k.into(), name: true_name(n, k) }).collect()
}

pub fn change_friends(f: impl FnOnce(&mut Vec<Friend>)) -> Vec<Friend> {
    change(friends, |f| save_friends(f), f).unwrap_or_else(|_| friends())
}
fn save_friends(f: &[Friend]) -> std::io::Result<()> {
    let text: String = f.iter().map(|f| format!("{}\t{}\n", f.key, f.name)).collect();
    write_file(&config_dir().join("friends"), &text)
}

// ---- notes about people ----
/// What you wrote down about someone, by their key. It stays on this computer.
pub fn notes() -> Vec<(String, String)> {
    let s = std::fs::read_to_string(config_dir().join("notes")).unwrap_or_default();
    s.lines().filter_map(|l| l.split_once('\t')).map(|(k, n)| (k.to_string(), n.to_string())).collect()
}
pub fn note_of(key: &str) -> String {
    notes().into_iter().find(|n| n.0 == key).map(|n| n.1).unwrap_or_default()
}
/// An empty one takes it away.
pub fn set_note(key: &str, text: &str) -> Vec<(String, String)> {
    let text = clean_text(text, 120);
    let save = |v: &Vec<(String, String)>| write_file(&config_dir().join("notes"), &v.iter().map(|(k, n)| format!("{k}\t{n}\n")).collect::<String>());
    change(notes, save, |v| {
        v.retain(|n| n.0 != key);
        if !text.is_empty() {
            v.push((key.to_string(), text));
        }
    })
    .unwrap_or_else(|_| notes())
}
/// A key as someone gave it: 64 letters and digits, whatever is around them.
pub fn key_in(text: &str) -> Option<String> {
    let t = text.trim().to_lowercase();
    let k = t.rsplit('/').next().unwrap_or(&t);
    (k.len() == 64 && k.bytes().all(|b| b.is_ascii_hexdigit())).then(|| k.to_string())
}

// ---- items: one real file each ----
pub fn items_dir() -> PathBuf {
    home().join("Dialtone").join("Items")
}

pub fn safe_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let s: String = base.chars().map(|c| if c.is_alphanumeric() || "._- ()".contains(c) { c } else { '_' }).take(80).collect();
    let s = s.trim_start_matches('.').trim().to_string();
    if s.is_empty() { "file".into() } else { s }
}

/// A path in `dir` that does not exist yet.
pub fn fresh_path(dir: &Path, name: &str) -> PathBuf {
    let _ = std::fs::create_dir_all(dir);
    let safe = safe_name(name);
    let mut p = dir.join(&safe);
    let mut n = 1;
    while p.symlink_metadata().is_ok() {
        n += 1;
        p = dir.join(format!("{n}-{safe}"));
    }
    p
}

pub fn read_item(path: &Path) -> Option<Item> {
    if std::fs::metadata(path).ok()?.len() > 8192 {
        return None;
    }
    serde_json::from_str::<Item>(&std::fs::read_to_string(path).ok()?).ok().filter(item_valid)
}

/// The folder in Items for a kind of item: what is caught, dug up and grown
/// is kept apart from the rest.
pub fn item_folder(kind: u8) -> Option<&'static str> {
    match kind {
        proto::KIND_FISH => Some("Fish"),
        proto::KIND_FIND => Some("Dug up"),
        proto::KIND_CROP => Some("Grown"),
        proto::KIND_MEAL => Some("Meals"),
        _ => None,
    }
}

/// The items right in a folder that are really `me`'s.
pub fn items_in(dir: &Path, me: &str) -> Vec<(PathBuf, Item)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut v: Vec<(PathBuf, Item)> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "item")).filter_map(|p| read_item(&p).map(|i| (p, i))).filter(|(_, i)| i.owner == me).collect();
    v.sort_by(|a, b| a.1.name.cmp(&b.1.name).then(a.1.id.cmp(&b.1.id)));
    v
}
/// The folders in the Items folder, by name.
pub fn item_folders() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(items_dir()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).take(200).collect();
    v.sort();
    v
}
/// All of `me`'s items: those in the Items folder and in the folders in it.
pub fn items(me: &str) -> Vec<(PathBuf, Item)> {
    let mut v = items_in(&items_dir(), me);
    for d in item_folders() {
        v.extend(items_in(&d, me));
    }
    v.sort_by(|a, b| a.1.name.cmp(&b.1.name).then(a.1.id.cmp(&b.1.id)));
    v
}

pub fn save_item(i: &Item) -> std::io::Result<()> {
    let dir = item_folder(i.kind).map_or_else(items_dir, |f| items_dir().join(f));
    let p = fresh_path(&dir, &format!("{}.item", i.name));
    write_file(&p, &serde_json::to_string_pretty(i).map_err(std::io::Error::other)?)
}
/// Put what lies loose in the Items folder into the folder of its kind.
/// How many were moved.
pub fn sort_items(me: &str) -> usize {
    let mut n = 0;
    for (p, i) in items_in(&items_dir(), me) {
        let Some(f) = item_folder(i.kind) else { continue };
        let to = fresh_path(&items_dir().join(f), &p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        n += std::fs::rename(&p, &to).is_ok() as usize;
    }
    n
}

/// How long ago a time was, in words.
pub fn ago(t: u64) -> String {
    match now().saturating_sub(t) {
        0..=90 => "just now".into(),
        s @ 91..=5400 => format!("{} min ago", s / 60),
        s @ 5401..=129_600 => format!("{} h ago", s / 3600),
        s => format!("{} days ago", s / 86_400),
    }
}

// ---- letters ----
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Letter {
    /// the other person, whichever way it went
    pub key: String,
    pub name: String,
    pub text: String,
    pub time: u64,
    pub world: String,
    pub sent: bool,
    pub read: bool,
}

pub fn letters() -> Vec<Letter> {
    std::fs::read_to_string(config_dir().join("mail.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn change_letters(f: impl FnOnce(&mut Vec<Letter>)) -> std::io::Result<Vec<Letter>> {
    change(letters, |l| save_letters(l), f)
}
fn save_letters(l: &[Letter]) -> std::io::Result<()> {
    write_file(&config_dir().join("mail.json"), &serde_json::to_string(l).map_err(std::io::Error::other)?)
}

/// Open sealed mail and file it. Returns who each new letter is from, or an
/// error if it couldn't be saved (then the world must keep its copy).
pub fn keep_mail(me: &Identity, world: &str, mails: &[Mail]) -> std::io::Result<Vec<String>> {
    let opened: Vec<Letter> = mails.iter().filter_map(|m| {
        let (time, text) = pm_open(me, &m.from_key, &m.data)?;
        Some(Letter { key: m.from_key.clone(), name: true_name(&m.from_name, &m.from_key), text, time, world: world.into(), sent: false, read: false })
    }).collect();
    let mut new = vec![];
    change_letters(|all| for l in opened {
        if !all.iter().any(|o| !o.sent && o.key == l.key && o.time == l.time && o.text == l.text) {
            new.push(l.name.clone());
            all.push(l);
        }
    })?;
    Ok(new)
}

// ---- connecting ----
pub struct Wire {
    pub stream: TcpStream,
    pub rd: BufReader<TcpStream>,
    pub sealer: Sealer,
    pub opener: Opener,
    pub world_key: String,
    their_nonce: String,
    my_eph: String,
    world_eph: String,
}

impl Wire {
    pub fn send(&mut self, m: &C2S) -> Result<(), String> {
        self.sealer.send(&mut self.stream, m).map_err(|e| e.to_string())
    }
    pub fn recv(&mut self) -> Result<S2C, String> {
        self.opener.recv(&mut self.rd).map_err(|e| in_words(&e))
    }
}

/// What went wrong, for someone who has never heard of a socket.
fn in_words(e: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    let s = e.to_string();
    match e.kind() {
        ConnectionRefused => "nobody answers there. Is that world running?".into(),
        TimedOut | WouldBlock => "there was no answer. It may be switched off, or behind a firewall".into(),
        UnexpectedEof | ConnectionReset | BrokenPipe => "it hung up".into(),
        HostUnreachable | NetworkUnreachable | NetworkDown => "it can't be reached. Are you online?".into(),
        _ if s.contains("lookup address") => "there is no such address".into(),
        Unsupported => "it runs a different version of Dialtone, and this can't be done between the two. Update the older one".into(),
        InvalidData => "whatever answers there is not a Dialtone world".into(),
        _ => s,
    }
}

/// Shake hands with a world and check its key: against `expect` if we were
/// told what it should be, and against what we saw on earlier visits.
pub fn dial(addr: &str, expect: Option<&str>, wait: Duration) -> Result<Wire, String> {
    let e = |x: std::io::Error| in_words(&x);
    let (behind, host) = split_addr(addr);
    // a name can stand for several addresses, not all of which work here
    let mut met = Err("address not found".to_string());
    for sock in host.to_socket_addrs().map_err(e)?.take(4) {
        met = TcpStream::connect_timeout(&sock, wait).map_err(e);
        if met.is_ok() {
            break;
        }
    }
    let mut stream = met?;
    stream.set_nodelay(true).ok();
    stream.set_read_timeout(Some(wait + Duration::from_secs(3))).map_err(e)?;
    stream.set_write_timeout(Some(Duration::from_secs(15))).map_err(e)?;
    let mut rd = BufReader::new(stream.try_clone().map_err(e)?);
    let my_nonce = nonce();
    let eph = EphKey::new();
    let my_eph = eph.public_hex();
    if let Some(k) = behind {
        stream.set_read_timeout(Some(wait + Duration::from_secs(10))).map_err(e)?;
        write_msg(&mut stream, &C2S::Through { key: k.into() }).map_err(e)?;
    }
    write_msg(&mut stream, &C2S::Hello { nonce: my_nonce.clone(), eph: my_eph.clone() }).map_err(e)?;
    let (world_key, their_nonce, world_eph, sig) = match read_msg(&mut rd) {
        Ok(S2C::Hello { world_key, nonce, eph, sig }) => (world_key, nonce, eph, sig),
        // from the world that passes calls on
        Ok(S2C::Error { text }) => return Err(clean_text(&text, 200)),
        Err(x) if behind.is_some() && x.kind() == std::io::ErrorKind::UnexpectedEof => return Err(format!("{host} does not pass calls on")),
        Err(x) => return Err(e(x)),
        Ok(_) => return Err("unexpected reply".into()),
    };
    if !verify(&world_key, &world_msg(&my_nonce, &my_eph, &world_eph), &sig) {
        return Err("the world could not prove it holds its key".into());
    }
    if behind.is_some_and(|k| k != world_key) {
        return Err("that is NOT the world you were sent to (its key is different). Refusing.".into());
    }
    if let Some(k) = expect {
        if k.len() < 16 || !world_key.starts_with(k) {
            return Err("that is NOT the world you were sent to (its key is different). Refusing.".into());
        }
    }
    if known_key(addr).is_some_and(|k| k != world_key) {
        return Err(format!("{addr} now shows a DIFFERENT world key. Refusing. (Edit known_worlds if this is expected.)"));
    }
    let (sealer, opener) = eph.session(&my_eph, &world_eph, true).ok_or("could not agree on session keys")?;
    Ok(Wire { stream, rd, sealer, opener, world_key, their_nonce, my_eph, world_eph })
}

/// Ask a world to pass calls on to the one whose key this is.
pub fn post(w: &mut Wire, world: &Identity) -> Result<(), String> {
    let sig = world.sign(&post_msg(&w.their_nonce, &w.world_key, &w.my_eph, &w.world_eph));
    w.send(&C2S::Post { key: world.public_hex(), sig })?;
    match w.recv() {
        Ok(S2C::Posted) => Ok(()),
        Ok(S2C::Error { text }) => Err(clean_text(&text, 200)),
        // one that has never heard of this just hangs up
        _ => Err("it doesn't pass calls on".into()),
    }
}

#[derive(Clone, Default)]
pub struct Me {
    pub nick: String,
    pub look: Look,
    pub sprite: Option<String>,
    pub visible_to: Vec<String>,
    /// this is a program speaking, not a person
    pub bot: bool,
}

/// Log in on a fresh wire, and from now on remember this world's key.
pub fn login(w: &mut Wire, addr: &str, id: &Identity, me: &Me, quiet: bool) -> Result<S2C, String> {
    login_as(w, addr, id, me, quiet, false, false)
}

/// Log in without going inside, to keep shared folders in step.
pub fn login_sync(w: &mut Wire, addr: &str, id: &Identity, me: &Me) -> Result<S2C, String> {
    login_as(w, addr, id, me, true, true, false)
}

/// Log in only to talk and listen.
pub fn login_chat(w: &mut Wire, addr: &str, id: &Identity, me: &Me) -> Result<S2C, String> {
    login_as(w, addr, id, me, false, false, true)
}

fn login_as(w: &mut Wire, addr: &str, id: &Identity, me: &Me, quiet: bool, sync: bool, chat: bool) -> Result<S2C, String> {
    remember_key(addr, &w.world_key);
    let sig = id.sign(&login_msg(&w.their_nonce, &w.world_key, &w.my_eph, &w.world_eph));
    w.send(&C2S::Login { ver: PROTO, key: id.public_hex(), nick: me.nick.clone(), sig, look: me.look, sprite: me.sprite.clone(), visible_to: me.visible_to.clone(), quiet, sync, bot: me.bot, chat })?;
    match w.recv()? {
        S2C::Error { text } => Err(text),
        m => Ok(m),
    }
}

/// Log in as version 0.1.0 did, to test that it still can.
#[doc(hidden)]
pub fn login_like_the_first(w: &mut Wire, id: &Identity) -> Result<S2C, String> {
    let sig = id.sign(&login_msg(&w.their_nonce, &w.world_key, &w.my_eph, &w.world_eph));
    let m = serde_json::json!({"t": "Login", "key": id.public_hex(), "nick": "old", "sig": sig, "look": Look::default()});
    w.sealer.send_raw(&mut w.stream, m.to_string().as_bytes()).map_err(|e| e.to_string())?;
    w.recv()
}

/// What a look through a world's letterbox found.
pub struct Peek {
    pub name: String,
    pub here: u32,
    pub friends: Vec<String>,
    pub new_mail: Vec<String>,
}

/// Collect our mail from a world, optionally leaving a letter, without
/// going in.
pub fn lobby(addr: &str, id: &Identity, letter: Option<(&str, &str)>) -> Result<Peek, String> {
    let mut w = dial(addr, None, Duration::from_secs(4))?;
    let me = Me { nick: nick(), ..Me::default() };
    let peek = peek(&mut w, addr, id, &me)?;
    if let Some((to, text)) = letter {
        let data = pm_seal(id, to, text).ok_or("that person's key is not usable")?;
        w.send(&C2S::MailSend { to_key: to.into(), data })?;
        if let S2C::Error { text } = w.recv()? {
            return Err(text);
        }
    }
    Ok(peek)
}
/// Look in and take our mail. The line stays open for more.
pub fn peek(w: &mut Wire, addr: &str, id: &Identity, me: &Me) -> Result<Peek, String> {
    let S2C::Lobby { name, here, friends, mails } = login(w, addr, id, me, true)? else { return Err("unexpected reply".into()) };
    let name = clean_text(&name, 40);
    let new_mail = keep_mail(id, &name, &mails).map_err(|e| format!("could not save mail: {e}"))?;
    if !mails.is_empty() {
        w.send(&C2S::MailAck)?;
    }
    Ok(Peek { name, here, friends, new_mail })
}

pub struct About {
    pub key: String,
    pub name: String,
    pub here: u32,
    pub links: Vec<Link>,
}

/// Ask a world what it is. Says nothing about who is asking.
pub fn describe(addr: &str, expect: Option<&str>) -> Result<About, String> {
    let mut w = dial(addr, expect, Duration::from_secs(3))?;
    w.send(&C2S::Describe)?;
    match w.recv()? {
        S2C::About { name, here, links } => Ok(About { key: w.world_key, name: clean_text(&name, 40), here, links }),
        _ => Err("unexpected reply".into()),
    }
}

// ---- discovery ----
#[derive(Clone, Debug)]
pub struct Found {
    pub addr: String,
    pub key: String,
    pub name: String,
    pub here: u32,
    /// "bookmark", or the world whose portal led here
    pub via: String,
}

fn local(addr: &str) -> bool {
    let Some(ip) = split_addr(addr).1.to_socket_addrs().ok().and_then(|mut a| a.next()).map(|a| a.ip()) else { return false };
    match ip {
        IpAddr::V4(v) => v.is_loopback() || v.is_private() || v.is_link_local() || v.is_unspecified(),
        IpAddr::V6(v) => v.is_loopback() || v.is_unspecified() || (v.segments()[0] & 0xfe00) == 0xfc00 || (v.segments()[0] & 0xffc0) == 0xfe80,
    }
}

const EXPLORE_MAX: usize = 60;
const EXPLORE_DEPTH: u32 = 4;

/// Walk outward from the bookmarks along portals, reporting each world as
/// it answers. There is no list anywhere; this is the list.
pub fn explore(tx: Sender<Found>) {
    let mut seen_addr = HashSet::new();
    let mut seen_key = HashSet::new();
    let mut queue: VecDeque<(String, Option<String>, String, u32)> = bookmarks().into_iter().map(|(a, _)| (a, None, "bookmark".to_string(), 0)).collect();
    let mut tried = 0;
    while let Some((addr, key, via, depth)) = queue.pop_front() {
        if tried >= EXPLORE_MAX || !seen_addr.insert(addr.clone()) {
            continue;
        }
        tried += 1;
        let Ok(a) = describe(&addr, key.as_deref()) else { continue };
        if !seen_key.insert(a.key.clone()) {
            continue;
        }
        if depth < EXPLORE_DEPTH {
            let here_local = local(&addr);
            for l in a.links.iter().take(30) {
                let (next, _) = parse_addr(&l.addr);
                // a world on the internet has no business pointing us at
                // machines on our own network
                if !here_local && local(&next) {
                    continue;
                }
                queue.push_back((next, l.key.clone(), a.name.clone(), depth + 1));
            }
        }
        if tx.send(Found { addr, key: a.key, name: a.name, here: a.here, via }).is_err() {
            return;
        }
    }
}

// ---- backup ----
const BACKED_UP: [&str; 8] = ["nick", "look", "friends", "notes", "worlds", "known_worlds", "mail.json", "desktop"];

pub fn backup_path() -> PathBuf {
    home().join("Dialtone").join("backup.txt")
}

/// Everything that is you: key, items, friends, worlds and letters, locked
/// with a passphrase.
pub fn backup(id: &Identity, passphrase: &str, to: &Path) -> std::io::Result<()> {
    let mut files: BTreeMap<String, String> = BTreeMap::new();
    for n in BACKED_UP {
        if let Ok(s) = std::fs::read_to_string(config_dir().join(n)) {
            files.insert(n.into(), s);
        }
    }
    let its: Vec<Item> = items(&id.public_hex()).into_iter().map(|(_, i)| i).collect();
    files.insert("items".into(), serde_json::to_string(&its).map_err(std::io::Error::other)?);
    let extra = serde_json::to_vec(&files).map_err(std::io::Error::other)?;
    write_file(to, &id.export(passphrase, &extra))
}

/// Become the person in the backup. The key that was here before is kept
/// next to it, never overwritten.
pub fn restore(from: &Path, passphrase: &str) -> Result<Identity, String> {
    let text = std::fs::read_to_string(from).map_err(|e| format!("can't read {}: {e}", from.display()))?;
    let (id, extra) = Identity::import(&text, passphrase).ok_or("wrong passphrase, or not a Dialtone backup")?;
    let keyfile = config_dir().join("identity.key");
    if keyfile.exists() {
        let old = config_dir().join(format!("identity-before-restore-{}.key", now()));
        std::fs::rename(&keyfile, old).map_err(|e| e.to_string())?;
    }
    id.save(&keyfile).map_err(|e| e.to_string())?;
    let files: BTreeMap<String, String> = serde_json::from_slice(&extra).unwrap_or_default();
    for (n, body) in &files {
        if BACKED_UP.contains(&n.as_str()) {
            write_file(&config_dir().join(n), body).map_err(|e| e.to_string())?;
        }
    }
    let have: HashSet<String> = items(&id.public_hex()).into_iter().map(|(_, i)| i.id).collect();
    let its: Vec<Item> = files.get("items").and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
    for i in its.iter().filter(|i| item_valid(i) && !have.contains(&i.id)) {
        save_item(i).map_err(|e| e.to_string())?;
    }
    Ok(id)
}

// ---- pictures ----

/// Load a 16x16 PNG as an avatar picture.
pub fn load_sprite(path: &Path) -> Result<String, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut d = png::Decoder::new(f);
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut r = d.read_info().map_err(|e| e.to_string())?;
    if (r.info().width, r.info().height) != (16, 16) {
        return Err("it must be 16x16 pixels".into());
    }
    let mut buf = vec![0; r.output_buffer_size()];
    let i = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let n = i.color_type.samples();
    let px: Vec<u8> = buf[..i.buffer_size()]
        .chunks(n)
        .flat_map(|p| {
            let alpha = if n == 2 || n == 4 { p[n - 1] } else { 255 };
            if alpha < 128 { [255, 0, 255] } else if n >= 3 { [p[0], p[1], p[2]] } else { [p[0]; 3] }
        })
        .collect();
    Ok(hex(&px))
}

pub fn save_png(path: &Path, w: u32, h: u32, rgb: &[u8]) -> Result<(), String> {
    let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().and_then(|mut w| w.write_image_data(rgb)).map_err(|e| e.to_string())
}

pub fn cached_tiles(hash: &str) -> Option<Vec<u8>> {
    let b = std::fs::read(tiles_path(hash)).ok()?;
    (b.len() == TILESET_BYTES && sha256_hex(&b) == hash).then_some(b)
}

/// Keep a downloaded tile sheet, but only if it is the one announced.
pub fn cache_tiles(hash: &str, data: &str) -> Option<Vec<u8>> {
    let b = unhex(data).filter(|b| b.len() == TILESET_BYTES && sha256_hex(b) == hash)?;
    let p = tiles_path(hash);
    let _ = std::fs::create_dir_all(p.parent()?);
    let _ = std::fs::write(p, &b);
    Some(b)
}

fn tiles_path(hash: &str) -> PathBuf {
    let ok = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
    home().join(".cache/dialtone/tiles").join(if ok { hash } else { "bad" })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn items_in_their_folders() {
        let t = std::env::temp_dir().join(format!("dtnet-items-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        std::fs::create_dir_all(&t).unwrap();
        // no other test here looks at the home folder
        std::env::set_var("HOME", &t);
        let (world, other) = (Identity::load_or_create(&t.join("w.key")).unwrap(), Identity::load_or_create(&t.join("o.key")).unwrap());
        let me = other.public_hex();
        let make = |kind: u8, name: &str, id: &str, owner: &str| {
            let w = world.public_hex();
            Item { kind, name: name.into(), id: id.into(), world: w.clone(), world_name: "W".into(), owner: owner.into(), sig: world.sign(&proto::item_msg(kind, name, id, &w, "W", owner)) }
        };
        // as they lay before: all in one folder
        let old = [make(proto::KIND_FISH, "Pike, 40 cm", "01", &me), make(proto::KIND_FIND, "Old coin", "02", &me), make(0, "Key", "03", &me), make(proto::KIND_FISH, "Pike, 40 cm", "04", &me)];
        for (n, i) in old.iter().enumerate() {
            write_file(&items_dir().join(format!("{n}.item")), &serde_json::to_string(i).unwrap()).unwrap();
        }
        assert_eq!((sort_items(&me), sort_items(&me)), (3, 0));
        // new ones go where they belong, and two of a name don't write over each other
        save_item(&make(proto::KIND_CROP, "Carrot", "05", &me)).unwrap();
        save_item(&make(proto::KIND_FISH, "Pike, 40 cm", "06", &me)).unwrap();
        save_item(&make(1, "Gem", "07", &me)).unwrap();
        // someone else's in there is not ours
        write_file(&items_dir().join("Fish").join("x.item"), &serde_json::to_string(&make(proto::KIND_FISH, "Eel", "08", &world.public_hex())).unwrap()).unwrap();
        let names = |d: &Path| items_in(d, &me).into_iter().map(|i| i.1.id).collect::<Vec<_>>();
        assert_eq!(names(&items_dir()), ["07", "03"]);
        assert_eq!(names(&items_dir().join("Fish")), ["01", "04", "06"]);
        assert_eq!((names(&items_dir().join("Dug up")), names(&items_dir().join("Grown"))), (vec!["02".to_string()], vec!["05".to_string()]));
        assert_eq!(items(&me).len(), 7);
        assert_eq!(item_folders().iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>(), ["Dug up", "Fish", "Grown"]);
        let _ = std::fs::remove_dir_all(&t);
    }
    #[test]
    fn addresses() {
        assert_eq!(parse_addr("example.org"), ("example.org:4040".into(), None));
        assert_eq!(parse_addr("example.org:99/ABCD"), ("example.org:99".into(), Some("abcd".into())));
        let k = "ab".repeat(32);
        assert_eq!(parse_addr(&format!(" {}@Example.org", k.to_uppercase())), (format!("{k}@Example.org:4040"), Some(k.clone())));
        assert_eq!(parse_addr(&format!("{k}@[::1]:7/{k}")), (format!("{k}@[::1]:7"), Some(k.clone())));
        assert_eq!(short_addr(&format!("{k}@a:7")), "abababab..@a:7");
        assert_eq!(split_addr("a:7"), (None, "a:7"));
        let full = format!("{k}@a:7");
        for (s, a, p) in [("a:7/mira/cellar/", "a:7", Some("mira/cellar")), ("a:7/deadbeefdeadbeef/mira", "a:7/deadbeefdeadbeef", Some("mira")), ("a:7/deadbeefdeadbeef", "a:7/deadbeefdeadbeef", None), (" a:7 ", "a:7", None), ("a/", "a", None), (&format!("{full}/bob"), &full, Some("bob"))] {
            assert_eq!(split_place(s), (a.to_string(), p.map(String::from)), "{s}");
        }
        assert_eq!(parse_addr("::1"), ("[::1]:4040".into(), None));
        assert_eq!(parse_addr("[::1]:5"), ("[::1]:5".into(), None));
    }
    #[test]
    fn names() {
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name(".bashrc"), "bashrc");
        assert_eq!(true_name("zed#ffffffff", "0123456789"), "zed#01234567");
    }
}
