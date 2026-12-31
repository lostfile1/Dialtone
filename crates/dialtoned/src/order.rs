//! Keeping order: helpers, muting, putting people out, a log of it all,
//! and passing voices on.

use super::*;
use proto::voice::{VOICES_MAX, VOICE_MAX, VOICE_REACH};

/// What a world remembers for keeping order.
#[derive(Serialize, Deserialize, Default)]
pub struct Order {
    /// from before there were ranks
    #[serde(default, skip_serializing)]
    pub helpers: Vec<String>,
    /// key: until when, and their name
    #[serde(default)]
    mutes: BTreeMap<String, (u64, String)>,
    /// more about each ban, for those who look after them
    #[serde(default)]
    banned: BTreeMap<String, Ban>,
    /// who has been here, so that newcomers can be told from regulars
    #[serde(default)]
    seen: BTreeMap<String, Seen>,
    #[serde(default)]
    log: VecDeque<Entry>,
    /// no one new may come in
    #[serde(default)]
    closed: bool,
    /// what was said outside lately
    #[serde(default)]
    said: VecDeque<Said>,
    /// and whether not to show it to people who come in
    #[serde(default)]
    forget: bool,
    /// no voices here
    #[serde(default)]
    silent: bool,
}

#[derive(Serialize, Deserialize)]
struct Ban {
    name: String,
    time: u64,
    /// a mark for where they came from, which only this world can make
    #[serde(default)]
    from: String,
}

#[derive(Serialize, Deserialize)]
struct Seen {
    name: String,
    first: u64,
    last: u64,
    /// as in a ban
    #[serde(default)]
    from: String,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    time: u64,
    by: String,
    what: String,
}

/// how much of what was said is shown to those who come later
const SAID_MAX: usize = 50;
const LOG_MAX: usize = 1000;
const SEEN_MAX: usize = 5000;
/// how long newcomers are kept out from where a banned person came
const BAN_PLACE: u64 = 7 * 86_400;
const DAY: u64 = 86_400;

pub fn length(secs: u64) -> String {
    match secs.div_ceil(60) {
        1 => "a minute".into(),
        m @ 2..=90 => format!("{m} minutes"),
        m @ 91..=2880 => format!("{} hours", m.div_ceil(60)),
        m => format!("{} days", m.div_ceil(1440)),
    }
}

impl Order {
    /// What someone was last called here.
    pub fn name_of(&self, key: &str) -> String {
        self.seen.get(key).map_or_else(|| tag(key), |s| s.name.clone())
    }
}

impl State {
    /// Something said outside is kept for those who come later.
    pub fn keep_said(&mut self, id: u32, text: &str) {
        let c = &self.clients[&id];
        if c.room != MAIN || self.world.order.forget {
            return;
        }
        let s = Said { time: now(), key: c.player.key.clone(), from: c.player.name.clone(), text: text.into(), badge: c.player.badge.clone() };
        let v = &mut self.world.order.said;
        v.push_back(s);
        while v.len() > SAID_MAX {
            v.pop_front();
        }
        self.dirty = true;
    }
    pub fn tell_said(&self, id: u32) {
        let v = &self.world.order.said;
        if !v.is_empty() {
            self.tell(id, &S2C::Past { lines: v.iter().cloned().collect() });
        }
    }

    // ---- newer versions ----

    /// Leave word for the part that looks after this machine, which looks
    /// for a newer version, and puts it in.
    fn ask_update(&mut self, id: u32, rest: &str) {
        let have = env!("CARGO_PKG_VERSION");
        if !std::path::Path::new("/etc/systemd/system/dialtone-update.path").exists() {
            return self.info(id, &format!("This world runs Dialtone {have}. It can't update itself here: put a newer dialtoned in its place and start it again."));
        }
        if rest != "yes" {
            return self.info(id, &format!("This world runs Dialtone {have}. /update yes looks for a newer one. If there is one, a backup is made, it is put in, and the world is away for a moment."));
        }
        // beside the worlds, in a folder that is watched, under our name
        let asked = self.path.canonicalize().and_then(|p| {
            let home = p.parent().ok_or(std::io::ErrorKind::NotFound)?;
            let (all, name) = (home.parent().ok_or(std::io::ErrorKind::NotFound)?, home.file_name().ok_or(std::io::ErrorKind::NotFound)?);
            std::fs::write(all.join(".wanted").join(name), "update\n")
        });
        self.note_by(id, "asked for an update".into());
        self.info(id, if asked.is_ok() { "Looking for a newer version. You will hear what came of it." } else { "The request could not be left. On the server, use: sudo dialtone-world update" });
    }
    /// What came of it.
    pub fn mind_update(&mut self) {
        let p = self.path.with_extension("said");
        let Ok(t) = std::fs::read_to_string(&p) else { return };
        let _ = std::fs::remove_file(&p);
        let t = clean_text(t.trim(), 300);
        if !t.is_empty() {
            self.note("The update", t.clone());
            for c in self.clients.values().filter(|c| self.is_owner(&c.player.key)).map(|c| c.player.id).collect::<Vec<_>>() {
                self.info(c, &t);
            }
        }
    }
    /// 2 for the owner, 1 for those who keep order, 0 for everyone else.
    pub fn rank(&self, key: &str) -> u8 {
        if self.is_owner(key) { 2 } else { self.may(key, "order") as u8 }
    }
    pub fn role(&self, id: u32) -> S2C {
        {
            let key = &self.clients[&id].player.key;
            S2C::Role { can_build: self.builds_some(id), staff: self.rank(key) > 0, bans: self.may(key, "ban"), ranks: self.may(key, "ranks"), storage: self.may_keep(key) }
        }
    }
    /// How long someone is still muted for.
    pub fn muted(&self, key: &str) -> Option<u64> {
        self.world.order.mutes.get(key).map(|m| m.0.saturating_sub(now())).filter(|s| *s > 0)
    }
    pub fn note(&mut self, by: &str, what: String) {
        self.day_order(by, &what);
        let l = &mut self.world.order.log;
        l.push_back(Entry { time: now(), by: by.into(), what });
        while l.len() > LOG_MAX {
            l.pop_front();
        }
        self.save();
    }
    /// Note something that someone here did.
    pub fn note_by(&mut self, id: u32, what: String) {
        let by = self.clients[&id].player.name.clone();
        self.note(&by, what);
    }
    /// Tell everyone here who keeps order. True if there was anyone.
    fn tell_staff(&self, text: &str) -> bool {
        let staff: Vec<u32> = self.clients.values().filter(|c| self.rank(&c.player.key) > 0).map(|c| c.player.id).collect();
        for s in &staff {
            self.info(*s, text);
        }
        !staff.is_empty()
    }

    /// A mark for an address: the same for the same place, but nobody who
    /// gets hold of this world's file can work the address out of it.
    fn place_mark(&self, ip: IpAddr) -> String {
        let ip = whereabouts(ip);
        if ip.is_loopback() { String::new() } else { sha256_hex(self.ident.sign(format!("place|{ip}").as_bytes()).as_bytes())[..32].to_string() }
    }
    /// Why someone may not come in, if they may not.
    pub fn refused(&self, key: &str, ip: IpAddr) -> Option<String> {
        if self.world.bans.iter().any(|b| b == key) {
            return Some("You are banned from this world.".into());
        }
        if let Some(until) = self.kicked.get(key).filter(|t| **t > Instant::now()) {
            return Some(format!("You were put out of this world. You can come back in {}.", length((*until - Instant::now()).as_secs())));
        }
        let known = self.is_owner(key) || self.world.ranks.any(key) || self.world.order.seen.contains_key(key) || self.world.rooms.values().any(|r| r.keepers.iter().any(|k| k == key)) || self.home_by(key).is_some();
        if known || self.world.owner.is_none() {
            return None;
        }
        if self.world.order.closed {
            return Some("This world isn't letting in anyone new at the moment.".into());
        }
        // a banned person only has to make a new key to look like someone
        // else; from the same place, that takes a week
        let mark = self.place_mark(ip);
        let since = now().saturating_sub(BAN_PLACE);
        (!mark.is_empty() && self.world.order.banned.values().any(|b| b.from == mark && b.time > since)).then(|| "This world isn't letting in anyone new from where you are.".into())
    }
    /// True if they were never here before.
    pub fn came(&mut self, id: u32) -> bool {
        let (key, name) = { let p = &self.clients[&id].player; (p.key.clone(), p.name.clone()) };
        let t = now();
        let from = self.place_mark(self.clients[&id].place);
        let seen = &mut self.world.order.seen;
        let new = !seen.contains_key(&key);
        seen.entry(key.clone()).and_modify(|s| (s.name, s.last, s.from) = (name.clone(), t, from.clone())).or_insert(Seen { name, first: t, last: t, from });
        while seen.len() > SEEN_MAX {
            let Some(old) = seen.iter().min_by_key(|s| s.1.last).map(|s| s.0.clone()) else { break };
            seen.remove(&old);
        }
        self.world.order.mutes.retain(|_, m| m.0 > t);
        self.dirty = true;
        if self.is_owner(&key) || self.world.ranks.any(&key) || self.may_keep(&key) {
            self.tell(id, &self.role(id));
        }
        if let Some(left) = self.muted(&key) {
            self.info(id, &format!("You are still muted here, for {}.", length(left)));
        }
        if self.is_owner(&key) {
            if let Some(e) = &self.backup.failed {
                self.info(id, &format!("The last backup of this world did not work: {e}."));
            }
        }
        new
    }

    /// Someone by the start of their name or by their tag: those here
    /// first, then those who were.
    pub fn whom(&self, pat: &str) -> Result<(String, String), String> {
        let here = self.find(pat);
        if let Ok(id) = here {
            let p = &self.clients[&id].player;
            return Ok((p.key.clone(), p.name.clone()));
        }
        let p = pat.to_lowercase();
        let t = p.trim_start_matches('#');
        let hits: Vec<_> = self.world.order.seen.iter().filter(|(k, s)| !p.is_empty() && (s.name.to_lowercase().starts_with(&p) || (t.len() >= 6 && k.starts_with(t)))).collect();
        match hits[..] {
            [(k, s)] => Ok((k.clone(), s.name.clone())),
            [] => here.map(|_| Default::default()).map_err(|e| e.replace("Nobody here", "Nobody")),
            _ => Err(format!("More than one person was called {pat}; add the #key part.")),
        }
    }

    /// Close every session of a key, once they have been told why.
    fn put_out(&mut self, key: &str, why: &str) {
        for c in self.clients.values().filter(|c| c.player.key == key) {
            c.tx.send(serde_json::to_string(&S2C::Error { text: why.into() }).unwrap());
            if let Some(s) = c.sock.as_ref().and_then(|s| s.try_clone().ok()) {
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(400));
                    let _ = s.shutdown(std::net::Shutdown::Both);
                });
            }
        }
    }

    /// `/kick NAME why` and the like. False if it isn't one of ours.
    pub fn order_command(&mut self, id: u32, key: &str, verb: &str, rest: &str) -> bool {
        let rank = self.rank(key);
        let me = self.clients[&id].player.name.clone();
        let (who, more) = rest.split_once(' ').map_or((rest, ""), |(a, b)| (a, b.trim()));
        let need = match verb {
            "report" => 0,
            "ban" | "unban" | "bans" => if self.may(key, "ban") { 0 } else { 3 },
            "mute" | "unmute" | "kick" | "mutes" | "log" | "newcomers" => 1,
            "voices" | "recent" | "update" | "backup" | "backups" => 2,
            _ => return false,
        };
        if rank < need {
            self.info(id, if need == 2 { "Only the world's owner can do that." } else { "Your rank here doesn't allow that." });
            return true;
        }
        let why = if more.is_empty() { String::new() } else { format!(": {}", clean_text(more, 120)) };
        match verb {
            "log" => {
                let n = rest.parse::<usize>().unwrap_or(12).clamp(1, 60);
                let pat = if rest.parse::<usize>().is_ok() { String::new() } else { rest.to_lowercase() };
                let t = now();
                let l: Vec<String> = self.world.order.log.iter().rev().filter(|e| pat.is_empty() || e.by.to_lowercase().contains(&pat) || e.what.to_lowercase().contains(&pat)).take(n).map(|e| {
                    let ago = t.saturating_sub(e.time);
                    format!("{}: {} {}", if ago < 60 { "Just now".into() } else { format!("{} ago", length(ago)) }, e.by, e.what)
                }).collect();
                if l.is_empty() {
                    self.info(id, "Nothing is in the log.");
                }
                for e in l.iter().rev() {
                    self.info(id, e);
                }
            }
            "mutes" => {
                let l: Vec<String> = self.world.order.mutes.iter().filter_map(|(k, m)| Some(format!("{} ({})", m.1, length(self.muted(k)?)))).collect();
                self.info(id, &format!("Muted: {}", if l.is_empty() { "nobody".into() } else { l.join(", ") }));
            }
            "bans" => {
                let l: Vec<String> = self.world.bans.iter().map(|k| self.world.order.banned.get(k).map_or_else(|| tag(k), |b| b.name.clone())).collect();
                self.info(id, &format!("Banned: {}", if l.is_empty() { "nobody".into() } else { l.join(", ") }));
            }
            "newcomers" => {
                let o = &mut self.world.order;
                o.closed = !o.closed;
                let closed = o.closed;
                self.note(&me, if closed { "stopped letting in newcomers" } else { "let newcomers in again" }.into());
                self.info(id, if closed { "Only people who have been here before can come in now. /newcomers lets everyone in again." } else { "Anyone can come in again." });
            }
            "voices" => {
                self.world.order.silent = !self.world.order.silent;
                let s = self.world.order.silent;
                self.note(&me, if s { "turned voices off" } else { "turned voices on" }.into());
                self.info(id, if s { "Nobody can talk out loud here now." } else { "People can talk out loud here again." });
            }
            "recent" => {
                let o = &mut self.world.order;
                o.forget = !o.forget;
                o.said.clear();
                let off = o.forget;
                self.save();
                self.info(id, if off { "People who come in see nothing of what was said before, and none of it is kept." } else { "People who come in see the last 50 things said outside." });
            }
            "update" => self.ask_update(id, rest),
            "backup" => {
                self.backup.want = Some(id);
                self.info(id, "Making a backup...");
            }
            "backups" => {
                let l: Vec<String> = backup::list(&self.backup.root).iter().map(|(n, m)| format!("{n} ({} MB)", m.size().div_ceil(1 << 20))).collect();
                self.info(id, &if l.is_empty() { "There are no backups yet. /backup makes one now.".to_string() } else { format!("Backups, newest first: {}. To go back to one, stop dialtoned and run it with --restore NAME.", l.join(", ")) });
            }
            "report" => {
                if who.is_empty() || more.is_empty() {
                    self.info(id, "Usage: /report NAME WHAT HAPPENED - goes to those who keep order here.");
                    return true;
                }
                let about = self.whom(who).map_or_else(|_| clean_text(who, 30), |w| w.1);
                self.note(&me, format!("reported {about}{why}"));
                let there = self.tell_staff(&format!("{me} reports {about}{why}"));
                self.info(id, if there { "Thank you. Someone who can act on it has been told." } else { "Thank you. It is noted for when someone who can act on it comes by." });
            }
            "unban" => {
                // by name if we have one, or by the start of the key
                let p = who.to_lowercase();
                let t = p.trim_start_matches('#').to_string();
                let hits: Vec<String> = self.world.bans.iter().filter(|k| !p.is_empty() && ((t.len() >= 6 && k.starts_with(&t)) || self.world.order.banned.get(*k).is_some_and(|b| b.name.to_lowercase().starts_with(&p)))).cloned().collect();
                match &hits[..] {
                    [k] => {
                        self.world.bans.retain(|b| b != k);
                        self.kicked.remove(k);
                        let n = self.world.order.banned.remove(k).map_or_else(|| tag(k), |b| b.name);
                        self.note(&me, format!("lifted the ban on {n}"));
                        self.info(id, &format!("{n} can come in again."));
                    }
                    [] => self.info(id, "Nobody banned is called that. /bans lists them."),
                    _ => self.info(id, "More than one banned person matches; add the #key part."),
                }
            }
            _ => {
                let (k, n) = match self.whom(who) {
                    Ok(w) => w,
                    Err(e) => {
                        self.info(id, &e);
                        return true;
                    }
                };
                if k == key {
                    self.info(id, "That's you.");
                    return true;
                }
                // someone without a rank stands below all who have one
                if self.level(&k) <= self.level(key) {
                    self.info(id, "They stand as high as you here. Only someone above them can do that.");
                    return true;
                }
                match verb {
                    "mute" => {
                        // a number first is how many minutes
                        let (mins, why) = match more.split_once(' ').unwrap_or((more, "")) {
                            (m, w) if m.parse::<u64>().is_ok() => (m.parse::<u64>().unwrap_or(60).clamp(1, 60 * 24 * 30), if w.is_empty() { String::new() } else { format!(": {}", clean_text(w, 120)) }),
                            _ => (60, why),
                        };
                        self.world.order.mutes.insert(k.clone(), (now() + mins * 60, n.clone()));
                        let long = length(mins * 60);
                        self.note(&me, format!("muted {n} for {long}{why}"));
                        self.hush_change(&k, &format!("You are muted here for {long}{why}. You can still walk about and listen."));
                        self.info(id, &format!("{n} is muted for {long}. /unmute NAME ends it."));
                    }
                    "unmute" => {
                        if self.world.order.mutes.remove(&k).is_none() {
                            self.info(id, &format!("{n} isn't muted."));
                            return true;
                        }
                        self.note(&me, format!("unmuted {n}"));
                        self.hush_change(&k, "You can talk again.");
                        self.info(id, &format!("{n} can talk again."));
                    }
                    "kick" => {
                        self.kicked.insert(k.clone(), Instant::now() + Duration::from_secs(120));
                        self.kicked.retain(|_, t| *t > Instant::now());
                        self.note(&me, format!("put out {n}{why}"));
                        self.put_out(&k, &format!("You were put out of this world{why}."));
                        self.info(id, &format!("{n} is out, and can come back in two minutes."));
                    }
                    _ => {
                        // they may have gone already
                        let from = self.world.order.seen.get(&k).map(|s| s.from.clone()).unwrap_or_default();
                        if !self.world.bans.contains(&k) {
                            self.world.bans.push(k.clone());
                        }
                        self.world.ranks.forget(&k);
                        self.world.order.said.retain(|s| s.key != k);
                        self.unsay_all(&k);
                        self.world.order.banned.insert(k.clone(), Ban { name: n.clone(), time: now(), from });
                        self.note(&me, format!("banned {n}{why}"));
                        self.put_out(&k, &format!("You were banned from this world{why}."));
                        self.info(id, &format!("{n} is banned. /unban NAME undoes it."));
                    }
                }
            }
        }
        true
    }

    /// The same for the web page.
    pub fn order_status(&self) -> serde_json::Value {
        let o = &self.world.order;
        serde_json::json!({
            "closed": o.closed, "silent": o.silent, "recent": !o.forget,
            "log": o.log.iter().rev().take(60).map(|e| serde_json::json!({"time": e.time, "by": e.by, "what": e.what})).collect::<Vec<_>>(),
            "bans": self.world.bans.iter().map(|k| serde_json::json!({"key": k, "name": o.banned.get(k).map_or_else(|| tag(k), |b| b.name.clone())})).collect::<Vec<_>>(),
            "mutes": o.mutes.iter().filter_map(|(k, m)| Some(serde_json::json!({"name": m.1, "mins": self.muted(k)?.div_ceil(60)}))).collect::<Vec<_>>(),
        })
    }

    /// Tell someone who was muted or unmuted, and close or open what they
    /// have in front of them.
    fn hush_change(&self, key: &str, text: &str) {
        for c in self.clients.values().filter(|c| c.player.key == key) {
            self.info(c.player.id, text);
            if let Some(t) = c.desk.clone() {
                self.seats(&t);
            }
        }
    }

    /// Is this something a muted person can't do? Then say so.
    pub fn hushed(&self, id: u32, key: &str, msg: &C2S) -> bool {
        let Some(left) = self.muted(key) else { return false };
        let loud = match msg {
            C2S::Chat { text } => match text.trim_start().strip_prefix('/') {
                None => true,
                Some(c) => ["note", "board", "doc", "cabinet", "calendar"].contains(&c.split(' ').next().unwrap_or("")),
            },
            // they can still write to those who keep order
            C2S::Whisper { to_key, .. } | C2S::MailSend { to_key, .. } => self.rank(to_key) == 0,
            C2S::FileOffer { .. } | C2S::DropFile { .. } | C2S::HoldFile { .. } | C2S::AddTrack { .. } | C2S::Upload { .. } | C2S::Draw { .. } | C2S::Wipe | C2S::Erase { .. } | C2S::Queue { .. } | C2S::Club { ask: proto::club::Ask::Guess { .. } | proto::club::Ask::Stroke { .. } } => true,
            C2S::Say { .. } => true,
            C2S::Voice { .. } => return true,
            _ => false,
        };
        if loud {
            self.info(id, &format!("You are muted here for another {}.", length(left)));
            if matches!(msg, C2S::DropFile { .. } | C2S::AddTrack { .. }) {
                self.tell(id, &S2C::DropEnd { why: "you are muted".into() });
            }
        }
        loud
    }

    /// Pass a moment of someone's voice to those near enough to hear it.
    pub fn voice(&mut self, id: u32, data: String) {
        if self.world.order.silent || data.is_empty() || data.len() > VOICE_MAX {
            if self.world.order.silent && self.clients[&id].spoke.is_none() {
                self.info(id, "Talking out loud is turned off in this world.");
                self.clients.get_mut(&id).unwrap().spoke = Some(Instant::now());
            }
            return;
        }
        let recent = |c: &Client| c.spoke.is_some_and(|t| t.elapsed() < Duration::from_millis(500));
        let c = &self.clients[&id];
        let (room, x, y) = (c.room.clone(), c.player.x, c.player.y);
        // with a crowd talking, whoever began first goes on
        if !recent(c) && self.clients.values().filter(|o| o.room == room && recent(o)).count() >= VOICES_MAX {
            return;
        }
        self.clients.get_mut(&id).unwrap().spoke = Some(Instant::now());
        let s = serde_json::to_string(&S2C::Voice { id, data }).unwrap();
        for o in self.clients.values().filter(|o| o.room == room && o.player.id != id && o.listens) {
            let near = (o.player.x - x).abs().max((o.player.y - y).abs()) <= VOICE_REACH;
            // late speech is worse than a gap: skip those who lag behind
            if near && o.tx.waiting.load(Ordering::Relaxed) < 64 << 10 {
                o.tx.send(s.clone());
            }
        }
    }
}

/// Backups as they stand.
#[derive(Default)]
pub struct Backups {
    pub root: PathBuf,
    pub off: bool,
    /// someone asked for one (0: from outside)
    pub want: Option<u32>,
    pub failed: Option<String>,
}

/// Make a backup when one is due or asked for, for as long as we run.
pub fn keep_backups(state: &Mutex<State>) {
    let began = Instant::now();
    let mut tried: Option<Instant> = None;
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if BACKUP.swap(false, Ordering::Relaxed) {
            state.held().backup.want = Some(0);
        }
        let (root, want, off) = {
            let mut st = state.held();
            (st.backup.root.clone(), st.backup.want.take(), st.backup.off)
        };
        if want.is_none() {
            // not in the first moments, and after trouble only each hour
            if off || began.elapsed().as_secs() % 60 != 30 || tried.is_some_and(|t| t.elapsed() < Duration::from_secs(3600)) {
                continue;
            }
            let last = backup::list(&root).first().map(|b| b.1.made);
            if last.map_or(began.elapsed() < Duration::from_secs(600), |t| now().saturating_sub(t) < DAY - 1800) {
                continue;
            }
        }
        tried = Some(Instant::now());
        // the world stands still only while its files are given second names
        let (staged, name, key) = {
            let mut st = state.held();
            st.save();
            (backup::stage(&st.path), st.world.name.clone(), st.ident.public_hex())
        };
        let r = staged.and_then(|s| {
            let r = backup::make(&s, &root, &name, &key);
            let _ = std::fs::remove_dir_all(&s);
            r
        });
        let mut st = state.held();
        let _ = std::fs::remove_dir_all(st.path.with_extension("staging"));
        let text = match &r {
            Ok((n, size)) => {
                println!("backup {n} made ({} MB)", size.div_ceil(1 << 20));
                st.backup.failed = None;
                format!("Backup {n} is made.")
            }
            Err(e) => {
                eprintln!("backup failed: {e}");
                st.backup.failed = Some(e.to_string());
                st.day_wrong(format!("The backup did not work: {e}."));
                format!("The backup did not work: {e}.")
            }
        };
        if want.is_some() || r.is_err() {
            for o in st.clients.values().filter(|c| st.is_owner(&c.player.key)).map(|c| c.player.id).collect::<Vec<_>>() {
                st.info(o, &text);
            }
        }
        drop(st);
        if r.is_ok() {
            backup::prune(&root);
        }
    }
}
