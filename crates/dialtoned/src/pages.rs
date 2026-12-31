//! The pages of homes (proto::page): who may read them, and the counter.

use super::*;
use proto::homes::Who;
use proto::page::{Act, View, LINES_MAX, PHOTOS_MAX, TEXT_MAX};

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
    /// by the number that `!photo` has in the text
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub photos: BTreeMap<u32, shelves::Kept>,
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
        Some(View { home: home.into(), by: h.by.clone(), text: h.page.text.clone(), visits: h.page.visits, changed: h.page.changed, mine: h.owner == *key, book: h.book.len() as u32, prev: step(ring.len() - 1), next: step(1), photos: h.page.photos.iter().map(|(n, k)| (*n, k.id.clone())).collect() })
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
                // a picture that the page has no more goes
                let has: HashSet<u32> = proto::page::read(&h.page.text).1.into_iter().filter_map(|b| if let proto::page::Block::Photo(n) = b { Some(n) } else { None }).collect();
                let gone: Vec<shelves::Kept> = h.page.photos.iter().filter(|p| !has.contains(p.0)).map(|p| p.1.clone()).collect();
                h.page.photos.retain(|n, _| has.contains(n));
                self.forget_looks(&gone);
                self.homes.changed = true;
                self.dirty = true;
            }
            Act::Photo { data } => {
                let me = self.clients[&id].player.clone();
                let h = &self.world.places[&home];
                let no = if h.owner != key {
                    Some("Only whose home it is can put pictures on its page.")
                } else if self.muted(&key).is_some() {
                    Some("You can't change your page while you are muted.")
                } else if h.page.photos.len() >= PHOTOS_MAX {
                    Some("Your page has six pictures already. Take a line with !photo out of it first.")
                } else if h.page.text.len() + 20 > TEXT_MAX || h.page.text.lines().count() + 2 > LINES_MAX {
                    Some("There is no room left on your page.")
                } else {
                    None
                };
                if let Some(no) = no {
                    return self.info(id, no);
                }
                let Some(k) = self.keep_photo(&me, &data) else { return self.info(id, "That picture can't be kept: it is too big, or this world has no room.") };
                let first = h.page.text.trim().is_empty().then(|| proto::page::first(&home, &h.by));
                let h = self.world.places.get_mut(&home).unwrap();
                let n = h.page.photos.keys().max().map_or(1, |n| n + 1);
                if let Some(t) = first {
                    h.page.text = t;
                }
                h.page.text = format!("{}\n!photo {n}", h.page.text.trim_end());
                h.page.changed = now();
                h.page.photos.insert(n, k);
                self.homes.changed = true;
                self.dirty = true;
            }
            Act::Get { id: want } => {
                if let Some(k) = self.world.places[&home].page.photos.values().find(|k| k.id == want) {
                    self.send_photo(id, k);
                }
                return;
            }
        }
        if let Some(view) = self.page_view(id, &home) {
            self.tell(id, &S2C::Page { view });
        }
    }
}
