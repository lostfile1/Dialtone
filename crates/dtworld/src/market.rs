//! Cooking at a stove, the museum, auctions, presents and badges.

use super::*;
use proto::cook::{self, BADGES, RECIPES};
use proto::field::{Act, THINGS};
use proto::shop::{next_bid, worth, Ask, Lot, News};

#[derive(Default)]
pub struct Market {
    museum: Vec<(u8, String)>,
    lots: Vec<Lot>,
    lots_at: Option<Instant>,
    /// presents that wait, and who the first is from
    pub presents: (u32, String),
    /// whom a present can be for: name and key
    people: Vec<(String, String)>,
    /// a list that is only read: its title and rows
    page: (String, Vec<(String, String)>),
}
/// Where an auction can start.
const STARTS: [u32; 8] = [5, 10, 25, 50, 100, 250, 500, 1000];

fn clock(s: u32) -> String {
    if s >= 3600 { format!("{} h {:02}", s / 3600, s / 60 % 60) } else if s >= 60 { format!("{} min", s / 60) } else { format!("{s} s") }
}

impl App {
    fn speaks_market(&self) -> bool {
        matches!(&self.screen, Screen::World(s) if s.ver >= 15)
    }
    /// A piece of that kind right beside us, or where the click was.
    pub fn piece_by(&self, kind: &str, at: Option<(i32, i32)>) -> bool {
        let Screen::World(s) = &self.screen else { return false };
        let Some(p) = s.players.get(&s.you) else { return false };
        let w = proto::furniture::builtin(kind).map_or(1, |d| d.w);
        let on = |x: i32, y: i32| s.furniture.iter().any(|f| f.kind == kind && (f.x..f.x + w).contains(&x) && (y == f.y || y == f.y - 1));
        match at {
            Some((x, y)) => on(x, y),
            None => [(0, -1), (0, 1), (-1, 0), (1, 0)].iter().any(|(a, b)| on(p.x + a, p.y + b)),
        }
    }
    /// Space beside a stove or a museum case, or a click on one. True if there was one.
    pub fn market_use(&mut self, at: Option<(i32, i32)>) -> bool {
        if !self.speaks_market() {
            return false;
        }
        if self.piece_by("stove", at) {
            self.open_finds_quietly();
            self.overlay = Overlay::Cook(0);
            return true;
        }
        if self.piece_by("showcase", at) {
            self.open_finds_quietly();
            self.shop_ask(Ask::Museum);
            return true;
        }
        false
    }
    fn have(&self, what: u8) -> u32 {
        self.out.finds.iter().find(|f| f.what == what).map_or(0, |f| f.n)
    }

    pub fn cook_list(&self, sel: usize) -> List {
        let rows = RECIPES.iter().map(|(meal, needs)| {
            let parts: Vec<String> = needs.iter().map(|(w, n)| format!("{} {}/{n}", THINGS[*w as usize].0.to_lowercase(), self.have(*w).min(99))).collect();
            Row { left: format!("{}{}", THINGS[*meal as usize].0, match self.have(*meal) { 0 => String::new(), n => format!(" x{n}") }), right: format!("{}  - sells for {}", parts.join(", "), worth(*meal).unwrap_or(0)), icon: Icon::Thing(KIND_MEAL) }
        }).collect();
        List { title: "The stove: what to cook?".into(), rows, sel, empty: "", foot: vec!["Enter: cook it   Esc: close", "What you cook is with your finds (C): sell it there, or make it an item to give."] }
    }
    pub fn museum_list(&self, sel: usize) -> List {
        let all: Vec<u8> = (0..THINGS.len() as u8).filter(|w| cook::shown(*w)).collect();
        let rows = all.iter().map(|w| match self.market.museum.iter().find(|m| m.0 == *w) {
            Some((_, by)) => Row { left: THINGS[*w as usize].0.into(), right: format!("from {}", clean_text(by, 30)), icon: Icon::Thing(proto::field::item_kind(*w).unwrap_or(KIND_FIND)) },
            None if self.have(*w) > 0 => Row { left: format!("? ? ?   you have a {}", THINGS[*w as usize].0.to_lowercase()), right: format!("Enter gives it, for {} coins", worth(*w).unwrap_or(1) * 3), icon: Icon::None },
            None => Row { left: "? ? ?".into(), right: "nobody has brought it yet".into(), icon: Icon::None },
        }).collect();
        List { title: format!("The museum: {} of {}", self.market.museum.len(), all.len()), rows, sel, empty: "", foot: vec!["Enter: give the museum the first of its kind   Esc: close", "It keeps the first of everything that swims or is dug up, and says who brought it."] }
    }
    pub fn lots_list(&self, sel: usize) -> List {
        let gone = self.market.lots_at.map_or(0, |t| t.elapsed().as_secs() as u32);
        let rows = self.market.lots.iter().map(|l| {
            let state = if l.mine { "yours".to_string() } else if l.ours { "you lead".into() } else { format!("Enter bids {}", next_bid(l)) };
            let short = |n: &str| clean_text(n.split('#').next().unwrap_or(""), 12);
            let bid = if l.bidder.is_empty() { format!("from {}", l.bid) } else { format!("{} by {}", l.bid, short(&l.bidder)) };
            Row { left: format!("{} ({})", clean_text(&l.name, 40), short(&l.by)), right: format!("{bid}, {}, {state}", clock(l.left.saturating_sub(gone))), icon: Icon::Thing(l.kind) }
        }).collect();
        List { title: format!("Auctions. You have {}", shop::coins(self.shop.coins)), rows, sel, empty: "Nothing is up for auction. In your inventory (I), A on an item from this world puts it up.", foot: vec!["Enter: bid   R: look again   Esc: close", "Your coins are held while you lead, and come back if someone bids more."] }
    }
    pub fn start_list(&self, sel: usize) -> List {
        let rows = STARTS.iter().map(|n| Row { left: format!("Bidding starts at {}", shop::coins(*n as u64)), right: String::new(), icon: Icon::None }).collect();
        List { title: "Put it up for auction, for a day".into(), rows, sel, empty: "", foot: vec!["Enter: start   Esc: back", "If nobody bids you get it back."] }
    }
    pub fn gift_list(&self, sel: usize) -> List {
        let rows = self.market.people.iter().map(|(n, _)| Row { left: n.clone(), right: String::new(), icon: Icon::None }).collect();
        List { title: "A present for whom?".into(), rows, sel, empty: "Nobody is here, and you have no friends listed yet.", foot: vec!["Enter: wrap it for them   Esc: back", "Someone who is out finds it when they come. /gift NAME COINS gives coins."] }
    }
    pub fn page_list(&self, sel: usize) -> List {
        let rows = self.market.page.1.iter().map(|(l, r)| Row { left: l.clone(), right: r.clone(), icon: Icon::None }).collect();
        List { title: self.market.page.0.clone(), rows, sel, empty: "None yet.", foot: vec!["Esc: close"] }
    }
    /// The item of the inventory row, if it is one from this world.
    fn bag_item(&mut self) -> Option<Item> {
        let Screen::World(s) = &self.screen else { return None };
        match self.bag.rows.get(self.bag.sel) {
            Some(BagRow::Item(_, i)) if i.world == s.world_key => Some(i.clone()),
            Some(BagRow::Item(..)) => {
                self.say(pal::HOT, "That is from another world; only things from here can go there.".into());
                None
            }
            _ => {
                self.say(pal::HOT, "That is for items: what you caught, dug up, grew, cooked or were given.".into());
                None
            }
        }
    }
    /// A and W in the inventory: auction it, or wrap it as a present.
    pub fn bag_market(&mut self, c: char) {
        if !self.speaks_market() {
            return self.say(pal::HOT, "This world runs an older Dialtone, which doesn't know that.".into());
        }
        if self.bag_item().is_none() {
            return;
        }
        if c == 'a' {
            self.overlay = Overlay::LotStart(2);
        } else {
            let Screen::World(s) = &self.screen else { return };
            let mut v: Vec<(String, String)> = s.players.values().filter(|p| p.id != s.you && p.bot == 0 && p.key != self.me).map(|p| (p.name.clone(), p.key.clone())).collect();
            v.sort();
            v.extend(self.friends.iter().filter(|f| f.key != self.me).map(|f| (format!("{} (friend)", clean_text(&f.name, 30)), f.key.clone())));
            v.dedup_by(|a, b| a.1 == b.1);
            self.market.people = v;
            self.overlay = Overlay::GiftTo(0);
        }
    }
    pub fn market_choose(&mut self, sel: usize) {
        match self.overlay {
            Overlay::Cook(_) => {
                if let Some((meal, _)) = RECIPES.get(sel) {
                    self.send(C2S::Field { act: Act::Cook { meal: *meal } });
                }
            }
            Overlay::Museum(_) => {
                let all: Vec<u8> = (0..THINGS.len() as u8).filter(|w| cook::shown(*w)).collect();
                if let Some(w) = all.get(sel).filter(|w| self.have(**w) > 0 && !self.market.museum.iter().any(|m| m.0 == **w)) {
                    self.shop_ask(Ask::Donate { what: *w });
                }
            }
            Overlay::Lots(_) => {
                if let Some(l) = self.market.lots.get(sel).filter(|l| !l.mine && !l.ours) {
                    let ask = Ask::Bid { lot: l.id, coins: next_bid(l) };
                    self.shop_ask(ask);
                }
            }
            Overlay::LotStart(_) => {
                if let (Some(item), Some(least)) = (self.bag_item(), STARTS.get(sel)) {
                    self.shop_ask(Ask::Auction { item, least: *least, hours: 24 });
                }
            }
            Overlay::GiftTo(_) => {
                if let (Some(item), Some((_, to))) = (self.bag_item(), self.market.people.get(sel).cloned()) {
                    self.overlay = Overlay::None;
                    self.shop_ask(Ask::Gift { to, item: Some(item), coins: 0, note: String::new() });
                }
            }
            _ => self.overlay = Overlay::None,
        }
    }
    pub fn market_msg(&mut self, n: News) {
        match n {
            News::Museum { has } => {
                self.market.museum = has.into_iter().filter(|m| (m.0 as usize) < THINGS.len()).take(64).collect();
                if !matches!(self.overlay, Overlay::Museum(_)) {
                    // what we could give it is in our book
                    self.open_finds_quietly();
                    self.overlay = Overlay::Museum(0);
                }
            }
            News::Lots { lots } => {
                (self.market.lots, self.market.lots_at) = (lots.into_iter().take(proto::shop::LOTS_MAX).collect(), Some(Instant::now()));
                if !matches!(self.overlay, Overlay::Lots(_)) {
                    self.overlay = Overlay::Lots(0);
                }
            }
            News::Presents { n, from } => {
                let more = n > self.market.presents.0;
                self.market.presents = (n, clean_text(&from, 30));
                if more {
                    self.sound_here(dtsound::Fx::ToneHigh, 0.3);
                    self.say(pal::TITLE, format!("A present from {} waits for you. O opens it.", self.market.presents.1));
                }
            }
            News::Opened { from, what, note } => {
                self.sound_here(dtsound::Fx::Take, 0.6);
                let note = clean_text(&note, 80);
                self.say(pal::TITLE, format!("{} gave you: {}.{}", clean_text(&from, 30), clean_text(&what, 80), if note.is_empty() { String::new() } else { format!(" \"{note}\"") }));
            }
            News::Badges { who, has } => {
                let rows = has.iter().filter_map(|b| BADGES.get(*b as usize)).map(|b| (b.0.to_string(), b.1.to_string())).collect();
                self.market.page = (format!("Badges of {}: {} of {}", clean_text(&who, 30), has.len().min(BADGES.len()), BADGES.len()), rows);
                self.overlay = Overlay::Page(0);
            }
            _ => {}
        }
    }
    /// O: open a present. L: the auctions.
    pub fn market_key(&mut self, c: char) {
        if !self.speaks_market() {
            return self.say(pal::HOT, "This world runs an older Dialtone, which doesn't know that.".into());
        }
        match c {
            'o' if self.market.presents.0 > 0 => self.shop_ask(Ask::Open),
            'o' => self.say(pal::TITLE, "No present waits for you. W in your inventory wraps one for someone.".into()),
            _ => self.shop_ask(Ask::Auctions),
        }
    }
    pub fn badges_msg(&mut self, id: u32, n: u8) {
        if let Screen::World(s) = &mut self.screen {
            if let Some(p) = s.players.get_mut(&id) {
                p.badges = n;
            }
        }
    }
    pub fn market_moved_on(&mut self) {
        self.market = Market::default();
        if matches!(self.overlay, Overlay::Cook(_) | Overlay::Museum(_) | Overlay::Lots(_) | Overlay::LotStart(_) | Overlay::GiftTo(_) | Overlay::Page(_)) {
            self.overlay = Overlay::None;
        }
    }
}
