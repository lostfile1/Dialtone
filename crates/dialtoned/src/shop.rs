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

impl State {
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
                let there = self.here_as(&by);
                let text = format!("{name} bought your {what} for {}.", coins(price));
                if there.is_empty() {
                    let p = self.purse(&by);
                    p.waiting.push(text);
                    let n = p.waiting.len();
                    p.waiting.drain(..n.saturating_sub(10));
                } else {
                    there.iter().for_each(|t| self.info(*t, &text));
                }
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
