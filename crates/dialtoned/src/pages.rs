//! The pages of homes (proto::page): who may read them, and the counter.

use super::*;
use proto::homes::Who;
use proto::page::{Act, View, LINES_MAX, TEXT_MAX};

/// readers remembered for a day, for each page
const READERS_MAX: usize = 2000;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Page {
    text: String,
    visits: u64,
    changed: u64,
    /// the day, and who has read it on that day
    #[serde(default)]
    day: u64,
    #[serde(default)]
    readers: HashSet<String>,
}
impl Page {
    pub fn there(&self) -> bool {
        !self.text.trim().is_empty()
    }
}

impl State {
    pub fn sample_page(&mut self, home: &str, text: &str) {
        if let Some(h) = self.world.places.get_mut(home) {
            (h.page.text, h.page.changed) = (text.into(), now());
        }
    }
    fn may_read(&self, key: &str, home: &str) -> bool {
        self.world.places.get(home).is_some_and(|h| h.who != Who::Friends || self.may_enter(key, home))
    }
    fn page_view(&self, id: u32, home: &str) -> Option<View> {
        let key = &self.clients[&id].player.key;
        let h = self.world.places.get(home)?;
        // the ring goes through those that everyone may find
        let ring: Vec<&String> = self.world.places.iter().filter(|(n, h)| *n == home || h.page.there() && h.who == Who::Public).map(|(n, _)| n).collect();
        let at = ring.iter().position(|n| *n == home)?;
        let step = |d: usize| (ring.len() > 1).then(|| ring[(at + d) % ring.len()].clone());
        Some(View { home: home.into(), by: h.by.clone(), text: h.page.text.clone(), visits: h.page.visits, changed: h.page.changed, mine: h.owner == *key, book: h.book.len() as u32, prev: step(ring.len() - 1), next: step(1) })
    }
    pub fn page_act(&mut self, id: u32, home: &str, act: Act) {
        let key = self.clients[&id].player.key.clone();
        let home = proto::homes::slug(home);
        if !self.world.places.contains_key(&home) {
            return self.info(id, "There is no such home here.");
        }
        if !self.may_read(&key, &home) {
            return self.info(id, "That page is only for people its owner chose.");
        }
        match act {
            Act::Look => {
                let h = self.world.places.get_mut(&home).unwrap();
                let day = now() / 86_400;
                if h.page.there() && h.owner != key {
                    if h.page.day != day {
                        h.page.day = day;
                        h.page.readers.clear();
                    }
                    if h.page.readers.len() < READERS_MAX && h.page.readers.insert(key.clone()) {
                        h.page.visits += 1;
                        self.homes.changed = true;
                        self.dirty = true;
                    }
                }
            }
            Act::Set { text } => {
                if self.world.places[&home].owner != key && self.rank(&key) == 0 {
                    return self.info(id, "Only whose home it is can write its page.");
                }
                if self.muted(&key).is_some() {
                    return self.info(id, "You can't change your page while you are muted.");
                }
                let lines = text.lines().take(LINES_MAX).map(|l| clean_text(l, 400)).collect::<Vec<_>>().join("\n");
                let text: String = lines.chars().scan(0, |n, c| { *n += c.len_utf8(); (*n <= TEXT_MAX).then_some(c) }).collect();
                let h = self.world.places.get_mut(&home).unwrap();
                (h.page.text, h.page.changed) = (text, now());
                self.homes.changed = true;
                self.dirty = true;
            }
        }
        if let Some(view) = self.page_view(id, &home) {
            self.tell(id, &S2C::Page { view });
        }
    }
}
