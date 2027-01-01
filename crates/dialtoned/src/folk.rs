//! Those who live in a world: bots an owner makes with /bot. They greet
//! people, answer to words, hand things out, swap them and ask questions.
//! They only know what they were told, and are always shown as bots.

use super::*;
use proto::cards::chance;

const FOLK_MAX: usize = 60;
const FOLK_EACH: usize = 3;
const LINES_MAX: usize = 40;
/// ids of their own, far from those of visitors
const FIRST: u32 = 0x4000_0000;
/// how near someone has to be, in tiles
const HEARS: i32 = 5;
const SEES: i32 = 3;

#[derive(Serialize, Deserialize, Clone)]
struct Gift {
    kind: u8,
    name: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Bot {
    id: u32,
    name: String,
    /// key of whoever made it
    by: String,
    pub room: String,
    x: i32,
    y: i32,
    look: Look,
    #[serde(default)]
    greet: String,
    /// words, and what it says to them
    #[serde(default)]
    says: Vec<(Vec<String>, String)>,
    #[serde(default)]
    gives: Vec<(Vec<String>, Gift)>,
    /// for one kind of thing, another
    #[serde(default)]
    swaps: Vec<(u8, Gift)>,
    #[serde(default)]
    quiz: Vec<(String, String)>,
    #[serde(default)]
    prize: Option<Gift>,
    /// said now and then to nobody in particular
    #[serde(default)]
    idle: Vec<String>,
    #[serde(default)]
    wander: bool,
}

/// What they remember while the world runs.
#[derive(Default)]
pub struct Memory {
    /// bot and visitor's key: when it last greeted them
    greeted: HashMap<(u32, String), Instant>,
    /// visitor's key: the bot, and the answer it is waiting for
    asked: HashMap<String, (u32, String)>,
    /// bot, visitor's key and thing: when it was given
    gave: HashMap<(u32, String, String), Instant>,
    idle: HashMap<u32, Instant>,
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}
/// Is one of these words, or word groups, in what was said?
fn among(said: &[String], any: &[String]) -> bool {
    any.iter().any(|a| {
        let a = words(a);
        !a.is_empty() && said.windows(a.len()).any(|w| w == a)
    })
}

fn gift(s: &str) -> Option<Gift> {
    let (k, name) = s.trim().split_once(' ').unwrap_or((s.trim(), ""));
    let kind = ITEM_NAMES.iter().position(|n| *n == k.to_lowercase())? as u8;
    let name = clean_text(name.trim(), 30);
    Some(Gift { kind, name: if name.is_empty() { ITEM_NAMES[kind as usize].into() } else { name } })
}

impl Bot {
    /// One that greets, and answers to some words.
    pub fn host(name: &str, room: &str, at: (i32, i32), look: Look, greet: &str, says: &[(&str, &str)]) -> Bot {
        Bot { id: FIRST, name: name.into(), by: String::new(), room: room.into(), x: at.0, y: at.1, look, greet: greet.into(), says: says.iter().map(|(w, t)| (w.split(' ').map(String::from).collect(), t.to_string())).collect(), gives: vec![], swaps: vec![], quiz: vec![], prize: None, idle: vec![], wander: false }
    }
    fn title(&self) -> String {
        format!("{} (bot)", self.name)
    }
    fn player(&self, world: &str) -> Player {
        Player { id: self.id, name: self.title(), key: sha256_hex(format!("bot|{world}|{}", self.id).as_bytes()), x: self.x, y: self.y, look: self.look, held: None, sprite: None, bot: 2, badge: None, away: false, phone: false, pose: 0, badges: 0, ride: false }
    }
    /// In one line, for the console.
    pub fn line(&self) -> String {
        format!("{}, in {}", self.name, if self.room == MAIN { "the main room" } else { &self.room })
    }
    fn full(&self) -> bool {
        self.says.len() + self.gives.len() + self.swaps.len() + self.quiz.len() + self.idle.len() >= LINES_MAX
    }
}

const HELP: [&str; 5] = [
    "/bot Rosa - put a new bot called Rosa where you stand, or see what she knows",
    "/bot Rosa greet Hello {name}, welcome!   /bot Rosa say help, lost = The library is up the path.   /bot Rosa idle Lovely day.",
    "/bot Rosa give cake = cup Slice of cake   /bot Rosa swap gem = key Key to the tower (someone gives her a gem and gets the key)",
    "/bot Rosa quiz What has a trunk? = elephant   /bot Rosa prize star Gold star   - she asks when someone says quiz",
    "/bot Rosa here   /bot Rosa wander   /bot Rosa look   /bot Rosa forget WORD   /bot Rosa remove",
];

impl State {
    pub fn folk_in(&self, room: &str) -> Vec<Player> {
        let w = self.ident.public_hex();
        self.world.folk.iter().filter(|b| b.room == room).map(|b| b.player(&w)).collect()
    }
    fn bot_says(&self, b: &Bot, to: Option<u32>, text: &str) {
        let m = S2C::Chat { from: b.title(), text: clean_text(text, 200), badge: None };
        match to {
            Some(id) => self.tell(id, &m),
            None => self.cast(&b.room, &m),
        }
    }
    fn fill(&self, text: &str, id: u32) -> String {
        let n = self.clients[&id].player.name.split('#').next().unwrap_or("").to_string();
        text.replace("{name}", &n).replace("{world}", &self.world.name).replace("{time}", &self.time_words())
    }
    fn hand_over(&mut self, b: &Bot, id: u32, g: &Gift) {
        let key = self.clients[&id].player.key.clone();
        let again = self.memory.gave.insert((b.id, key.clone(), g.name.clone()), Instant::now()).is_some_and(|t| t.elapsed() < Duration::from_secs(600));
        if again {
            return self.bot_says(b, Some(id), "You just had one!");
        }
        let item = self.issue(g.kind, &g.name, &key);
        self.tell(id, &S2C::Grant { item });
    }

    pub fn folk_at(&self, room: &str, x: i32, y: i32) -> bool {
        self.world.folk.iter().any(|b| b.room == room && (b.x, b.y) == (x, y))
    }
    /// Someone took a step or came in: is there one to greet them?
    pub fn folk_see(&mut self, id: u32) {
        let c = &self.clients[&id];
        if c.player.bot != 0 {
            return;
        }
        let (room, x, y, key) = (c.room.clone(), c.player.x, c.player.y, c.player.key.clone());
        let Some(b) = self.world.folk.iter().find(|b| b.room == room && !b.greet.is_empty() && (b.x - x).abs().max((b.y - y).abs()) <= SEES).cloned() else { return };
        let t = self.memory.greeted.insert((b.id, key), Instant::now());
        if t.is_none_or(|t| t.elapsed() > Duration::from_secs(300)) {
            // only to them, so a busy place doesn't fill with hellos
            self.bot_says(&b, Some(id), &self.fill(&b.greet, id));
        }
        if self.memory.greeted.len() > 5000 {
            self.memory.greeted.retain(|_, t| t.elapsed() < Duration::from_secs(300));
        }
    }

    /// Someone said something out loud. The nearest answers, or the one
    /// whose name was said.
    pub fn folk_hear(&mut self, id: u32, text: &str) {
        let c = &self.clients[&id];
        // two bots could go on for ever
        if c.player.bot != 0 {
            return;
        }
        let (room, x, y, key) = (c.room.clone(), c.player.x, c.player.y, c.player.key.clone());
        let said = words(text);
        let far = |b: &Bot| (b.x - x).abs().max((b.y - y).abs());
        let Some(b) = self.world.folk.iter().filter(|b| b.room == room && (far(b) <= HEARS || said.contains(&b.name.to_lowercase()))).min_by_key(|b| (!said.contains(&b.name.to_lowercase()), far(b))).cloned() else { return };
        if let Some((who, answer)) = self.memory.asked.get(&key).cloned() {
            if who == b.id && !among(&said, &["quiz".into()]) {
                self.memory.asked.remove(&key);
                if among(&said, std::slice::from_ref(&answer)) {
                    self.bot_says(&b, None, &format!("That's right, {}! Say quiz for another.", self.fill("{name}", id)));
                    if let Some(g) = &b.prize {
                        self.hand_over(&b, id, g);
                    }
                } else {
                    self.bot_says(&b, None, &format!("No, it's {answer}. Say quiz to try another."));
                }
                return;
            }
        }
        if !b.quiz.is_empty() && among(&said, &["quiz".into()]) {
            let (q, a) = b.quiz[chance(b.quiz.len())].clone();
            self.memory.asked.insert(key, (b.id, a));
            return self.bot_says(&b, None, &q);
        }
        if let Some((_, g)) = b.gives.iter().find(|g| among(&said, &g.0)) {
            self.hand_over(&b, id, g);
        }
        if let Some((_, t)) = b.says.iter().find(|s| among(&said, &s.0)) {
            self.bot_says(&b, None, &self.fill(t, id));
        }
    }

    /// Someone hands a thing to a bot. False if `to` isn't one.
    pub fn folk_take(&mut self, id: u32, to: u32, item: &Item) -> bool {
        let here = self.clients[&id].room.clone();
        let Some(b) = self.world.folk.iter().find(|b| b.id == to && b.room == here).cloned() else { return false };
        let key = self.clients[&id].player.key.clone();
        let ours = item.world == self.ident.public_hex() && item_valid(item) && item.owner == key && !self.world.retired.contains(&item.id);
        match b.swaps.iter().find(|s| s.0 == item.kind) {
            Some((_, g)) if ours => {
                self.world.retired.insert(item.id.clone());
                self.save();
                self.tell(id, &S2C::Gave { id: item.id.clone() });
                self.clients.get_mut(&id).unwrap().player.held = None;
                self.cast_from(id, &S2C::Held { id, held: None });
                let got = self.issue(g.kind, &g.name, &key);
                self.tell(id, &S2C::Grant { item: got });
                self.bot_says(&b, Some(id), &format!("Thank you! Here is {} for it.", g.name));
            }
            Some(_) => self.bot_says(&b, Some(id), "I can only take what is yours and comes from this world."),
            None if b.swaps.is_empty() => self.bot_says(&b, Some(id), "That's kind, but you keep it."),
            None => self.bot_says(&b, Some(id), &format!("No thank you. I'm looking for a {}.", b.swaps.iter().map(|s| ITEM_NAMES[s.0 as usize]).collect::<Vec<_>>().join(" or a "))),
        }
        true
    }

    /// Let them stroll and say something, where there is anyone to see it.
    pub fn mind_folk(&mut self) {
        let busy: HashSet<String> = self.clients.values().map(|c| c.room.clone()).collect();
        for i in 0..self.world.folk.len() {
            let b = &self.world.folk[i];
            let Some(r) = self.world.rooms.get(&b.room).filter(|_| busy.contains(&b.room)) else { continue };
            if b.wander && chance(3) == 0 {
                let (dx, dy) = [(0, 1), (0, -1), (1, 0), (-1, 0)][chance(4)];
                let (x, y) = (b.x + dx, b.y + dy);
                // people come to talk to it: then it stays
                let company = self.clients.values().any(|c| c.room == b.room && (c.player.x - b.x).abs().max((c.player.y - b.y).abs()) <= 2);
                if !company && r.open(x, y) && !r.special(x, y) {
                    let (id, room) = (b.id, b.room.clone());
                    (self.world.folk[i].x, self.world.folk[i].y) = (x, y);
                    self.cast(&room, &S2C::Move { id, x, y });
                    self.react(&room);
                }
            }
            let b = &self.world.folk[i];
            if !b.idle.is_empty() {
                let next = *self.memory.idle.entry(b.id).or_insert_with(|| Instant::now() + Duration::from_secs(20));
                if Instant::now() >= next {
                    let t = &b.idle[chance(b.idle.len())];
                    self.bot_says(b, None, t);
                    let wait = 90 + chance(90) as u64;
                    self.memory.idle.insert(b.id, Instant::now() + Duration::from_secs(wait));
                }
            }
        }
    }

    pub fn bot_command(&mut self, id: u32, key: &str, rest: &str) {
        let mut p = rest.trim().splitn(3, ' ');
        let (name, what, more) = (p.next().unwrap_or(""), p.next().unwrap_or("").to_lowercase(), p.next().unwrap_or("").trim());
        if name.is_empty() || name == "help" {
            for h in HELP {
                self.info(id, h);
            }
            return;
        }
        if !self.builds_here(id) {
            return self.info(id, "Only those who build here can make bots.");
        }
        let owner = self.is_owner(key);
        let (room, x, y) = { let c = &self.clients[&id]; (c.room.clone(), c.player.x, c.player.y) };
        let Some(i) = self.world.folk.iter().position(|b| b.name.eq_ignore_ascii_case(name)) else {
            if !what.is_empty() {
                return self.info(id, &format!("There is no bot called {name}. /bot {name} makes one where you stand."));
            }
            let nick: String = name.chars().filter(|c| c.is_alphanumeric() || "-_".contains(*c)).take(16).collect();
            if nick != name {
                return self.info(id, "A bot's name is one word of letters and digits, up to 16.");
            }
            if self.world.folk.len() >= FOLK_MAX || (!owner && self.world.folk.iter().filter(|b| b.by == key).count() >= FOLK_EACH) {
                return self.info(id, "There are as many bots as there can be. /bot NAME remove takes one away.");
            }
            if !self.room(id).open(x, y) || self.room(id).special(x, y) {
                return self.info(id, "Stand somewhere clear first.");
            }
            let n = self.world.folk.iter().map(|b| b.id + 1).max().unwrap_or(FIRST).max(FIRST);
            let b = Bot { id: n, name: nick.clone(), by: key.into(), room: room.clone(), x, y, look: any_look(), ..Bot::default() };
            let player = b.player(&self.ident.public_hex());
            self.world.folk.push(b);
            self.save();
            self.cast(&room, &S2C::Join { player });
            self.info(id, &format!("{nick} is here. Next, for example: /bot {nick} greet Hello {{name}}!   /bot help tells what else there is."));
            return;
        };
        if !owner && self.world.folk[i].by != key {
            return self.info(id, "Somebody else made that one.");
        }
        let world = self.ident.public_hex();
        let b = &mut self.world.folk[i];
        if b.full() && matches!(what.as_str(), "say" | "give" | "swap" | "quiz" | "idle") {
            return self.info(id, "That is as much as it can remember. /bot NAME forget WORD makes room.");
        }
        let pair = more.split_once('=').map(|(a, c)| (a.trim(), c.trim())).filter(|(a, c)| !a.is_empty() && !c.is_empty());
        let list = |a: &str| -> Vec<String> { a.split(',').map(|w| clean_text(w.trim(), 40).to_lowercase()).filter(|w| !w.is_empty()).take(10).collect() };
        let note = match (what.as_str(), pair) {
            ("", _) => {
                let mut v = vec![format!("{} is in {}{}.", b.name, if b.room == MAIN { "the main room" } else { &b.room }, if b.wander { ", and wanders" } else { "" })];
                if !b.greet.is_empty() {
                    v.push(format!("Greets: {}", b.greet));
                }
                v.extend(b.says.iter().map(|s| format!("To {}: {}", s.0.join(", "), s.1)));
                v.extend(b.gives.iter().map(|s| format!("To {}: gives {}", s.0.join(", "), s.1.name)));
                v.extend(b.swaps.iter().map(|s| format!("For a {}: gives {}", ITEM_NAMES[s.0 as usize], s.1.name)));
                v.extend(b.quiz.iter().map(|s| format!("Asks: {} ({})", s.0, s.1)));
                v.extend(b.idle.iter().map(|s| format!("Says now and then: {s}")));
                for l in v {
                    self.info(id, &l);
                }
                return self.info(id, "/bot help tells what else it can learn.");
            }
            ("greet", _) => {
                b.greet = clean_text(more, 200);
                if more.is_empty() { "It greets nobody now.".into() } else { "It will greet people who come near.".to_string() }
            }
            ("say", Some((a, c))) => {
                b.says.push((list(a), clean_text(c, 200)));
                format!("It answers to: {}.", list(a).join(", "))
            }
            ("give", Some((a, c))) => match gift(c) {
                Some(g) => {
                    let t = format!("It gives {} to whoever says: {}.", g.name, list(a).join(", "));
                    b.gives.push((list(a), g));
                    t
                }
                None => return self.info(id, &format!("After the = goes a kind and a name. Kinds: {}", ITEM_NAMES.join(" "))),
            },
            ("swap", Some((a, c))) => match (ITEM_NAMES.iter().position(|n| *n == a.to_lowercase()), gift(c)) {
                (Some(k), Some(g)) => {
                    let t = format!("Whoever gives it a {} gets {}.", ITEM_NAMES[k], g.name);
                    b.swaps.retain(|s| s.0 != k as u8);
                    b.swaps.push((k as u8, g));
                    t
                }
                _ => return self.info(id, &format!("Usage: /bot NAME swap KIND = KIND NAME. Kinds: {}", ITEM_NAMES.join(" "))),
            },
            ("quiz", Some((a, c))) => {
                b.quiz.push((clean_text(a, 180), clean_text(c, 40)));
                format!("It has {} to ask. People say quiz to start.", if b.quiz.len() == 1 { "one question".into() } else { format!("{} questions", b.quiz.len()) })
            }
            ("prize", _) => {
                b.prize = gift(more);
                match &b.prize {
                    Some(g) => format!("A right answer earns {}.", g.name),
                    None => "There is no prize now. For one: /bot NAME prize star Gold star".into(),
                }
            }
            ("idle", _) if !more.is_empty() => {
                b.idle.push(clean_text(more, 200));
                "It will say that now and then.".into()
            }
            ("wander", _) => {
                b.wander = !b.wander;
                if b.wander { "It strolls about now.".into() } else { "It stays where it is now.".to_string() }
            }
            ("forget", _) if !more.is_empty() => {
                let w = more.to_lowercase();
                let count = |b: &Bot| b.says.len() + b.gives.len() + b.swaps.len() + b.quiz.len() + b.idle.len();
                let before = count(b);
                b.says.retain(|s| !s.0.contains(&w));
                b.gives.retain(|s| !s.0.contains(&w));
                b.swaps.retain(|s| ITEM_NAMES[s.0 as usize] != w);
                b.quiz.retain(|s| !s.0.to_lowercase().contains(&w));
                b.idle.retain(|s| !s.to_lowercase().contains(&w));
                format!("Forgotten: {}.", before - count(b))
            }
            ("look" | "here", _) => {
                let was = b.room.clone();
                if what == "look" {
                    b.look = any_look();
                } else {
                    (b.room, b.x, b.y) = (room.clone(), x, y);
                }
                let (bid, now, player) = (b.id, b.room.clone(), b.player(&world));
                self.cast(&was, &S2C::Leave { id: bid });
                self.cast(&now, &S2C::Join { player });
                if what == "look" { "How about this? Say it again for another.".into() } else { "Here it is.".to_string() }
            }
            ("remove", _) => {
                let b = self.world.folk.remove(i);
                self.cast(&b.room, &S2C::Leave { id: b.id });
                format!("{} is gone.", b.name)
            }
            _ => {
                for h in HELP {
                    self.info(id, h);
                }
                return;
            }
        };
        self.save();
        self.info(id, &note);
    }
}

fn any_look() -> Look {
    let n = |m: u8| chance(m as usize) as u8;
    Look { skin: n(SKINS), hair: n(HAIRS), hair_col: n(COLORS), shirt: 1 + n(COLORS), pants: n(COLORS), hat: n(5), ..Look::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hears_words_and_not_parts_of_them() {
        let w = |s: &str| words(s);
        let any = ["help".to_string(), "ice cream".into()];
        assert!(among(&w("Can you HELP me?"), &any) && among(&w("any ice-cream?"), &any));
        assert!(!among(&w("unhelpful"), &any) && !among(&w("ice"), &any) && !among(&w(""), &any));
        assert_eq!(gift("cup Slice of cake").unwrap().name, "Slice of cake");
        assert!(gift("sword x").is_none());
    }
}
