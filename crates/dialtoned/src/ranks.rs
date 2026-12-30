//! Ranks: what each lets people do, who has them, and the prefix before
//! their names. The first in the list is the owner's; higher ones come
//! first. Someone can have several, and may do what any of them allows.

use super::*;
use proto::ranks::{prefix, Badge, View, COLORS, MAY, NAME_MAX};

const RANKS_MAX: usize = 24;
const OWNER: &str = "owner";

#[derive(Serialize, Deserialize, Clone)]
pub struct Rank {
    name: String,
    badge: Badge,
    /// words from MAY
    may: Vec<String>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Ranks {
    list: Vec<Rank>,
    /// key: names of their ranks
    held: BTreeMap<String, Vec<String>>,
}

impl Ranks {
    /// The ranks to begin with, and those people had before there were any.
    pub fn begin(&mut self, helpers: &mut Vec<String>, builders: &mut Vec<String>) {
        if self.list.is_empty() {
            let r = |name: &str, text: &str, color: u8, may: &[&str]| Rank { name: name.into(), badge: Badge { text: text.into(), color }, may: may.iter().map(|m| m.to_string()).collect() };
            let all: Vec<&str> = MAY.iter().map(|m| m.0).collect();
            self.list = vec![r(OWNER, "Owner", 0, &all), r("admin", "Admin", 6, &all), r("helper", "Helper", 4, &["order", "ban"]), r("builder", "Builder", 3, &["home", "storage"])];
        }
        for (v, n) in [(helpers, "helper"), (builders, "builder")] {
            for k in v.drain(..) {
                let h = self.held.entry(k).or_default();
                if !h.iter().any(|x| x == n) {
                    h.push(n.into());
                }
            }
        }
    }
    /// Something new for ranks that were there before it. Who gives such
    /// ranks to others gets it too, or they couldn't any more.
    pub fn allow_too(&mut self, names: &[&str], what: &str) {
        for r in self.list.iter_mut().filter(|r| (names.contains(&r.name.as_str()) || ["ranks", "home"].iter().all(|w| r.may.iter().any(|m| m == w))) && !r.may.iter().any(|m| m == what)) {
            r.may.push(what.into());
        }
    }
    fn at(&self, name: &str) -> Option<usize> {
        self.list.iter().position(|r| r.name == name)
    }
    fn of<'a>(&'a self, key: &str) -> impl Iterator<Item = &'a Rank> {
        let held = self.held.get(key);
        self.list.iter().filter(move |r| held.is_some_and(|h| h.contains(&r.name)))
    }
    pub fn names(&self) -> Vec<String> {
        self.list.iter().map(|r| r.name.clone()).collect()
    }
    pub fn any(&self, key: &str) -> bool {
        self.of(key).next().is_some()
    }
    pub fn forget(&mut self, key: &str) {
        self.held.remove(key);
    }
}

fn words(may: &[String]) -> String {
    let v: Vec<&str> = MAY.iter().filter(|m| may.iter().any(|x| x == m.0)).map(|m| m.1).collect();
    if v.is_empty() { "nothing more than visitors".into() } else { v.join(", ") }
}

impl State {
    /// Is someone allowed one of the things in MAY?
    pub fn may(&self, key: &str, what: &str) -> bool {
        self.is_owner(key) || (what == "home" && self.world.homes) || (what == "files" && self.world.open_drops) || (what == "storage" && self.world.store.everyone) || self.world.ranks.of(key).any(|r| r.may.iter().any(|m| m == what))
    }
    /// How high someone stands: 0 for the owner, then down the list.
    pub fn level(&self, key: &str) -> usize {
        if self.is_owner(key) {
            return 0;
        }
        self.world.ranks.of(key).next().and_then(|r| self.world.ranks.at(&r.name)).unwrap_or(usize::MAX)
    }
    pub fn badge(&self, key: &str) -> Option<Badge> {
        let r = &self.world.ranks;
        let own = r.list.first().filter(|_| self.is_owner(key));
        own.into_iter().chain(r.of(key)).map(|r| &r.badge).find(|b| !b.text.is_empty()).cloned()
    }
    /// Those someone could be given by this person: lower than their own,
    /// and without anything they may not do themselves.
    fn may_give(&self, key: &str, i: usize) -> bool {
        i > 0 && self.may(key, "ranks") && self.level(key) < i && (self.is_owner(key) || self.world.ranks.list[i].may.iter().all(|m| self.may(key, m)))
    }

    /// Ranks have changed: tell everyone what they may do and are called.
    fn ranks_changed(&mut self) {
        self.save();
        let all: Vec<(u32, String, Option<Badge>)> = self.clients.values().filter(|c| c.sock.is_some()).map(|c| (c.player.id, c.room.clone(), self.badge(&c.player.key))).collect();
        for (id, room, badge) in all {
            let p = &mut self.clients.get_mut(&id).unwrap().player;
            if p.badge != badge {
                p.badge = badge.clone();
                self.cast(&room, &S2C::Badge { id, badge });
            }
            self.tell(id, &self.role(id));
            self.show_channels(id);
            self.show_areas(id);
        }
        let desks: HashSet<String> = self.clients.values().filter_map(|c| c.desk.clone()).collect();
        for d in desks {
            self.seats(&d);
        }
    }

    pub fn show_ranks(&self, id: u32) {
        let key = &self.clients[&id].player.key;
        let ranks = self.world.ranks.list.iter().enumerate().map(|(i, r)| {
            let who = |k: &String| (k.clone(), self.world.order.name_of(k));
            let people = if i == 0 { self.world.owner.iter().map(who).collect() } else { self.world.ranks.held.iter().filter(|h| h.1.contains(&r.name)).map(|h| who(h.0)).take(200).collect() };
            View { name: r.name.clone(), badge: r.badge.clone(), may: r.may.clone(), people, give: self.may_give(key, i) }
        }).collect();
        self.tell(id, &S2C::Ranks { ranks, edit: self.is_owner(key) });
    }

    /// Give someone a rank, or take it from them.
    fn rank_for(&mut self, id: u32, key: &str, who: &str, name: &str, give: Option<bool>) -> Result<String, String> {
        let i = self.world.ranks.at(name).ok_or_else(|| format!("There is no rank called {name}. /ranks lists them."))?;
        if i == 0 {
            return Err("There is only one owner, and that can't be given away here.".into());
        }
        if !self.may_give(key, i) {
            return Err(if self.may(key, "ranks") { "You can only give ranks below your own.".into() } else { "Your rank doesn't let you give ranks.".into() });
        }
        let (k, n) = self.whom(who)?;
        if k == key && !self.is_owner(key) {
            return Err("That's you.".into());
        }
        if self.level(&k) <= self.level(key) && k != key {
            return Err("They stand as high as you here. Only the owner can do that.".into());
        }
        let h = self.world.ranks.held.entry(k.clone()).or_default();
        let on = give.unwrap_or(!h.iter().any(|r| r == name));
        h.retain(|r| r != name);
        if on {
            h.push(name.into());
        }
        if h.is_empty() {
            self.world.ranks.forget(&k);
        }
        let may = words(&self.world.ranks.list[i].may);
        self.note_by(id, if on { format!("made {n} {name}") } else { format!("took the rank {name} from {n}") });
        self.ranks_changed();
        for c in self.clients.values().filter(|c| c.player.key == k).map(|c| c.player.id).collect::<Vec<_>>() {
            self.info(c, &if on { format!("You have the rank {name} here now. You may: {may}.{}", if name == "builder" { " Press H, or type /home." } else { "" }) } else { format!("You no longer have the rank {name} here.") });
        }
        Ok(if on { format!("{n} has the rank {name} now, and may: {may}.") } else { format!("{n} no longer has the rank {name}.") })
    }

    /// `/rank ...`, `/ranks`, and `/admin NAME` and the like. False if it
    /// isn't one of ours.
    pub fn rank_command(&mut self, id: u32, key: &str, verb: &str, rest: &str) -> bool {
        let said = match verb {
            "ranks" | "admins" | "helpers" | "builders" => {
                if self.clients[&id].ver >= 7 && verb == "ranks" && self.clients[&id].sock.is_some() {
                    self.show_ranks(id);
                    return true;
                }
                let lines: Vec<String> = self.world.ranks.list.iter().filter(|r| verb == "ranks" || r.name == verb.trim_end_matches('s')).map(|r| {
                    let who: Vec<String> = if r.name == OWNER { self.world.owner.iter().map(|k| self.world.order.name_of(k)).collect() } else { self.world.ranks.held.iter().filter(|h| h.1.contains(&r.name)).map(|h| self.world.order.name_of(h.0)).collect() };
                    format!("{} [{}]: {}. May: {}", r.name, r.badge.text, if who.is_empty() { "nobody".into() } else { who.join(", ") }, words(&r.may))
                }).collect();
                for l in lines {
                    self.info(id, &l);
                }
                return true;
            }
            "admin" | "helper" | "builder" => {
                if rest.is_empty() {
                    Err(format!("Usage: /{verb} NAME gives someone the rank {verb}, or takes it back."))
                } else {
                    self.rank_for(id, key, rest.split_whitespace().next().unwrap_or(""), verb, None)
                }
            }
            "rank" => self.rank_edit(id, key, rest),
            _ => return false,
        };
        match said {
            Ok(t) => self.info(id, &t),
            Err(e) => self.info(id, &e),
        }
        true
    }

    fn rank_edit(&mut self, id: u32, key: &str, rest: &str) -> Result<String, String> {
        const HELP: &str = "/rank give NAME RANK  /rank take NAME RANK  - For the owner: /rank new RANK  /rank delete RANK  /rank allow RANK WHAT  /rank deny RANK WHAT  /rank prefix RANK TEXT (or none)  /rank color RANK COLOR  /rank up RANK  /rank down RANK  - /ranks shows them all";
        let mut w = rest.splitn(3, ' ').map(str::trim);
        let (what, a, b) = (w.next().unwrap_or(""), w.next().unwrap_or(""), w.next().unwrap_or(""));
        if matches!(what, "give" | "take") {
            if b.is_empty() {
                return Err(format!("Usage: /rank {what} NAME RANK"));
            }
            return self.rank_for(id, key, a, &b.to_lowercase(), Some(what == "give"));
        }
        let name = a.to_lowercase();
        if !matches!(what, "new" | "delete" | "allow" | "deny" | "prefix" | "color" | "colour" | "up" | "down") {
            return Err(HELP.into());
        }
        if !self.is_owner(key) {
            return Err("Only the world's owner can change ranks.".into());
        }
        if name.is_empty() {
            return Err(HELP.into());
        }
        if what == "new" {
            if name.chars().count() > NAME_MAX || !name.chars().all(|c| c.is_alphanumeric() || c == '-') {
                return Err(format!("A rank is called by one word of up to {NAME_MAX} letters."));
            }
            if self.world.ranks.at(&name).is_some() {
                return Err("There is a rank called that already.".into());
            }
            if self.world.ranks.list.len() >= RANKS_MAX {
                return Err("This world has as many ranks as it can hold.".into());
            }
            let first: String = name.chars().take(1).flat_map(char::to_uppercase).chain(name.chars().skip(1)).collect();
            let color = (self.world.ranks.list.len() % COLORS.len()) as u8;
            self.world.ranks.list.push(Rank { name: name.clone(), badge: Badge { text: prefix(if b.is_empty() { &first } else { b }), color }, may: vec![] });
            self.note_by(id, format!("made the rank {name}"));
            self.save();
            self.ranks_shown();
            return Ok(format!("The rank {name} is there, below the others. /rank allow {name} WHAT says what it may do; /ranks shows it."));
        }
        let i = self.world.ranks.at(&name).ok_or_else(|| format!("There is no rank called {name}. /ranks lists them."))?;
        let list = &mut self.world.ranks.list;
        let mut log = None;
        let said = match what {
            "allow" | "deny" => {
                if i == 0 {
                    return Err("The owner may always do everything.".into());
                }
                let ask: Vec<String> = b.split([' ', ',']).filter(|x| !x.is_empty()).map(str::to_lowercase).collect();
                let ask: Vec<String> = if ask == ["all"] { MAY.iter().map(|m| m.0.to_string()).collect() } else { ask };
                if ask.is_empty() || ask.iter().any(|x| !MAY.iter().any(|m| m.0 == x)) {
                    return Err(format!("What can be allowed: {}, or all.", MAY.iter().map(|m| format!("{} ({})", m.0, m.1)).collect::<Vec<_>>().join(", ")));
                }
                let r = &mut list[i];
                r.may.retain(|m| !ask.contains(m));
                if what == "allow" {
                    r.may.extend(MAY.iter().map(|m| m.0.to_string()).filter(|m| ask.contains(m)));
                }
                log = Some(format!("changed what {name} may do"));
                format!("{name} may now: {}.", words(&r.may))
            }
            "prefix" => {
                let t = if b.eq_ignore_ascii_case("none") { String::new() } else { prefix(b) };
                if t.is_empty() && !b.eq_ignore_ascii_case("none") {
                    return Err(format!("Usage: /rank prefix {name} TEXT, up to 12 letters, or none."));
                }
                list[i].badge.text = t.clone();
                if t.is_empty() { format!("{name} has no prefix now.") } else { format!("{name} is shown as [{t}] now.") }
            }
            "color" | "colour" => {
                let Some(c) = COLORS.iter().position(|c| c.0 == b.to_lowercase()) else {
                    return Err(format!("Colours: {}", COLORS.map(|c| c.0).join(", ")));
                };
                list[i].badge.color = c as u8;
                format!("{name} is {} now.", COLORS[c].0)
            }
            _ if i == 0 => return Err("The owner's rank stays where it is.".into()),
            "delete" => {
                list.remove(i);
                for h in self.world.ranks.held.values_mut() {
                    h.retain(|r| *r != name);
                }
                self.world.ranks.held.retain(|_, h| !h.is_empty());
                log = Some(format!("removed the rank {name}"));
                format!("The rank {name} is gone, and nobody has it any more.")
            }
            _ => {
                let to = if what == "up" { i - 1 } else { i + 1 };
                if to == 0 || to >= list.len() {
                    return Err(format!("{name} can't go further {what}."));
                }
                list.swap(i, to);
                format!("The order is now: {}", list.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", "))
            }
        };
        if let Some(l) = log {
            self.note_by(id, l);
        }
        self.ranks_changed();
        self.ranks_shown();
        Ok(said)
    }
    /// The owner has the list open while changing it.
    fn ranks_shown(&self) {
        for c in self.clients.values().filter(|c| c.ver >= 7 && c.sock.is_some() && c.ranks_open) {
            self.show_ranks(c.player.id);
        }
    }

    pub fn ranks_status(&self) -> serde_json::Value {
        serde_json::json!(self.world.ranks.list.iter().skip(1).map(|r| &r.name).collect::<Vec<_>>())
    }
    pub fn ranks_of(&self, key: &str) -> Vec<String> {
        self.world.ranks.of(key).map(|r| r.name.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn those_from_before() {
        let mut r = Ranks::default();
        let (mut h, mut b) = (vec!["ann".to_string()], vec!["ann".to_string(), "sam".to_string()]);
        r.begin(&mut h, &mut b);
        // again at the next start, when the lists are empty
        r.begin(&mut h, &mut b);
        let of = |k: &str| r.of(k).map(|r| r.name.clone()).collect::<Vec<_>>();
        assert_eq!((of("ann"), of("sam"), of("eve")), (vec!["helper".to_string(), "builder".to_string()], vec!["builder".to_string()], vec![]));
        assert_eq!(r.list.len(), 4);
    }
}
