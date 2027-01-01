//! Swapping things with someone, what costs coins to wear and ride,
//! contests, and the best of a world.

use super::*;
use proto::contest::{Kind, Now};
use proto::field::THINGS;
use proto::trade::{Ask, News, Side};
use proto::wear;

#[derive(Default)]
pub struct Fair {
    /// who asked us to trade
    pub asked: Vec<u32>,
    trade: Option<Trade>,
    /// what things to wear and ride cost here, and how many are left; and which are ours
    pub prices: Vec<(String, u32, Option<u32>)>,
    pub have: Vec<String>,
    contest: Option<(Now, Instant)>,
    top: Vec<(String, String)>,
}
struct Trade {
    with: u32,
    rev: u32,
    coins: u32,
    finds: Vec<(u8, u32)>,
    /// ids of the items we put up
    items: Vec<String>,
    mine: Side,
    theirs: Side,
}
enum TradeRow {
    Coins,
    Find(u8, u32),
    Thing(Item),
    Note(String),
    Agree,
}

/// The names in the wardrobe, by row: which kind, and what each is called.
pub const WORN: [(&str, &str, &[&str]); 3] = [("Special hat", "hat", &wear::FANCY), ("Outfit", "outfit", &wear::OUTFITS), ("Pet's special coat", "shine", &wear::SHINES)];

impl App {
    fn speaks_fair(&self) -> bool {
        matches!(&self.screen, Screen::World(s) if s.ver >= 14)
    }

    // ---- trading ----

    pub fn trade_with(&mut self, to: u32) {
        if !self.speaks_fair() {
            return self.say(pal::HOT, "This world runs an older Dialtone, which doesn't know that.".into());
        }
        self.fair.asked.retain(|a| *a != to);
        self.send(C2S::Trade { ask: Ask::With { to } });
    }
    pub fn trade_msg(&mut self, n: News) {
        match n {
            News::Asked { from } => {
                if !self.fair.asked.contains(&from) {
                    self.fair.asked.push(from);
                }
                self.sound_here(dtsound::Fx::ToneHigh, 0.25);
            }
            News::Table { with, rev, mine, theirs } => {
                let fresh = self.fair.trade.as_ref().is_none_or(|t| t.with != with);
                let t = self.fair.trade.get_or_insert(Trade { with, rev, coins: 0, finds: vec![], items: vec![], mine: Side::default(), theirs: Side::default() });
                (t.with, t.rev) = (with, rev);
                // the world says what really is on the table
                (t.coins, t.finds, t.items) = (mine.coins, mine.finds.clone(), mine.items.iter().map(|i| i.2.clone()).collect());
                (t.mine, t.theirs) = (mine, theirs);
                if fresh {
                    self.open_finds_quietly();
                    self.overlay = Overlay::Trade(0);
                }
            }
            News::Over { done, why } => {
                self.fair.trade = None;
                if matches!(self.overlay, Overlay::Trade(_)) {
                    self.overlay = Overlay::None;
                }
                self.say(if done { pal::TITLE } else { pal::HOT }, clean_text(&why, 120));
                if done {
                    self.sound_here(dtsound::Fx::ToneHigh, 0.3);
                }
            }
        }
    }
    fn trade_rows(&self) -> Vec<TradeRow> {
        let Some(t) = &self.fair.trade else { return vec![] };
        let Screen::World(s) = &self.screen else { return vec![] };
        let mut v = vec![TradeRow::Coins];
        v.extend(self.out.finds.iter().filter(|f| f.n > 0 && (f.what as usize) < THINGS.len()).map(|f| TradeRow::Find(f.what, f.n)));
        v.extend(dtnet::items(&self.me).into_iter().filter(|i| i.1.world == s.world_key).take(20).map(|i| TradeRow::Thing(i.1)));
        let them = s.players.get(&t.with).map_or("They".to_string(), |p| p.name.split('#').next().unwrap_or("").to_string());
        let mut theirs: Vec<String> = vec![];
        if t.theirs.coins > 0 {
            theirs.push(shop::coins(t.theirs.coins as u64));
        }
        theirs.extend(t.theirs.finds.iter().filter(|f| (f.0 as usize) < THINGS.len()).map(|(w, n)| format!("{n} x {}", THINGS[*w as usize].0)));
        theirs.extend(t.theirs.items.iter().map(|i| clean_text(&i.1, 40)));
        if theirs.is_empty() {
            v.push(TradeRow::Note(format!("{them} offers nothing yet")));
        }
        v.extend(theirs.into_iter().map(|l| TradeRow::Note(format!("{them} offers: {l}"))));
        v.push(TradeRow::Agree);
        v
    }
    pub fn trade_list(&self, sel: usize) -> List {
        let Some(t) = &self.fair.trade else { return List { title: "Trade".into(), rows: vec![], sel: 0, empty: "It is over.", foot: vec![] } };
        let who = if let Screen::World(s) = &self.screen { s.players.get(&t.with).map(|p| p.name.clone()) } else { None }.unwrap_or_else(|| "someone".into());
        let rows = self.trade_rows().into_iter().map(|r| match r {
            TradeRow::Coins => Row { left: "You give: coins".into(), right: format!("< {} >  of {}", t.coins, self.shop.coins), icon: Icon::None },
            TradeRow::Find(w, n) => Row { left: format!("You give: {}", THINGS[w as usize].0), right: format!("< {} >  of {n}", t.finds.iter().find(|f| f.0 == w).map_or(0, |f| f.1)), icon: Icon::None },
            TradeRow::Thing(i) => Row { left: format!("You give: [{}] {}", if t.items.contains(&i.id) { "x" } else { " " }, clean_text(&i.name, 40)), right: String::new(), icon: Icon::Thing(i.kind) },
            TradeRow::Note(l) => Row { left: l, right: String::new(), icon: Icon::None },
            TradeRow::Agree => Row { left: if t.mine.agreed { "You have agreed".into() } else { "Agree to this".into() }, right: if t.theirs.agreed { "they have agreed".into() } else if t.mine.agreed { "waiting for them".into() } else { String::new() }, icon: Icon::None },
        }).collect();
        List { title: format!("Trade with {who}"), rows, sel, empty: "", foot: vec!["Left/Right: less or more   digits: coins   Enter: agree   Esc: leave the trade", "Nothing changes hands until both have agreed to the same."] }
    }
    fn trade_put(&mut self) {
        let Some(t) = &self.fair.trade else { return };
        let Screen::World(s) = &self.screen else { return };
        let items = dtnet::items(&self.me).into_iter().map(|i| i.1).filter(|i| i.world == s.world_key && t.items.contains(&i.id)).collect();
        let ask = Ask::Put { coins: t.coins, finds: t.finds.clone(), items };
        self.send(C2S::Trade { ask });
    }
    /// True if the key was for the trade.
    pub fn trade_key(&mut self, sel: usize, k: &Key) -> bool {
        let rows = self.trade_rows();
        let have = self.shop.coins.min(u32::MAX as u64) as u32;
        let Some(t) = &mut self.fair.trade else { return false };
        let d: i64 = match k { Key::Left => -1, Key::Right => 1, _ => 0 };
        match (rows.get(sel), k) {
            (_, Key::Escape) => {
                self.send(C2S::Trade { ask: Ask::Leave });
                self.overlay = Overlay::None;
                return true;
            }
            (Some(TradeRow::Agree), Key::Enter) => {
                let rev = t.rev;
                self.send(C2S::Trade { ask: Ask::Agree { rev } });
                return true;
            }
            (Some(TradeRow::Coins), Key::Left | Key::Right) => t.coins = (t.coins as i64 + d).clamp(0, have as i64) as u32,
            (Some(TradeRow::Coins), Key::Char(c)) if c.is_ascii_digit() => t.coins = (t.coins as u64 * 10 + c.to_digit(10).unwrap_or(0) as u64).min(have as u64) as u32,
            (Some(TradeRow::Coins), Key::Backspace) => t.coins /= 10,
            (Some(TradeRow::Find(w, n)), Key::Left | Key::Right | Key::Enter) => {
                let d = if *k == Key::Enter { 1 } else { d };
                let now = (t.finds.iter().find(|f| f.0 == *w).map_or(0, |f| f.1) as i64 + d).clamp(0, *n as i64) as u32;
                t.finds.retain(|f| f.0 != *w);
                if now > 0 && t.finds.len() < proto::trade::FINDS_MAX {
                    t.finds.push((*w, now));
                }
            }
            (Some(TradeRow::Thing(i)), Key::Left | Key::Right | Key::Enter) => {
                if t.items.contains(&i.id) {
                    t.items.retain(|x| *x != i.id);
                } else if t.items.len() < proto::trade::ITEMS_MAX {
                    t.items.push(i.id.clone());
                }
            }
            (_, Key::Enter | Key::Left | Key::Right) => return true,
            _ => return false,
        }
        self.trade_put();
        true
    }

    // ---- what is worn and ridden ----

    pub fn has_wear(&self, kind: &str) -> bool {
        self.fair.have.iter().any(|h| h == kind)
    }
    /// What something costs here, and whether any is left.
    pub fn wear_price(&self, kind: &str) -> Option<(u32, Option<u32>)> {
        self.fair.prices.iter().find(|p| p.0 == kind).map(|p| (p.1, p.2))
    }
    /// Our look without what we haven't got in this world.
    pub fn worn(&self) -> Look {
        let mut l = self.look;
        for (what, n) in [("hat", &mut l.fancy), ("outfit", &mut l.outfit), ("shine", &mut l.shine)] {
            if *n > 0 && !self.has_wear(&wear::kind(what, *n)) {
                *n = 0;
            }
        }
        l
    }
    pub fn wear_msg(&mut self, prices: Vec<(String, u32, Option<u32>)>, have: Vec<String>) {
        let grew = have.len() > self.fair.have.len() && !self.fair.have.is_empty();
        (self.fair.prices, self.fair.have) = (prices.into_iter().take(64).collect(), have.into_iter().take(64).collect());
        let boat = self.has_wear(wear::BOAT);
        let worn = self.worn();
        if let Screen::World(s) = &mut self.screen {
            s.boat = boat;
            if grew {
                // what was just bought goes on
                let m = C2S::SetLook { look: worn, sprite: self.sprite.clone() };
                s.link.send(&m);
            }
            let you = s.you;
            if let Some(p) = s.players.get_mut(&you) {
                p.look = worn;
            }
        }
    }
    /// The row of the wardrobe, as it reads.
    pub fn worn_row(&self, i: usize) -> String {
        let (_, what, names) = WORN[i];
        let n = [self.look.fancy, self.look.outfit, self.look.shine][i] as usize;
        if n == 0 {
            return "none".into();
        }
        let kind = wear::kind(what, n as u8);
        let name = names.get(n).copied().unwrap_or("?");
        match self.wear_price(&kind) {
            _ if self.has_wear(&kind) => name.to_string(),
            Some((_, Some(0))) => format!("{name} - sold out"),
            Some((p, left)) => format!("{name} - {}{}, Enter buys", shop::coins(p as u64), left.map(|l| format!(", {l} left")).unwrap_or_default()),
            None => format!("{name} - not to be had in this world"),
        }
    }
    /// Enter in the wardrobe, on one of those rows.
    pub fn worn_buy(&mut self, i: usize) {
        let n = [self.look.fancy, self.look.outfit, self.look.shine][i];
        let kind = wear::kind(WORN[i].1, n);
        if n > 0 && !self.has_wear(&kind) && self.wear_price(&kind).is_some() {
            self.shop_ask(proto::shop::Ask::Buy { kind });
        }
    }
    pub fn riding(&self) -> bool {
        matches!(&self.screen, Screen::World(s) if s.players.get(&s.you).is_some_and(|p| p.ride))
    }
    /// R: on the bike, or off it.
    pub fn ride_key(&mut self) {
        if !self.speaks_fair() {
            return self.say(pal::HOT, "This world runs an older Dialtone, which doesn't know that.".into());
        }
        if !self.has_wear(wear::BIKE) {
            let p = self.wear_price(wear::BIKE).map_or(0, |p| p.0);
            return self.say(pal::TITLE, format!("A bike costs {} here. Type /buy bike", shop::coins(p as u64)));
        }
        let on = !self.riding();
        self.send(C2S::Ride { on });
    }
    pub fn ride_msg(&mut self, id: u32, on: bool) {
        if let Screen::World(s) = &mut self.screen {
            if let Some(p) = s.players.get_mut(&id) {
                p.ride = on;
            }
        }
    }
    /// Under someone who rides, or who is out on the water.
    pub fn draw_ride(&self, s: &Session, p: &Player, x: i32, y: i32, dir: u8) {
        let (ui, b) = (&self.ui, self.buf);
        let f = |c: u32, dx: i32, dy: i32, w: i32, h: i32| ui.fill(b, c, x + dx, y + dy, w, h);
        if s.tile(p.x, p.y) == Some(T_WATER) {
            f(0x3a2414, -3, 19, 38, 10);
            f(0x8a5a30, -2, 19, 36, 8);
            f(0xa87444, -2, 19, 36, 3);
            f(0x3a2414, 0, 28, 32, 2);
            f(0xd8e8f8, -5, 29, 6, 1);
            return f(0xd8e8f8, 31, 29, 6, 1);
        }
        if !p.ride {
            return;
        }
        let wheel = |wx: i32| {
            f(pal::DARK, wx + 2, 19, 6, 10);
            f(pal::DARK, wx, 21, 10, 6);
            f(0xc8ccd4, wx + 3, 22, 4, 4);
        };
        if dir == 1 || dir == 2 {
            wheel(-2);
            wheel(24);
            f(0xd03838, 4, 21, 24, 2);
            f(0xd03838, if dir == 1 { 6 } else { 24 }, 14, 2, 8);
            f(pal::DARK, if dir == 1 { 3 } else { 22 }, 13, 7, 2);
        } else {
            f(pal::DARK, 13, 20, 6, 10);
            f(0xc8ccd4, 15, 22, 2, 6);
            f(pal::DARK, 6, 15, 20, 2);
        }
    }

    // ---- contests ----

    pub fn contest_msg(&mut self, now: Option<Now>) {
        self.fair.contest = now.map(|mut n| {
            n.top.truncate(3);
            (n, Instant::now())
        });
    }
    /// One line at the top about the contest that is on.
    pub fn draw_contest(&self) {
        let Some((n, since)) = &self.fair.contest else { return };
        let left = (n.left as u64).saturating_sub(since.elapsed().as_secs());
        let clock = format!("{}:{:02}", left / 60, left % 60);
        let first = n.top.first().map(|t| t.0.split('#').next().unwrap_or("").to_string());
        let t = match n.kind {
            Kind::Fish => format!(" Fishing contest {clock}  prize {}  {} ", n.prize, match (first, n.top.first()) { (Some(f), Some(t)) => format!("1. {f} {} cm", t.1), _ => "nobody yet".into() }),
            Kind::Race if n.going => format!(" Race to the flag {clock}  prize {} {} ", n.prize, first.map(|f| format!(" 1. {f}")).unwrap_or_default()),
            Kind::Race => format!(" A race for {} is about to start ", shop::coins(n.prize as u64)),
        };
        let t = dtui::Ui::cut(&t, ((self.w - 220) / self.ui.cw as i32).max(12) as usize);
        let y = if matches!(&self.screen, Screen::World(s) if s.build) { 72 } else { 6 };
        self.ui.text(self.buf, (self.w - self.ui.text_w(&t)) / 2, y, pal::BLACK, pal::ACCENT, &t);
    }
    /// The flag of a race, where it stands in this room.
    pub fn draw_flag(&self, s: &Session, cx: i32, cy: i32) {
        let Some((Now { flag: Some((room, fx, fy)), .. }, _)) = &self.fair.contest else { return };
        if *room != s.room {
            return;
        }
        let (ui, b) = (&self.ui, self.buf);
        let (x, y) = (fx * TS as i32 - cx, fy * TS as i32 - cy);
        ui.fill(b, pal::DARK, x + 6, y - 26, 3, 54);
        for i in 0..12 {
            let (cxx, cyy) = (i % 4, i / 4);
            ui.fill(b, if (cxx + cyy) % 2 == 0 { 0xffffff } else { 0x181818 }, x + 9 + cxx * 5, y - 25 + cyy * 5, 5, 5);
        }
    }

    // ---- the best of a world ----

    pub fn open_top(&mut self) {
        if !self.speaks_fair() {
            return self.say(pal::HOT, "This world runs an older Dialtone, which doesn't know that.".into());
        }
        self.shop_ask(proto::shop::Ask::Top);
    }
    pub fn top_msg(&mut self, coins: Vec<(String, u64)>, fish: Vec<(String, String, u32)>, wins: Vec<(String, u32)>) {
        let name = |n: &str| clean_text(n, 40);
        let mut v = vec![("MOST COINS".to_string(), String::new())];
        v.extend(coins.iter().take(5).enumerate().map(|(i, c)| (format!("{}. {}", i + 1, name(&c.0)), c.1.to_string())));
        v.push(("BIGGEST FISH".into(), String::new()));
        v.extend(fish.iter().take(5).enumerate().map(|(i, f)| (format!("{}. {}", i + 1, name(&f.0)), format!("{}, {} cm", clean_text(&f.1, 30), f.2))));
        v.push(("MOST GAMES WON".into(), String::new()));
        v.extend(wins.iter().take(5).enumerate().map(|(i, w)| (format!("{}. {}", i + 1, name(&w.0)), w.1.to_string())));
        self.fair.top = v;
        self.overlay = Overlay::Top(0);
    }
    pub fn top_list(&self, sel: usize) -> List {
        let rows = self.fair.top.iter().map(|(l, r)| Row { left: l.clone(), right: r.clone(), icon: Icon::None }).collect();
        List { title: "The best of this world".into(), rows, sel, empty: "", foot: vec!["Esc: close"] }
    }
    pub fn fair_moved_on(&mut self) {
        self.fair = Fair::default();
        if matches!(self.overlay, Overlay::Trade(_) | Overlay::Top(_)) {
            self.overlay = Overlay::None;
        }
    }
}
