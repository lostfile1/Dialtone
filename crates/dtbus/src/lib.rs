//! A small way to talk over D-Bus, which is how Linux programs reach the
//! services of the system and each other. Only what the desktop needs: one
//! thread to a connection, and no files passed along.

mod value;
pub use value::{dict, path, s, strings, var, V};

use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

pub const PROPS: &str = "org.freedesktop.DBus.Properties";
const BUS: &str = "org.freedesktop.DBus";
const LARGEST: usize = 64 << 20;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Call,
    Reply,
    Error,
    Signal,
}

#[derive(Clone, Debug)]
pub struct Msg {
    pub kind: Kind,
    pub serial: u32,
    pub reply_to: u32,
    pub path: String,
    pub iface: String,
    pub member: String,
    pub error: String,
    pub sender: String,
    /// does the caller want to hear back?
    pub wants: bool,
    pub args: Vec<V>,
}
impl Msg {
    pub fn is(&self, iface: &str, member: &str) -> bool {
        (self.iface == iface || self.iface.is_empty()) && self.member == member
    }
    pub fn arg(&self, i: usize) -> &V {
        const NONE: V = V::U8(0);
        self.args.get(i).unwrap_or(&NONE)
    }
}

pub struct Bus {
    sock: UnixStream,
    buf: Vec<u8>,
    waiting: VecDeque<Msg>,
    serial: u32,
    /// questions whose answers come by way of `next`
    asked: Vec<u32>,
    /// our own name on it
    pub name: String,
    dead: bool,
}

/// The ways an address offers.
fn open(addr: &str) -> Option<UnixStream> {
    addr.split(';').find_map(|a| {
        let a = a.strip_prefix("unix:")?;
        let get = |k: &str| a.split(',').find_map(|p| p.strip_prefix(k)?.strip_prefix('=')).map(unescape);
        if let Some(p) = get("path") {
            return UnixStream::connect(p).ok();
        }
        use std::os::linux::net::SocketAddrExt;
        let at = std::os::unix::net::SocketAddr::from_abstract_name(get("abstract")?).ok()?;
        UnixStream::connect_addr(&at).ok()
    })
}
fn unescape(t: &str) -> String {
    let mut out = vec![];
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| t.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl Bus {
    /// The one that the programs of this login share.
    pub fn session() -> Option<Bus> {
        let own = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok().filter(|a| !a.is_empty());
        let usual = || std::env::var("XDG_RUNTIME_DIR").ok().map(|d| format!("unix:path={d}/bus"));
        Bus::at(&own.or_else(usual)?)
    }
    /// The one of the whole computer.
    pub fn system() -> Option<Bus> {
        let own = std::env::var("DBUS_SYSTEM_BUS_ADDRESS").ok().filter(|a| !a.is_empty());
        Bus::at(&own.unwrap_or_else(|| "unix:path=/run/dbus/system_bus_socket;unix:path=/var/run/dbus/system_bus_socket".into()))
    }
    pub fn at(addr: &str) -> Option<Bus> {
        let mut sock = open(addr)?;
        sock.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        sock.set_write_timeout(Some(Duration::from_secs(5))).ok()?;
        let uid = unsafe { libc::getuid() }.to_string();
        let hex: String = uid.bytes().map(|b| format!("{b:02x}")).collect();
        sock.write_all(format!("\0AUTH EXTERNAL {hex}\r\n").as_bytes()).ok()?;
        let mut line = vec![];
        while !line.ends_with(b"\r\n") {
            let mut b = [0];
            if line.len() > 4096 || sock.read(&mut b).ok()? == 0 {
                return None;
            }
            line.push(b[0]);
        }
        if !line.starts_with(b"OK") {
            return None;
        }
        sock.write_all(b"BEGIN\r\n").ok()?;
        let mut bus = Bus { sock, buf: vec![], waiting: VecDeque::new(), serial: 0, asked: vec![], name: String::new(), dead: false };
        bus.name = bus.call(BUS, "/org/freedesktop/DBus", BUS, "Hello", vec![]).ok()?.first()?.text();
        Some(bus)
    }
    /// Has the other end gone?
    pub fn dead(&self) -> bool {
        self.dead
    }

    /// Fields are (number, value) as the protocol counts them.
    fn send(&mut self, kind: u8, quiet: bool, fields: Vec<(u8, V)>, args: &[V]) -> u32 {
        self.serial = self.serial.wrapping_add(1).max(1);
        let mut body = vec![];
        args.iter().for_each(|a| value::write(&mut body, a));
        let mut f: Vec<V> = fields.into_iter().map(|(n, v)| V::Struct(vec![V::U8(n), var(v)])).collect();
        if !args.is_empty() {
            f.push(V::Struct(vec![V::U8(8), var(V::Sig(args.iter().map(V::sig).collect()))]));
        }
        let mut out = vec![b'l', kind, quiet as u8, 1];
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(self.serial.to_le_bytes());
        value::write(&mut out, &V::Arr("(yv)".into(), f));
        value::pad(&mut out, 8);
        out.extend(body);
        if self.sock.write_all(&out).is_err() {
            self.dead = true;
        }
        self.serial
    }
    /// Ask and wait. What else comes meanwhile is kept for `next`.
    pub fn call(&mut self, to: &str, at: &str, iface: &str, member: &str, args: Vec<V>) -> Result<Vec<V>, String> {
        self.call_for(Duration::from_secs(3), to, at, iface, member, args)
    }
    pub fn call_for(&mut self, wait: Duration, to: &str, at: &str, iface: &str, member: &str, args: Vec<V>) -> Result<Vec<V>, String> {
        let n = self.send(1, false, vec![(1, path(at)), (2, s(iface)), (3, s(member)), (6, s(to))], &args);
        let until = Instant::now() + wait;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.read(left) {
                Some(m) if m.reply_to == n && m.kind == Kind::Reply => return Ok(m.args),
                Some(m) if m.reply_to == n && m.kind == Kind::Error => {
                    let said = m.arg(0).text();
                    return Err(if said.is_empty() { m.error } else { said });
                }
                Some(m) if matches!(m.kind, Kind::Call | Kind::Signal) || self.asked.contains(&m.reply_to) => self.waiting.push_back(m),
                Some(_) => {}
                None if self.dead || left.is_zero() => return Err("no answer".into()),
                None => {}
            }
        }
    }
    /// Ask, and have the answer come with what `next` gives, by this number.
    /// For what takes long, or asks us something back meanwhile.
    pub fn ask(&mut self, to: &str, at: &str, iface: &str, member: &str, args: Vec<V>) -> u32 {
        let n = self.send(1, false, vec![(1, path(at)), (2, s(iface)), (3, s(member)), (6, s(to))], &args);
        self.asked.push(n);
        n
    }
    /// Say something and expect no answer.
    pub fn tell(&mut self, to: &str, at: &str, iface: &str, member: &str, args: Vec<V>) {
        self.send(1, true, vec![(1, path(at)), (2, s(iface)), (3, s(member)), (6, s(to))], &args);
    }
    pub fn reply(&mut self, to: &Msg, args: Vec<V>) {
        if to.wants {
            self.send(2, true, vec![(5, V::U32(to.serial)), (6, s(&to.sender))], &args);
        }
    }
    /// `why` is a word that all know, or a whole name for one that not all do.
    pub fn refuse(&mut self, to: &Msg, why: &str) {
        if to.wants {
            let name = if why.contains('.') { why.into() } else { format!("org.freedesktop.DBus.Error.{why}") };
            self.send(3, true, vec![(4, s(name)), (5, V::U32(to.serial)), (6, s(&to.sender))], &[s(why)]);
        }
    }
    pub fn signal(&mut self, at: &str, iface: &str, member: &str, args: Vec<V>) {
        self.send(4, true, vec![(1, path(at)), (2, s(iface)), (3, s(member))], &args);
    }

    /// Be known by a name. False if somebody else is already.
    pub fn own(&mut self, name: &str) -> bool {
        self.call(BUS, "/org/freedesktop/DBus", BUS, "RequestName", vec![s(name), V::U32(4)]).is_ok_and(|r| matches!(r.first().and_then(V::int), Some(1 | 4)))
    }
    /// Hear signals like this.
    pub fn listen(&mut self, rule: &str) {
        let _ = self.call(BUS, "/org/freedesktop/DBus", BUS, "AddMatch", vec![s(format!("type='signal',{rule}"))]);
    }
    /// The full name of whoever has this one.
    pub fn owner(&mut self, name: &str) -> Option<String> {
        self.call(BUS, "/org/freedesktop/DBus", BUS, "GetNameOwner", vec![s(name)]).ok()?.first().map(V::text)
    }
    pub fn prop(&mut self, to: &str, at: &str, iface: &str, name: &str) -> Option<V> {
        self.call(to, at, PROPS, "Get", vec![s(iface), s(name)]).ok()?.first().map(|v| v.open().clone())
    }
    pub fn props(&mut self, to: &str, at: &str, iface: &str) -> Option<V> {
        self.call(to, at, PROPS, "GetAll", vec![s(iface)]).ok()?.into_iter().next()
    }

    /// The next call or signal, or the answer to what was asked, if one
    /// comes in time.
    pub fn next(&mut self, wait: Duration) -> Option<Msg> {
        if let Some(m) = self.waiting.pop_front() {
            self.asked.retain(|n| *n != m.reply_to);
            return Some(m);
        }
        let until = Instant::now() + wait;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.read(left) {
                Some(m) if matches!(m.kind, Kind::Call | Kind::Signal) => {
                    // whoever answers here is still there
                    if m.kind == Kind::Call && m.is("org.freedesktop.DBus.Peer", "Ping") {
                        self.reply(&m, vec![]);
                        continue;
                    }
                    return Some(m);
                }
                Some(m) if self.asked.contains(&m.reply_to) => {
                    self.asked.retain(|n| *n != m.reply_to);
                    return Some(m);
                }
                Some(_) => {}
                None if self.dead || left.is_zero() => return None,
                None => {}
            }
        }
    }

    /// One message of any kind.
    fn read(&mut self, wait: Duration) -> Option<Msg> {
        let until = Instant::now() + wait;
        loop {
            match parse(&self.buf) {
                Got::One(m, n) => {
                    self.buf.drain(..n);
                    match m {
                        // our own names coming and going are no news
                        Some(m) if m.sender == BUS && matches!(m.member.as_str(), "NameAcquired" | "NameLost") => continue,
                        Some(m) => return Some(m),
                        None => continue, // one that we can't make out
                    }
                }
                Got::Bad => {
                    self.dead = true;
                    return None;
                }
                Got::More => {}
            }
            if self.dead {
                return None;
            }
            let left = until.saturating_duration_since(Instant::now()).max(Duration::from_millis(1));
            let _ = self.sock.set_read_timeout(Some(left));
            let mut b = [0; 16384];
            match self.sock.read(&mut b) {
                Ok(0) => self.dead = true,
                Ok(n) => self.buf.extend(&b[..n]),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return None,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => self.dead = true,
            }
        }
    }
}

enum Got {
    More,
    Bad,
    One(Option<Msg>, usize),
}
fn parse(b: &[u8]) -> Got {
    if b.len() < 16 {
        return Got::More;
    }
    let n = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
    if b[0] != b'l' {
        return Got::Bad;
    }
    let (body, fields) = (n(4), n(12));
    if body > LARGEST || fields > LARGEST {
        return Got::Bad;
    }
    let from = (16 + fields).next_multiple_of(8);
    if b.len() < from + body {
        return Got::More;
    }
    let read = || -> Option<Msg> {
        let f = value::Reader { b: &b[..from], at: 12 }.all("a(yv)", 0)?;
        let field = |k: i64| f[0].items().iter().map(V::items).find(|i| i[0].int() == Some(k)).map(|i| i[1].open());
        let text = |k| field(k).map(V::text).unwrap_or_default();
        Some(Msg {
            kind: match b[1] { 1 => Kind::Call, 2 => Kind::Reply, 3 => Kind::Error, 4 => Kind::Signal, _ => return None },
            serial: n(8) as u32,
            reply_to: field(5).and_then(V::int).unwrap_or(0) as u32,
            path: text(1),
            iface: text(2),
            member: text(3),
            error: text(4),
            sender: text(7),
            wants: b[2] & 1 == 0,
            args: value::Reader { b: &b[from..from + body], at: 0 }.all(&text(8), 0)?,
        })
    };
    Got::One(read(), from + body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    /// Two programs on a bus of their own, if there is a daemon to make one.
    #[test]
    fn two_talk() {
        let Ok(mut d) = Command::new("dbus-daemon").args(["--session", "--nofork", "--print-address"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { return };
        let mut addr = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(d.stdout.as_mut().unwrap()), &mut addr).unwrap();
        let addr = addr.trim().to_string();
        let a2 = addr.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let t = std::thread::spawn(move || {
            let mut b = Bus::at(&a2).unwrap();
            assert!(b.own("org.dialtone.Test"));
            tx.send(()).unwrap();
            let m = b.next(Duration::from_secs(5)).unwrap();
            assert!(m.is("org.dialtone.Test", "Twice") && m.path == "/x");
            b.signal("/x", "org.dialtone.Test", "Asked", vec![m.arg(0).clone()]);
            b.reply(&m, vec![V::I64(m.arg(0).int().unwrap() * 2), V::Bytes(vec![5; 200_000])]);
            let m = b.next(Duration::from_secs(5)).unwrap();
            b.refuse(&m, "UnknownMethod");
            // one that asks back before it answers
            let m = b.next(Duration::from_secs(5)).unwrap();
            let r = b.call(&m.sender, "/me", "org.dialtone.Me", "Sure", vec![]).unwrap();
            b.reply(&m, r);
        });
        rx.recv().unwrap();
        let mut b = Bus::at(&addr).unwrap();
        assert!(!b.own("org.dialtone.Test"));
        b.listen("interface='org.dialtone.Test'");
        let r = b.call("org.dialtone.Test", "/x", "org.dialtone.Test", "Twice", vec![V::I32(21)]).unwrap();
        assert_eq!((r[0].int(), r[1].bytes().unwrap().len()), (Some(42), 200_000));
        assert_eq!(b.call("org.dialtone.Test", "/x", "org.dialtone.Test", "What", vec![]).unwrap_err(), "UnknownMethod");
        let m = b.next(Duration::from_secs(5)).unwrap();
        assert!(m.kind == Kind::Signal && m.member == "Asked");
        let n = b.ask("org.dialtone.Test", "/x", "org.dialtone.Test", "Slow", vec![]);
        let m = b.next(Duration::from_secs(5)).unwrap();
        assert!(m.kind == Kind::Call && m.is("org.dialtone.Me", "Sure"));
        b.reply(&m, vec![s("yes")]);
        let m = b.next(Duration::from_secs(5)).unwrap();
        assert!(m.kind == Kind::Reply && m.reply_to == n && m.arg(0).str() == Some("yes"));
        t.join().unwrap();
        let _ = d.kill();
        let _ = d.wait();
        assert!(b.next(Duration::from_secs(5)).is_none() && b.dead());
    }
}
