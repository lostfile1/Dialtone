//! Coins and what is for sale (proto::shop). The world keeps every purse, so
//! nobody can make coins up.

use super::*;
use proto::shop::{worth, Ask, Good, News, DAILY, PRICE_MAX};
use proto::wear;

/// purses kept; an empty one needs no place
const PURSES_MAX: usize = 20_000;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Purse {
    pub(super) coins: u64,
    /// games won, for the best of the world
    #[serde(default)]
    wins: u32,
    /// what games brought, and on which day
    #[serde(default)]
    played: (u64, u32),
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bought: Vec<String>,
    /// what was sold while they were out
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    waiting: Vec<String>,
}

fn coins(n: u64) -> String {
    if n == 1 { "1 coin".into() } else { format!("{n} coins") }
}

/// the most the owner hands out at once
const GIVE_MAX: u64 = 1_000_000;

/// A name and a number, whichever way round they were typed.
fn name_and_number(t: &str) -> Option<(&str, u64)> {
    let num = |n: &str| n.replace([',', '_'], "").parse::<u64>().ok().filter(|n| *n > 0);
    // coins at the end, unless that isn't one
    let ends = t.rsplit_once(' ').and_then(|(a, b)| Some((a.trim(), num(b)?)));
    ends.or_else(|| t.split_once(' ').and_then(|(a, b)| Some((b.trim(), num(a)?)))).filter(|n| !n.0.is_empty())
}

impl State {
    /// `/coins`: what one has; and for the owner, handing them out.
    pub fn coins_command(&mut self, id: u32, key: &str, rest: &str) {
        let at_server = key == console::CONSOLE;
        let owner = at_server || self.is_owner(key);
        let has = |st: &State, k: &str| st.world.purses.get(k).map_or(0, |p| p.coins);
        const HOW: &str = "/coins give NAME COINS (or everyone, for all who are here)  /coins take NAME COINS  /coins NAME (what someone has)  /coins list";
        if rest.is_empty() {
            if at_server {
                return self.info(id, HOW);
            }
            self.info(id, &format!("You have {} in this world.", coins(has(self, key))));
            return self.info(id, if owner { HOW } else { "What you catch, dig up and grow sells for coins, and winning games brings some. /pay NAME COINS gives someone yours." });
        }
        if !owner {
            return self.info(id, "Only the world's owner can do that. /coins says what you have, and /pay NAME COINS gives someone yours.");
        }
        let (verb, more) = rest.split_once(' ').map_or((rest, ""), |(a, b)| (a, b.trim()));
        let me = self.clients[&id].player.name.clone();
        match verb.to_lowercase().as_str() {
            "list" if more.is_empty() => {
                let mut v: Vec<(u64, String)> = self.world.purses.iter().filter(|p| p.1.coins > 0).map(|(k, p)| (p.coins, self.whom(&format!("#{k}")).map_or_else(|_| format!("#{}", tag(k)), |w| w.1))).collect();
                v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                let (n, all) = (v.len(), v.iter().fold(0u64, |a, c| a.saturating_add(c.0)));
                if n == 0 {
                    return self.info(id, "Nobody has any coins yet.");
                }
                let l: Vec<String> = v.into_iter().take(20).map(|(c, w)| format!("{w}: {c}")).collect();
                self.info(id, &format!("{}{}. {} in all.", l.join(", "), if n > 20 { format!(" and {} more", n - 20) } else { String::new() }, coins(all)));
            }
            "give" => {
                let Some((who, n)) = name_and_number(more) else { return self.info(id, "Usage: /coins give NAME COINS, or /coins give everyone COINS") };
                if n > GIVE_MAX {
                    return self.info(id, &format!("At most {} at once.", coins(GIVE_MAX)));
                }
                let everyone = who.eq_ignore_ascii_case("everyone");
                let to: Vec<(String, String)> = if everyone {
                    let all: BTreeMap<String, String> = self.clients.values().map(|c| &c.player).filter(|p| p.bot == 0 && p.key != key && p.key != console::CONSOLE).map(|p| (p.key.clone(), p.name.clone())).collect();
                    all.into_iter().collect()
                } else {
                    match self.whom(who) {
                        Ok(w) => vec![w],
                        Err(e) => return self.info(id, &e),
                    }
                };
                if to.is_empty() {
                    return self.info(id, "Nobody else is here.");
                }
                for (k, _) in &to {
                    self.paid(k, n);
                    if k != key {
                        self.tell_of_coins(k, format!("The owner gave you {}.", coins(n)));
                    }
                }
                let whom = if everyone { format!("everyone here ({})", to.len()) } else { to[0].1.clone() };
                self.note(&me, format!("gave {} to {whom}", coins(n)));
                let now = if everyone { String::new() } else { format!(" That makes {}.", has(self, &to[0].0)) };
                self.info(id, &format!("Gave {} to {whom}.{now}", coins(n)));
            }
            "take" => {
                let Some((who, n)) = name_and_number(more) else { return self.info(id, "Usage: /coins take NAME COINS") };
                let (k, name) = match self.whom(who) { Ok(w) => w, Err(e) => return self.info(id, &e) };
                let n = n.min(has(self, &k));
                if n == 0 {
                    return self.info(id, &format!("{name} has no coins."));
                }
                self.purse(&k).coins -= n;
                for c in self.here_as(&k) {
                    self.show_purse(c);
                }
                if k != key {
                    self.tell_of_coins(&k, format!("The owner took {} from you.", coins(n)));
                }
                self.note(&me, format!("took {} from {name}", coins(n)));
                self.info(id, &format!("Took {} from {name}. That leaves {}.", coins(n), has(self, &k)));
            }
            _ => match self.whom(rest) {
                Ok((k, name)) => self.info(id, &format!("{name} has {}.", coins(has(self, &k)))),
                Err(e) => { self.info(id, &e); self.info(id, HOW) }
            },
        }
    }
    /// Now, or when they come back.
    pub fn tell_of_coins(&mut self, key: &str, text: String) {
        let there = self.here_as(key);
        if there.is_empty() {
            let p = self.purse(key);
            p.waiting.push(text.clone());
            let n = p.waiting.len();
            p.waiting.drain(..n.saturating_sub(10));
        }
        for t in there {
            self.info(t, &text);
        }
    }
    pub fn show_purse(&self, id: u32) {
        let c = &self.clients[&id];
        if c.ver >= 13 {
            self.tell(id, &S2C::Shop { news: News::Purse { coins: self.world.purses.get(&c.player.key).map_or(0, |p| p.coins) } });
        }
    }
    pub fn purse(&mut self, key: &str) -> &mut Purse {
        self.dirty = true;
        let all = &mut self.world.purses;
        if !all.contains_key(key) && all.len() >= PURSES_MAX {
            // who has bought something keeps it
            if let Some(k) = all.iter().filter(|p| p.1.bought.is_empty()).min_by_key(|p| p.1.coins).map(|p| p.0.clone()) {
                all.remove(&k);
            }
        }
        all.entry(key.into()).or_default()
    }
    pub fn here_as(&self, key: &str) -> Vec<u32> {
        self.clients.values().filter(|c| c.player.key == key && c.phone.is_none()).map(|c| c.player.id).collect()
    }
    pub fn paid(&mut self, key: &str, n: u64) {
        let p = self.purse(key);
        p.coins = p.coins.saturating_add(n);
        let has = p.coins;
        for id in self.here_as(key) {
            self.show_purse(id);
        }
        if has >= 100 {
            self.award(key, 7);
        }
        if has >= 1000 {
            self.award(key, 8);
        }
    }
    /// A game was won: so much, unless they had enough of that today.
    pub fn won(&mut self, id: u32, n: u32) {
        let Some(key) = self.clients.get(&id).filter(|c| c.player.bot == 0).map(|c| c.player.key.clone()) else { return };
        let day = now() / 86_400;
        let p = self.purse(&key);
        if p.played.0 != day {
            p.played = (day, 0);
        }
        p.wins = p.wins.saturating_add(1);
        let wins = p.wins;
        let n = n.min(DAILY.saturating_sub(p.played.1));
        p.played.1 += n;
        if n > 0 {
            self.info(id, &format!("You get {} for that.", coins(n as u64)));
            self.paid(&key, n as u64);
        }
        if wins >= 10 {
            self.award(&key, 10);
        }
    }
    /// Someone came in.
    pub fn purse_for(&mut self, id: u32) {
        let key = self.clients[&id].player.key.clone();
        let told = self.world.purses.get_mut(&key).map(|p| std::mem::take(&mut p.waiting)).unwrap_or_default();
        if !told.is_empty() {
            self.dirty = true;
        }
        for t in told {
            self.info(id, &format!("While you were out: {t}"));
        }
        self.show_purse(id);
        self.show_wear(Some(id));
        self.show_contest(Some(id));
        let key = self.clients[&id].player.key.clone();
        self.deliver(&key);
    }

    /// May they put this piece down? What is for sale has to be bought.
    pub fn has_piece(&self, key: &str, kind: &str) -> bool {
        let bought = || self.world.purses.get(key).is_some_and(|p| p.bought.iter().any(|b| b == kind));
        match self.made.get(kind) {
            Some(m) => m.price == 0 || m.by == key || bought(),
            // what the world itself sells
            None => self.price_of(kind) == 0 || self.is_owner(key) || bought(),
        }
    }
    /// The same for what is worn and ridden.
    pub fn has_wear(&self, key: &str, kind: &str) -> bool {
        self.has_piece(key, kind)
    }
    /// What something costs here; nothing if it is free.
    pub fn price_of(&self, kind: &str) -> u32 {
        match self.made.get(kind) {
            Some(m) => m.price,
            None => self.world.prices.get(kind).copied().unwrap_or_else(|| wear::all().iter().find(|w| w.0 == kind).map_or(0, |w| w.2)),
        }
    }
    /// A look without what they haven't got here.
    pub fn fit_look(&self, key: &str, mut l: Look) -> Look {
        for (what, n) in [("hat", &mut l.fancy), ("outfit", &mut l.outfit), ("shine", &mut l.shine)] {
            if *n > 0 && !self.has_wear(key, &wear::kind(what, *n)) {
                *n = 0;
            }
        }
        l
    }
    /// What there is to wear and ride, to one or to everyone.
    pub fn show_wear(&self, id: Option<u32>) {
        let all = wear::all();
        for c in self.clients.values().filter(|c| c.ver >= 14 && id.is_none_or(|i| i == c.player.id) && c.phone.is_none() && c.player.key != console::CONSOLE) {
            let prices = all.iter().map(|w| (w.0.clone(), self.price_of(&w.0), self.world.stock.get(&w.0).copied())).collect();
            let have = all.iter().filter(|w| self.has_wear(&c.player.key, &w.0)).map(|w| w.0.clone()).collect();
            self.tell(c.player.id, &S2C::Shop { news: News::Wear { prices, have } });
        }
    }
    /// What a word names that the world sells: a piece, or something to wear.
    fn sold_kind(&self, text: &str) -> Option<(String, String)> {
        let t = text.trim().to_lowercase();
        if let Some(w) = wear::all().into_iter().find(|w| w.0 == t || w.1 == t) {
            return Some((w.0, w.1));
        }
        proto::furniture::BUILTIN.iter().find(|b| b.0 == t || b.1.to_lowercase() == t).map(|b| (b.0.to_string(), b.1.to_string()))
            .or_else(|| self.made.iter().find(|(k, m)| **k == t || m.made.def.name.to_lowercase() == t).map(|(k, m)| (k.clone(), m.made.def.name.clone())))
    }
    /// `/price`: what the world itself sells, and for how much.
    pub fn price_command(&mut self, id: u32, rest: &str) {
        const HOW: &str = "/price THING COINS (0 makes it free)  /price THING COINS 5 (only 5 to be had; a thing is a piece of furniture, crown, halo, suit, bike, boat and so on)  /price (what costs something)";
        if rest.is_empty() {
            let mut l: Vec<String> = wear::all().iter().map(|w| (w.1.clone(), w.0.clone())).chain(self.world.prices.keys().filter(|k| !k.contains(':')).filter_map(|k| Some((builtin(k)?.name, k.clone())))).map(|(n, k)| {
                let left = self.world.stock.get(&k).map(|n| format!(", {n} left")).unwrap_or_default();
                match self.price_of(&k) { 0 => format!("{n}: free{left}"), p => format!("{n}: {p}{left}") }
            }).collect();
            l.sort();
            self.info(id, &l.join(", "));
            return self.info(id, HOW);
        }
        // the name may be several words; the numbers come last
        let words: Vec<&str> = rest.split_whitespace().collect();
        let nums: Vec<u32> = words.iter().rev().map_while(|w| w.parse::<u32>().ok()).collect();
        let name = words[..words.len() - nums.len()].join(" ");
        let (coins_n, left) = match nums[..] { [c] => (c, None), [l, c] => (c, Some(l)), _ => return self.info(id, HOW) };
        let Some((kind, what)) = self.sold_kind(&name) else { return self.info(id, &format!("Nothing here is called {name}. {HOW}")) };
        self.price_set(id, kind, what, coins_n, left);
    }
    fn price_set(&mut self, id: u32, kind: String, what: String, coins_n: u32, left: Option<u32>) {
        if let Some(m) = self.made.get(&kind) {
            if !self.is_owner(&m.by) {
                return self.info(id, "Someone else made that; what it costs is up to them.");
            }
            self.made.get_mut(&kind).unwrap().price = coins_n.min(PRICE_MAX);
            let _ = self.keep_made(&kind);
        } else {
            self.world.prices.insert(kind.clone(), coins_n.min(PRICE_MAX));
        }
        match left {
            Some(n) => { self.world.stock.insert(kind.clone(), n); }
            None => { self.world.stock.remove(&kind); }
        }
        self.save();
        let me = self.clients[&id].player.name.clone();
        let cost = if coins_n == 0 { "is free".to_string() } else { format!("costs {}", coins(coins_n.min(PRICE_MAX) as u64)) };
        let rare = left.map(|n| format!(", and only {n} can be had")).unwrap_or_default();
        self.note(&me, format!("set a price: {what} {cost}{rare}"));
        self.info(id, &format!("The {what} {cost} now{rare}. The owner has everything without paying."));
        self.show_goods();
        self.show_wear(None);
        self.refit_looks();
    }
    /// After prices changed: nobody wears what they would have to buy.
    fn refit_looks(&mut self) {
        let off: Vec<(u32, Look)> = self.clients.values().filter_map(|c| { let l = self.fit_look(&c.player.key, c.player.look); (l != c.player.look).then_some((c.player.id, l)) }).collect();
        for (id, look) in off {
            let c = self.clients.get_mut(&id).unwrap();
            c.player.look = look;
            let (room, sprite) = (c.room.clone(), c.player.sprite.clone());
            self.cast(&room, &S2C::Look { id, look, sprite });
        }
    }
    /// The best of this world, in words and as a list.
    pub fn top(&self) -> (Vec<(String, u64)>, Vec<(String, String, u32)>, Vec<(String, u32)>) {
        let name = |k: &str| self.whom(&format!("#{k}")).map_or_else(|_| format!("#{}", tag(k)), |w| w.1);
        let mut c: Vec<(&String, u64)> = self.world.purses.iter().filter(|p| p.1.coins > 0).map(|p| (p.0, p.1.coins)).collect();
        c.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        let mut w: Vec<(&String, u32)> = self.world.purses.iter().filter(|p| p.1.wins > 0).map(|p| (p.0, p.1.wins)).collect();
        w.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        let mut f = self.biggest_fish();
        f.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        (c.iter().take(5).map(|x| (name(x.0), x.1)).collect(), f.iter().take(5).map(|x| (name(&x.0), x.1.clone(), x.2)).collect(), w.iter().take(5).map(|x| (name(x.0), x.1)).collect())
    }
    pub fn top_command(&self, id: u32) {
        let (c, f, w) = self.top();
        let or = |v: Vec<String>| if v.is_empty() { "nobody yet".to_string() } else { v.join(", ") };
        self.info(id, &format!("Most coins: {}", or(c.iter().map(|x| format!("{} {}", x.0, x.1)).collect())));
        self.info(id, &format!("Biggest fish: {}", or(f.iter().map(|x| format!("{} ({}, {} cm)", x.0, x.1.to_lowercase(), x.2)).collect())));
        self.info(id, &format!("Most games won: {}", or(w.iter().map(|x| format!("{} {}", x.0, x.1)).collect())));
    }
    /// The same picture under another name would get round the price.
    pub fn copies(&self, key: &str, made: &Made) -> bool {
        self.made.values().any(|m| m.price > 0 && m.by != key && m.made.pixels == made.pixels)
    }
    fn goods(&self, key: &str, by: Option<&str>) -> Vec<Good> {
        let stock = |k: &str| self.world.stock.get(k).copied();
        let mut v: Vec<Good> = self.made.iter().filter(|(_, m)| m.price > 0 && by.is_none_or(|b| b == m.by)).map(|(k, m)| Good { kind: k.clone(), name: m.made.def.name.clone(), by: m.by_name.clone(), price: m.price, sold: m.sold, mine: m.by == key, have: m.by != key && self.has_piece(key, k), left: stock(k) }).collect();
        // and what the world itself asks coins for, at any counter of its owner's and outside
        if by.is_none_or(|b| self.is_owner(b)) {
            let world = clean_nick(&self.world.name);
            let mine = self.is_owner(key);
            v.extend(self.world.prices.iter().filter(|p| *p.1 > 0 && !p.0.contains(':')).filter_map(|(k, p)| Some(Good { kind: k.clone(), name: builtin(k)?.name, by: world.clone(), price: *p, sold: 0, mine, have: !mine && self.has_piece(key, k), left: stock(k) })));
        }
        v.sort_by(|a, b| (a.name.to_lowercase(), &a.kind).cmp(&(b.name.to_lowercase(), &b.kind)));
        v
    }
    fn keep_made(&self, kind: &str) -> std::io::Result<()> {
        let Some(m) = self.made.get(kind) else { return Ok(()) };
        // whole or not at all
        let (p, tmp) = (self.made_path(kind), self.made_path(kind).with_extension("tmp"));
        std::fs::write(&tmp, serde_json::to_string(m)?).and_then(|_| std::fs::rename(&tmp, p))
    }

    pub fn shop_ask(&mut self, id: u32, ask: Ask) {
        let (key, name, room) = { let c = &self.clients[&id]; (c.player.key.clone(), c.player.name.clone(), c.room.clone()) };
        match ask {
            Ask::Purse => self.show_purse(id),
            Ask::Goods { piece } => {
                let whose = match piece {
                    None => None,
                    Some(p) => {
                        if !self.world.rooms[&room].furniture.iter().any(|f| f.id == p && f.kind == "shopcounter") {
                            return;
                        }
                        // in a home it is the shop of whoever lives there
                        self.home_of(&room).filter(|(_, h)| h.club.is_none()).map(|(_, h)| (h.owner.clone(), h.by.clone()))
                    }
                };
                let goods = self.goods(&key, whose.as_ref().map(|w| w.0.as_str()));
                self.tell(id, &S2C::Shop { news: News::Goods { piece, whose: whose.map_or(String::new(), |w| w.1), goods } });
            }
            Ask::Price { kind, coins: n } => {
                if !self.made.contains_key(&kind) && (builtin(&kind).is_some() || wear::name(&kind).is_some()) {
                    // what the world sells is up to its owner
                    if !self.is_owner(&key) {
                        return self.info(id, "Only the world's owner can say what that costs.");
                    }
                    let what = builtin(&kind).map(|d| d.name).or_else(|| wear::name(&kind)).unwrap_or_default();
                    let left = self.world.stock.get(&kind).copied();
                    return self.price_set(id, kind, what, n, left);
                }
                let Some(m) = self.made.get_mut(&kind) else { return };
                if m.by != key {
                    return self.info(id, "Only whoever made it can say what it costs.");
                }
                m.price = n.min(PRICE_MAX);
                let (n, what) = (m.price, m.made.def.name.clone());
                if let Err(e) = self.keep_made(&kind) {
                    eprintln!("could not save furniture: {e}");
                }
                self.info(id, &if n == 0 { format!("{what} is free for everyone again.") } else { format!("{what} costs {} now. A shop counter in your home shows it, and so does the furniture window.", coins(n as u64)) });
                self.show_goods();
            }
            Ask::Buy { kind } => {
                let worn = wear::name(&kind);
                let (price, by, what) = match self.made.get(&kind) {
                    Some(m) => (m.price as u64, Some(m.by.clone()), m.made.def.name.clone()),
                    None => match builtin(&kind).map(|d| d.name).or_else(|| worn.clone()) {
                        Some(what) => (self.price_of(&kind) as u64, None, what),
                        None => return self.info(id, "That isn't for sale any more."),
                    },
                };
                if self.has_piece(&key, &kind) {
                    return self.info(id, &if worn.is_some() { format!("You have the {what} already.") } else { format!("You can use {what} already: press U.") });
                }
                if self.world.stock.get(&kind) == Some(&0) {
                    return self.info(id, &format!("{what} is sold out."));
                }
                let p = self.purse(&key);
                if p.coins < price {
                    let have = p.coins;
                    return self.info(id, &format!("{what} costs {}, and you have {have}. What you catch, dig up and grow sells for some: press C.", coins(price)));
                }
                p.coins -= price;
                p.bought.push(kind.clone());
                self.show_purse(id);
                if let Some(n) = self.world.stock.get_mut(&kind) {
                    *n -= 1;
                }
                // what the world sells is paid to nobody
                if let Some(by) = by {
                    self.made.get_mut(&kind).unwrap().sold += 1;
                    let _ = self.keep_made(&kind);
                    self.paid(&by, price);
                    self.tell_of_coins(&by, format!("{name} bought your {what} for {}.", coins(price)));
                }
                self.info(id, &match kind.as_str() {
                    wear::BIKE => "The bike is yours. G gets on and off it, outdoors.".to_string(),
                    wear::BOAT => "The boat is yours. Walk onto water and you are in it.".to_string(),
                    _ if worn.is_some() => format!("The {what} is yours: Tab opens the wardrobe."),
                    _ => format!("{what} is yours, to put down as often as you like: press U."),
                });
                self.show_wear(None);
                self.show_goods();
            }
            Ask::Pay { to, coins: n } => {
                let Some(them) = self.clients.get(&to).filter(|c| c.room == room && c.player.key != key && c.player.bot != 2 && c.phone.is_none() && !c.player.away).map(|c| c.player.clone()) else { return self.info(id, "They are not in this room.") };
                let n = n as u64;
                let p = self.purse(&key);
                if n == 0 || p.coins < n {
                    let have = p.coins;
                    return self.info(id, &format!("You have {}.", coins(have)));
                }
                p.coins -= n;
                self.show_purse(id);
                self.paid(&them.key, n);
                self.info(id, &format!("You gave {} {}.", them.name, coins(n)));
                self.info(to, &format!("{name} gave you {}.", coins(n)));
            }
            a @ (Ask::Museum | Ask::Donate { .. } | Ask::Auctions | Ask::Auction { .. } | Ask::Bid { .. } | Ask::Gift { .. } | Ask::Open | Ask::Badges { .. }) => self.market_ask(id, a),
            Ask::Top => {
                let (coins, fish, wins) = self.top();
                self.tell(id, &S2C::Shop { news: News::Top { coins, fish, wins } });
            }
            Ask::Sell { what, n } => {
                let Some(each) = worth(what) else { return self.info(id, "Seeds are for planting.") };
                let n = self.give_up(&key, what, n);
                if n == 0 {
                    return self.info(id, "You have none of those left.");
                }
                let got = each as u64 * n as u64;
                self.info(id, &format!("Sold {} for {}.", if n == 1 { format!("a {}", proto::field::THINGS[what as usize].0.to_lowercase()) } else { format!("{n} of those") }, coins(got)));
                self.paid(&key, got);
                self.show_book(id);
            }
        }
    }
    /// Everyone who may be looking sees what changed.
    fn show_goods(&self) {
        for c in self.clients.values().filter(|c| c.ver >= 13 && !c.player.away && c.phone.is_none() && c.player.key != console::CONSOLE) {
            self.tell(c.player.id, &S2C::Shop { news: News::Goods { piece: None, whose: String::new(), goods: self.goods(&c.player.key, None) } });
        }
    }
}
