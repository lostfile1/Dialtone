//! Swapping things with someone (proto::trade), riding, and contests.

use super::*;
use proto::contest::{share, Kind, Now};
use proto::trade::{Ask, News, Side, FINDS_MAX, ITEMS_MAX};
use proto::wear;

#[derive(Default)]
pub struct Fair {
    /// who asked whom to trade
    asked: HashMap<u32, u32>,
    tables: HashMap<u32, Table>,
    contest: Option<Contest>,
}
struct Table {
    with: u32,
    coins: u32,
    finds: Vec<(u8, u32)>,
    items: Vec<Item>,
    agreed: bool,
    rev: u32,
}
struct Contest {
    kind: Kind,
    prize: u32,
    ends: Instant,
    going: bool,
    flag: Option<(String, i32, i32)>,
    /// key, name, and centimetres; in a race, in the order they came in
    best: Vec<(String, String, u32)>,
    racers: Vec<String>,
    by: String,
}

const RACE_SECS: u64 = 180;

fn coins(n: u64) -> String {
    if n == 1 { "1 coin".into() } else { format!("{n} coins") }
}

impl State {
    // ---- trading ----

    fn side(t: &Table) -> Side {
        Side { coins: t.coins, finds: t.finds.clone(), items: t.items.iter().map(|i| (i.kind, clean_text(&i.name, 40), i.id.clone())).collect(), agreed: t.agreed }
    }
    fn show_swap(&self, id: u32) {
        let Some(mine) = self.fair.tables.get(&id) else { return };
        let Some(theirs) = self.fair.tables.get(&mine.with) else { return };
        self.tell(id, &S2C::Trade { news: News::Table { with: mine.with, rev: mine.rev, mine: Self::side(mine), theirs: Self::side(theirs) } });
    }
    /// Whatever they were about, it is off.
    pub fn end_trade(&mut self, id: u32, why: &str) {
        self.fair.asked.retain(|a, b| *a != id && *b != id);
        let Some(t) = self.fair.tables.remove(&id) else { return };
        self.fair.tables.remove(&t.with);
        for who in [id, t.with] {
            if self.clients.contains_key(&who) {
                self.tell(who, &S2C::Trade { news: News::Over { done: false, why: why.into() } });
            }
        }
    }
    /// Is what they put up still theirs to give?
    fn can_give(&self, id: u32) -> bool {
        let (Some(t), Some(c)) = (self.fair.tables.get(&id), self.clients.get(&id)) else { return false };
        let key = &c.player.key;
        let me = self.ident.public_hex();
        self.world.purses.get(key).map_or(0, |p| p.coins) >= t.coins as u64
            && t.finds.iter().all(|(w, n)| self.field_has(key, *w) >= *n)
            && t.items.iter().all(|i| item_valid(i) && i.owner == *key && i.world == me && !self.world.retired.contains(&i.id))
    }
    pub fn trade_ask(&mut self, id: u32, ask: Ask) {
        let (key, name, room) = { let c = &self.clients[&id]; (c.player.key.clone(), c.player.name.clone(), c.room.clone()) };
        match ask {
            Ask::With { to } => {
                let Some(them) = self.clients.get(&to).filter(|c| c.room == room && c.player.key != key && c.player.bot == 0 && c.phone.is_none() && !c.player.away) else { return self.info(id, "They are not in this room.") };
                if them.ver < 14 {
                    return self.info(id, "They use an older Dialtone, which can't trade yet. /pay NAME COINS still works.");
                }
                let their = them.player.name.clone();
                if self.fair.tables.contains_key(&id) || self.fair.tables.contains_key(&to) {
                    return self.info(id, &format!("{their} is in the middle of a trade."));
                }
                if self.fair.asked.get(&to) != Some(&id) {
                    self.fair.asked.insert(id, to);
                    self.tell(to, &S2C::Trade { news: News::Asked { from: id } });
                    self.info(to, &format!("{name} would like to trade with you. Click them and choose \"Trade...\"."));
                    return self.info(id, &format!("Asked {their} to trade. It begins when they say yes."));
                }
                self.fair.asked.retain(|a, b| ![*a, *b].iter().any(|x| *x == id || *x == to));
                for (a, b) in [(id, to), (to, id)] {
                    self.fair.tables.insert(a, Table { with: b, coins: 0, finds: vec![], items: vec![], agreed: false, rev: 1 });
                }
                self.show_swap(id);
                self.show_swap(to);
            }
            Ask::Put { coins: n, finds, items } => {
                let Some(with) = self.fair.tables.get(&id).map(|t| t.with) else { return };
                let me = self.ident.public_hex();
                let n = (n as u64).min(self.world.purses.get(&key).map_or(0, |p| p.coins)) as u32;
                let mut f: Vec<(u8, u32)> = vec![];
                for (w, k) in finds.into_iter().take(FINDS_MAX * 2) {
                    let k = k.min(self.field_has(&key, w));
                    if k > 0 && !f.iter().any(|x| x.0 == w) && f.len() < FINDS_MAX {
                        f.push((w, k));
                    }
                }
                let mut it: Vec<Item> = vec![];
                for i in items.into_iter().take(ITEMS_MAX * 2) {
                    if i.world != me {
                        self.info(id, &format!("{} is from another world; only things from here can be traded here.", clean_text(&i.name, 40)));
                    } else if item_valid(&i) && i.owner == key && !self.world.retired.contains(&i.id) && !it.iter().any(|x| x.id == i.id) && it.len() < ITEMS_MAX {
                        it.push(i);
                    }
                }
                let rev = self.fair.tables[&id].rev + 1;
                let t = self.fair.tables.get_mut(&id).unwrap();
                (t.coins, t.finds, t.items, t.agreed, t.rev) = (n, f, it, false, rev);
                if let Some(o) = self.fair.tables.get_mut(&with) {
                    (o.agreed, o.rev) = (false, rev);
                }
                self.show_swap(id);
                self.show_swap(with);
            }
            Ask::Agree { rev } => {
                let Some((with, now)) = self.fair.tables.get(&id).map(|t| (t.with, t.rev)) else { return };
                if rev != now {
                    return self.show_swap(id);
                }
                self.fair.tables.get_mut(&id).unwrap().agreed = true;
                if self.fair.tables.get(&with).is_some_and(|t| t.agreed) {
                    return self.swap_now(id, with);
                }
                self.show_swap(id);
                self.show_swap(with);
            }
            Ask::Leave => self.end_trade(id, &format!("{name} left the trade.")),
        }
    }
    /// Both said yes to the same: everything changes hands at once, or nothing.
    fn swap_now(&mut self, a: u32, b: u32) {
        if !self.can_give(a) || !self.can_give(b) {
            for who in [a, b] {
                if let Some(t) = self.fair.tables.get_mut(&who) {
                    (t.agreed, t.rev) = (false, t.rev + 1);
                }
                self.info(who, "Something that was put up isn't there any more. Look again, then agree.");
                self.show_swap(who);
            }
            return;
        }
        let (Some(ta), Some(tb)) = (self.fair.tables.remove(&a), self.fair.tables.remove(&b)) else { return };
        let keys = [self.clients[&a].player.key.clone(), self.clients[&b].player.key.clone()];
        let names = [self.clients[&a].player.name.clone(), self.clients[&b].player.name.clone()];
        for (t, from, to) in [(&ta, 0, 1), (&tb, 1, 0)] {
            let (ids, fk, tk) = ([a, b], &keys[from], &keys[to]);
            if t.coins > 0 {
                self.purse(fk).coins -= t.coins as u64;
                self.paid(tk, t.coins as u64);
            }
            for (w, n) in &t.finds {
                let n = self.give_up(fk, *w, *n);
                self.field_add(tk, *w, n);
            }
            for i in &t.items {
                self.world.retired.insert(i.id.clone());
                let fresh = self.issue(i.kind, &i.name, tk);
                self.tell(ids[to], &S2C::Grant { item: fresh });
                self.tell(ids[from], &S2C::Gave { id: i.id.clone() });
            }
            if !t.items.is_empty() {
                // one of them may have been in their hand
                self.clients.get_mut(&ids[from]).unwrap().player.held = None;
                self.cast_from(ids[from], &S2C::Held { id: ids[from], held: None });
            }
        }
        for (who, other) in [(a, 1), (b, 0)] {
            self.show_purse(who);
            self.show_book(who);
            self.tell(who, &S2C::Trade { news: News::Over { done: true, why: format!("You and {} have traded.", names[other]) } });
        }
        for k in &keys {
            self.award(k, 6);
        }
        self.save();
    }

    // ---- riding ----

    pub fn ride(&mut self, id: u32, on: bool) {
        let (key, room) = { let c = &self.clients[&id]; (c.player.key.clone(), c.room.clone()) };
        if on {
            if !self.has_wear(&key, wear::BIKE) {
                return self.info(id, &format!("A bike costs {} here. /buy bike", coins(self.price_of(wear::BIKE) as u64)));
            }
            if self.world.rooms[&room].at_home {
                return self.info(id, "Not indoors.");
            }
            if self.fair.contest.as_ref().is_some_and(|c| c.kind == Kind::Race && c.going && c.racers.contains(&key)) {
                return self.info(id, "A race is run on foot.");
            }
        }
        let p = &mut self.clients.get_mut(&id).unwrap().player;
        if p.ride != on {
            (p.ride, p.pose) = (on, 0);
            self.cast(&room, &S2C::Ride { id, on });
        }
    }
    /// How soon after a step the next may come.
    pub fn step_gap(&self, id: u32) -> Duration {
        Duration::from_millis(if self.clients[&id].player.ride { 40 } else { 70 })
    }
    /// May they go onto this tile? Water takes a boat.
    pub fn may_step(&self, id: u32, x: i32, y: i32) -> bool {
        let r = self.room(id);
        r.open(x, y) || (r.tile(x, y) == Some(T_WATER) && !r.taken.contains(&(x, y)) && self.has_wear(&self.clients[&id].player.key, wear::BOAT))
    }

    // ---- contests ----

    fn contest_now(&self) -> Option<Now> {
        let c = self.fair.contest.as_ref()?;
        let mut top: Vec<(String, u32)> = c.best.iter().map(|b| (b.1.clone(), b.2)).collect();
        if c.kind == Kind::Fish {
            top.sort_by(|a, b| b.1.cmp(&a.1));
        }
        top.truncate(3);
        Some(Now { kind: c.kind, prize: c.prize, left: c.ends.saturating_duration_since(Instant::now()).as_secs() as u32, going: c.going, flag: c.flag.clone(), top })
    }
    pub fn show_contest(&self, id: Option<u32>) {
        let m = S2C::Contest { now: self.contest_now() };
        for c in self.clients.values().filter(|c| c.ver >= 14 && id.is_none_or(|i| i == c.player.id) && c.player.key != console::CONSOLE) {
            self.tell(c.player.id, &m);
        }
    }
    pub fn tell_all(&self, text: &str) {
        for c in self.clients.values().filter(|c| c.player.key != console::CONSOLE) {
            self.info(c.player.id, text);
        }
    }
    fn end_contest(&mut self, called_off: bool) {
        let Some(mut c) = self.fair.contest.take() else { return };
        if c.kind == Kind::Fish {
            c.best.sort_by(|a, b| b.2.cmp(&a.2));
        }
        if called_off || c.best.is_empty() {
            self.tell_all(if called_off { "The contest was called off." } else { "The contest is over. Nobody won this time." });
            return self.show_contest(None);
        }
        let mut said = vec![];
        for (place, (key, name, n)) in c.best.iter().take(3).enumerate() {
            let got = share(c.prize, place);
            if place == 0 {
                self.award(key, 9);
            }
            if got > 0 {
                self.paid(key, got as u64);
                self.tell_of_coins(key, format!("You came {} in the contest and won {}.", ["first", "second", "third"][place], coins(got as u64)));
            }
            said.push(if c.kind == Kind::Fish { format!("{}. {name} with {n} cm ({})", place + 1, coins(got as u64)) } else { format!("{}. {name} ({})", place + 1, coins(got as u64)) });
        }
        self.tell_all(&format!("The {} is over: {}", if c.kind == Kind::Fish { "fishing contest" } else { "race" }, said.join(", ")));
        self.note(&c.by.clone(), format!("held a contest: {}", said.join(", ")));
        self.show_contest(None);
    }
    pub fn mind_contest(&mut self) {
        if self.fair.contest.as_ref().is_some_and(|c| Instant::now() >= c.ends) {
            self.end_contest(false);
        }
    }
    /// A fish was caught.
    pub fn contest_fish(&mut self, id: u32, size: u32) {
        let (key, name) = { let p = &self.clients[&id].player; (p.key.clone(), p.name.clone()) };
        let Some(c) = self.fair.contest.as_mut().filter(|c| c.kind == Kind::Fish) else { return };
        match c.best.iter().position(|b| b.0 == key) {
            Some(i) if c.best[i].2 >= size => return,
            Some(i) => c.best[i].2 = size,
            None if c.best.len() < 200 => c.best.push((key, name.clone(), size)),
            None => return,
        }
        if c.best.iter().all(|b| b.2 <= size) {
            self.tell_all(&format!("{name} leads the fishing contest with {size} cm."));
        }
        self.show_contest(None);
    }
    /// Someone took a step.
    pub fn contest_step(&mut self, id: u32) {
        let (key, name, at) = { let c = &self.clients[&id]; (c.player.key.clone(), c.player.name.clone(), (c.room.clone(), c.player.x, c.player.y)) };
        let Some(c) = self.fair.contest.as_mut().filter(|c| c.kind == Kind::Race && c.going) else { return };
        if c.flag.as_ref() != Some(&at) || !c.racers.contains(&key) || c.best.iter().any(|b| b.0 == key) {
            return;
        }
        let place = c.best.len() as u32 + 1;
        c.best.push((key, name.clone(), place));
        let done = c.best.len() >= 3.min(c.racers.len());
        self.tell_all(&format!("{name} is {} at the flag!", ["first", "second", "third"][(place as usize - 1).min(2)]));
        if done {
            return self.end_contest(false);
        }
        self.show_contest(None);
    }
    pub fn contest_command(&mut self, id: u32, key: &str, is_owner: bool, rest: &str) {
        let (me, room, x, y) = { let c = &self.clients[&id]; (c.player.name.clone(), c.room.clone(), c.player.x, c.player.y) };
        let mut p = rest.split_whitespace();
        let (verb, a, b) = (p.next().unwrap_or("").to_lowercase(), p.next().unwrap_or(""), p.next().unwrap_or(""));
        const HOW: &str = "/contest fish MINUTES PRIZE (the biggest fish wins)  /contest race PRIZE (typed where the finish is; then /contest go where it starts)  /contest stop";
        if verb.is_empty() {
            return match self.contest_now() {
                Some(n) => {
                    let top = if n.top.is_empty() { "nobody yet".into() } else { n.top.iter().map(|t| if n.kind == Kind::Fish { format!("{} {} cm", t.0, t.1) } else { t.0.clone() }).collect::<Vec<_>>().join(", ") };
                    self.info(id, &match n.kind {
                        Kind::Fish => format!("A fishing contest is on for {} more: the biggest fish wins {}. So far: {top}.", order::length(n.left as u64), coins(n.prize as u64)),
                        Kind::Race if n.going => format!("A race to the flag is on for {}. So far: {top}.", coins(n.prize as u64)),
                        Kind::Race => format!("A race for {} is about to start. Stand by whoever holds it.", coins(n.prize as u64)),
                    });
                }
                None => self.info(id, if is_owner { HOW } else { "No contest is on. The owner of this world can hold one." }),
            };
        }
        if !is_owner {
            return self.info(id, "Only the world's owner can do that. /contest says what is on.");
        }
        let prize = |t: &str| t.parse::<u32>().ok().filter(|n| (1..=100_000).contains(n));
        match verb.as_str() {
            "stop" if self.fair.contest.is_some() => {
                self.end_contest(true);
                self.info(id, "Called off. Nobody was paid.");
            }
            "stop" => self.info(id, "No contest is on."),
            "fish" | "race" if self.fair.contest.is_some() => self.info(id, "One contest at a time. /contest stop calls it off."),
            "fish" => {
                let (Some(mins), Some(prize)) = (a.parse::<u64>().ok().filter(|m| (1..=180).contains(m)), prize(b)) else { return self.info(id, "Usage: /contest fish MINUTES PRIZE - up to 180 minutes, and up to 100000 coins.") };
                self.fair.contest = Some(Contest { kind: Kind::Fish, prize, ends: Instant::now() + Duration::from_secs(mins * 60), going: true, flag: None, best: vec![], racers: vec![], by: me });
                self.tell_all(&format!("A fishing contest! Whoever catches the biggest fish in the next {} wins {}. Second gets half, third a quarter. Space beside water fishes.", order::length(mins * 60), coins(prize as u64)));
                self.show_contest(None);
            }
            "race" => {
                let Some(prize) = prize(a) else { return self.info(id, "Usage: /contest race PRIZE - typed where the finish is.") };
                if key == console::CONSOLE || !self.room(id).open(x, y) {
                    return self.info(id, "For a race, stand in the world where the finish is to be.");
                }
                self.fair.contest = Some(Contest { kind: Kind::Race, prize, ends: Instant::now() + Duration::from_secs(600), going: false, flag: Some((room, x, y)), best: vec![], racers: vec![], by: me.clone() });
                self.tell_all(&format!("A race for {}! The flag is the finish. Come and stand by {me}, who says when it starts.", coins(prize as u64)));
                self.info(id, "The flag is here. Now walk to where it starts, wait for the others, and type /contest go");
                self.show_contest(None);
            }
            "go" => {
                let Some(flag) = self.fair.contest.as_ref().filter(|c| c.kind == Kind::Race && !c.going).and_then(|c| c.flag.clone()) else { return self.info(id, "First /contest race PRIZE where the finish is.") };
                if flag.0 != room || (flag.1 - x).abs() + (flag.2 - y).abs() < 8 {
                    return self.info(id, "Start further from the flag: at least 8 steps, in the same place.");
                }
                let racers: Vec<(u32, String)> = self.clients.values().filter(|c| c.room == room && c.player.bot == 0 && c.phone.is_none() && !c.player.away && (c.player.x - x).abs() + (c.player.y - y).abs() <= 5).map(|c| (c.player.id, c.player.key.clone())).collect();
                for (r, _) in &racers {
                    self.ride(*r, false);
                }
                let n = racers.len();
                let c = self.fair.contest.as_mut().unwrap();
                (c.going, c.ends, c.racers) = (true, Instant::now() + Duration::from_secs(RACE_SECS), racers.into_iter().map(|r| r.1).collect());
                self.tell_all(&format!("Go! {n} {} for the flag.", if n == 1 { "runs" } else { "run" }));
                self.show_contest(None);
            }
            _ => self.info(id, HOW),
        }
    }
}
