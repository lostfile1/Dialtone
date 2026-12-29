//! Reaching a world that can't be called from outside, such as one at home
//! behind a router.
//!
//! It calls out to a world that can, and stays on the line. Visitors call
//! that one and ask to be put through. From then on it only carries bytes:
//! the two ends shake hands with each other, so it can neither read what is
//! said nor pretend to be the world behind it.

use crate::*;
use std::io::Write;
use std::net::{Ipv6Addr, Shutdown};
use std::sync::mpsc::RecvTimeoutError;

/// worlds we pass calls on for, calls under way in all, and for one world
const POSTS_MAX: usize = 64;
const CALLS_MAX: usize = 120;
const CALLS_EACH: usize = 40;
const PICK_WAIT: Duration = Duration::from_secs(8);
/// a world on the line says something this often, or it is taken for gone
const PING: Duration = Duration::from_secs(45);
const SILENT: Duration = Duration::from_secs(120);

/// Whom we pass calls on for.
#[derive(Default, PartialEq, Debug)]
pub enum Whom {
    #[default]
    Nobody,
    Anyone,
    Only(Vec<String>),
}

impl Whom {
    pub fn read(s: &str) -> Option<Whom> {
        if s == "anyone" {
            return Some(Whom::Anyone);
        }
        let keys: Vec<String> = s.split(',').map(|k| k.trim().to_lowercase()).collect();
        keys.iter().all(|k| unhex(k).is_some_and(|b| b.len() == 32)).then_some(Whom::Only(keys))
    }
    fn has(&self, key: &str) -> bool {
        match self {
            Whom::Nobody => false,
            Whom::Anyone => true,
            Whom::Only(v) => v.iter().any(|k| k == key),
        }
    }
}

#[derive(Default)]
struct Lines {
    /// each world on the line: which line, and what to say down it
    posts: HashMap<String, (u64, Sender<S2C>)>,
    /// callers waiting for the world to pick up
    ringing: HashMap<String, Sender<TcpStream>>,
    calls: HashMap<String, usize>,
    next: u64,
}

#[derive(Default)]
pub struct Exchange {
    whom: Whom,
    lines: Mutex<Lines>,
}

impl Exchange {
    pub fn new(whom: Whom) -> Exchange {
        Exchange { whom, ..Default::default() }
    }

    /// A world wants its calls passed on. Stays until it hangs up.
    pub fn post(&self, key: String, mut sealer: Sealer, mut opener: Opener, rd: &mut BufReader<TcpStream>, mut out: TcpStream) -> std::io::Result<()> {
        let key = key.to_lowercase();
        if !self.whom.has(&key) {
            return sealer.send(&mut out, &S2C::Error { text: if self.whom == Whom::Nobody { "it doesn't pass calls on".into() } else { "it passes calls on only for worlds its owner chose".into() } });
        }
        let (tx, rx) = channel();
        let line = {
            let mut l = self.lines.lock().unwrap();
            if l.posts.len() >= POSTS_MAX && !l.posts.contains_key(&key) {
                drop(l);
                return sealer.send(&mut out, &S2C::Error { text: "it passes calls on for as many worlds as it can already".into() });
            }
            l.next += 1;
            let n = l.next;
            // the newest line counts: the older one may be long dead
            l.posts.insert(key.clone(), (n, tx.clone()));
            n
        };
        out.set_read_timeout(Some(SILENT))?;
        println!("passing calls on for {}", &key[..16]);
        let _ = tx.send(S2C::Posted);
        std::thread::spawn(move || {
            for m in rx {
                if sealer.send(&mut out, &m).is_err() {
                    break;
                }
            }
            let _ = out.shutdown(Shutdown::Both);
        });
        loop {
            match opener.recv::<C2S>(rd) {
                Ok(C2S::Ping) => {
                    let _ = tx.send(S2C::Posted);
                }
                Err(e) if is_news_to_us(&e) => {}
                _ => break,
            }
        }
        let mut l = self.lines.lock().unwrap();
        if l.posts.get(&key).is_some_and(|p| p.0 == line) {
            l.posts.remove(&key);
        }
        Ok(())
    }

    /// Put a caller through, and carry what they say until one hangs up.
    pub fn through(&self, key: &str, from: Ipv6Addr, rd: BufReader<TcpStream>, mut out: TcpStream) -> std::io::Result<()> {
        let ticket = nonce();
        let (tx, rx) = channel();
        let rang = {
            let mut l = self.lines.lock().unwrap();
            let all: usize = l.calls.values().sum();
            match l.posts.get(key).map(|p| p.1.clone()) {
                None => Err("that world isn't there just now. Its owner may be away"),
                Some(_) if all >= CALLS_MAX || l.calls.get(key).copied().unwrap_or(0) >= CALLS_EACH => Err("too many people are calling there just now"),
                Some(p) => {
                    let _ = p.send(S2C::Call { ticket: ticket.clone(), from });
                    l.ringing.insert(ticket.clone(), tx);
                    *l.calls.entry(key.into()).or_default() += 1;
                    Ok(())
                }
            }
        };
        if let Err(text) = rang {
            return write_msg(&mut out, &S2C::Error { text: text.into() });
        }
        let far = rx.recv_timeout(PICK_WAIT);
        self.lines.lock().unwrap().ringing.remove(&ticket);
        let r = match far {
            Ok(far) => carry(rd, out, far),
            Err(_) => write_msg(&mut out, &S2C::Error { text: "that world doesn't answer just now".into() }),
        };
        let mut l = self.lines.lock().unwrap();
        if let Some(n) = l.calls.get_mut(key) {
            *n -= 1;
            if *n == 0 {
                l.calls.remove(key);
            }
        }
        r
    }

    /// The far end of a call. The caller's thread looks after it from here.
    pub fn pick(&self, ticket: &str, stream: TcpStream) {
        if let Some(tx) = self.lines.lock().unwrap().ringing.remove(ticket) {
            let _ = tx.send(stream);
        }
    }
}

fn carry(rd: BufReader<TcpStream>, near: TcpStream, far: TcpStream) -> std::io::Result<()> {
    // both ends notice silence themselves, sooner than this
    for s in [&near, &far] {
        s.set_read_timeout(Some(Duration::from_secs(660)))?;
        s.set_write_timeout(Some(Duration::from_secs(20)))?;
    }
    let mut to_far = far.try_clone()?;
    // what the caller said already goes first
    to_far.write_all(rd.buffer())?;
    let mut from_near = rd.into_inner();
    let (mut from_far, mut to_near) = (far.try_clone()?, near.try_clone()?);
    let hang_up = || {
        let _ = near.shutdown(Shutdown::Both);
        let _ = far.shutdown(Shutdown::Both);
    };
    std::thread::scope(|t| {
        t.spawn(|| {
            let _ = std::io::copy(&mut from_far, &mut to_near);
            hang_up();
        });
        let _ = std::io::copy(&mut from_near, &mut to_far);
        hang_up();
    });
    Ok(())
}

/// Be reachable through the world at `addr`, for as long as we run.
pub fn stay_on_the_line(addr: String, state: Arc<Mutex<State>>, ident: Arc<Identity>, gate: Arc<Mutex<Gate>>, reach: Reach) {
    let (addr, expect) = dtnet::parse_addr(&addr);
    let mine = format!("{}@{addr}", ident.public_hex());
    let mut wait = 5;
    loop {
        let began = Instant::now();
        let r = hold(&addr, expect.as_deref(), &mine, &state, &ident, &gate, &reach);
        if began.elapsed() > Duration::from_secs(60) {
            wait = 5;
        }
        reach.set(false, "", &format!("{} can't be used to reach this world: {}", dtnet::short_addr(&addr), r.err().unwrap_or_else(|| "it hung up".into())));
        std::thread::sleep(Duration::from_secs(wait));
        wait = (wait * 2).min(120);
    }
}

fn hold(addr: &str, expect: Option<&str>, mine: &str, state: &Arc<Mutex<State>>, ident: &Arc<Identity>, gate: &Arc<Mutex<Gate>>, reach: &Reach) -> Result<(), String> {
    if dtnet::split_addr(addr).0.is_some() {
        return Err("it is behind another world itself".into());
    }
    let mut w = dtnet::dial(addr, expect, Duration::from_secs(8))?;
    if w.world_key == ident.public_hex() {
        return Err("that is this very world".into());
    }
    dtnet::post(&mut w, ident)?;
    reach.set(true, mine, "");
    let e = |x: std::io::Error| x.to_string();
    w.stream.set_read_timeout(Some(SILENT)).map_err(e)?;
    // calls are picked up at the very machine we are talking to
    let there = w.stream.peer_addr().map_err(e)?;
    let dtnet::Wire { mut stream, mut rd, mut sealer, mut opener, .. } = w;
    let (stop, stopped) = channel::<()>();
    std::thread::spawn(move || {
        while let Err(RecvTimeoutError::Timeout) = stopped.recv_timeout(PING) {
            if sealer.send(&mut stream, &C2S::Ping).is_err() {
                break;
            }
        }
        let _ = stream.shutdown(Shutdown::Both);
    });
    let r = loop {
        match opener.recv::<S2C>(&mut rd) {
            Ok(S2C::Call { ticket, from }) => {
                let place = IpAddr::V6(from);
                if !gate.lock().unwrap().admit(place) {
                    continue;
                }
                let (state, ident, gate) = (state.clone(), ident.clone(), gate.clone());
                std::thread::spawn(move || {
                    let _ = pick_up(there, ticket, place, state, ident);
                    gate.lock().unwrap().release(place);
                });
            }
            Ok(_) => {}
            Err(e) if is_news_to_us(&e) => {}
            Err(_) => break Ok(()),
        }
    };
    drop(stop);
    r
}

fn pick_up(there: std::net::SocketAddr, ticket: String, place: IpAddr, state: Arc<Mutex<State>>, ident: Arc<Identity>) -> std::io::Result<()> {
    let mut s = TcpStream::connect_timeout(&there, Duration::from_secs(6))?;
    s.set_write_timeout(Some(Duration::from_secs(10)))?;
    write_msg(&mut s, &C2S::Pick { ticket })?;
    serve(s, state, ident, Arc::default(), place)
}

/// How others can reach this world, kept in a file beside it for `dtworld`
/// to read: whether they can, the address to give them, and what is wrong.
#[derive(Clone)]
pub struct Reach(pub PathBuf);

impl Reach {
    pub fn set(&self, ok: bool, addr: &str, why: &str) {
        let line = format!("{}\t{addr}\t{}\n", if ok { "yes" } else { "no" }, clean_text(why, 300));
        if std::fs::read_to_string(&self.0).is_ok_and(|s| s == line) {
            return;
        }
        println!("{}", if ok { format!("others can reach this world at {addr}") } else { why.to_string() });
        let _ = std::fs::write(&self.0, line);
    }
}
