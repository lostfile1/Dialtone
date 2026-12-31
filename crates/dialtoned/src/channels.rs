//! Chat channels: what is said there goes to everyone in the world, wherever
//! they are, and the last hundred lines of each stay.

use super::*;

const CHANNELS_MAX: usize = 20;
const LINES_MAX: usize = 100;

#[derive(Serialize, Deserialize, Clone)]
pub struct Channel {
    pub name: String,
    #[serde(default)]
    topic: String,
    /// ranks that may write there and those that see it; empty is everyone
    #[serde(default)]
    write: Vec<String>,
    #[serde(default)]
    read: Vec<String>,
    #[serde(default)]
    lines: VecDeque<Word>,
    /// of the club with the same name: only its members see it
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub club: bool,
}
impl Channel {
    pub fn of_club(name: &str, topic: &str) -> Channel {
        Channel { name: name.into(), topic: topic.into(), write: vec![], read: vec![], lines: VecDeque::new(), club: true }
    }
    pub fn set_topic(&mut self, t: String) {
        self.topic = t;
    }
}

/// What a new world begins with, and one from before there were any.
pub fn first() -> Vec<Channel> {
    [("general", "Anything at all"), ("help", "Ask, and answer"), ("trading", "What you have, and what you look for")].map(|(n, t)| Channel { name: n.into(), topic: t.into(), write: vec![], read: vec![], lines: VecDeque::new(), club: false }).to_vec()
}

fn those(ranks: &[String]) -> String {
    if ranks.is_empty() { "everyone".into() } else { ranks.join(", ") }
}

impl State {
    fn one_of(&self, key: &str, ranks: &[String]) -> bool {
        ranks.is_empty() || self.is_owner(key) || self.ranks_of(key).iter().any(|r| ranks.contains(r))
    }
    fn sees(&self, key: &str, c: &Channel) -> bool {
        if c.club { self.world.clubs.rank(&c.name, key) > 0 } else { self.one_of(key, &c.read) }
    }
    pub fn channel_list(&self, key: &str) -> Vec<Chan> {
        self.world.channels.iter().filter(|c| self.sees(key, c)).map(|c| Chan { name: c.name.clone(), topic: c.topic.clone(), write: self.one_of(key, &c.write), last: c.lines.back().map_or(0, |l| l.n) }).collect()
    }
    pub fn show_channels(&self, id: u32) {
        let c = &self.clients[&id];
        if c.real >= 11 {
            self.tell(id, &S2C::Channels { list: self.channel_list(&c.player.key), tidy: self.rank(&c.player.key) > 0 });
        }
    }
    pub fn channels_changed(&mut self) {
        self.save();
        for id in self.clients.keys().copied().collect::<Vec<_>>() {
            self.show_channels(id);
        }
    }
    /// The channel, if this person can see it.
    fn channel(&self, key: &str, name: &str) -> Option<usize> {
        self.world.channels.iter().position(|c| c.name.eq_ignore_ascii_case(name) && self.sees(key, c))
    }
    pub fn channel_lines(&self, key: &str, name: &str) -> Option<Vec<Word>> {
        self.channel(key, name).map(|i| self.world.channels[i].lines.iter().cloned().collect())
    }
    pub fn read_channel(&self, id: u32, name: &str) {
        let key = &self.clients[&id].player.key;
        if let Some(lines) = self.channel_lines(key, name) {
            self.tell(id, &S2C::Heard { channel: name.into(), lines });
        }
    }
    /// Those who hear a channel, whether in the world or on a phone.
    fn to_channel(&mut self, i: usize, m: &S2C) {
        let ch = self.world.channels[i].clone_head();
        for c in self.clients.values().filter(|c| c.real >= 11 && self.sees(&c.player.key, &ch)) {
            self.tell(c.player.id, m);
        }
    }
    /// Say something in a channel. Gives back why it could not be said.
    pub fn say_in(&mut self, key: &str, name: &str, badge: Option<proto::ranks::Badge>, channel: &str, text: &str) -> Result<(), String> {
        let text = clean_text(text.trim(), 400);
        let i = self.channel(key, channel).ok_or_else(|| format!("There is no channel called {}.", clean_text(channel, 20)))?;
        if text.is_empty() {
            return Ok(());
        }
        if !self.one_of(key, &self.world.channels[i].write) {
            return Err(format!("In #{} only {} can write.", self.world.channels[i].name, those(&self.world.channels[i].write)));
        }
        self.world.words += 1;
        let line = Word { n: self.world.words, time: now(), key: key.into(), from: name.into(), text, badge, marks: vec![] };
        let c = &mut self.world.channels[i];
        c.lines.push_back(line.clone());
        while c.lines.len() > LINES_MAX {
            c.lines.pop_front();
        }
        let channel = c.name.clone();
        self.dirty = true;
        self.to_channel(i, &S2C::Word { channel, line });
        Ok(())
    }
    /// Take a line back: one's own, or anyone's for those who keep order.
    pub fn unsay(&mut self, id: u32, channel: &str, n: u64) {
        let (key, me) = { let p = &self.clients[&id].player; (p.key.clone(), p.name.clone()) };
        let Some(i) = self.channel(&key, channel) else { return };
        let c = &self.world.channels[i];
        let Some(l) = c.lines.iter().find(|l| l.n == n).cloned() else { return };
        if l.key != key {
            if self.rank(&key) == 0 || self.level(&l.key) <= self.level(&key) {
                return self.info(id, "You can only take back what you said yourself.");
            }
            self.note(&me, format!("removed what {} said in #{}: {}", l.from, c.name, l.text));
        }
        let name = self.world.channels[i].name.clone();
        self.world.channels[i].lines.retain(|l| l.n != n);
        self.dirty = true;
        self.to_channel(i, &S2C::Unsaid { channel: name, ns: vec![n] });
    }
    /// What someone thinks of a line; the same again takes it back.
    pub fn mark_line(&mut self, id: u32, channel: &str, n: u64, what: u8) {
        let (key, me) = { let p = &self.clients[&id].player; (p.key.clone(), p.name.clone()) };
        let Some(i) = self.channel(&key, channel) else { return };
        if self.muted(&key).is_some() || what as usize >= MARKS.len() {
            return;
        }
        let c = &mut self.world.channels[i];
        let Some(l) = c.lines.iter_mut().find(|l| l.n == n) else { return };
        // a name can change, the end of it is from the key
        let end = format!("#{}", tag(&key));
        let mine = |v: &str| v.trim_end_matches(" (bot)").ends_with(&end);
        match l.marks.iter().position(|m| m.0 == what) {
            Some(k) if l.marks[k].1.iter().any(|v| mine(v)) => {
                l.marks[k].1.retain(|v| !mine(v));
                if l.marks[k].1.is_empty() {
                    l.marks.remove(k);
                }
            }
            Some(k) if l.marks[k].1.len() < MARKED_MAX => l.marks[k].1.push(me),
            Some(_) => return,
            None => l.marks.push((what, vec![me])),
        }
        let (channel, marks) = (c.name.clone(), l.marks.clone());
        self.dirty = true;
        let ch = self.world.channels[i].clone_head();
        for c in self.clients.values().filter(|c| c.real >= 13 && self.sees(&c.player.key, &ch)) {
            self.tell(c.player.id, &S2C::Marked { channel: channel.clone(), n, marks: marks.clone() });
        }
    }
    /// Nothing of a banned person stays.
    pub fn unsay_all(&mut self, key: &str) {
        for i in 0..self.world.channels.len() {
            let c = &mut self.world.channels[i];
            let ns: Vec<u64> = c.lines.iter().filter(|l| l.key == key).map(|l| l.n).collect();
            if !ns.is_empty() {
                c.lines.retain(|l| l.key != key);
                let channel = c.name.clone();
                self.to_channel(i, &S2C::Unsaid { channel, ns });
            }
        }
    }
    /// The lines since a time in which someone's name is called.
    pub fn named_since(&self, key: &str, name: &str, since: u64) -> Vec<(String, Word)> {
        let nick = name.split('#').next().unwrap_or("").to_lowercase();
        let calls = |t: &str| t.to_lowercase().split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-')).any(|w| w == nick);
        let mut v: Vec<(String, Word)> = self.world.channels.iter().filter(|c| self.sees(key, c)).flat_map(|c| c.lines.iter().filter(|l| l.time > since && l.key != key && calls(&l.text)).map(|l| (c.name.clone(), l.clone()))).collect();
        v.sort_by_key(|l| l.1.n);
        v.split_off(v.len().saturating_sub(5))
    }

    pub fn channel_command(&mut self, id: u32, rest: &str) {
        let key = self.clients[&id].player.key.clone();
        let mut p = rest.trim().splitn(3, ' ');
        let (verb, name, more) = (p.next().unwrap_or("").to_lowercase(), p.next().unwrap_or("").trim_start_matches('#').to_lowercase(), clean_text(p.next().unwrap_or("").trim(), 200));
        if verb.is_empty() {
            let runs = self.may(&key, "ranks");
            let l: Vec<String> = self.world.channels.iter().filter(|c| self.sees(&key, c)).map(|c| format!("#{}{}{}{}", c.name, if c.topic.is_empty() { String::new() } else { format!(": {}", c.topic) }, if c.write.is_empty() { String::new() } else { format!(" (only {} can write)", those(&c.write)) }, if c.read.is_empty() { String::new() } else { format!(" (only {} see it)", those(&c.read)) })).collect();
            for t in &l {
                self.info(id, t);
            }
            return self.info(id, match (l.is_empty(), runs) { (true, false) => "There are no channels here.", (false, false) => "They are above what is said in the chat window.", (_, true) => "/channel new NAME TOPIC   /channel write NAME RANK or everyone   /channel read NAME RANK or everyone   /channel topic, up, clear, remove NAME" });
        }
        if !self.may(&key, "ranks") {
            return self.info(id, "Your rank here doesn't allow that.");
        }
        let at = self.world.channels.iter().position(|c| c.name == name);
        if verb == "new" {
            let ok = (1..=16).contains(&name.chars().count()) && name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_');
            if !ok || at.is_some() || self.world.clubs.there(&name) {
                return self.info(id, "Give it a name of one word, up to 16 letters, that no other channel has.");
            }
            if self.world.channels.iter().filter(|c| !c.club).count() >= CHANNELS_MAX {
                return self.info(id, "There are as many channels as there can be.");
            }
            self.world.channels.push(Channel { name: name.clone(), topic: more, write: vec![], read: vec![], lines: VecDeque::new(), club: false });
            self.info(id, &format!("#{name} is there. /channel write {name} RANK lets only that rank write."));
            self.note_by(id, format!("made the channel #{name}"));
            return self.channels_changed();
        }
        let Some(i) = at else { return self.info(id, &format!("There is no channel called {name}. /channel lists them.")) };
        if self.world.channels[i].club {
            return self.info(id, &format!("#{name} belongs to the club {name}, and only its members see it. /club close {name} ends it."));
        }
        let c = &mut self.world.channels[i];
        let said = match verb.as_str() {
            "remove" => {
                self.world.channels.remove(i);
                self.note_by(id, format!("removed the channel #{name}"));
                format!("#{name} is gone, with all that was said there.")
            }
            "clear" => {
                let ns = c.lines.drain(..).map(|l| l.n).collect();
                self.to_channel(i, &S2C::Unsaid { channel: name.clone(), ns });
                self.note_by(id, format!("cleared #{name}"));
                format!("#{name} is empty now.")
            }
            "topic" => {
                c.topic = more;
                format!("#{name} has a new topic.")
            }
            "up" => {
                self.world.channels.swap(i, i.saturating_sub(1));
                format!("#{name} is further to the front.")
            }
            "write" | "read" => {
                let all = self.world.ranks.names();
                let mut ranks = vec![];
                for r in more.split(',').map(str::trim).filter(|r| !r.is_empty() && !matches!(r.to_lowercase().as_str(), "everyone" | "all")) {
                    match all.iter().find(|a| a.eq_ignore_ascii_case(r)) {
                        Some(a) => ranks.push(a.clone()),
                        None => return self.info(id, &format!("There is no rank called {r}. /ranks lists them.")),
                    }
                }
                if more.is_empty() {
                    return self.info(id, &format!("Usage: /channel {verb} {name} RANK, RANK - or everyone"));
                }
                let t = format!("#{name}: {} can {} now.", those(&ranks), if verb == "write" { "write there" } else { "see it" });
                let c = &mut self.world.channels[i];
                *if verb == "write" { &mut c.write } else { &mut c.read } = ranks;
                self.note_by(id, format!("changed who can {verb} #{name}"));
                t
            }
            _ => return self.info(id, "/channel new, write, read, topic, up, clear or remove NAME"),
        };
        self.info(id, &said);
        self.channels_changed();
    }

    // ---- for those who are not here ----

    /// What someone would find if they came in now. Nothing is used up.
    pub fn news_for(&self, key: &str, name: &str, since: u64) -> S2C {
        let missed = self.world.places.values().filter(|h| h.owner == key).flat_map(|h| &h.news).filter(|n| n.0 > since).take(20).chain(self.world.clubs.missed(key).iter().filter(|n| n.0 > since)).cloned().collect();
        S2C::News {
            inside: self.clients.values().any(|c| c.player.key == key && c.sock.is_some() && c.phone.is_none()),
            given: self.world.store.given_to(key),
            missed,
            soon: self.events_for(key),
            named: self.named_since(key, name, since),
        }
    }
}

impl Channel {
    /// Without its lines, which are many.
    fn clone_head(&self) -> Channel {
        Channel { name: self.name.clone(), topic: String::new(), write: self.write.clone(), read: self.read.clone(), lines: VecDeque::new(), club: self.club }
    }
}
