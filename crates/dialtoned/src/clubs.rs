//! Clubs: a name, the people in it, a channel only they see, a shelf of
//! files and a home that they share.

use super::*;
use proto::clubs::*;
use proto::homes::{slug, Plan, Who};

const CLUBS_MAX: usize = 200;
const WAITING_MAX: usize = 50;

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Person {
    name: String,
    rank: u8,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Club {
    about: String,
    open: bool,
    people: BTreeMap<String, Person>,
    /// keys and names of who asked, and who was invited
    #[serde(default)]
    asked: Vec<(String, String)>,
    #[serde(default)]
    invited: Vec<(String, String)>,
    shelf: String,
}
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Clubs {
    list: BTreeMap<String, Club>,
    /// only ranks with "clubs" can start one
    ranks_only: bool,
    /// ranks from before there were clubs have been given it
    ranked: bool,
    /// key: what happened while they were out
    news: BTreeMap<String, Vec<(u64, String)>>,
}
impl Club {
    fn rank(&self, key: &str) -> u8 {
        self.people.get(key).map_or(NONE, |p| p.rank)
    }
    fn leader(&self) -> Option<(&String, &Person)> {
        self.people.iter().find(|p| p.1.rank == LEADER)
    }
}
impl Clubs {
    /// What someone is in a club.
    pub fn rank(&self, club: &str, key: &str) -> u8 {
        self.list.get(club).map_or(NONE, |c| c.rank(key))
    }
    pub fn there(&self, club: &str) -> bool {
        self.list.contains_key(club)
    }
    /// The club that a shelf in storage belongs to.
    pub fn by_shelf(&self, shelf: &str) -> Option<&str> {
        self.list.iter().find(|c| c.1.shelf == shelf).map(|c| c.0.as_str())
    }
    pub fn shelves(&self, key: &str) -> Vec<(String, String)> {
        self.list.iter().filter(|c| c.1.rank(key) > NONE).map(|(n, c)| (c.shelf.clone(), format!("club {n}"))).collect()
    }
    pub fn missed(&self, key: &str) -> &[(u64, String)] {
        self.news.get(key).map_or(&[], |v| v)
    }
    pub fn take_missed(&mut self, key: &str) -> Vec<(u64, String)> {
        self.news.remove(key).unwrap_or_default()
    }
    fn of(&self, key: &str) -> Vec<&String> {
        self.list.iter().filter(|c| c.1.rank(key) > NONE).map(|c| c.0).collect()
    }
}

impl State {
    pub fn begin_clubs(&mut self) {
        if !self.world.clubs.ranked {
            self.world.clubs.ranked = true;
            self.world.ranks.allow_too(&["admin"], "clubs");
            self.dirty = true;
        }
    }
    pub fn club_home(&self, club: &str) -> Option<String> {
        self.world.places.iter().find(|h| h.1.club.as_deref() == Some(club)).map(|h| h.0.clone())
    }
    fn club_cards(&self, key: &str) -> Vec<Card> {
        let here: HashSet<&str> = self.clients.values().filter(|c| c.sock.is_some()).map(|c| c.player.key.as_str()).collect();
        let mut v: Vec<Card> = self.world.clubs.list.iter().map(|(n, c)| {
            let mine = c.rank(key);
            let in_it = mine > NONE;
            let mut people: Vec<(String, u8, bool)> = if in_it { c.people.iter().map(|(k, p)| (p.name.clone(), p.rank, here.contains(k.as_str()))).collect() } else { vec![] };
            people.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then(a.0.cmp(&b.0)));
            let has = |v: &[(String, String)]| v.iter().any(|a| a.0 == key);
            Card {
                name: n.clone(), about: c.about.clone(), open: c.open, size: c.people.len() as u32, leader: c.leader().map_or(String::new(), |l| l.1.name.clone()),
                mine, asked: has(&c.asked), invited: has(&c.invited),
                home: if in_it { self.club_home(n) } else { None }, shelf: in_it.then(|| c.shelf.clone()), people,
                wants: if mine >= OFFICER { c.asked.iter().map(|a| a.1.clone()).collect() } else { vec![] },
            }
        }).collect();
        v.sort_by(|a, b| (b.mine > 0).cmp(&(a.mine > 0)).then(b.invited.cmp(&a.invited)).then(b.size.cmp(&a.size)).then(a.name.cmp(&b.name)));
        v
    }
    fn may_start(&self, key: &str) -> bool {
        !self.world.clubs.ranks_only || self.may(key, "clubs")
    }
    /// They have the list open: from now on they hear of changes.
    pub fn show_clubs(&mut self, id: u32) {
        let Some(c) = self.clients.get_mut(&id).filter(|c| c.real >= 12) else { return };
        c.clubs_open = true;
        let key = c.player.key.clone();
        self.tell(id, &S2C::Clubs { list: self.club_cards(&key), start: self.may_start(&key) });
    }
    fn clubs_changed(&mut self) {
        self.save();
        for id in self.clients.values().filter(|c| c.clubs_open).map(|c| c.player.id).collect::<Vec<_>>() {
            self.show_clubs(id);
        }
    }
    /// Tell someone, now or when they come.
    fn tell_member(&mut self, key: &str, text: &str) {
        let here: Vec<u32> = self.clients.values().filter(|c| c.player.key == key && c.sock.is_some()).map(|c| c.player.id).collect();
        for id in &here {
            self.info(*id, text);
        }
        let news = &mut self.world.clubs.news;
        if here.is_empty() && (news.len() < 500 || news.contains_key(key)) {
            let v = news.entry(key.into()).or_default();
            v.push((now(), text.into()));
            if v.len() > 10 {
                v.remove(0);
            }
        }
    }
    fn tell_officers(&mut self, club: &str, but: &str, text: &str) {
        let all: Vec<String> = self.world.clubs.list[club].people.iter().filter(|p| p.1.rank >= OFFICER && p.0 != but).map(|p| p.0.clone()).collect();
        for k in all {
            self.tell_member(&k, text);
        }
    }

    // ---- coming and going ----

    fn club_in(&mut self, club: &str, key: &str, name: &str) -> Result<(), String> {
        if self.world.clubs.of(key).len() >= BELONG_MAX {
            return Err(format!("{name} is in {BELONG_MAX} clubs already, as many as can be."));
        }
        let c = self.world.clubs.list.get_mut(club).unwrap();
        if c.people.len() >= PEOPLE_MAX {
            return Err(format!("{club} has {PEOPLE_MAX} members, as many as can be."));
        }
        c.asked.retain(|a| a.0 != key);
        c.invited.retain(|a| a.0 != key);
        c.people.insert(key.into(), Person { name: name.into(), rank: MEMBER });
        self.channels_changed();
        for i in self.clients.values().filter(|c| c.player.key == key && c.sock.is_some()).map(|c| c.player.id).collect::<Vec<_>>() {
            self.tell(i, &self.role(i));
        }
        Ok(())
    }
    fn club_out(&mut self, club: &str, key: &str) {
        let c = self.world.clubs.list.get_mut(club).unwrap();
        c.people.remove(key);
        let shelf = c.shelf.clone();
        self.off_shelf(&shelf, Some(key));
        self.channels_changed();
        if let Some(h) = self.club_home(club) {
            self.turn_out(&h);
        }
    }
    fn close_club(&mut self, club: &str) {
        if let Some(h) = self.club_home(club) {
            self.remove_home(&h);
        }
        if let Some(c) = self.world.clubs.list.remove(club) {
            self.off_shelf(&c.shelf, None);
        }
        self.world.channels.retain(|c| !(c.club && c.name == club));
        self.channels_changed();
    }
    /// Which club is meant: named, or the only one they are in. And the rest.
    fn club_meant(&self, key: &str, text: &str) -> Result<(String, String), String> {
        let (first, more) = text.split_once(' ').unwrap_or((text, ""));
        let n = slug(first.trim_start_matches('#'));
        if self.world.clubs.there(&n) {
            return Ok((n, more.trim().into()));
        }
        match &self.world.clubs.of(key)[..] {
            [one] => Ok((one.to_string(), text.trim().into())),
            [] if first.is_empty() => Err("Which club? /club lists them.".into()),
            [] => Err(format!("There is no club called {first}. /club lists them.")),
            v => Err(format!("Say which club: {}.", v.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "))),
        }
    }
    /// Someone in it, by the start of their name.
    fn in_club(&self, club: &str, pat: &str) -> Result<(String, String), String> {
        let p = pat.trim().to_lowercase();
        let v: Vec<(&String, &Person)> = self.world.clubs.list[club].people.iter().filter(|x| !p.is_empty() && x.1.name.to_lowercase().starts_with(&p)).collect();
        match v[..] {
            [(k, m)] => Ok((k.clone(), m.name.clone())),
            [] => Err(format!("Nobody in {club} is called {pat}.")),
            _ => Err(format!("More than one in {club} is called {pat}; add the #key part.")),
        }
    }

    pub fn club_command(&mut self, id: u32, key: &str, rest: &str) {
        match self.club_do(id, key, rest) {
            Ok(t) | Err(t) if t.is_empty() => {}
            Ok(t) => {
                self.info(id, &t);
                self.clubs_changed();
            }
            Err(t) => self.info(id, &t),
        }
    }
    fn club_do(&mut self, id: u32, key: &str, rest: &str) -> Result<String, String> {
        let name = self.clients[&id].player.name.split(" (bot)").next().unwrap_or("").to_string();
        let (verb, more) = rest.trim().split_once(' ').map_or((rest.trim(), ""), |(a, b)| (a, b.trim()));
        let runs = self.may(key, "ranks");
        if verb.is_empty() || verb == "help" {
            for c in self.club_cards(key).iter().take(if verb.is_empty() { 30 } else { 0 }) {
                self.info(id, &format!("{}: {}, {} in it, {}{}{}", c.name, if c.open { "open to all" } else { "by asking" }, c.size, if c.mine > 0 { format!("you are its {}", standing(c.mine)).replace("its member", "a member") } else { format!("led by {}", c.leader) }, if c.invited { ", you are invited" } else { "" }, if c.about.is_empty() { String::new() } else { format!(". {}", c.about) }));
            }
            self.info(id, "/club new NAME WHAT IT IS ABOUT   /club join, leave or home CLUB   For its officers: /club invite, accept, refuse or remove CLUB PERSON   For its leader: /club officer, member or leader CLUB PERSON, /club open, closed or close CLUB, /club about CLUB TEXT");
            if runs || self.is_owner(key) {
                self.info(id, "/club start everyone, or /club start ranks: who may start one. /club close CLUB works for you too.");
            }
            return Ok(String::new());
        }
        if verb == "start" {
            if !self.is_owner(key) {
                return Err("Only the world's owner can do that.".into());
            }
            self.world.clubs.ranks_only = match more { "everyone" => false, "ranks" => true, _ => return Err("Usage: /club start everyone, or /club start ranks".into()) };
            return Ok(if self.world.clubs.ranks_only { "Only ranks that allow it can start a club now. /ranks shows which." } else { "Everyone can start a club now." }.into());
        }
        if verb == "new" {
            let (n, about) = more.split_once(' ').unwrap_or((more, ""));
            let n = slug(n);
            if key == console::CONSOLE {
                return Err("Someone in the world has to start it.".into());
            }
            if !self.may_start(key) {
                return Err("Your rank here doesn't allow that. The world's owner can.".into());
            }
            if !(2..=NAME_MAX).contains(&n.chars().count()) {
                return Err(format!("Usage: /club new NAME WHAT IT IS ABOUT - with a name of one word, up to {NAME_MAX} letters."));
            }
            if self.world.channels.iter().any(|c| c.name.eq_ignore_ascii_case(&n)) || self.world.clubs.there(&n) {
                return Err(format!("There is already something called {n} here. Choose another name."));
            }
            let of = self.world.clubs.of(key);
            if of.len() >= BELONG_MAX || of.iter().filter(|c| self.world.clubs.rank(c, key) == LEADER).count() >= LEAD_MAX {
                return Err(format!("You can lead {LEAD_MAX} clubs and be in {BELONG_MAX}."));
            }
            if self.world.clubs.list.len() >= CLUBS_MAX {
                return Err("This world has as many clubs as it can hold.".into());
            }
            let about = clean_text(about.trim(), ABOUT_MAX);
            self.world.clubs.list.insert(n.clone(), Club { about: about.clone(), open: false, people: BTreeMap::from([(key.to_string(), Person { name, rank: LEADER })]), asked: vec![], invited: vec![], shelf: nonce()[..16].into() });
            self.world.channels.push(channels::Channel::of_club(&n, &about));
            self.channels_changed();
            return Ok(format!("{n} is there, and you lead it. Its channel is #{n}, its files are in Storage under Shelves. /club invite {n} PERSON asks someone in, /club home {n} makes its home."));
        }
        let (club, arg) = self.club_meant(key, more)?;
        let mine = self.world.clubs.rank(&club, key);
        let need = |n: u8| if mine >= n { Ok(()) } else { Err(format!("Only {} of {club} can do that.", if n == LEADER { "the leader" } else { "officers" })) };
        let c = self.world.clubs.list.get_mut(&club).unwrap();
        match verb {
            "join" => {
                if mine > NONE {
                    return Err(format!("You are in {club} already."));
                }
                if key == console::CONSOLE {
                    return Err("The console can't be in a club.".into());
                }
                if c.open || c.invited.iter().any(|a| a.0 == key) {
                    self.club_in(&club, key, &name)?;
                    self.tell_officers(&club, key, &format!("{name} joined {club}."));
                    return Ok(format!("You are in {club} now. Its channel is #{club}."));
                }
                if c.asked.iter().any(|a| a.0 == key) {
                    return Err(format!("You have asked already. Someone who runs {club} has to say yes."));
                }
                if c.asked.len() >= WAITING_MAX {
                    return Err("Too many are waiting for an answer there. Try again later.".into());
                }
                c.asked.push((key.into(), name.clone()));
                self.tell_officers(&club, key, &format!("{name} asks to join {club}. /club accept {club} {name} lets them in."));
                Ok(format!("You asked to join {club}. You are told when somebody lets you in."))
            }
            "leave" if mine == NONE => {
                let had = c.asked.len() + c.invited.len();
                c.asked.retain(|a| a.0 != key);
                c.invited.retain(|a| a.0 != key);
                if had > c.asked.len() + c.invited.len() { Ok(format!("You are not joining {club}.")) } else { Err(format!("You are not in {club}.")) }
            }
            "leave" if mine == LEADER => Err(format!("You lead {club}. /club leader {club} PERSON hands it to somebody, or /club close {club} ends it.")),
            "leave" => {
                self.club_out(&club, key);
                self.tell_officers(&club, key, &format!("{name} left {club}."));
                Ok(format!("You left {club}. Your files are off its shelf."))
            }
            "invite" => {
                need(OFFICER)?;
                let (k, n) = self.whom(&arg)?;
                let c = self.world.clubs.list.get_mut(&club).unwrap();
                if c.people.contains_key(&k) {
                    return Err(format!("{n} is in {club} already."));
                }
                if c.asked.iter().any(|a| a.0 == k) {
                    self.club_in(&club, &k, &n)?;
                    self.tell_member(&k, &format!("You are in {club} now."));
                    return Ok(format!("{n} had asked, and is in {club} now."));
                }
                if c.invited.iter().any(|a| a.0 == k) {
                    return Err(format!("{n} is invited already."));
                }
                if c.invited.len() >= WAITING_MAX {
                    return Err(format!("{WAITING_MAX} people are invited already. Wait until some have answered."));
                }
                c.invited.push((k.clone(), n.clone()));
                // who ignores them sees no notice, but finds it in the list
                self.tell_member(&k, &format!("{name} invites you into the club {club}. /club join {club} says yes, /club leave {club} no."));
                Ok(format!("{n} is invited into {club}."))
            }
            "accept" | "refuse" => {
                need(OFFICER)?;
                let p = arg.to_lowercase();
                let v: Vec<(String, String)> = c.asked.iter().filter(|a| !p.is_empty() && a.1.to_lowercase().starts_with(&p)).cloned().collect();
                let [(k, n)] = &v[..] else { return Err(if v.is_empty() { format!("Nobody called {arg} asks to join {club}.") } else { format!("More than one is called {arg}; add the #key part.") }) };
                if verb == "refuse" {
                    c.asked.retain(|a| a.0 != *k);
                    return Ok(format!("{n} is not let in. They are not told."));
                }
                self.club_in(&club, k, n)?;
                self.tell_member(k, &format!("You are in {club} now. Its channel is #{club}."));
                Ok(format!("{n} is in {club} now."))
            }
            "remove" => {
                need(OFFICER)?;
                let (k, n) = self.in_club(&club, &arg)?;
                if self.world.clubs.rank(&club, &k) >= mine {
                    return Err(format!("{n} isn't below you in {club}."));
                }
                self.club_out(&club, &k);
                self.tell_member(&k, &format!("You are no longer in {club}."));
                Ok(format!("{n} is no longer in {club}."))
            }
            "officer" | "member" | "leader" => {
                // a club whose leader never comes back can be given to another
                if !(self.is_owner(key) && verb == "leader") {
                    need(LEADER)?;
                }
                let (k, n) = self.in_club(&club, &arg)?;
                if self.world.clubs.rank(&club, &k) == LEADER {
                    return Err(format!("{n} leads {club}."));
                }
                let leads = self.world.clubs.list.values().filter(|c| c.rank(&k) == LEADER).count();
                if verb == "leader" && leads >= LEAD_MAX {
                    return Err(format!("{n} leads {LEAD_MAX} clubs already."));
                }
                let to = match verb { "officer" => OFFICER, "leader" => LEADER, _ => MEMBER };
                let c = self.world.clubs.list.get_mut(&club).unwrap();
                if to == LEADER {
                    c.people.values_mut().filter(|p| p.rank == LEADER).for_each(|p| p.rank = OFFICER);
                    if let Some(h) = self.world.places.values_mut().find(|h| h.club.as_ref() == Some(&club)) {
                        h.owner = k.clone();
                        self.homes.changed = true;
                    }
                }
                self.world.clubs.list.get_mut(&club).unwrap().people.get_mut(&k).unwrap().rank = to;
                let what = match to { LEADER => "leads", OFFICER => "is an officer of", _ => "is a member of" };
                self.tell_member(&k, &format!("In {club} you are {} now.", match to { LEADER => "the leader", OFFICER => "an officer", _ => "a member" }));
                Ok(format!("{n} {what} {club} now."))
            }
            "open" | "closed" => {
                need(LEADER)?;
                c.open = verb == "open";
                Ok(if c.open { format!("Anyone can join {club} now.") } else { format!("Who wants to join {club} has to ask now.") })
            }
            "about" => {
                need(LEADER)?;
                c.about = clean_text(&arg, ABOUT_MAX);
                let t = c.about.clone();
                if let Some(ch) = self.world.channels.iter_mut().find(|c| c.club && c.name == club) {
                    ch.set_topic(t);
                }
                self.channels_changed();
                Ok(format!("What {club} is about is changed."))
            }
            "home" => self.make_club_home(id, key, &club, mine),
            "close" => {
                if !self.is_owner(key) && !runs {
                    need(LEADER)?;
                }
                if arg != "yes" {
                    let home = self.club_home(&club).map_or(String::new(), |h| format!(", and its home {h} with all its rooms and what is in them"));
                    return Err(format!("That ends {club} for its {} members, with what was said in #{club}{home}, for good. Files stay with whoever put them there. /club close {club} yes does it.", self.world.clubs.list[&club].people.len()));
                }
                let all: Vec<String> = self.world.clubs.list[&club].people.keys().filter(|k| *k != key).cloned().collect();
                self.close_club(&club);
                for k in all {
                    self.tell_member(&k, &format!("The club {club} has been closed."));
                }
                if mine < LEADER {
                    self.note_by(id, format!("closed the club {club}"));
                }
                Ok(format!("{club} is closed."))
            }
            _ => Err("/club help says what there is.".into()),
        }
    }

    fn make_club_home(&mut self, id: u32, key: &str, club: &str, mine: u8) -> Result<String, String> {
        if let Some(h) = self.club_home(club) {
            if mine == NONE && !self.may_enter(key, &h) {
                return Err(format!("{club} has a home, for its members only."));
            }
            if self.clients[&id].player.away {
                return Err(format!("The home of {club} is {h}. Go there in the World Browser: /go {h}"));
            }
            self.go_to(id, &h);
            return Ok(String::new());
        }
        if mine < OFFICER {
            return Err(format!("{club} has no home yet. Its leader or an officer can make one."));
        }
        if !self.may(key, "home") {
            return Err("Builders can make a home here, and the owner of this world chooses them. Any officer of the club who is one can do it.".into());
        }
        if self.world.places.len() >= self.homes_max {
            return Err("This world has as many homes as it can hold.".into());
        }
        let leader = self.world.clubs.list[club].leader().map_or(key.to_string(), |l| l.0.clone());
        let plan = Plan { house: true, ..Plan::default() };
        let name = self.make_shared(club, &leader, &plan);
        let h = self.world.places.get_mut(&name).unwrap();
        (h.club, h.who, h.about) = (Some(club.into()), Who::Friends, format!("The home of the club {club}."));
        self.homes.changed = true;
        self.save();
        let note = if plan.house && self.world.rooms[MAIN].land.is_some() {
            let far = self.build_house(&name, None, plan.walls, plan.roof);
            self.show_houses();
            match far { Ok(_) => " Its house is on the map.".into(), Err(e) => format!(" {e}") }
        } else {
            String::new()
        };
        if !self.clients[&id].player.away {
            self.go_to(id, &name);
        }
        Ok(format!("This is the home of {club}: {name}.{note} All its members can come in and build here. The leader changes it with /home while inside."))
    }
}
