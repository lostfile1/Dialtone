//! Coins, and what is for sale in a world.

use super::*;
use proto::shop::{Ask, Good, News};

#[derive(Default)]
pub struct Shop {
    pub coins: u64,
    /// all there is for sale here
    pub all: Vec<Good>,
    /// the counter we are at: which, whose, and what is on it
    at: Option<(u32, String, Vec<Good>)>,
}

pub fn coins(n: u64) -> String {
    if n == 1 { "1 coin".into() } else { format!("{n} coins") }
}

impl App {
    pub fn shop_ask(&mut self, ask: Ask) {
        if matches!(&self.screen, Screen::World(s) if s.ver >= 13) {
            self.send(C2S::Shop { ask });
        }
    }
    pub fn shop_msg(&mut self, n: News) {
        match n {
            News::Purse { coins } => {
                if coins > self.shop.coins && self.shop.coins > 0 {
                    self.sound_here(dtsound::Fx::ToneHigh, 0.25);
                }
                self.shop.coins = coins;
            }
            News::Goods { piece, whose, mut goods } => {
                goods.truncate(proto::furniture::MADE_MAX);
                for g in &mut goods {
                    (g.name, g.by) = (clean_text(&g.name, 40), clean_text(&g.by, 40));
                }
                self.fetch_goods(goods.iter().map(|g| g.kind.clone()).collect());
                match piece {
                    None => {
                        // one we look at changes along
                        if let Some(a) = &mut self.shop.at {
                            for g in &mut a.2 {
                                if let Some(n) = goods.iter().find(|n| n.kind == g.kind) {
                                    *g = n.clone();
                                }
                            }
                        }
                        self.shop.all = goods;
                    }
                    Some(p) => {
                        self.shop.at = Some((p, clean_text(&whose, 40), goods));
                        if !matches!(self.overlay, Overlay::Shop(_)) {
                            self.overlay = Overlay::Shop(0);
                        }
                    }
                }
            }
        }
    }
    pub fn shop_near(&self) -> Option<u32> {
        let Screen::World(s) = &self.screen else { return None };
        let p = s.players.get(&s.you)?;
        [(0, -1), (0, 1), (-1, 0), (1, 0)].iter().find_map(|(a, b)| self.shop_at(p.x + a, p.y + b))
    }
    pub fn shop_at(&self, x: i32, y: i32) -> Option<u32> {
        let Screen::World(s) = &self.screen else { return None };
        s.furniture.iter().find(|f| f.kind == "shopcounter" && (f.x..f.x + 2).contains(&x) && (y == f.y || y == f.y - 1)).map(|f| f.id)
    }
    pub fn shop_list(&self, sel: usize) -> List {
        let Some((_, whose, goods)) = &self.shop.at else { return List { title: String::new(), rows: vec![], sel: 0, empty: "", foot: vec![] } };
        let short = |n: &str| n.split('#').next().unwrap_or("").to_string();
        let rows = goods.iter().map(|g| Row {
            left: if whose.is_empty() { format!("{}, by {}", g.name, short(&g.by)) } else { g.name.clone() },
            right: if g.mine { format!("{}, sold {}x", coins(g.price as u64), g.sold) } else if g.have { "yours".into() } else { coins(g.price as u64) },
            icon: Icon::None,
        }).collect();
        let title = if whose.is_empty() { "For sale in this world".into() } else { format!("The shop of {}", short(whose)) };
        List { title: format!("{title}. You have {}", coins(self.shop.coins)), rows, sel, empty: "Nothing is for sale here yet. Furniture you made can be: press U, then \"This world\", then P.", foot: vec!["Enter: buy it   Esc: close", "What you catch, dig up and grow sells for coins: press C, then S. Winning games brings some too."] }
    }
    pub fn shop_choose(&mut self, sel: usize) {
        let Some(g) = self.shop.at.as_ref().and_then(|a| a.2.get(sel)).cloned() else { return };
        if g.mine || g.have {
            return self.say(pal::TITLE, format!("{} is yours. Press U where you may build, then \"This world\".", g.name));
        }
        self.shop_ask(Ask::Buy { kind: g.kind });
    }
    /// The kind of what is chosen, to show what it looks like.
    pub fn shop_sees(&self) -> Option<String> {
        let Overlay::Shop(sel) = self.overlay else { return None };
        self.shop.at.as_ref()?.2.get(sel).map(|g| g.kind.clone())
    }
    /// Beside the list, where there is room for it.
    pub fn draw_goods(&self) {
        let Some(kind) = self.shop_sees() else { return };
        let g = self.list_box(&self.list());
        let x = g.x + g.w + 4;
        if x + 116 > self.w {
            return;
        }
        self.ui.bevel(self.buf, x, g.y, 112, 144, true, 0xcaa46c);
        if let Some((w, h)) = self.stamp_size(&kind) {
            self.stamp(&kind, false, false, x + (112 - w) / 2, g.y + (144 - h) / 2);
        }
    }
    pub fn shop_moved_on(&mut self) {
        self.shop = Shop::default();
        self.left_shop();
    }
    pub fn left_shop(&mut self) {
        self.shop.at = None;
        if matches!(self.overlay, Overlay::Shop(_)) {
            self.overlay = Overlay::None;
        }
    }
    /// `/pay NAME COINS`
    pub fn pay(&mut self, who: &str, n: &str) {
        let Screen::World(s) = &self.screen else { return };
        let who = who.to_lowercase();
        let hits: Vec<u32> = s.players.values().filter(|p| p.id != s.you && !p.away && !who.is_empty() && p.name.to_lowercase().starts_with(&who)).map(|p| p.id).collect();
        match (&hits[..], n.trim().parse::<u32>()) {
            ([to], Ok(coins)) if coins > 0 => { let to = *to; self.shop_ask(Ask::Pay { to, coins }) }
            _ => self.say(pal::HOT, "Usage: /pay NAME COINS - NAME must match one other person in this room.".into()),
        }
    }
}
