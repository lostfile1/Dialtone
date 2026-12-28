//! When to say that something is about to happen.

use crate::*;
use std::collections::BTreeMap;

/// A reminder whose time has come.
#[derive(Debug, PartialEq)]
pub struct Due {
    /// says which reminder it is, so that it is given only once
    pub key: String,
    pub text: String,
}

/// Reminders already given, by key, and when.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Reminded(pub BTreeMap<String, i64>);

fn path() -> PathBuf {
    dtui::config_dir().join("reminded.json")
}

impl Reminded {
    pub fn load() -> Reminded {
        std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    /// Note one down. False if it was given before.
    pub fn first(&mut self, key: &str, now: i64) -> bool {
        self.0.insert(key.into(), now).is_none()
    }
    pub fn save(&mut self, now: i64) {
        // nothing is due for longer than an event of a month lasts
        self.0.retain(|_, t| now - *t < 60 * 86_400);
        let _ = dtnet::write_file(&path(), &serde_json::to_string(self).unwrap_or_default());
    }
}

/// The reminders of these events that should have been given by now, and
/// are still of use: an event added late, or a computer that was off,
/// doesn't make one miss what hasn't started.
pub fn due(events: &[Event], now: &Zoned, h24: bool) -> Vec<Due> {
    let mut out = vec![];
    let (tz, today) = (now.time_zone(), now.date());
    for e in events {
        let Some(m) = e.remind else { continue };
        let (Ok(from), Ok(to)) = (today.checked_sub(2.days()), today.checked_add((2 + m.abs() / 1440).days())) else { continue };
        for o in e.between(from, to, tz) {
            // on the wall clock, so that "at nine" is nine on any day
            let at = if o.all_day { o.start.datetime().checked_add(m.minutes()).ok().and_then(|d| d.to_zoned(tz.clone()).ok()) } else { o.start.checked_add(m.minutes()).ok() };
            let late = if o.all_day { o.start.date().tomorrow().ok().and_then(|d| d.to_zoned(tz.clone()).ok()) } else { o.start.checked_add(10.minutes()).ok() };
            let (Some(at), Some(late)) = (at, late) else { continue };
            // a reminder may be set for after the start
            if *now < at || *now >= late.max(at.saturating_add(10.minutes())) {
                continue;
            }
            let day = day_name(o.start.date(), today);
            let when = if o.all_day {
                day
            } else {
                let mins = (o.start.timestamp().as_second() - now.timestamp().as_second() + 30).div_euclid(60);
                match mins {
                    ..=0 => format!("now ({})", clock(&o.start, h24)),
                    1..=90 => format!("in {mins} minute{} ({})", if mins == 1 { "" } else { "s" }, clock(&o.start, h24)),
                    _ => format!("{day}, {}", clock(&o.start, h24)),
                }
            };
            let place = if e.place.is_empty() { String::new() } else { format!(", {}", proto::clean_text(&e.place, 60)) };
            let title = proto::clean_text(&e.title, 80);
            out.push(Due { key: format!("{}|{}|{m}", e.path.display(), o.start.timestamp().as_second()), text: format!("{}: {when}{place}", if title.is_empty() { "(no title)" } else { &title }) });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    fn at(d: Date, h: i8, m: i8) -> Zoned {
        d.at(h, m, 0, 0).to_zoned(TimeZone::get("America/New_York").unwrap()).unwrap()
    }
    #[test]
    fn at_the_right_time() {
        let d = date(2027, 3, 12);
        let mut e = Event::new(When::At(at(d, 9, 0)));
        (e.title, e.place, e.remind) = ("Dentist".into(), "Main St".into(), Some(-15));
        let e = [e];
        let say = |n: Zoned| due(&e, &n, true).into_iter().map(|d| d.text).collect::<Vec<_>>();
        assert!(say(at(d, 8, 44)).is_empty());
        assert_eq!(say(at(d, 8, 45)), ["Dentist: in 15 minutes (09:00), Main St"]);
        assert_eq!(say(at(d, 8, 59)), ["Dentist: in 1 minute (09:00), Main St"]);
        assert_eq!(say(at(d, 9, 5)), ["Dentist: now (09:00), Main St"]);
        assert!(say(at(d, 9, 10)).is_empty() && say(at(d.yesterday().unwrap(), 8, 50)).is_empty());
        // the same reminder all along
        assert_eq!(due(&e, &at(d, 8, 45), true)[0].key, due(&e, &at(d, 9, 5), false)[0].key);
    }
    #[test]
    fn days_and_repeats() {
        // the day before the clocks change, for a birthday every year
        let mut e = Event::new(When::Day(date(2000, 3, 14)));
        (e.title, e.remind) = ("Birthday".into(), Some(-15 * 60));
        e.repeat = Some(Repeat { every: Every::Year, step: 1, until: None, count: None });
        let mut on_day = e.clone();
        on_day.remind = Some(540);
        assert!(due(&[e.clone()], &at(date(2027, 3, 13), 8, 59), true).is_empty());
        assert_eq!(due(&[e.clone()], &at(date(2027, 3, 13), 9, 0), true)[0].text, "Birthday: tomorrow");
        assert!(due(&[on_day.clone()], &at(date(2027, 3, 14), 8, 59), true).is_empty());
        assert_eq!(due(&[on_day.clone()], &at(date(2027, 3, 14), 9, 0), true)[0].text, "Birthday: today");
        assert!(due(&[on_day], &at(date(2027, 3, 15), 0, 0), true).is_empty());
        assert_ne!(due(&[e.clone()], &at(date(2027, 3, 13), 9, 0), true)[0].key, due(&[e], &at(date(2028, 3, 13), 9, 0), true)[0].key);
    }
}
