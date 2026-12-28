//! The form for making and changing an event.

use super::*;
use dtdates::{read_date, read_time, Every, Repeat};

pub const TITLE: usize = 0;
const CAL: usize = 1;
const DAY: usize = 2;
const TIME: usize = 3;
const LONG: usize = 4;
const REPEAT: usize = 5;
const UNTIL: usize = 6;
const REMIND: usize = 7;
const PLACE: usize = 8;
const NOTES: usize = 9;
const LABELS: [&str; 10] = ["What", "Calendar", "Day", "Time", "Lasts", "Repeats", "Until", "Remind me", "Where", "Notes"];

const REPEATS: [(&str, Option<(Every, u32)>); 6] = [("Never", None), ("Every day", Some((Every::Day, 1))), ("Every week", Some((Every::Week, 1))), ("Every two weeks", Some((Every::Week, 2))), ("Every month", Some((Every::Month, 1))), ("Every year", Some((Every::Year, 1)))];
/// minutes from the start, for events with a time and for whole days
const TIMED: [(&str, Option<i64>); 8] = [("No", None), ("When it starts", Some(0)), ("5 minutes before", Some(-5)), ("15 minutes before", Some(-15)), ("30 minutes before", Some(-30)), ("An hour before", Some(-60)), ("Two hours before", Some(-120)), ("A day before", Some(-1440))];
const WHOLE: [(&str, Option<i64>); 4] = [("No", None), ("At nine that day", Some(540)), ("At nine the day before", Some(540 - 1440)), ("A week before", Some(540 - 7 * 1440))];

pub struct Form {
    /// the event as it was, if it isn't a new one
    pub was: Option<Event>,
    pub cal: String,
    /// the day it was opened on
    pub day: Date,
    text: [String; 10],
    repeat: usize,
    remind: Option<i64>,
    pub at: usize,
    /// what was wrong, and otherwise something worth knowing
    pub said: String,
    note: String,
    pub sure: bool,
    pub warned: bool,
}

fn long_text(e: &Event) -> String {
    match (e.all_day(), e.long) {
        (true, 1) => "1 day".into(),
        (true, n) => format!("{n} days"),
        (false, m) => format!("{}:{:02}", m / 60, m % 60),
    }
}

/// 1:30, 45m, 2h, 3 days, and for whole days also just a number.
fn read_long(s: &str, all_day: bool) -> Option<i64> {
    let s = s.trim().to_lowercase().replace(' ', "");
    if let Some((h, m)) = s.split_once(':') {
        let num = |t: &str| t.bytes().all(|b| b.is_ascii_digit()).then(|| t.parse::<i64>().ok()).flatten();
        return Some(num(h)? * 60 + num(m).filter(|m| *m < 60)?).filter(|m| !all_day && *m <= 31 * 1440);
    }
    let i = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let n: i64 = s[..i].parse().ok().filter(|n| *n <= 100_000)?;
    match (&s[i..], all_day) {
        ("" | "d" | "day" | "days", true) => (1..=366).contains(&n).then_some(n),
        ("m" | "min" | "mins" | "minutes", false) => (n <= 31 * 1440).then_some(n),
        ("h" | "hour" | "hours", false) => (n <= 31 * 24).then_some(n * 60),
        _ => None,
    }
}

impl Form {
    pub fn new(day: Date, cal: &str, h24: bool) -> Form {
        // the next full hour today, or nine in the morning
        let now = Zoned::now();
        let h = if now.date() == day && now.hour() < 23 { now.hour() + 1 } else { 9 };
        let time = day.at(h, 0, 0, 0).to_zoned(now.time_zone().clone()).map(|z| clock(&z, h24)).unwrap_or_default();
        let mut text: [String; 10] = Default::default();
        text[DAY] = day.to_string();
        text[TIME] = time;
        text[LONG] = "1:00".into();
        Form { was: None, cal: cal.into(), day, text, repeat: 0, remind: Some(-15), at: TITLE, said: String::new(), note: String::new(), sure: false, warned: false }
    }
    pub fn edit(e: Event, cal: &str, day: Date, h24: bool) -> Form {
        let mut f = Form::new(day, cal, h24);
        f.text[TITLE] = e.title.clone();
        f.text[PLACE] = e.place.clone();
        f.text[NOTES] = e.notes.clone();
        f.text[LONG] = long_text(&e);
        (f.text[DAY], f.text[TIME]) = match &e.when {
            When::Day(d) => (d.to_string(), String::new()),
            When::At(z) => (z.date().to_string(), clock(z, h24)),
        };
        if let Some(r) = &e.repeat {
            // one past the list: something other than what we offer
            f.repeat = REPEATS.iter().position(|x| x.1 == Some((r.every, r.step))).unwrap_or(REPEATS.len());
            f.text[UNTIL] = r.until.map(|u| u.date().to_string()).unwrap_or_default();
        }
        f.remind = e.remind;
        f.note = match (e.fixed, &e.when) {
            (Some(why), _) => format!("You can only look at this one: {why}."),
            (None, When::At(z)) if z.time_zone() != Zoned::now().time_zone() => format!("Times are as in {}, where it was made.", z.time_zone().iana_name().unwrap_or("another place")),
            _ if e.repeat.is_some() => "What you change here changes every repeat.".into(),
            _ => String::new(),
        };
        f.was = Some(e);
        f
    }
    pub fn fixed(&self) -> bool {
        self.was.as_ref().is_some_and(|w| w.fixed.is_some())
    }
    fn all_day(&self) -> bool {
        self.text[TIME].trim().is_empty()
    }

    /// The event as it is filled in, or the field that's wrong and why.
    pub fn read(&self) -> Result<Event, (usize, String)> {
        let wrong = |f: usize, s: &str| Err((f, s.to_string()));
        if self.fixed() {
            return wrong(self.at, &self.note);
        }
        if self.text[TITLE].trim().is_empty() {
            return wrong(TITLE, "Say what it is.");
        }
        let Some(day) = read_date(&self.text[DAY]) else { return wrong(DAY, "Write the day as year-month-day, such as 2027-01-05.") };
        let when = if self.all_day() {
            When::Day(day)
        } else {
            let Some((h, m)) = read_time(&self.text[TIME]) else { return wrong(TIME, "Write the time as 14:30 or 2:30 pm, or leave it empty for all day.") };
            // it stays in the zone it was made in
            let tz = match self.was.as_ref().map(|w| &w.when) {
                Some(When::At(z)) => z.time_zone().clone(),
                _ => Zoned::now().time_zone().clone(),
            };
            match day.at(h, m, 0, 0).to_zoned(tz) {
                Ok(z) => When::At(z),
                Err(_) => return wrong(TIME, "There is no such time on that day."),
            }
        };
        // a length left over from the other sort of event means its usual one
        let usual = if self.all_day() { 1 } else { 60 };
        let long = match read_long(&self.text[LONG], self.all_day()) {
            Some(n) => n,
            None if self.text[LONG].trim().is_empty() || read_long(&self.text[LONG], !self.all_day()).is_some() => usual,
            None => return wrong(LONG, if self.all_day() { "Write how many days." } else { "Write how long as 1:30, 45m or 2h." }),
        };
        let until = match self.text[UNTIL].trim() {
            "" => None,
            t => match read_date(t).filter(|d| *d >= day) {
                Some(d) => Some(d.at(23, 59, 59, 0)),
                None => return wrong(UNTIL, "Write the last day as year-month-day, after it starts, or leave it empty."),
            },
        };
        let mut e = self.was.clone().unwrap_or_else(|| Event::new(when.clone()));
        let before = e.repeat.take();
        let same = |r: &Repeat| r.until.map(|u| u.date()) == until.map(|u| u.date());
        e.repeat = match REPEATS.get(self.repeat).map(|r| r.1) {
            Some(None) => None,
            // unchanged, so what it says beyond our choices stays
            Some(Some(x)) if before.as_ref().is_some_and(|r| (r.every, r.step) == x && same(r)) => before,
            Some(Some((every, step))) => Some(Repeat { every, step, until, count: None }),
            None => before.map(|r| if same(&r) { r } else { Repeat { until, count: None, ..r } }),
        };
        if e.repeat.is_none() {
            e.skip.clear();
        }
        e.title = self.text[TITLE].trim().into();
        e.place = self.text[PLACE].trim().into();
        e.notes = self.text[NOTES].trim().into();
        (e.when, e.long, e.remind) = (when, long, self.remind);
        // as it will read back, so that comparing works
        Ok(e)
    }

    pub fn next(&mut self, by: i32) {
        loop {
            self.at = (self.at as i32 + by).rem_euclid(LABELS.len() as i32) as usize;
            let skip = (self.at == CAL && self.was.is_some()) || (self.at == UNTIL && self.repeat == 0);
            if !skip {
                return;
            }
        }
    }
    fn choices(&self) -> &'static [(&'static str, Option<i64>)] {
        if self.all_day() { &WHOLE } else { &TIMED }
    }
    fn turn(&mut self, by: i32, cals: &[String]) {
        let step = |i: usize, n: usize| (i as i32 + by).rem_euclid(n as i32) as usize;
        match self.at {
            CAL if self.was.is_none() => {
                let i = cals.iter().position(|c| *c == self.cal).unwrap_or(0);
                self.cal = cals[step(i, cals.len())].clone();
            }
            REPEAT => self.repeat = step(self.repeat.min(REPEATS.len() - 1), REPEATS.len()),
            REMIND => {
                let c = self.choices();
                let i = c.iter().position(|x| x.1 == self.remind).unwrap_or(0);
                self.remind = c[step(i, c.len())].1;
            }
            _ => {}
        }
    }
    pub fn key(&mut self, k: Key, ctrl: bool, cals: &[String]) {
        if self.fixed() {
            return;
        }
        self.sure = false;
        if !self.warned {
            self.said.clear();
        }
        let choice = matches!(self.at, CAL | REPEAT | REMIND);
        match k {
            Key::Left if choice => self.turn(-1, cals),
            Key::Right | Key::Char(' ') if choice => self.turn(1, cals),
            _ if choice => {}
            Key::Char('u') if ctrl => self.text[self.at].clear(),
            Key::Backspace => {
                self.text[self.at].pop();
            }
            Key::Char(c) if !ctrl && self.text[self.at].chars().count() < if self.at == NOTES { 2000 } else { 120 } => self.text[self.at].push(c),
            _ => {}
        }
        // a reminder only makes sense for the sort of event it is
        if self.at == TIME && !self.choices().iter().any(|c| c.1 == self.remind) && self.was.as_ref().is_none_or(|w| w.all_day() != self.all_day()) {
            self.remind = if self.remind.is_some() { self.choices()[if self.all_day() { 1 } else { 3 }].1 } else { None };
        }
    }

    fn shown(&self, i: usize, cals: &[Calendar]) -> String {
        match i {
            CAL => cals.iter().find(|c| c.id == self.cal).map(|c| if c.world.is_empty() { c.name.clone() } else { format!("{}, {}", c.name, c.world) }).unwrap_or_default(),
            REPEAT => REPEATS.get(self.repeat).map_or("In its own way", |r| r.0).into(),
            REMIND => match self.choices().iter().find(|c| c.1 == self.remind) {
                Some(c) => c.0.into(),
                None => {
                    let m = self.remind.unwrap_or(0);
                    format!("{} minutes {}", m.abs(), if m < 0 { "before" } else { "after it starts" })
                }
            },
            _ => self.text[i].replace('\n', " / "),
        }
    }
}

impl App {
    /// Left, top, width, height, height of a line.
    fn form_box(&self) -> (i32, i32, i32, i32, i32) {
        let row = self.ui.ch as i32 + 13;
        let (w, h) = (520.min(self.w - 16), row * 12 + 4 * (self.ui.ch as i32 + 2) + 40);
        ((self.w - w) / 2, ((self.h - h) / 2).max(4), w, h, row)
    }
    fn form_buttons(&self) -> Vec<(&'static str, i32, i32)> {
        let Some(f) = &self.form else { return vec![] };
        let (x, _, w, _, _) = self.form_box();
        let mut v = vec![];
        if !f.fixed() {
            v.push(("Save", x + 12, 80));
        }
        v.push((if f.fixed() { "Close" } else { "Cancel" }, x + 98, 80));
        if let Some(e) = &f.was {
            if e.repeat.is_some() && !f.fixed() {
                v.push(("Leave out this day", x + w - 272, 176));
            }
            if e.fixed != Some("its file holds more than one event") {
                v.push(("Delete", x + w - 90, 78));
            }
        }
        v
    }
    pub fn click_form(&mut self, x: i32, y: i32) {
        let (fx, fy, fw, fh, row) = self.form_box();
        if x < fx || x >= fx + fw || y < fy || y >= fy + fh {
            return;
        }
        if y >= fy + fh - 36 {
            match self.form_buttons().iter().find(|b| x >= b.1 && x < b.1 + b.2).map(|b| b.0) {
                Some("Save") => self.save(),
                Some("Cancel" | "Close") => self.form = None,
                Some("Delete") => self.delete(),
                Some(_) => self.skip(),
                None => {}
            }
            return;
        }
        let cals: Vec<String> = self.cals.iter().map(|c| c.id.clone()).collect();
        let Some(f) = self.form.as_mut().filter(|f| !f.fixed()) else { return };
        let i = ((y - fy - self.ui.ch as i32 - 16).max(0) / row) as usize;
        if i < LABELS.len() && !(i == UNTIL && f.repeat == 0) {
            f.at = i;
            f.turn(1, &cals);
        }
    }

    pub fn draw_form(&self) {
        let Some(f) = &self.form else { return };
        let (ui, b) = (&self.ui, self.buf);
        let (x, y, w, h, row) = self.form_box();
        let (cw, ch) = (ui.cw as i32, ui.ch as i32);
        ui.fill(b, pal::DARK, x + 5, y + 5, w, h);
        ui.bevel(b, x, y, w, h, true, pal::FACE);
        ui.fill(b, ui.theme.title, x + 3, y + 3, w - 6, ch + 8);
        ui.text(b, x + 10, y + 7, pal::WHITE, ui.theme.title, if f.was.is_some() { "Event" } else { "New event" });
        let (lx, fx) = (x + 12, x + 12 + 11 * cw);
        for (i, label) in LABELS.iter().enumerate() {
            let ry = y + ch + 16 + i as i32 * row;
            let still = f.fixed() || (i == CAL && f.was.is_some()) || (i == UNTIL && f.repeat == 0);
            let on = i == f.at && !still;
            let (fw, tall) = (x + w - 12 - fx, if i == NOTES { ch * 3 + 14 } else { ch + 8 });
            let face = if still { pal::FACE } else { pal::WHITE };
            ui.text(b, lx, ry + 4, if on { ui.theme.title } else { pal::BLACK }, pal::FACE, label);
            ui.bevel(b, fx, ry, fw, tall, false, face);
            if on {
                ui.fill(b, ui.theme.accent, fx - 5, ry, 3, tall);
            }
            let choice = matches!(i, CAL | REPEAT | REMIND);
            let mut t = f.shown(i, &self.cals);
            if on && !choice {
                t.push('_');
            }
            let cols = ((fw - 16) / cw).max(4) as usize;
            if i == NOTES {
                let lines = dtui::wrap(&if on { format!("{}_", f.text[NOTES]) } else { f.text[NOTES].clone() }, cols);
                for (k, l) in lines.iter().skip(if on { lines.len().saturating_sub(3) } else { 0 }).take(3).enumerate() {
                    ui.text(b, fx + 8, ry + 5 + k as i32 * (ch + 1), pal::BLACK, face, l);
                }
                continue;
            }
            // the end of what is being typed has to be in sight
            let n = t.chars().count();
            let t: String = t.chars().skip(if on { n.saturating_sub(cols) } else { 0 }).take(cols).collect();
            ui.text(b, fx + 8, ry + 4, if still { pal::SHADE } else { pal::BLACK }, face, &t);
            let hint = match i {
                TIME if f.all_day() && !on => "all day",
                TIME if on => "empty: all day",
                UNTIL if f.repeat > 0 && f.text[UNTIL].is_empty() => "empty: for ever",
                _ if choice && !still => "< >",
                _ => "",
            };
            ui.text(b, fx + fw - 8 - ui.text_w(hint), ry + 4, pal::SHADE, face, hint);
        }
        let sy = y + h - 36 - 2 * (ch + 1) - 6;
        let said = if !f.said.is_empty() { &f.said } else if !f.note.is_empty() { &f.note } else { "Tab: next   Left and Right: choose   Enter: save   Esc: cancel" };
        for (k, l) in dtui::wrap(said, ((w - 24) / cw) as usize).iter().take(2).enumerate() {
            ui.text(b, lx, sy + k as i32 * (ch + 1), if f.said.is_empty() { pal::SHADE } else { pal::HOT }, pal::FACE, l);
        }
        for (label, bx, bw) in self.form_buttons() {
            ui.button(b, bx, y + h - 32, bw, 24, label, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dtdates::jiff::civil::date;
    #[test]
    fn filling_it_in() {
        let mut f = Form::new(date(2027, 1, 5), "me", true);
        assert_eq!(f.read().unwrap_err().0, TITLE);
        f.text[TITLE] = " Lunch ".into();
        f.text[TIME] = "12:30".into();
        let e = f.read().unwrap();
        assert!(e.title == "Lunch" && e.long == 60 && e.remind == Some(-15) && !e.all_day());
        // emptying the time makes it a whole day, with a reminder to suit
        f.at = TIME;
        f.key(Key::Char('u'), true, &[]);
        let e = f.read().unwrap();
        assert!(e.all_day() && e.long == 1 && e.remind == Some(540));
        for (at, bad) in [(DAY, "5 May"), (TIME, "noonish"), (LONG, "a while")] {
            let mut g = Form { was: None, cal: "me".into(), text: f.text.clone(), ..Form::new(date(2027, 1, 5), "me", true) };
            g.text[at] = bad.into();
            assert_eq!(g.read().unwrap_err().0, at);
        }
    }
    #[test]
    fn changing_keeps_the_rest() {
        let t = "BEGIN:VEVENT\nUID:x\nSUMMARY:Class\nDTSTART;TZID=Europe/Paris:20270105T100000\nDTEND;TZID=Europe/Paris:20270105T113000\nRRULE:FREQ=WEEKLY;INTERVAL=3;COUNT=4\nEXDATE;TZID=Europe/Paris:20270126T100000\nCOLOR:red\nBEGIN:VALARM\nTRIGGER:-PT7M\nEND:VALARM\nEND:VEVENT";
        let e = dtdates::parse(t, Zoned::now().time_zone()).remove(0);
        let mut f = Form::edit(e.clone(), "me", date(2027, 1, 5), false);
        assert_eq!(f.read().unwrap(), e);
        assert_eq!((f.shown(LONG, &[]), f.shown(REPEAT, &[]), f.shown(REMIND, &[])), ("1:30".into(), "In its own way".into(), "7 minutes before".into()));
        f.text[TITLE] = "Klasse".into();
        assert_eq!(f.read().unwrap(), Event { title: "Klasse".into(), ..e });
        f.at = REPEAT;
        f.key(Key::Right, false, &[]);
        assert!(f.read().unwrap().repeat.is_none());
    }
    #[test]
    fn lengths() {
        for (s, d, n) in [("1:30", false, 90), ("45m", false, 45), ("2 hours", false, 120), ("0:00", false, 0), ("3", true, 3), ("2 days", true, 2)] {
            assert_eq!(read_long(s, d), Some(n), "{s}");
        }
        for (s, d) in [("3", false), ("1:75", false), ("", true), ("0", true), ("1:30", true), ("-1", true), ("999999999999999999999h", false)] {
            assert_eq!(read_long(s, d), None, "{s}");
        }
    }
}
