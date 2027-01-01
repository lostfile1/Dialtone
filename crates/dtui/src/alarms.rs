//! Alarms and timers, kept in a file that the clock program writes and the
//! desktop reads to ring them.

use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Alarm {
    pub h: u32,
    pub m: u32,
    pub on: bool,
}
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Rings {
    pub alarms: Vec<Alarm>,
    /// when each timer is over, in seconds since 1970, and for how many minutes it was set
    pub timers: Vec<(u64, u32)>,
}
pub const ALARMS_MAX: usize = 6;
pub const TIMERS_MAX: usize = 6;

fn file() -> PathBuf {
    crate::config_dir().join("alarms")
}
pub fn parse(t: &str) -> Rings {
    let mut r = Rings::default();
    for l in t.lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        let n = |i: usize| f.get(i).and_then(|v| v.parse::<u64>().ok());
        match (f.first().copied(), n(1), n(2), n(3)) {
            (Some("a"), Some(h), Some(m), Some(on)) if h < 24 && m < 60 && r.alarms.len() < ALARMS_MAX => r.alarms.push(Alarm { h: h as u32, m: m as u32, on: on == 1 }),
            (Some("t"), Some(end), Some(mins), _) if r.timers.len() < TIMERS_MAX => r.timers.push((end, mins.min(6000) as u32)),
            _ => {}
        }
    }
    r
}
impl Rings {
    pub fn text(&self) -> String {
        self.alarms.iter().map(|a| format!("a {} {} {}\n", a.h, a.m, a.on as u8)).chain(self.timers.iter().map(|t| format!("t {} {}\n", t.0, t.1))).collect()
    }
    pub fn load() -> Rings {
        parse(&std::fs::read_to_string(file()).unwrap_or_default())
    }
    pub fn save(&self) {
        let (p, tmp) = (file(), file().with_extension("new"));
        if std::fs::write(&tmp, self.text()).is_ok() {
            let _ = std::fs::rename(tmp, p);
        }
    }
    /// What rings now: the alarms of this minute, and the timers that are over,
    /// which are taken off. `rang` is the minute alarms last rang in.
    pub fn due(&mut self, now: u64, (h, m): (u32, u32), rang: &mut Option<(u32, u32)>) -> Vec<String> {
        let mut v = vec![];
        if *rang != Some((h, m)) {
            for a in self.alarms.iter().filter(|a| a.on && (a.h, a.m) == (h, m)) {
                v.push(format!("Alarm: it is {:02}:{:02}", a.h, a.m));
                *rang = Some((h, m));
            }
        }
        let n = self.timers.len();
        for t in self.timers.iter().filter(|t| t.0 <= now) {
            v.push(format!("Timer: {} {} are over", t.1, if t.1 == 1 { "minute" } else { "minutes" }));
        }
        self.timers.retain(|t| t.0 > now);
        if self.timers.len() != n {
            self.save();
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rings_once() {
        let mut r = parse("a 7 30 1\na 7 30 0\na 25 0 1\nt 100 5\nt 900 1\nnonsense\n");
        assert_eq!((r.alarms.len(), r.timers.len()), (2, 2));
        assert_eq!(parse(&r.text()), r);
        let mut rang = None;
        assert_eq!(r.due(50, (7, 29), &mut rang), Vec::<String>::new());
        assert_eq!(r.due(60, (7, 30), &mut rang), ["Alarm: it is 07:30"]);
        // not again in the same minute; the timer when its time has come, and then it is gone
        assert_eq!(r.due(100, (7, 30), &mut rang), ["Timer: 5 minutes are over"]);
        assert_eq!((r.due(101, (7, 30), &mut rang).len(), r.timers.len()), (0, 1));
    }
}
