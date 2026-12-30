//! Bluetooth, by way of BlueZ, which every Linux with Bluetooth has.

use dtbus::{path, s, var, Bus, Kind, Msg, V};
use std::time::{Duration, Instant};

const BZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const AGENT: &str = "org.bluez.Agent1";
const ME: &str = "/org/dialtone/agent";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Glance {
    Off,
    On,
    Connected,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Dev {
    pub id: String,
    pub name: String,
    /// what it is, in a word
    pub what: &'static str,
    pub kept: bool,
    pub here: bool,
    /// out of a hundred, for those that tell
    pub battery: Option<u8>,
    near: i64,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct State {
    /// is there Bluetooth in this computer?
    pub there: bool,
    pub on: bool,
    pub devs: Vec<Dev>,
    adapter: String,
}

/// None without asking for it to be started, if it isn't running.
fn objects(b: &mut Bus) -> Option<V> {
    b.owner(BZ)?;
    b.call(BZ, "/", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects", vec![]).ok()?.into_iter().next()
}
pub fn state(b: &mut Bus) -> State {
    objects(b).map(|o| read(&o)).unwrap_or_default()
}
pub fn glance(b: &mut Bus) -> Option<Glance> {
    let s = state(b);
    s.there.then(|| if !s.on { Glance::Off } else if s.devs.iter().any(|d| d.here) { Glance::Connected } else { Glance::On })
}

fn what(icon: &str) -> &'static str {
    match icon {
        "audio-headset" | "audio-headphones" => "headphones",
        "audio-card" => "speaker",
        "input-gaming" => "controller",
        "input-keyboard" => "keyboard",
        "input-mouse" => "mouse",
        "input-tablet" => "tablet",
        "phone" => "phone",
        "computer" => "computer",
        "printer" => "printer",
        "camera-photo" | "camera-video" => "camera",
        _ => "",
    }
}

fn read(all: &V) -> State {
    let mut st = State::default();
    let of = |i: &str| all.items().iter().filter_map(move |p| match p {
        V::Pair(k, v) => Some((k.text(), v.get(i)?.clone(), (**v).clone())),
        _ => None,
    }).collect::<Vec<_>>();
    let is = |v: &V, k: &str| v.get(k).and_then(V::bool) == Some(true);
    // one that is on counts before one that isn't
    let Some((id, a, _)) = of(ADAPTER).into_iter().max_by_key(|a| is(&a.1, "Powered")) else { return st };
    (st.there, st.on, st.adapter) = (true, is(&a, "Powered"), id);
    for (id, d, whole) in of(DEVICE) {
        if d.get("Adapter").map(V::text).as_deref() != Some(&st.adapter) {
            continue;
        }
        let kept = is(&d, "Paired") || is(&d, "Bonded");
        // most things in the air have no name, and nobody wants those
        if !kept && d.get("Name").is_none() {
            continue;
        }
        let name = d.get("Alias").or(d.get("Name")).map(V::text).unwrap_or_default();
        st.devs.push(Dev {
            id,
            name: name.chars().filter(|c| !c.is_control()).take(60).collect(),
            what: d.get("Icon").and_then(V::str).map_or("", what),
            kept,
            here: is(&d, "Connected"),
            battery: whole.get("org.bluez.Battery1").and_then(|b| b.get("Percentage")?.int()).map(|n| n.clamp(0, 100) as u8),
            near: d.get("RSSI").and_then(V::int).unwrap_or(-200),
        });
    }
    // in steps, so that the list doesn't jump about
    st.devs.sort_by_key(|d| (!d.here, !d.kept, d.what.is_empty(), std::cmp::Reverse(d.near / 15), d.name.to_lowercase()));
    st
}

/// What the other end wants to know while it is joined.
#[derive(Clone, Debug, PartialEq)]
pub enum Question {
    /// do both show this?
    Same(String),
    /// this is to be typed over there
    Type(String),
    /// what does it say in its papers? only digits, or anything
    Enter(bool),
    /// it wants in by itself
    Allow,
}
pub enum Ask {
    Power(bool),
    Join(Dev),
    Leave(Dev),
    Forget(Dev),
    /// to the question: none for no
    Answer(Option<String>),
}
pub enum Told {
    State(State),
    Question(String, Question),
    /// it is over; what came of it
    Done(String),
}

/// The part that talks to BlueZ, for as long as the window is there.
pub fn work(asks: std::sync::mpsc::Receiver<Ask>, tell: impl Fn(Told) -> bool) {
    loop {
        if let Some(b) = Bus::system() {
            if !(Talk { b, st: State::default(), asked: None, joining: None, searching: false, refused: false }).go(&asks, &tell) {
                return;
            }
        } else if !tell(Told::State(State::default())) {
            return;
        }
        std::thread::sleep(Duration::from_secs(3));
    }
}

struct Talk {
    b: Bus,
    st: State,
    /// a question of BlueZ that waits for an answer
    asked: Option<Msg>,
    /// what is under way: with whom, the number of the question, and
    /// whether it is only being paired yet
    joining: Option<(Dev, u32, bool)>,
    searching: bool,
    /// it was we who said no
    refused: bool,
}

fn plain(e: &str) -> String {
    let l = e.to_lowercase();
    if l.contains("authentication") || l.contains("rejected") || l.contains("cancel") {
        "It said no. Was the code right, and is it ready to connect?".into()
    } else if l.contains("timeout") || l.contains("page") || l.contains("host is down") || l.contains("attempt") || l.contains("create-socket") || l.contains("no answer") {
        "It can't be reached. Is it on, near, and ready to connect?".into()
    } else if l.contains("profile") || l.contains("protocol not available") {
        "This computer lacks a part for it. Sound needs PulseAudio or PipeWire with Bluetooth.".into()
    } else if l.contains("blocked") {
        "Bluetooth is switched off by a key or a switch of this computer.".into()
    } else {
        e.into()
    }
}

impl Talk {
    fn go(&mut self, asks: &std::sync::mpsc::Receiver<Ask>, tell: &impl Fn(Told) -> bool) -> bool {
        if self.b.owner(BZ).is_some() {
            let _ = self.b.call(BZ, "/org/bluez", "org.bluez.AgentManager1", "RegisterAgent", vec![path(ME), s("KeyboardDisplay")]);
            let _ = self.b.call(BZ, "/org/bluez", "org.bluez.AgentManager1", "RequestDefaultAgent", vec![path(ME)]);
        }
        let mut looked = None::<Instant>;
        while !self.b.dead() {
            if looked.is_none_or(|t| t.elapsed() > Duration::from_millis(1500)) {
                looked = Some(Instant::now());
                self.st = state(&mut self.b);
                if !tell(Told::State(self.st.clone())) {
                    return false;
                }
                // look round, but not while one is being joined: it disturbs
                let want = self.st.on && self.joining.is_none();
                if want != self.searching && self.st.there {
                    let _ = self.b.call(BZ, &self.st.adapter.clone(), ADAPTER, if want { "StartDiscovery" } else { "StopDiscovery" }, vec![]);
                }
                self.searching = want;
            }
            loop {
                match asks.try_recv() {
                    Ok(a) => {
                        self.act(a, tell);
                        looked = None;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(_) => return false,
                }
            }
            let Some(m) = self.b.next(Duration::from_millis(80)) else { continue };
            if m.kind == Kind::Call {
                self.answer(m, tell);
            } else if self.joining.as_ref().is_some_and(|j| j.1 == m.reply_to) && m.reply_to != 0 {
                self.went(m, tell);
                looked = None;
            }
        }
        true
    }

    fn act(&mut self, a: Ask, tell: &impl Fn(Told) -> bool) {
        let ad = self.st.adapter.clone();
        match a {
            Ask::Power(on) => {
                let r = self.b.call(BZ, &ad, dtbus::PROPS, "Set", vec![s(ADAPTER), s("Powered"), var(V::Bool(on))]);
                tell(Told::Done(r.map_or_else(|e| plain(&e), |_| String::new())));
            }
            Ask::Join(d) => {
                if self.joining.is_some() {
                    return;
                }
                if std::mem::take(&mut self.searching) {
                    let _ = self.b.call(BZ, &ad, ADAPTER, "StopDiscovery", vec![]);
                }
                let n = self.b.ask(BZ, &d.id, DEVICE, if d.kept { "Connect" } else { "Pair" }, vec![]);
                let new = !d.kept;
                self.refused = false;
                self.joining = Some((d, n, new));
            }
            Ask::Leave(d) => {
                let r = self.b.call_for(Duration::from_secs(10), BZ, &d.id, DEVICE, "Disconnect", vec![]);
                tell(Told::Done(r.map_or_else(|e| plain(&e), |_| format!("Disconnected {}.", d.name))));
            }
            Ask::Forget(d) => {
                let r = self.b.call(BZ, &ad, ADAPTER, "RemoveDevice", vec![path(d.id)]);
                tell(Told::Done(r.map_or_else(|e| plain(&e), |_| format!("Forgot {}.", d.name))));
            }
            Ask::Answer(t) => {
                self.refused = t.is_none();
                let Some(m) = self.asked.take() else {
                    // it only had something to type, and is told to stop
                    if t.is_none() {
                        if let Some((d, _, true)) = &self.joining {
                            let id = d.id.clone();
                            self.b.tell(BZ, &id, DEVICE, "CancelPairing", vec![]);
                        }
                    }
                    return;
                };
                match (t, m.member.as_str()) {
                    (None, _) => self.b.refuse(&m, "org.bluez.Error.Rejected"),
                    (Some(t), "RequestPinCode") => self.b.reply(&m, vec![s(t)]),
                    (Some(t), "RequestPasskey") => self.b.reply(&m, vec![V::U32(t.parse().unwrap_or(0))]),
                    _ => self.b.reply(&m, vec![]),
                }
            }
        }
    }

    /// BlueZ has something to ask.
    fn answer(&mut self, m: Msg, tell: &impl Fn(Told) -> bool) {
        if m.iface != AGENT || m.path != ME || Some(m.sender.clone()) != self.b.owner(BZ) {
            return self.b.refuse(&m, "UnknownMethod");
        }
        let id = m.arg(0).text();
        let known = self.st.devs.iter().find(|d| d.id == id).cloned().or_else(|| self.joining.as_ref().map(|j| j.0.clone()).filter(|d| d.id == id));
        let name = known.as_ref().map(|d| d.name.clone()).or_else(|| self.b.prop(BZ, &id, DEVICE, "Alias").map(|v| v.text())).unwrap_or_else(|| "Something".into());
        // six digits, with the zeros before
        let digits = |i: usize| format!("{:06}", m.arg(i).int().unwrap_or(0));
        let ask = match m.member.as_str() {
            "RequestConfirmation" => Question::Same(digits(1)),
            "RequestPinCode" => Question::Enter(false),
            "RequestPasskey" => Question::Enter(true),
            "RequestAuthorization" => {
                // we asked for it ourselves
                if self.joining.as_ref().is_some_and(|j| j.0.id == id) {
                    return self.b.reply(&m, vec![]);
                }
                Question::Allow
            }
            "DisplayPinCode" | "DisplayPasskey" => {
                self.b.reply(&m, vec![]);
                tell(Told::Question(name, Question::Type(if m.member == "DisplayPinCode" { m.arg(1).text() } else { digits(1) })));
                return;
            }
            // one that was let in may use what it is for
            "AuthorizeService" if known.is_some_and(|d| d.kept) || self.joining.as_ref().is_some_and(|j| j.0.id == id) => return self.b.reply(&m, vec![]),
            "AuthorizeService" => return self.b.refuse(&m, "org.bluez.Error.Rejected"),
            "Cancel" => {
                self.asked = None;
                self.b.reply(&m, vec![]);
                tell(Told::Done("It took too long, or the other end stopped.".into()));
                return;
            }
            "Release" => return self.b.reply(&m, vec![]),
            _ => return self.b.refuse(&m, "UnknownMethod"),
        };
        if let Some(old) = self.asked.replace(m) {
            self.b.refuse(&old, "org.bluez.Error.Rejected");
        }
        tell(Told::Question(name, ask));
    }

    /// What was under way has an end, good or bad.
    fn went(&mut self, m: Msg, tell: &impl Fn(Told) -> bool) {
        let Some((d, _, pairing)) = self.joining.take() else { return };
        self.asked = None;
        let already = m.error.ends_with("AlreadyExists") || m.error.ends_with("AlreadyConnected");
        if m.kind == Kind::Error && std::mem::take(&mut self.refused) {
            tell(Told::Done("Nothing was connected.".into()));
            return;
        }
        if m.kind == Kind::Error && !already {
            let why = m.arg(0).text();
            // one that is still doing that is not wrong
            tell(Told::Done(plain(if why.is_empty() { &m.error } else { &why })));
            return;
        }
        if pairing {
            // so that it comes back by itself from now on
            let _ = self.b.call(BZ, &d.id, dtbus::PROPS, "Set", vec![s(DEVICE), s("Trusted"), var(V::Bool(true))]);
            let n = self.b.ask(BZ, &d.id, DEVICE, "Connect", vec![]);
            self.joining = Some((Dev { kept: true, ..d }, n, false));
            return;
        }
        tell(Told::Done(format!("Connected to {}.", d.name)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dtbus::dict;
    #[test]
    fn what_is_near() {
        let pair = |k: V, v: V| V::Pair(Box::new(k), Box::new(v));
        let object = |id: &str, i: Vec<(&str, Vec<(&str, V)>)>| pair(path(id), V::Arr("{sa{sv}}".into(), i.into_iter().map(|(n, p)| pair(s(n), dict(p))).collect()));
        let dev = |n: Option<&str>, paired: bool, on: bool, rssi: i16| {
            let mut v = vec![("Adapter", path("/h0")), ("Alias", s(n.unwrap_or("AA-BB"))), ("Paired", V::Bool(paired)), ("Connected", V::Bool(on)), ("RSSI", V::I16(rssi)), ("Icon", s("audio-headset"))];
            v.extend(n.map(|n| ("Name", s(n))));
            (DEVICE, v)
        };
        let all = |on: bool| V::Arr("{oa{sa{sv}}}".into(), vec![
            object("/h0", vec![(ADAPTER, vec![("Powered", V::Bool(on))])]),
            object("/h0/a", vec![dev(Some("Far"), false, false, -90)]),
            object("/h0/b", vec![dev(Some("Near"), false, false, -40)]),
            object("/h0/c", vec![dev(None, false, false, -30)]),
            object("/h0/d", vec![dev(Some("Mine"), true, true, -80), ("org.bluez.Battery1", vec![("Percentage", V::U8(70))])]),
        ]);
        let st = read(&all(true));
        assert_eq!(st.devs.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Mine", "Near", "Far"]);
        assert_eq!((st.devs[0].battery, st.devs[0].what, st.on, st.there), (Some(70), "headphones", true, true));
        assert_eq!(read(&V::U8(1)), State::default());
    }
}
