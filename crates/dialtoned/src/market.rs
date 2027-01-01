//! Cooking, the museum, auctions, presents and badges (proto::cook, shop).

use super::*;
use proto::cook::{self, BADGES, MEALS};
use proto::field::THINGS;
use proto::shop::{next_bid, worth, Ask, Lot, News, LOTS_EACH, LOTS_MAX};

/// An item that waits at the auction.
#[derive(Serialize, Deserialize, Clone)]
pub struct Held {
    id: u32,
    seller: String,
    seller_name: String,
    kind: u8,
    name: String,
    least: u32,
    /// who bids most: their key, name, and how much, which the world holds
    best: Option<(String, String, u32)>,
    ends: u64,
}
/// Something that waits for someone: a present, or what an auction brought.
#[derive(Serialize, Deserialize, Clone)]
pub struct Parcel {
    from: String,
    item: Option<(u8, String)>,
    coins: u32,
    note: String,
    /// a present, to be opened; the rest just arrives
    wrapped: bool,
}
const PARCELS_MAX: usize = 40;

fn coins(n: u64) -> String {
    if n == 1 { "1 coin".into() } else { format!("{n} coins") }
}

impl State {
    // ---- badges ----

    pub fn award(&mut self, key: &str, b: u8) {
        if key == console::CONSOLE || b as usize >= BADGES.len() {
            return;
        }
        let has = self.world.badges.entry(key.to_string()).or_default();
        if has.contains(&b) {
            return;
        }
        has.push(b);
        let n = has.len() as u8;
        for id in self.here_as(key) {
            self.info(id, &format!("You earned a badge: {} - you {}.", BADGES[b as usize].0, BADGES[b as usize].1));
            let c = self.clients.get_mut(&id).unwrap();
            c.player.badges = n;
            let room = c.room.clone();
            self.cast(&room, &S2C::Badges { id, n });
        }
    }
    /// After something was found: the badges for it.
    pub fn found_badges(&mut self, key: &str, what: u8) {
        match THINGS[what as usize].1 {
            proto::field::Group::Fish if what != 11 => {
                self.award(key, 0);
                if (0..=10u8).all(|f| self.field_ever(key, f)) {
                    self.award(key, 13);
                }
            }
            proto::field::Group::Dug => self.award(key, 1),
            proto::field::Group::Crop => self.award(key, 2),
            _ => {}
        }
    }

    // ---- cooking ----

    pub fn cook(&mut self, id: u32, meal: u8) {
        let (key, room, x, y) = { let c = &self.clients[&id]; (c.player.key.clone(), c.room.clone(), c.player.x, c.player.y) };
        let Some(needs) = cook::recipe(meal) else { return };
        if !self.world.rooms[&room].furniture.iter().any(|f| f.kind == "stove" && (f.x - x).abs() + (f.y - y).abs() <= 2) {
            return self.info(id, "Cooking takes a stove: stand beside one.");
        }
        if let Some((w, n)) = needs.iter().find(|(w, n)| self.field_has(&key, *w) < *n) {
            return self.info(id, &format!("{} takes {n} x {}, and you have {}.", THINGS[meal as usize].0, THINGS[*w as usize].0.to_lowercase(), self.field_has(&key, *w)));
        }
        for (w, n) in needs {
            self.give_up(&key, *w, *n);
        }
        self.field_add(&key, meal, 1);
        self.info(id, &format!("You cooked: {}. It sells for {}, or Enter in your finds makes it an item to give.", THINGS[meal as usize].0, coins(worth(meal).unwrap_or(0) as u64)));
        self.award(&key, 3);
        self.show_book(id);
    }

    // ---- the museum ----

    fn show_museum(&self, id: u32) {
        let has = self.world.museum.iter().map(|(w, by)| (*w, by.1.clone())).collect();
        self.tell(id, &S2C::Shop { news: News::Museum { has } });
    }
    fn donate(&mut self, id: u32, what: u8) {
        let (key, name) = { let p = &self.clients[&id].player; (p.key.clone(), p.name.clone()) };
        if !cook::shown(what) {
            return self.info(id, "The museum shows what swims and what is dug up.");
        }
        if let Some(by) = self.world.museum.get(&what) {
            return self.info(id, &format!("The museum has a {} already, from {}.", THINGS[what as usize].0.to_lowercase(), by.1));
        }
        if self.give_up(&key, what, 1) == 0 {
            return self.info(id, "You have none of those.");
        }
        self.world.museum.insert(what, (key.clone(), name.clone()));
        let thanks = worth(what).unwrap_or(1) as u64 * 3;
        self.paid(&key, thanks);
        self.tell_all(&format!("{name} gave the museum its {}. It has {} of {} things now.", THINGS[what as usize].0.to_lowercase(), self.world.museum.len(), cook::museum_size()));
        self.info(id, &format!("The museum thanks you with {}.", coins(thanks)));
        self.award(&key, 4);
        if self.world.museum.values().filter(|b| b.0 == key).count() >= 5 {
            self.award(&key, 5);
        }
        self.save();
        self.show_book(id);
        self.show_museum(id);
    }

    // ---- what waits for someone ----

    /// Hand over what has no wrapping, and say how many presents wait.
    pub fn deliver(&mut self, key: &str) {
        let Some(&id) = self.here_as(key).first() else { return };
        let old = self.clients[&id].ver < 15;
        let all = self.world.parcels.remove(key).unwrap_or_default();
        let (now, later): (Vec<Parcel>, Vec<Parcel>) = all.into_iter().partition(|p| !p.wrapped || old);
        for p in now {
            self.unpack(id, key, &p);
            let what = Self::inside(&p);
            self.info(id, &if p.wrapped { format!("A present from {}: {what}.{}", p.from, if p.note.is_empty() { String::new() } else { format!(" \"{}\"", p.note) }) } else { format!("{}: {what}.", p.note) });
        }
        if let Some(first) = later.first() {
            self.tell(id, &S2C::Shop { news: News::Presents { n: later.len() as u32, from: first.from.clone() } });
            self.world.parcels.insert(key.to_string(), later);
        }
    }
    fn inside(p: &Parcel) -> String {
        match (&p.item, p.coins) {
            (Some(i), 0) => i.1.clone(),
            (Some(i), c) => format!("{} and {}", i.1, coins(c as u64)),
            (None, c) => coins(c as u64),
        }
    }
    fn unpack(&mut self, id: u32, key: &str, p: &Parcel) {
        if let Some((kind, name)) = &p.item {
            let item = self.issue(*kind, name, key);
            self.tell(id, &S2C::Grant { item });
        }
        if p.coins > 0 {
            self.paid(key, p.coins as u64);
        }
    }
    fn send_parcel(&mut self, key: &str, p: Parcel) {
        self.world.parcels.entry(key.to_string()).or_default().push(p);
        self.save();
        self.deliver(key);
    }
    /// Take an item from someone for good: it is the world's to hand on.
    fn take_item(&mut self, id: u32, key: &str, i: &Item) -> bool {
        if !item_valid(i) || i.owner != key || i.world != self.ident.public_hex() || self.world.retired.contains(&i.id) {
            self.info(id, "Only things from this world, that are yours, can go there.");
            return false;
        }
        self.world.retired.insert(i.id.clone());
        self.tell(id, &S2C::Gave { id: i.id.clone() });
        if self.clients[&id].player.held.is_some() {
            self.clients.get_mut(&id).unwrap().player.held = None;
            self.cast_from(id, &S2C::Held { id, held: None });
        }
        true
    }
    pub fn gift(&mut self, id: u32, to: &str, item: Option<Item>, n: u32, note: &str) {
        let (key, name) = { let p = &self.clients[&id].player; (p.key.clone(), p.name.clone()) };
        if to == key {
            return self.info(id, "A present is for someone else.");
        }
        let Ok((to, their)) = self.whom(&format!("#{to}")) else { return self.info(id, "This world doesn't know them; they have to have been here once.") };
        if self.world.parcels.get(&to).map_or(0, |p| p.len()) >= PARCELS_MAX {
            return self.info(id, &format!("{their} has too much waiting already."));
        }
        if item.is_none() && n == 0 {
            return self.info(id, "A present has something in it: an item, coins, or both.");
        }
        if self.world.purses.get(&key).map_or(0, |p| p.coins) < n as u64 {
            return self.info(id, "You don't have that many coins.");
        }
        if let Some(i) = &item {
            if !self.take_item(id, &key, i) {
                return;
            }
        }
        if n > 0 {
            self.purse(&key).coins -= n as u64;
            self.show_purse(id);
        }
        let p = Parcel { from: name, item: item.map(|i| (i.kind, clean_text(&i.name, 40))), coins: n, note: clean_text(note, 80), wrapped: true };
        self.info(id, &format!("Your present for {their} is wrapped: {}. {}", Self::inside(&p), if self.here_as(&to).is_empty() { "It waits until they come." } else { "They have it now." }));
        self.award(&key, 11);
        self.send_parcel(&to, p);
    }
    fn open(&mut self, id: u32) {
        let key = self.clients[&id].player.key.clone();
        let Some(v) = self.world.parcels.get_mut(&key).filter(|v| !v.is_empty()) else { return };
        let p = v.remove(0);
        let left = v.len() as u32;
        let next = v.first().map(|p| p.from.clone()).unwrap_or_default();
        if left == 0 {
            self.world.parcels.remove(&key);
        }
        self.unpack(id, &key, &p);
        self.save();
        self.tell(id, &S2C::Shop { news: News::Opened { from: p.from.clone(), what: Self::inside(&p), note: p.note.clone() } });
        self.tell(id, &S2C::Shop { news: News::Presents { n: left, from: next } });
    }

    // ---- auctions ----

    fn show_lots(&self, id: u32) {
        let key = &self.clients[&id].player.key;
        let t = now();
        let lots = self.world.lots.iter().map(|l| Lot { id: l.id, kind: l.kind, name: l.name.clone(), by: l.seller_name.clone(), bid: l.best.as_ref().map_or(l.least, |b| b.2), bidder: l.best.as_ref().map(|b| b.1.clone()).unwrap_or_default(), left: l.ends.saturating_sub(t) as u32, mine: l.seller == *key, ours: l.best.as_ref().is_some_and(|b| b.0 == *key) }).collect();
        self.tell(id, &S2C::Shop { news: News::Lots { lots } });
    }
    fn auction(&mut self, id: u32, item: Item, least: u32, hours: u8) {
        let (key, name) = { let p = &self.clients[&id].player; (p.key.clone(), p.name.clone()) };
        if !(1..=100_000).contains(&least) || !(1..=48).contains(&hours) {
            return self.info(id, "An auction starts at 1 to 100000 coins and runs 1 to 48 hours.");
        }
        if self.world.lots.len() >= LOTS_MAX || self.world.lots.iter().filter(|l| l.seller == key).count() >= LOTS_EACH {
            return self.info(id, &format!("There is room for {LOTS_EACH} auctions each, and {LOTS_MAX} in all."));
        }
        if !self.take_item(id, &key, &item) {
            return;
        }
        self.world.next_lot += 1;
        let what = clean_text(&item.name, 40);
        self.world.lots.push(Held { id: self.world.next_lot, seller: key, seller_name: name.clone(), kind: item.kind, name: what.clone(), least, best: None, ends: now() + hours as u64 * 3600 });
        self.save();
        self.tell_all(&format!("{name} put {what} up for auction, from {}. /auctions shows what there is.", coins(least as u64)));
        self.show_lots(id);
    }
    fn bid(&mut self, id: u32, lot: u32, n: u32) {
        let (key, name) = { let p = &self.clients[&id].player; (p.key.clone(), p.name.clone()) };
        let Some(i) = self.world.lots.iter().position(|l| l.id == lot) else { return self.info(id, "That auction is over.") };
        let l = &self.world.lots[i];
        if l.seller == key {
            return self.info(id, "That one is yours.");
        }
        let least = next_bid(&Lot { id: 0, kind: 0, name: String::new(), by: String::new(), bid: l.best.as_ref().map_or(l.least, |b| b.2), bidder: l.best.as_ref().map(|b| b.1.clone()).unwrap_or_default(), left: 0, mine: false, ours: false });
        if n < least {
            self.info(id, &format!("The next bid is {} or more.", coins(least as u64)));
            return self.show_lots(id);
        }
        // what one has bid already counts
        let mine = l.best.as_ref().filter(|b| b.0 == key).map_or(0, |b| b.2);
        if self.world.purses.get(&key).map_or(0, |p| p.coins) + (mine as u64) < n as u64 {
            return self.info(id, "You don't have that many coins.");
        }
        let (what, before) = (l.name.clone(), l.best.clone());
        if let Some((k, _, was)) = before {
            self.paid(&k, was as u64);
            if k != key {
                self.tell_of_coins(&k, format!("Someone bid more for {what}. Your {} are back.", coins(was as u64)));
            }
        }
        self.purse(&key).coins -= n as u64;
        self.show_purse(id);
        let l = &mut self.world.lots[i];
        l.best = Some((key, name, n));
        // a bid in the last minute gives the others a minute more
        l.ends = l.ends.max(now() + 60);
        self.save();
        self.info(id, &format!("You bid {} for {what}. The coins are held until it ends or someone bids more.", coins(n as u64)));
        self.show_lots(id);
    }
    pub fn mind_lots(&mut self) {
        let t = now();
        if !self.world.lots.iter().any(|l| l.ends <= t) {
            return;
        }
        let (over, on): (Vec<Held>, Vec<Held>) = std::mem::take(&mut self.world.lots).into_iter().partition(|l| l.ends <= t);
        self.world.lots = on;
        for l in over {
            match l.best {
                Some((k, who, n)) => {
                    self.paid(&l.seller, n as u64);
                    self.tell_of_coins(&l.seller, format!("{who} won your auction of {} for {}.", l.name, coins(n as u64)));
                    self.award(&k, 12);
                    self.send_parcel(&k, Parcel { from: l.seller_name, item: Some((l.kind, l.name.clone())), coins: 0, note: format!("You won the auction for {}", coins(n as u64)), wrapped: false });
                }
                None => self.send_parcel(&l.seller.clone(), Parcel { from: l.seller_name, item: Some((l.kind, l.name)), coins: 0, note: "Nobody bid at your auction, so this is back".into(), wrapped: false }),
            }
        }
        self.save();
    }

    pub fn market_ask(&mut self, id: u32, ask: Ask) {
        match ask {
            Ask::Museum => self.show_museum(id),
            Ask::Donate { what } => self.donate(id, what),
            Ask::Auctions => self.show_lots(id),
            Ask::Auction { item, least, hours } => self.auction(id, item, least, hours),
            Ask::Bid { lot, coins } => self.bid(id, lot, coins),
            Ask::Gift { to, item, coins, note } => self.gift(id, &to, item, coins, &note),
            Ask::Open => self.open(id),
            Ask::Badges { of } => {
                let Some(p) = self.clients.get(&of).map(|c| &c.player) else { return };
                let has = self.world.badges.get(&p.key).cloned().unwrap_or_default();
                self.tell(id, &S2C::Shop { news: News::Badges { who: p.name.clone(), has } });
            }
            _ => {}
        }
    }
    /// `/badges`, `/museum`, `/auctions` and `/gift NAME COINS words`, in words.
    pub fn market_command(&mut self, id: u32, cmd: &str, rest: &str) {
        let key = self.clients[&id].player.key.clone();
        match cmd {
            "badges" => {
                let has = self.world.badges.get(&key).cloned().unwrap_or_default();
                let l: Vec<String> = has.iter().filter_map(|b| BADGES.get(*b as usize)).map(|b| format!("{} ({})", b.0, b.1)).collect();
                self.info(id, &if l.is_empty() { format!("No badges yet. There are {}: for catching, digging, growing, cooking, trading and more.", BADGES.len()) } else { format!("Your badges, {} of {}: {}", l.len(), BADGES.len(), l.join(", ")) });
            }
            "museum" if self.clients[&id].ver >= 15 && self.clients[&id].phone.is_none() && key != console::CONSOLE => self.show_museum(id),
            "auctions" if self.clients[&id].ver >= 15 && self.clients[&id].phone.is_none() && key != console::CONSOLE => self.show_lots(id),
            "museum" => {
                let l: Vec<String> = self.world.museum.iter().map(|(w, by)| format!("{} from {}", THINGS[*w as usize].0, by.1)).collect();
                self.info(id, &format!("The museum has {} of {} things{}{}", l.len(), cook::museum_size(), if l.is_empty() { ". Bring it the first of anything that swims or is dug up: at a museum case." } else { ": " }, l.join(", ")));
            }
            "auctions" => {
                let t = now();
                let l: Vec<String> = self.world.lots.iter().map(|l| format!("{} from {}: {} ({} left)", l.name, l.seller_name, coins(l.best.as_ref().map_or(l.least, |b| b.2) as u64), order::length(l.ends.saturating_sub(t)))).collect();
                self.info(id, &if l.is_empty() { "Nothing is up for auction. In your inventory, A on an item from this world puts it up.".to_string() } else { l.join(";  ") });
            }
            _ => {
                let mut p = rest.splitn(3, ' ');
                let (who, n, note) = (p.next().unwrap_or(""), p.next().and_then(|n| n.parse::<u32>().ok()), p.next().unwrap_or(""));
                let Some(n) = n.filter(|n| *n > 0) else { return self.info(id, "Usage: /gift NAME COINS and a few words - or wrap an item in your inventory with W.") };
                match self.whom(who) {
                    Ok((k, _)) => self.gift(id, &k, None, n, note),
                    Err(e) => self.info(id, &e),
                }
            }
        }
    }
    /// Does someone have the rod, the shovel?
    pub fn has_tool(&self, id: u32, tool: &str) -> bool {
        self.has_wear(&self.clients[&id].player.key, tool)
    }
    pub fn meals_hidden(ver: u32, what: u8) -> bool {
        ver < 15 && what >= MEALS
    }
}
