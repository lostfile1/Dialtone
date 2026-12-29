//! The weather in one place, from Open-Meteo (open-meteo.com), which asks
//! for no name and no key. Nothing is sent before a place was typed.

use serde_json::Value;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    pub place: String,
    pub now: i32,
    pub code: u32,
    pub day: bool,
    /// today, tomorrow and the day after: the day, what it is like, the
    /// warmest and the coldest
    pub days: Vec<(String, u32, i32, i32)>,
}

pub enum State {
    /// no place yet
    None,
    Asking,
    Known(Weather),
    Failed(String),
}

/// What a number stands for, in a word or two.
pub fn words(code: u32) -> &'static str {
    match code {
        0 => "Clear",
        1 | 2 => "Some cloud",
        3 => "Cloudy",
        45 | 48 => "Fog",
        51..=57 => "Drizzle",
        61..=67 | 80..=82 => "Rain",
        71..=77 | 85 | 86 => "Snow",
        95..=99 => "Thunder",
        _ => "Weather",
    }
}

fn plain(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Sunday is 0.
fn weekday(date: &str) -> Option<usize> {
    let mut p = date.split('-').map(|n| n.parse::<i64>().ok());
    let (y, m, d) = (p.next()??, p.next()??, p.next()??);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(1900..3000).contains(&y) {
        return None;
    }
    let y = if m < 3 { y - 1 } else { y };
    Some(((y + y / 4 - y / 100 + y / 400 + [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4][m as usize - 1] + d) % 7) as usize)
}

pub fn read(place: &str, v: &Value) -> Option<Weather> {
    let c = &v["current"];
    let d = &v["daily"];
    let n = |v: &Value| v.as_f64().filter(|n| n.is_finite()).map(|n| n.round() as i32);
    let days = d["time"].as_array()?.iter().enumerate().take(3).filter_map(|(i, t)| {
        let name = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][weekday(t.as_str()?)?];
        Some((name.to_string(), n(&d["weather_code"][i])? as u32, n(&d["temperature_2m_max"][i])?, n(&d["temperature_2m_min"][i])?))
    }).collect();
    Some(Weather { place: place.into(), now: n(&c["temperature_2m"])?, code: n(&c["weather_code"])? as u32, day: c["is_day"].as_f64() != Some(0.0), days })
}

/// Ask for it. Takes as long as the network does.
pub fn ask(place: &str, fahrenheit: bool) -> Result<Weather, String> {
    let get = |url: String| dtnet::news::fetch(&url).ok_or("no answer from open-meteo.com")?.parse::<Value>().map_err(|_| "an answer that makes no sense");
    let base = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.into());
    let g = get(format!("{}?name={}&count=1", base("DIALTONE_PLACES", "https://geocoding-api.open-meteo.com/v1/search"), plain(place)))?;
    let p = &g["results"][0];
    let (Some(lat), Some(lon)) = (p["latitude"].as_f64(), p["longitude"].as_f64()) else { return Err(format!("no place called {place}")) };
    let name = p["name"].as_str().unwrap_or(place).chars().filter(|c| !c.is_control()).take(40).collect::<String>();
    let unit = if fahrenheit { "&temperature_unit=fahrenheit" } else { "" };
    // a place, not a house: two decimals are about a kilometre
    let v = get(format!("{}?latitude={lat:.2}&longitude={lon:.2}&current=temperature_2m,weather_code,is_day&daily=temperature_2m_max,temperature_2m_min,weather_code&forecast_days=3&timezone=auto{unit}", base("DIALTONE_WEATHER", "https://api.open-meteo.com/v1/forecast")))?;
    read(&name, &v).ok_or("an answer that makes no sense".into())
}

/// When to ask again: every half hour, or in five minutes if it failed.
pub fn due(s: &State, at: Option<Instant>) -> bool {
    let wait = if matches!(s, State::Known(_)) { 1800 } else { 300 };
    !matches!(s, State::Asking) && at.is_none_or(|t| t.elapsed() > Duration::from_secs(wait))
}

/// Fahrenheit is for those whose computer speaks as they do in America.
pub fn fahrenheit() -> bool {
    match dtui::setting("degrees").as_deref() {
        Some("f") => true,
        Some("c") => false,
        _ => ["LC_ALL", "LC_MEASUREMENT", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty())).is_some_and(|l| l.starts_with("en_US")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_answer() {
        let v: Value = serde_json::from_str(r#"{"current":{"time":"2026-12-29T11:00","interval":900,"temperature_2m":-3.6,"weather_code":71,"is_day":1},"daily":{"time":["2026-12-29","2026-12-30","2026-12-31"],"temperature_2m_max":[-1.2,2.5,4],"temperature_2m_min":[-8,-4.4,0],"weather_code":[71,3,0]}}"#).unwrap();
        let w = read("Oslo", &v).unwrap();
        assert_eq!((w.now, words(w.code), w.day), (-4, "Snow", true));
        assert_eq!(w.days[1], ("Wed".into(), 3, 3, -4));
        for bad in ["{}", "[]", r#"{"current":{"temperature_2m":"x"}}"#, r#"{"error":true,"reason":"no"}"#] {
            assert!(read("x", &serde_json::from_str(bad).unwrap()).is_none(), "{bad}");
        }
    }
    #[test]
    fn names() {
        assert_eq!(plain("São Paulo&x=1"), "S%C3%A3o%20Paulo%26x%3D1");
        assert_eq!([weekday("2026-12-29"), weekday("2024-02-29"), weekday("2000-01-01"), weekday("x")], [Some(2), Some(4), Some(6), None]);
    }
}
