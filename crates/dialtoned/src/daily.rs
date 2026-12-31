//! What happened in a day, as a letter to whoever the world belongs to.

use super::*;

const NAMES_MAX: usize = 500;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Day {
    /// which it is, counted by the clock on the wall
    day: u64,
    /// who came: their name, and whether for the first time
    #[serde(default)]
    came: BTreeMap<String, (String, bool)>,
    /// tiles and pieces that each changed, by key
    #[serde(default)]
    built: BTreeMap<String, (String, u32, u32)>,
    #[serde(default)]
    homes: Vec<String>,
    /// furniture that was brought in
    #[serde(default)]
    made: Vec<String>,
    /// what those who keep order did, and what was reported
    #[serde(default)]
    order: Vec<String>,
    /// what went wrong with the world itself
    #[serde(default)]
    wrong: BTreeMap<String, u32>,
    #[serde(default)]
    off: bool,
}

/// The day by the clock here, and the hour and minute.
fn today() -> (u64, String) {
    let t = now() as libc::time_t;
    // SAFETY: both point at live values of the right kind
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    };
    ((t as i64 + tm.tm_gmtoff as i64).max(0) as u64 / 86_400, format!("{:02}:{:02}", tm.tm_hour, tm.tm_min))
}
fn date(day: u64) -> String {
    // noon of that day is on that day everywhere
    let t = (day * 86_400 + 43_200) as libc::time_t;
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::gmtime_r(&t, &mut tm);
        tm
    };
    let days = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    let months = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    format!("{}, {} {}", days[tm.tm_wday.clamp(0, 6) as usize], tm.tm_mday, months[tm.tm_mon.clamp(0, 11) as usize])
}
fn some(v: Vec<String>, most: usize) -> String {
    let n = v.len();
    let mut t = v.into_iter().take(most).collect::<Vec<_>>().join(", ");
    if n > most {
        t += &format!(" and {} more", n - most);
    }
    t
}
fn many(n: u32, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

impl Day {
    /// Is there anything in it that the owner doesn't know?
    fn empty(&self, owner: &str) -> bool {
        !self.came.keys().any(|k| k != owner) && self.order.is_empty() && self.wrong.is_empty()
    }
    fn text(&self, world: &str, owner: &str) -> String {
        let mut t = format!("{world}, {}\n\n", date(self.day));
        let others: Vec<&(String, bool)> = self.came.iter().filter(|c| c.0 != owner).map(|c| c.1).collect();
        if others.is_empty() {
            t += "Nobody else came by.\n";
        } else {
            t += &format!("WHO CAME: {}\n{}\n", many(others.len() as u32, "visitor"), some(others.iter().map(|c| c.0.clone()).collect(), 40));
            let new: Vec<String> = others.iter().filter(|c| c.1).map(|c| c.0.clone()).collect();
            if !new.is_empty() {
                t += &format!("For the first time: {}\n", some(new, 30));
            }
        }
        if !self.built.is_empty() || !self.homes.is_empty() || !self.made.is_empty() {
            t += "\nWHAT WAS BUILT\n";
            for (name, tiles, pieces) in self.built.values().take(20) {
                let mut v = vec![];
                if *tiles > 0 { v.push(many(*tiles, "tile")); }
                if *pieces > 0 { v.push(many(*pieces, "piece")); }
                t += &format!("{name}: {}\n", v.join(" and "));
            }
            if !self.homes.is_empty() {
                t += &format!("New homes: {}\n", some(self.homes.clone(), 20));
            }
            if !self.made.is_empty() {
                t += &format!("New furniture: {}\n", some(self.made.clone(), 20));
            }
        }
        if !self.order.is_empty() {
            t += "\nKEEPING ORDER\n";
            t += &self.order.iter().take(30).map(|o| format!("{o}\n")).collect::<String>();
            if self.order.len() > 30 {
                t += &format!("and {} more: /log 40\n", self.order.len() - 30);
            }
        }
        if !self.wrong.is_empty() {
            t += "\nTROUBLE\n";
            t += &self.wrong.iter().map(|(w, n)| if *n > 1 { format!("{w} ({n} times)\n") } else { format!("{w}\n") }).collect::<String>();
        } else {
            t += "\nNo trouble with the world itself.\n";
        }
        t += "\n/daily off stops these letters.";
        // a letter has only so much room
        t.chars().take(3500).collect()
    }
}

impl State {
    pub fn day_came(&mut self, id: u32, new: bool) {
        self.mind_day();
        let p = &self.clients[&id].player;
        let d = &mut self.world.day;
        if p.bot == 0 && (d.came.len() < NAMES_MAX || d.came.contains_key(&p.key)) {
            let e = d.came.entry(p.key.clone()).or_insert((p.name.clone(), new));
            e.0 = p.name.clone();
        }
    }
    pub fn day_built(&mut self, key: &str, tiles: usize, pieces: usize) {
        let Some(name) = self.clients.values().find(|c| c.player.key == key).map(|c| c.player.name.clone()) else { return };
        let d = &mut self.world.day;
        if d.built.len() < NAMES_MAX || d.built.contains_key(key) {
            let e = d.built.entry(key.into()).or_insert((name, 0, 0));
            (e.1, e.2) = (e.1.saturating_add(tiles as u32), e.2.saturating_add(pieces as u32));
        }
    }
    pub fn day_home(&mut self, what: String) {
        if self.world.day.homes.len() < NAMES_MAX {
            self.world.day.homes.push(what);
        }
    }
    pub fn day_made(&mut self, what: String) {
        if self.world.day.made.len() < NAMES_MAX {
            self.world.day.made.push(what);
        }
    }
    pub fn day_order(&mut self, by: &str, what: &str) {
        if self.world.day.order.len() < NAMES_MAX {
            let at = today().1;
            self.world.day.order.push(format!("{at}  {by} {what}"));
        }
    }
    pub fn day_wrong(&mut self, what: String) {
        let w = &mut self.world.day.wrong;
        if w.len() < 50 || w.contains_key(&what) {
            *w.entry(what).or_default() += 1;
        }
        self.dirty = true;
    }

    /// The letter, put in the owner's box here. False if there is no owner.
    fn send_day(&mut self) -> bool {
        let Some(owner) = self.world.owner.clone() else { return false };
        let text = self.world.day.text(&self.world.name, &owner);
        let Some(data) = proto::pm_seal(&self.ident, &owner, &text) else { return false };
        let (me, name) = (self.ident.public_hex(), format!("{}#{}", clean_nick(&self.world.name), tag(&self.ident.public_hex())));
        // one that wasn't fetched yet makes way after a week
        let old: Vec<usize> = self.world.mail.iter().enumerate().filter(|m| m.1.to == owner && m.1.mail.from_key == me).map(|m| m.0).collect();
        if old.len() >= 7 {
            self.world.mail.remove(old[0]);
        }
        if let Err(e) = self.put_mail(&me, &name, &owner, data) {
            eprintln!("the daily letter could not be left: {e}");
        }
        true
    }
    pub fn mind_day(&mut self) {
        let day = today().0;
        let d = &self.world.day;
        if d.day == day {
            return;
        }
        let owner = self.world.owner.clone().unwrap_or_default();
        if d.day > 0 && !d.off && !d.empty(&owner) {
            self.send_day();
        }
        self.world.day = Day { day, off: self.world.day.off, ..Day::default() };
        // who is here at midnight is here on the new day too
        for id in self.clients.values().filter(|c| c.phone.is_none()).map(|c| c.player.id).collect::<Vec<_>>() {
            self.day_came(id, false);
        }
        self.dirty = true;
    }
    pub fn daily_command(&mut self, id: u32, rest: &str) {
        match rest {
            "on" | "off" => {
                self.world.day.off = rest == "off";
                self.save();
                self.info(id, if rest == "on" { "Each morning there is a letter about the day before, if anything happened." } else { "No more daily letters." });
            }
            "now" => {
                let ok = self.send_day();
                self.info(id, if ok { "A letter about today so far is in your mail." } else { "This world has no owner yet to write to." });
            }
            _ => {
                let owner = self.world.owner.clone().unwrap_or_default();
                for l in self.world.day.text(&self.world.name, &owner).lines().filter(|l| !l.trim().is_empty()).take(40) {
                    self.info(id, l);
                }
                self.info(id, &format!("The daily letter is {}. /daily on, /daily off, or /daily now for one of today so far.", if self.world.day.off { "off" } else { "on" }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_day_in_words() {
        let mut d = Day { day: 20_818, ..Day::default() };
        assert!(d.empty("o"));
        d.came.insert("o".into(), ("Boss#1".into(), false));
        assert!(d.empty("o"));
        d.came.insert("a".into(), ("Ann#2".into(), true));
        d.built.insert("a".into(), ("Ann#2".into(), 12, 1));
        d.wrong.insert("The backup failed".into(), 2);
        let t = d.text("Meadow", "o");
        assert!(!d.empty("o"));
        for w in ["Meadow, Thursday, 31 December", "1 visitor\nAnn#2\nFor the first time: Ann#2", "Ann#2: 12 tiles and 1 piece", "The backup failed (2 times)"] {
            assert!(t.contains(w), "{w} is not in\n{t}");
        }
        assert_eq!(some((0..5).map(|n| n.to_string()).collect(), 3), "0, 1, 2 and 2 more");
    }
}
