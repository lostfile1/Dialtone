//! Reading and writing iCalendar files (RFC 5545), as much of it as people
//! use. What we don't understand is shown as well as we can, and never
//! written back wrongly: such events can only be looked at.

use crate::*;
use jiff::civil::Time;
use jiff::Timestamp;

/// Name, parameters (upper case names), value.
type Line = (String, Vec<(String, String)>, String);

fn split(l: &str) -> Option<Line> {
    // a colon inside quotes is part of a parameter
    let mut quoted = false;
    let at = l.char_indices().find(|(_, c)| {
        quoted ^= *c == '"';
        *c == ':' && !quoted
    })?.0;
    let (head, value) = (&l[..at], &l[at + 1..]);
    let mut parts = head.split(';');
    let name = parts.next()?.trim().to_uppercase();
    let params = parts.filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_uppercase(), v.trim_matches('"').to_string())).collect();
    Some((name, params, value.to_string()))
}

fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut c = s.chars();
    while let Some(ch) = c.next() {
        match ch {
            '\\' => match c.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(x) => out.push(x),
                None => {}
            },
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

fn escaped(s: &str) -> String {
    s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace('\r', "").replace('\n', "\\n")
}

fn read_day(s: &str) -> Option<Date> {
    let s = s.get(..8).filter(|s| s.bytes().all(|b| b.is_ascii_digit()))?;
    Date::new(s[..4].parse().ok()?, s[4..6].parse().ok()?, s[6..].parse().ok()?).ok()
}

fn read_moment(s: &str) -> Option<DateTime> {
    let t = s.get(8..15).filter(|t| t.starts_with('T') && t[1..].bytes().all(|b| b.is_ascii_digit()))?;
    let (h, m, sec): (i8, i8, i8) = (t[1..3].parse().ok()?, t[3..5].parse().ok()?, t[5..].parse().ok()?);
    Some(read_day(s)?.to_datetime(Time::new(h, m, sec.min(59), 0).ok()?))
}

/// A date or moment, and whether its time zone was one we don't know.
fn read_when(params: &[(String, String)], v: &str, here: &TimeZone) -> Option<(When, bool)> {
    let v = v.trim();
    if v.len() == 8 {
        return Some((When::Day(read_day(v)?), false));
    }
    let at = read_moment(v)?;
    if v.ends_with('Z') {
        let z = at.to_zoned(TimeZone::UTC).ok()?;
        return Some((When::At(z.with_time_zone(here.clone())), false));
    }
    let tz = params.iter().find(|p| p.0 == "TZID").map(|p| p.1.trim_start_matches('/'));
    match tz.map(TimeZone::get) {
        Some(Ok(tz)) => Some((When::At(at.to_zoned(tz).ok()?), false)),
        Some(Err(_)) => Some((When::At(at.to_zoned(here.clone()).ok()?), true)),
        None => Some((When::At(at.to_zoned(here.clone()).ok()?), false)),
    }
}

/// A length such as -PT1H30M or P2D, in minutes.
fn read_length(s: &str) -> Option<i64> {
    let s = s.trim();
    let (sign, s) = match s.strip_prefix('-') {
        Some(r) => (-1, r),
        None => (1, s.strip_prefix('+').unwrap_or(s)),
    };
    let (mut secs, mut n) = (0i64, None::<i64>);
    for c in s.strip_prefix('P')?.chars() {
        if let Some(d) = c.to_digit(10) {
            n = Some(n.unwrap_or(0).checked_mul(10)?.checked_add(d as i64)?).filter(|n| *n < 1_000_000_000);
            n?;
            continue;
        }
        let per = match c {
            'T' => continue,
            'W' => 7 * 86_400,
            'D' => 86_400,
            'H' => 3600,
            'M' => 60,
            'S' => 1,
            _ => return None,
        };
        secs = secs.checked_add(n.take()?.checked_mul(per)?)?;
    }
    Some(sign * secs / 60)
}

/// None if it asks for something we can't do.
fn read_rule(v: &str, when: &When) -> Option<Repeat> {
    let mut r = Repeat { every: Every::Day, step: 1, until: None, count: None };
    let mut freq = false;
    for p in v.trim().split(';').filter(|p| !p.is_empty()) {
        let (k, v) = p.split_once('=')?;
        let day = match when {
            When::Day(d) => *d,
            When::At(z) => z.date(),
        };
        match k.to_uppercase().as_str() {
            "FREQ" => {
                r.every = match v.to_uppercase().as_str() {
                    "DAILY" => Every::Day,
                    "WEEKLY" => Every::Week,
                    "MONTHLY" => Every::Month,
                    "YEARLY" => Every::Year,
                    _ => return None,
                };
                freq = true;
            }
            "INTERVAL" => r.step = v.parse().ok().filter(|n| (1..=1000).contains(n))?,
            "COUNT" => r.count = Some(v.parse().ok().filter(|n| (1..=5000).contains(n))?),
            "UNTIL" => {
                r.until = Some(match (read_moment(v), when) {
                    (Some(u), When::At(z)) if v.ends_with('Z') => u.to_zoned(TimeZone::UTC).ok()?.with_time_zone(z.time_zone().clone()).datetime(),
                    (Some(u), _) => u,
                    (None, _) => read_day(v)?.at(23, 59, 59, 0),
                })
            }
            "WKST" => {}
            // only when it says what the start says already
            "BYDAY" if v.eq_ignore_ascii_case(&weekday(day)[..2]) && r.every == Every::Week => {}
            "BYMONTHDAY" if v.parse() == Ok(day.day()) && r.every == Every::Month => {}
            _ => return None,
        }
    }
    freq.then_some(r)
}

/// All the events in a file. `here` is for times that name no zone.
pub fn parse(text: &str, here: &TimeZone) -> Vec<Event> {
    let mut lines: Vec<String> = vec![];
    for l in text.trim_start_matches('\u{feff}').split('\n').map(|l| l.trim_end_matches('\r')) {
        match (l.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(more), Some(last)) => last.push_str(more),
            _ => lines.push(l.to_string()),
        }
    }
    let mut out: Vec<Event> = vec![];
    let mut cur: Option<Vec<String>> = None;
    for l in lines {
        let up = l.trim().to_uppercase();
        if up == "BEGIN:VEVENT" {
            cur = Some(vec![]);
        } else if up == "END:VEVENT" {
            out.extend(cur.take().and_then(|c| read_event(&c, here)));
        } else if let Some(c) = &mut cur {
            c.push(l);
        }
        if out.len() >= 1000 {
            break;
        }
    }
    if out.len() > 1 {
        for e in &mut out {
            e.fixed = Some("its file holds more than one event");
        }
    }
    out
}

fn read_event(lines: &[String], here: &TimeZone) -> Option<Event> {
    let mut e = Event::new(When::Day(Date::constant(2000, 1, 1)));
    e.uid.clear();
    let (mut start, mut end, mut length, mut rule) = (None, None, None, None);
    let (mut inside, mut alarms) = (0, 0);
    for l in lines {
        let Some((name, params, v)) = split(l) else { continue };
        match name.as_str() {
            "BEGIN" => {
                inside += 1;
                if v.trim().eq_ignore_ascii_case("VALARM") { alarms += 1 } else { e.fixed = Some("another program made it, with parts we don't know") }
            }
            "END" => inside -= 1,
            "TRIGGER" if inside == 1 => {
                let odd = params.iter().any(|p| (p.0 == "RELATED" && !p.1.eq_ignore_ascii_case("START")) || p.0 == "VALUE" && p.1.eq_ignore_ascii_case("DATE-TIME"));
                match read_length(&v).filter(|n| !odd && n.abs() <= 28 * 1440) {
                    Some(n) if alarms == 1 => e.remind = Some(n),
                    _ => e.fixed = Some("another program set its reminders"),
                }
            }
            _ if inside > 0 => {}
            "UID" => e.uid = v.trim().chars().take(200).collect(),
            "SUMMARY" => e.title = plain(&v).replace('\n', " ").chars().take(200).collect(),
            "LOCATION" => e.place = plain(&v).replace('\n', " ").chars().take(200).collect(),
            "DESCRIPTION" => e.notes = plain(&v).chars().take(4000).collect(),
            "DTSTART" => start = read_when(&params, &v, here),
            "DTEND" => end = read_when(&params, &v, here),
            "DURATION" => length = read_length(&v),
            "RRULE" if rule.is_none() => rule = Some(v),
            "EXDATE" => {
                for x in v.split(',') {
                    match (read_when(&params, x, here), &start) {
                        (Some((When::Day(d), _)), _) => e.skip.push(d),
                        (Some((When::At(z), _)), Some((When::At(s), _))) => e.skip.push(z.with_time_zone(s.time_zone().clone()).date()),
                        (Some((When::At(z), _)), _) => e.skip.push(z.date()),
                        _ => {}
                    }
                }
            }
            "RDATE" | "RRULE" | "EXRULE" | "RECURRENCE-ID" => e.fixed = Some("it repeats in a way we don't know"),
            "DTSTAMP" => {}
            _ => {
                if e.extra.len() < 100 {
                    e.extra.push(l.clone());
                }
            }
        }
    }
    let (when, strange) = start?;
    if strange {
        e.fixed = Some("its time zone is one we don't know, so its time may be off");
    }
    e.long = match (&when, end, length) {
        (When::Day(a), Some((When::Day(b), _)), _) => days_between(*a, b).clamp(1, 366),
        (When::At(a), Some((When::At(b), _)), _) => ((b.timestamp().as_second() - a.timestamp().as_second()) / 60).clamp(0, 31 * 1440),
        (When::Day(_), _, Some(m)) => (m / 1440).clamp(1, 366),
        (When::At(_), _, Some(m)) => m.clamp(0, 31 * 1440),
        (When::Day(_), ..) => 1,
        (When::At(_), ..) => 0,
    };
    if let Some(r) = rule {
        e.repeat = read_rule(&r, &when);
        if e.repeat.is_none() {
            e.fixed = Some("it repeats in a way we don't know, so only its first time is shown");
        }
    }
    e.when = when;
    e.skip.truncate(500);
    if e.uid.is_empty() {
        e.uid = format!("{}@dialtone", &proto::sha256_hex(lines.join("\n").as_bytes())[..24]);
    }
    Some(e)
}

/// Lines are at most 75 bytes; what goes on starts with a space.
fn fold(out: &mut String, l: &str) {
    let mut n = 0;
    for c in l.chars() {
        if n + c.len_utf8() > 74 {
            out.push_str("\r\n ");
            n = 1;
        }
        out.push(c);
        n += c.len_utf8();
    }
    out.push_str("\r\n");
}

fn utc(z: &Zoned) -> String {
    z.with_time_zone(TimeZone::UTC).strftime("%Y%m%dT%H%M%SZ").to_string()
}

fn length(minutes: i64) -> String {
    format!("{}PT{}M", if minutes < 0 { "-" } else { "" }, minutes.abs())
}

pub fn write(e: &Event) -> String {
    let mut l: Vec<String> = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//Dialtone//Calendar//EN", "BEGIN:VEVENT"].map(String::from).into();
    l.push(format!("UID:{}", e.uid));
    l.push(format!("DTSTAMP:{}", utc(&Timestamp::now().to_zoned(TimeZone::UTC))));
    // a zone with no name can't be written down; the moment itself can
    let zone = |z: &Zoned| z.time_zone().iana_name().filter(|n| *n != "UTC").map(String::from);
    let stamp = |name: &str, z: &Zoned| match zone(z) {
        Some(n) => format!("{name};TZID={n}:{}", z.strftime("%Y%m%dT%H%M%S")),
        None => format!("{name}:{}", utc(z)),
    };
    match &e.when {
        When::Day(d) => {
            l.push(format!("DTSTART;VALUE=DATE:{}", d.strftime("%Y%m%d")));
            l.push(format!("DTEND;VALUE=DATE:{}", d.saturating_add(e.long.max(1).days()).strftime("%Y%m%d")));
        }
        When::At(z) => {
            l.push(stamp("DTSTART", z));
            l.push(stamp("DTEND", &z.saturating_add(e.long.max(0).minutes())));
        }
    }
    if let Some(r) = &e.repeat {
        let f = match r.every {
            Every::Day => "DAILY",
            Every::Week => "WEEKLY",
            Every::Month => "MONTHLY",
            Every::Year => "YEARLY",
        };
        let mut s = format!("RRULE:FREQ={f}");
        if r.step > 1 {
            s += &format!(";INTERVAL={}", r.step);
        }
        if let Some(c) = r.count {
            s += &format!(";COUNT={c}");
        } else if let Some(u) = r.until {
            s += &match &e.when {
                When::Day(_) => format!(";UNTIL={}", u.date().strftime("%Y%m%d")),
                When::At(z) => u.to_zoned(z.time_zone().clone()).map(|u| format!(";UNTIL={}", utc(&u))).unwrap_or_default(),
            };
        }
        l.push(s);
    }
    for d in &e.skip {
        l.push(match &e.when {
            When::Day(_) => format!("EXDATE;VALUE=DATE:{}", d.strftime("%Y%m%d")),
            When::At(z) => d.to_datetime(z.time()).to_zoned(z.time_zone().clone()).map(|x| stamp("EXDATE", &x)).unwrap_or_default(),
        });
    }
    l.push(format!("SUMMARY:{}", escaped(&e.title)));
    if !e.place.is_empty() {
        l.push(format!("LOCATION:{}", escaped(&e.place)));
    }
    if !e.notes.is_empty() {
        l.push(format!("DESCRIPTION:{}", escaped(&e.notes)));
    }
    l.extend(e.extra.iter().cloned());
    if let Some(m) = e.remind {
        l.extend(["BEGIN:VALARM".into(), "ACTION:DISPLAY".into(), format!("DESCRIPTION:{}", escaped(&e.title)), format!("TRIGGER:{}", length(m)), "END:VALARM".into()]);
    }
    l.extend(["END:VEVENT".into(), "END:VCALENDAR".into()]);
    let mut out = String::new();
    for x in l.iter().filter(|x| !x.is_empty()) {
        fold(&mut out, x);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    fn ny() -> TimeZone {
        TimeZone::get("America/New_York").unwrap()
    }
    #[test]
    fn there_and_back() {
        let mut e = Event::new(When::At(date(2027, 3, 4).at(9, 30, 0, 0).to_zoned(ny()).unwrap()));
        e.title = "Lunch, with; back\\slash and a long name that has to be folded because it goes on – für alle".into();
        e.place = "Café 9".into();
        e.notes = "one\ntwo\n\nEND:VEVENT".into();
        e.long = 95;
        e.remind = Some(-15);
        e.repeat = Some(Repeat { every: Every::Week, step: 2, until: Some(date(2027, 6, 1).at(23, 59, 59, 0)), count: None });
        e.skip = vec![date(2027, 3, 18)];
        e.extra = vec!["X-THING;A=\"b:c\":1".into(), "CATEGORIES:WORK".into()];
        let text = write(&e);
        assert!(text.split("\r\n").all(|l| l.len() <= 75), "{text}");
        assert_eq!(parse(&text, &TimeZone::UTC), [e.clone()]);
        e.when = When::Day(date(2027, 12, 31));
        (e.long, e.remind) = (3, Some(540));
        assert_eq!(parse(&write(&e), &ny()), [e]);
    }
    #[test]
    fn from_other_programs() {
        let t = "BEGIN:VCALENDAR\nBEGIN:VTIMEZONE\nTZID:Europe/Paris\nBEGIN:STANDARD\nDTSTART:19701025T030000\nEND:STANDARD\nEND:VTIMEZONE\nBEGIN:VEVENT\nSUMMARY:Stand\n -up\nDTSTART;TZID=\"Europe/Paris\":20270105T100000\nDURATION:PT45M\nRRULE:FREQ=WEEKLY;BYDAY=TU;WKST=MO\nEND:VEVENT\nEND:VCALENDAR";
        let e = &parse(t, &ny())[0];
        assert_eq!((e.title.as_str(), e.long, e.fixed), ("Stand-up", 45, None));
        assert_eq!(e.between(date(2027, 1, 12), date(2027, 1, 12), &ny())[0].start.hour(), 4);
        // UTC times are seen in our own zone
        let e = &parse("BEGIN:VEVENT\nDTSTART:20270105T170000Z\nEND:VEVENT", &ny())[0];
        assert!(matches!(&e.when, When::At(z) if z.hour() == 12));
        // what we can't do is shown, but not offered for change
        for l in ["RRULE:FREQ=MONTHLY;BYDAY=1MO", "RRULE:FREQ=WEEKLY;BYDAY=MO,WE", "RDATE:20270107T100000", "RRULE:FREQ=SECONDLY"] {
            let e = &parse(&format!("BEGIN:VEVENT\nDTSTART:20270105T100000\n{l}\nEND:VEVENT"), &ny())[0];
            assert!(e.fixed.is_some() && e.between(date(2027, 1, 1), date(2027, 12, 1), &ny()).len() == 1, "{l}");
        }
        assert!(parse("BEGIN:VEVENT\nDTSTART;TZID=Moon:20270105T100000\nEND:VEVENT", &ny())[0].fixed.is_some());
    }
    #[test]
    fn rubbish_does_no_harm() {
        for t in ["", "BEGIN:VEVENT", "BEGIN:VEVENT\nEND:VEVENT", "BEGIN:VEVENT\nDTSTART:99999999T999999\nEND:VEVENT", "BEGIN:VEVENT\nDTSTART:2027é105\nEND:VEVENT", "BEGIN:VEVENT\nDTSTART:\nEND:VEVENT", " \n \n"] {
            assert!(parse(t, &ny()).is_empty(), "{t}");
        }
        // far out numbers neither overflow nor take for ever
        for l in ["DTEND:99991231T235959Z", "DURATION:P999999999999999999W", "DURATION:P99999999W", "RRULE:FREQ=DAILY;INTERVAL=0", "RRULE:FREQ=YEARLY;INTERVAL=1000", "RRULE:FREQ=DAILY;COUNT=4000000000", "RRULE:FREQ=DAILY;UNTIL=00010101", "BEGIN:VALARM\nTRIGGER:-P9999999999D\nEND:VALARM"] {
            for start in ["DTSTART:99991231T235959", "DTSTART:00010101T000000Z", "DTSTART;VALUE=DATE:20270229", "DTSTART;VALUE=DATE:20240229"] {
                for e in parse(&format!("BEGIN:VEVENT\n{start}\n{l}\nEND:VEVENT"), &ny()) {
                    let t = std::time::Instant::now();
                    let _ = (e.between(date(2027, 1, 1), date(2027, 2, 10), &ny()), e.between(date(9999, 12, 1), date(9999, 12, 31), &ny()), write(&e));
                    assert!(t.elapsed().as_millis() < 300, "{start} {l}");
                }
            }
        }
    }
}
