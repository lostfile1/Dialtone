//! Calendars: folders of events, each an ordinary iCalendar (.ics) file,
//! so that other programs can read them and `dtsync` can share them.

mod ics;
mod remind;

pub use ics::{parse, write};
pub use remind::{due, Due, Reminded};

pub use jiff;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{ToSpan, Zoned};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum When {
    /// All day, wherever you are.
    Day(Date),
    /// A moment, in the time zone it was made in: what repeats at nine
    /// stays at nine there when the clocks change.
    At(Zoned),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Every {
    Day,
    Week,
    Month,
    Year,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Repeat {
    pub every: Every,
    pub step: u32,
    /// the last moment it may still start, in the event's own time
    pub until: Option<DateTime>,
    pub count: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// the file it is in
    pub path: PathBuf,
    pub uid: String,
    pub title: String,
    pub place: String,
    pub notes: String,
    pub when: When,
    /// in minutes, or in days if it is all day
    pub long: i64,
    pub repeat: Option<Repeat>,
    /// repeats that are left out
    pub skip: Vec<Date>,
    /// minutes from its start (all day: from midnight) to its reminder
    pub remind: Option<i64>,
    /// why it can only be looked at, if so
    pub fixed: Option<&'static str>,
    /// lines from other programs, which are kept as they are
    pub extra: Vec<String>,
}

/// One time that an event happens, as seen from here.
#[derive(Clone, Debug, PartialEq)]
pub struct Occurrence {
    pub all_day: bool,
    pub start: Zoned,
    pub end: Zoned,
}

impl Occurrence {
    /// Does it touch this day? What ends at midnight doesn't touch the next.
    pub fn on(&self, d: Date) -> bool {
        let last = if self.end > self.start { self.end.checked_sub(1.second()).map(|e| e.date()).unwrap_or(d) } else { self.start.date() };
        self.start.date() <= d && d <= last
    }
}

/// The date `k` steps on, or None if there is no such day (31 February).
fn step_on(d: Date, every: Every, k: i64) -> Option<Date> {
    let months = match every {
        Every::Day => return d.checked_add(k.days()).ok(),
        Every::Week => return d.checked_add((k * 7).days()).ok(),
        Every::Month => k,
        Every::Year => k * 12,
    };
    let m = d.year() as i64 * 12 + d.month() as i64 - 1 + months;
    Date::new(i16::try_from(m.div_euclid(12)).ok()?, m.rem_euclid(12) as i8 + 1, d.day()).ok()
}

impl Event {
    pub fn new(when: When) -> Event {
        let id = proto::nonce();
        let long = if matches!(when, When::Day(_)) { 1 } else { 60 };
        Event { path: PathBuf::new(), uid: format!("{}@dialtone", &id[..24]), title: String::new(), place: String::new(), notes: String::new(), when, long, repeat: None, skip: vec![], remind: None, fixed: None, extra: vec![] }
    }
    pub fn all_day(&self) -> bool {
        matches!(self.when, When::Day(_))
    }
    fn first(&self) -> DateTime {
        match &self.when {
            When::Day(d) => d.at(0, 0, 0, 0),
            When::At(z) => z.datetime(),
        }
    }
    fn seen(&self, at: DateTime, tz: &TimeZone) -> Option<Occurrence> {
        let (start, end) = match &self.when {
            When::Day(_) => {
                (at.to_zoned(tz.clone()).ok()?, at.checked_add(self.long.clamp(1, 366).days()).ok()?.to_zoned(tz.clone()).ok()?)
            }
            When::At(z) => {
                let s = at.to_zoned(z.time_zone().clone()).ok()?.with_time_zone(tz.clone());
                let e = s.checked_add(self.long.clamp(0, 31 * 1440).minutes()).ok()?;
                (s, e)
            }
        };
        Some(Occurrence { all_day: self.all_day(), start, end })
    }
    /// All the times it happens that touch these days, in order.
    pub fn between(&self, from: Date, to: Date, tz: &TimeZone) -> Vec<Occurrence> {
        let first = self.first();
        let Some(r) = &self.repeat else {
            return self.seen(first, tz).filter(|o| touches(o, from, to)).into_iter().collect();
        };
        let step = r.step.max(1) as i64;
        // start a little before the first that could matter; but one that
        // comes a set number of times must be counted from the beginning
        let days = days_between(first.date(), from) - 2 - if self.all_day() { self.long.clamp(1, 366) } else { self.long.clamp(0, 31 * 1440) / 1440 };
        let per = match r.every {
            Every::Day => 1,
            Every::Week => 7,
            Every::Month => 31,
            Every::Year => 366,
        };
        let near = if r.count.is_some() { 0 } else { (days / (per * step)).max(0) };
        let (mut out, mut k, mut n) = (vec![], near, 0);
        while out.len() < 500 && k < near + 40_000 {
            let d = step_on(first.date(), r.every, k * step);
            k += 1;
            let Some(d) = d else {
                if k * step > 120_000 {
                    break;
                }
                continue;
            };
            let at = d.to_datetime(first.time());
            n += 1;
            if r.count.is_some_and(|c| n > c) || r.until.is_some_and(|u| at > u) || days_between(to, d) > 2 {
                break;
            }
            if self.skip.contains(&d) {
                continue;
            }
            if let Some(o) = self.seen(at, tz).filter(|o| touches(o, from, to)) {
                out.push(o);
            }
        }
        out
    }
}

fn days_between(a: Date, b: Date) -> i64 {
    a.until(b).map(|s| s.get_days() as i64).unwrap_or(0)
}

fn touches(o: &Occurrence, from: Date, to: Date) -> bool {
    o.start.date() <= to && (o.on(from) || o.start.date() >= from)
}

// ---- calendars ----

#[derive(Clone, Debug, PartialEq)]
pub struct Calendar {
    /// "me", or its cabinet's number
    pub id: String,
    pub name: String,
    pub world: String,
    pub dir: PathBuf,
}

/// Your own calendar, and those you share and keep.
pub fn calendars() -> Vec<Calendar> {
    let mut v = vec![Calendar { id: "me".into(), name: "Just me".into(), world: String::new(), dir: dtnet::home().join("Dialtone").join("Calendar") }];
    v.extend(dtnet::shared::kept().into_iter().filter(|k| k.cal).map(|k| Calendar { id: k.id, name: proto::clean_text(&k.name, 40), world: proto::clean_text(&k.world, 40), dir: k.dir }));
    v
}

/// The events of one calendar, read again only when files change.
#[derive(Default)]
pub struct Book {
    seen: Vec<(PathBuf, u64, std::time::SystemTime)>,
    pub events: Vec<Event>,
    /// files that could not be read
    pub bad: usize,
}

const FILE_MAX: u64 = 256 << 10;

impl Book {
    /// True if something is different.
    pub fn refresh(&mut self, dir: &Path) -> bool {
        let mut now: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("ics")) && !e.file_name().to_string_lossy().starts_with('.')).filter_map(|e| {
            let m = std::fs::symlink_metadata(e.path()).ok().filter(|m| m.is_file() && m.len() <= FILE_MAX)?;
            Some((e.path(), m.len(), m.modified().ok()?))
        }).take(3000).collect();
        now.sort();
        if now == self.seen {
            return false;
        }
        self.events.clear();
        self.bad = 0;
        for (p, _, _) in &now {
            let found = std::fs::read(p).map(|b| parse(&String::from_utf8_lossy(&b), &TimeZone::system())).unwrap_or_default();
            self.bad += found.is_empty() as usize;
            self.events.extend(found.into_iter().map(|e| Event { path: p.clone(), ..e }));
        }
        self.seen = now;
        true
    }
}

/// Write an event down in a calendar: in the file it came from, or in a
/// new one named after it.
pub fn save(dir: &Path, e: &mut Event) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    if e.path.as_os_str().is_empty() {
        let t: String = dtnet::safe_name(&e.title).chars().take(40).collect();
        e.path = dir.join(format!("{} {}.ics", if e.title.trim().is_empty() { "event" } else { t.trim() }, &proto::nonce()[..6]));
    }
    let tmp = e.path.with_file_name(format!(".dt-{}.new", &proto::nonce()[..12]));
    let r = std::fs::write(&tmp, write(e)).and_then(|_| std::fs::rename(&tmp, &e.path));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

// ---- in words ----

pub fn clock(z: &Zoned, h24: bool) -> String {
    let (h, m) = (z.hour(), z.minute());
    if h24 { format!("{h:02}:{m:02}") } else { format!("{}:{m:02} {}", (h + 11) % 12 + 1, if h < 12 { "am" } else { "pm" }) }
}

const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

pub fn weekday(d: Date) -> &'static str {
    DAYS[d.weekday().to_monday_zero_offset() as usize]
}

/// "today", "tomorrow", or "Tue 5 January".
pub fn day_name(d: Date, today: Date) -> String {
    match days_between(today, d) {
        0 => "today".into(),
        1 => "tomorrow".into(),
        -1 => "yesterday".into(),
        _ => format!("{} {} {}{}", &weekday(d)[..3], d.day(), MONTHS[d.month() as usize - 1], if d.year() == today.year() { String::new() } else { format!(" {}", d.year()) }),
    }
}

/// Read a time as people write it: 14:30, 9, 9:15 pm, 930, 2pm.
pub fn read_time(s: &str) -> Option<(i8, i8)> {
    let s = s.trim().to_lowercase().replace(['.', ' '], "");
    let (s, pm) = match (s.strip_suffix("pm"), s.strip_suffix("am")) {
        (Some(r), _) => (r.to_string(), Some(true)),
        (_, Some(r)) => (r.to_string(), Some(false)),
        _ => (s, None),
    };
    let (h, m) = match s.split_once(':') {
        Some((h, m)) if m.len() == 2 => (h.to_string(), m.to_string()),
        Some(_) => return None,
        None if s.len() > 2 => (s.get(..s.len() - 2)?.to_string(), s.get(s.len() - 2..)?.to_string()),
        None => (s, "0".into()),
    };
    let num = |t: &str| t.bytes().all(|b| b.is_ascii_digit()).then(|| t.parse::<i8>().ok()).flatten();
    let (h, m) = (num(&h)?, num(&m)?);
    let h = match pm {
        Some(pm) if (1..=12).contains(&h) => h % 12 + if pm { 12 } else { 0 },
        Some(_) => return None,
        None => h,
    };
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some((h, m))
}

/// Read a date: 2027-01-05, or a day like 5 or 5/1 is refused as unclear.
pub fn read_date(s: &str) -> Option<Date> {
    let p: Vec<&str> = s.trim().split(['-', '/']).collect();
    if p.len() != 3 || p[0].len() != 4 {
        return None;
    }
    Date::new(p[0].parse().ok()?, p[1].parse().ok()?, p[2].parse().ok()?).ok().filter(|d| (1900..3000).contains(&d.year()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    fn ny() -> TimeZone {
        TimeZone::get("America/New_York").unwrap()
    }
    fn rep(every: Every, step: u32) -> Option<Repeat> {
        Some(Repeat { every, step, until: None, count: None })
    }
    fn starts(e: &Event, a: Date, b: Date, tz: &TimeZone) -> Vec<String> {
        e.between(a, b, tz).iter().map(|o| o.start.strftime("%m-%d %H:%M").to_string()).collect()
    }
    #[test]
    fn nine_stays_nine() {
        // weekly at 9 in New York, across both clock changes of 2027
        let mut e = Event::new(When::At(date(2027, 3, 4).at(9, 0, 0, 0).to_zoned(ny()).unwrap()));
        e.repeat = rep(Every::Week, 1);
        assert_eq!(starts(&e, date(2027, 3, 1), date(2027, 3, 31), &ny()), ["03-04 09:00", "03-11 09:00", "03-18 09:00", "03-25 09:00"]);
        // and seen from London it moves for the weeks in between
        let ldn = TimeZone::get("Europe/London").unwrap();
        assert_eq!(starts(&e, date(2027, 3, 1), date(2027, 4, 2), &ldn), ["03-04 14:00", "03-11 14:00", "03-18 13:00", "03-25 13:00", "04-01 14:00"]);
        // years later, without counting there one by one
        assert_eq!(starts(&e, date(2327, 3, 1), date(2327, 3, 7), &ny()).len(), 1);
    }
    #[test]
    fn months_and_years() {
        let mut e = Event::new(When::Day(date(2027, 1, 31)));
        e.repeat = rep(Every::Month, 1);
        assert_eq!(starts(&e, date(2027, 1, 1), date(2027, 6, 30), &ny()), ["01-31 00:00", "03-31 00:00", "05-31 00:00"]);
        let mut e = Event::new(When::Day(date(2024, 2, 29)));
        e.repeat = rep(Every::Year, 1);
        assert_eq!(e.between(date(2025, 1, 1), date(2032, 12, 31), &ny()).len(), 2);
        // every other day, five times, one of them left out
        let mut e = Event::new(When::Day(date(2027, 1, 1)));
        e.repeat = Some(Repeat { count: Some(5), ..rep(Every::Day, 2).unwrap() });
        e.skip = vec![date(2027, 1, 5)];
        assert_eq!(starts(&e, date(2027, 1, 1), date(2027, 2, 1), &ny()), ["01-01 00:00", "01-03 00:00", "01-07 00:00", "01-09 00:00"]);
        e.repeat = Some(Repeat { until: Some(date(2027, 1, 7).at(23, 59, 59, 0)), ..rep(Every::Day, 2).unwrap() });
        assert_eq!(starts(&e, date(2027, 1, 2), date(2027, 2, 1), &ny()), ["01-03 00:00", "01-07 00:00"]);
    }
    #[test]
    fn long_ones_touch_their_days() {
        let mut e = Event::new(When::Day(date(2027, 1, 30)));
        e.long = 4;
        let o = e.between(date(2027, 2, 1), date(2027, 2, 28), &ny());
        assert!(o.len() == 1 && o[0].on(date(2027, 2, 2)) && !o[0].on(date(2027, 2, 3)));
        let mut e = Event::new(When::At(date(2027, 1, 1).at(22, 0, 0, 0).to_zoned(ny()).unwrap()));
        e.long = 120;
        assert!(!e.between(date(2027, 1, 1), date(2027, 1, 1), &ny())[0].on(date(2027, 1, 2)));
        e.long = 0;
        assert!(e.between(date(2027, 1, 1), date(2027, 1, 1), &ny())[0].on(date(2027, 1, 1)));
    }
    #[test]
    fn as_people_write_them() {
        for (s, t) in [("14:30", (14, 30)), ("9", (9, 0)), ("9:15 pm", (21, 15)), ("12am", (0, 0)), ("12 pm", (12, 0)), ("930", (9, 30)), ("2 p.m.", (14, 0)), ("0:05", (0, 5))] {
            assert_eq!(read_time(s), Some(t), "{s}");
        }
        for s in ["", "25", "9:5", "13pm", "9:60", "nine", "-3", "é00", "0pm", "+1"] {
            assert_eq!(read_time(s), None, "{s}");
        }
        assert_eq!(read_date("2027-01-05"), Some(date(2027, 1, 5)));
        assert!(read_date("2027-02-30").is_none() && read_date("5/1/27").is_none());
        assert_eq!(day_name(date(2027, 1, 5), date(2027, 1, 4)), "tomorrow");
        assert_eq!(day_name(date(2027, 1, 5), date(2026, 12, 1)), "Tue 5 January 2027");
    }
}
