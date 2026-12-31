//! Coins and what is for sale (proto::shop). The world keeps every purse, so
//! nobody can make coins up.

use super::*;
use proto::shop::{worth, Ask, Good, News, DAILY, PRICE_MAX};

/// purses kept; an empty one needs no place
const PURSES_MAX: usize = 20_000;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Purse {
    coins: u64,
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
    fn tell_of_coins(&mut self, key: &str, text: String) {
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
    fn show_purse(&self, id: u32) {
        let c = &self.clients[&id];
        if c.ver >= 13 {
            self.tell(id, &S2C::Shop { news: News::Purse { coins: self.world.purses.get(&c.player.key).map_or(0, |p| p.coins) } });
        }
    }
    fn purse(&mut self, key: &str) -> &mut Purse {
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
    fn here_as(&self, key: &str) -> Vec<u32> {
        self.clients.values().filter(|c| c.player.key == key && c.phone.is_none()).map(|c| c.player.id).collect()
    }
    fn paid(&mut self, key: &str, n: u64) {
        let p = self.purse(key);
        p.coins = p.coins.saturating_add(n);
        for id in self.here_as(key) {
            self.show_purse(id);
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
        let n = n.min(DAILY.saturating_sub(p.played.1));
        p.played.1 += n;
        if n > 0 {
            self.info(id, &format!("You get {} for that.", coins(n as u64)));
            self.paid(&key, n as u64);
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
    }

    /// May they put this piece down? What is for sale has to be bought.
    pub fn has_piece(&self, key: &str, kind: &str) -> bool {
        self.made.get(kind).is_none_or(|m| m.price == 0 || m.by == key || self.world.purses.get(key).is_some_and(|p| p.bought.iter().any(|b| b == kind)))
    }
    /// The same picture under another name would get round the price.
    pub fn copies(&self, key: &str, made: &Made) -> bool {
        self.made.values().any(|m| m.price > 0 && m.by != key && m.made.pixels == made.pixels)
    }
    fn goods(&self, key: &str, by: Option<&str>) -> Vec<Good> {
        let mut v: Vec<Good> = self.made.iter().filter(|(_, m)| m.price > 0 && by.is_none_or(|b| b == m.by)).map(|(k, m)| Good { kind: k.clone(), name: m.made.def.name.clone(), by: m.by_name.clone(), price: m.price, sold: m.sold, mine: m.by == key, have: m.by != key && self.has_piece(key, k) }).collect();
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
                let Some(m) = self.made.get(&kind) else { return self.info(id, "That isn't for sale any more.") };
                let (price, by, what) = (m.price as u64, m.by.clone(), m.made.def.name.clone());
                if self.has_piece(&key, &kind) {
                    return self.info(id, &format!("You can use {what} already: press U."));
                }
                let p = self.purse(&key);
                if p.coins < price {
                    let have = p.coins;
                    return self.info(id, &format!("{what} costs {}, and you have {have}. What you catch, dig up and grow sells for some: press C.", coins(price)));
                }
                p.coins -= price;
                p.bought.push(kind.clone());
                self.show_purse(id);
                self.made.get_mut(&kind).unwrap().sold += 1;
                let _ = self.keep_made(&kind);
                self.paid(&by, price);
                self.tell_of_coins(&by, format!("{name} bought your {what} for {}.", coins(price)));
                self.info(id, &format!("{what} is yours, to put down as often as you like: press U, then \"This world\"."));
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
