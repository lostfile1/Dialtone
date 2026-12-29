//! Tray icons in the way that newer programs have them: each is an object
//! on the bus with a picture and a menu, and we are both the list of them
//! and the one who shows it.

use dtbus::{s, strings, var, Bus, Kind, Msg, V};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";
const MOST: usize = 24;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Item {
    /// whose it is, and where there
    pub who: String,
    pub at: String,
    pub title: String,
    pub icon: String,
    /// a folder of its own to look for it in
    pub dir: String,
    pub image: Option<(usize, usize, Vec<u32>)>,
    pub menu: String,
    pub only_menu: bool,
    pub hidden: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Row {
    Line,
    Entry { id: i32, label: String, on: bool, tick: Option<bool>, more: bool },
}

pub enum Ask {
    /// which one, which button, where on the screen
    Press(Item, u8, i32, i32),
    Menu(Item, i32),
    Pick(Item, i32),
}
pub enum Told {
    Items(Vec<Item>),
    /// the menu of one, and which part of it
    Menu(Item, i32, Vec<Row>),
}

/// The picture nearest to what we draw, of those it offers.
fn best(v: &V) -> Option<(usize, usize, Vec<u32>)> {
    let ok = |i: &V| {
        let i = i.items();
        let n = |k: usize| i.get(k)?.int().and_then(|n| usize::try_from(n).ok()).filter(|n| (1..=512).contains(n));
        let (w, h) = (n(0)?, n(1)?);
        let b = i.get(2)?.bytes().filter(|b| b.len() >= w * h * 4)?;
        Some((w, h, b.chunks_exact(4).take(w * h).map(|p| u32::from_be_bytes([p[0], p[1], p[2], p[3]])).collect()))
    };
    v.items().iter().filter_map(ok).min_by_key(|(w, _, _): &(usize, usize, Vec<u32>)| if *w >= 32 { *w } else { 1000 - w })
}

fn fetch(b: &mut Bus, who: &str, at: &str) -> Option<Item> {
    let p = b.props(who, at, ITEM)?;
    let t = |k: &str| p.get(k).map(V::text).unwrap_or_default();
    let calls = t("Status") == "NeedsAttention";
    let pick = |a: &str, z: &str| if calls && !t(a).is_empty() { t(a) } else { t(z) };
    let image = ["AttentionIconPixmap", "IconPixmap"].iter().filter(|k| calls || **k == "IconPixmap").find_map(|k| best(p.get(k)?));
    Some(Item {
        who: who.into(),
        at: at.into(),
        title: [t("Title"), t("Id")].into_iter().find(|t| !t.is_empty()).unwrap_or_default().chars().filter(|c| !c.is_control()).take(80).collect(),
        icon: pick("AttentionIconName", "IconName"),
        dir: t("IconThemePath"),
        image,
        menu: Some(t("Menu")).filter(|m| m.len() > 1 && m != "/NO_DBUSMENU").unwrap_or_default(),
        only_menu: p.get("ItemIsMenu").and_then(V::bool) == Some(true),
        hidden: t("Status") == "Passive",
    })
}

/// One level of a menu: `(id, properties, what is in it)`.
fn rows(layout: &V) -> Vec<Row> {
    let of = layout.items();
    of.get(2).map_or(&[][..], V::items).iter().filter_map(|c| {
        let i = c.open().items();
        let (id, p) = (i.first()?.int()? as i32, i.get(1)?);
        if p.get("visible").and_then(V::bool) == Some(false) {
            return None;
        }
        if p.get("type").and_then(V::str) == Some("separator") {
            return Some(Row::Line);
        }
        // one low line marks a letter, two are one
        let label = p.get("label").map(V::text).unwrap_or_default().replace("__", "\u{1}").replace('_', "").replace('\u{1}', "_");
        let tick = p.get("toggle-type").and_then(V::str).filter(|t| !t.is_empty()).map(|_| p.get("toggle-state").and_then(V::int) == Some(1));
        Some(Row::Entry { id, label: label.chars().filter(|c| !c.is_control()).take(80).collect(), on: p.get("enabled").and_then(V::bool) != Some(false), tick, more: p.get("children-display").and_then(V::str) == Some("submenu") })
    }).take(60).collect()
}

struct Tray {
    b: Bus,
    items: Vec<Item>,
}
impl Tray {
    fn add(&mut self, name: &str, sender: &str) {
        // some give a place on their own connection, some a name
        let (who, at) = if name.starts_with('/') { (sender.to_string(), name.to_string()) } else { (name.to_string(), "/StatusNotifierItem".to_string()) };
        // by the name that lasts as long as the program does
        let who = if who.starts_with(':') { who } else { self.b.owner(&who).unwrap_or(who) };
        if self.items.len() >= MOST || self.items.iter().any(|i| i.who == who && i.at == at) {
            return;
        }
        let i = fetch(&mut self.b, &who, &at).unwrap_or(Item { who: who.clone(), at: at.clone(), hidden: true, ..Item::default() });
        self.items.push(i);
        self.b.signal("/StatusNotifierWatcher", WATCHER, "StatusNotifierItemRegistered", vec![s(format!("{who}{at}"))]);
    }
    fn answer(&mut self, m: &Msg) {
        let list = |t: &Tray| strings(&t.items.iter().map(|i| format!("{}{}", i.who, i.at)).collect::<Vec<_>>().iter().map(String::as_str).collect::<Vec<_>>());
        if m.is(WATCHER, "RegisterStatusNotifierItem") {
            self.b.reply(m, vec![]);
            let name = m.arg(0).text();
            self.add(&name, &m.sender);
        } else if m.is(WATCHER, "RegisterStatusNotifierHost") {
            self.b.reply(m, vec![]);
        } else if m.is(dtbus::PROPS, "Get") {
            let v = match m.arg(1).str() {
                Some("IsStatusNotifierHostRegistered") => V::Bool(true),
                Some("ProtocolVersion") => V::I32(0),
                Some("RegisteredStatusNotifierItems") => list(self),
                _ => return self.b.refuse(m, "UnknownProperty"),
            };
            self.b.reply(m, vec![var(v)]);
        } else if m.is(dtbus::PROPS, "GetAll") {
            let all = dtbus::dict(vec![("IsStatusNotifierHostRegistered", V::Bool(true)), ("ProtocolVersion", V::I32(0)), ("RegisteredStatusNotifierItems", list(self))]);
            self.b.reply(m, vec![all]);
        } else if m.is("org.freedesktop.DBus.Introspectable", "Introspect") {
            self.b.reply(m, vec![s(include_str!("watcher.xml"))]);
        } else {
            self.b.refuse(m, "UnknownMethod");
        }
    }
}

pub fn start() -> (Sender<Ask>, Receiver<Told>) {
    let (tx, asks) = channel::<Ask>();
    let (told, rx) = channel();
    std::thread::spawn(move || loop {
        if let Some(mut b) = Bus::session() {
            b.listen(&format!("interface='{ITEM}'"));
            b.listen("sender='org.freedesktop.DBus',member='NameOwnerChanged'");
            if b.own(WATCHER) {
                b.own(&format!("org.kde.StatusNotifierHost-{}", std::process::id()));
                b.signal("/StatusNotifierWatcher", WATCHER, "StatusNotifierHostRegistered", vec![]);
                if !serve(&mut Tray { b, items: vec![] }, &asks, &told) {
                    return;
                }
                if told.send(Told::Items(vec![])).is_err() {
                    return;
                }
            }
        }
        std::thread::sleep(Duration::from_secs(10));
        while asks.try_recv().is_ok() {}
    });
    (tx, rx)
}

/// Until the bus goes. False if it is we who go.
fn serve(t: &mut Tray, asks: &Receiver<Ask>, told: &Sender<Told>) -> bool {
    let mut had: Vec<Item> = vec![];
    // those that changed, and when: some do so many times at once
    let mut stale: Vec<(String, Instant)> = vec![];
    while !t.b.dead() {
        for a in asks.try_iter() {
            let r = match a {
                Ask::Press(i, button, x, y) => {
                    let at = vec![V::I32(x), V::I32(y)];
                    let r = match button {
                        2 => t.b.call(&i.who, &i.at, ITEM, "SecondaryActivate", at).map(|_| ()),
                        3 => t.b.call(&i.who, &i.at, ITEM, "ContextMenu", at).map(|_| ()),
                        4 | 5 => t.b.call(&i.who, &i.at, ITEM, "Scroll", vec![V::I32(if button == 4 { 120 } else { -120 }), s("vertical")]).map(|_| ()),
                        _ => t.b.call(&i.who, &i.at, ITEM, "Activate", at).map(|_| ()),
                    };
                    // some have nothing but a menu, and only say so now
                    (r.is_err() && button == 1 && !i.menu.is_empty()).then_some((i, 0))
                }
                Ask::Menu(i, part) => Some((i, part)),
                Ask::Pick(i, id) => {
                    t.b.tell(&i.who, &i.menu, MENU, "Event", vec![V::I32(id), s("clicked"), var(s("")), V::U32(0)]);
                    None
                }
            };
            let Some((i, part)) = r else { continue };
            let _ = t.b.call_for(Duration::from_millis(1500), &i.who, &i.menu, MENU, "AboutToShow", vec![V::I32(part)]);
            if let Ok(l) = t.b.call(&i.who, &i.menu, MENU, "GetLayout", vec![V::I32(part), V::I32(1), strings(&[])]) {
                let r = l.get(1).map(rows).unwrap_or_default();
                if !r.is_empty() {
                    let _ = told.send(Told::Menu(i, part, r));
                }
            }
        }
        if let Some(m) = t.b.next(Duration::from_millis(80)) {
            if m.kind == Kind::Call {
                t.answer(&m);
            } else if m.member == "NameOwnerChanged" && m.arg(2).str() == Some("") {
                let who = m.arg(0).text();
                t.items.retain(|i| i.who != who);
            } else if m.iface == ITEM && !stale.iter().any(|x| x.0 == m.sender) {
                stale.push((m.sender.clone(), Instant::now()));
            }
        }
        if let Some(k) = stale.iter().position(|x| x.1.elapsed() > Duration::from_millis(100)) {
            let who = stale.remove(k).0;
            for i in (0..t.items.len()).filter(|i| t.items[*i].who == who).collect::<Vec<_>>() {
                let at = t.items[i].at.clone();
                if let Some(n) = fetch(&mut t.b, &who, &at) {
                    t.items[i] = n;
                }
            }
        }
        let now: Vec<Item> = t.items.iter().filter(|i| !i.hidden).cloned().collect();
        if now != had {
            had = now.clone();
            if told.send(Told::Items(now)).is_err() {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use dtbus::dict;
    #[test]
    fn a_menu() {
        let e = |id: i32, p: Vec<(&str, V)>| var(V::Struct(vec![V::I32(id), dict(p), V::Arr("v".into(), vec![])]));
        let l = V::Struct(vec![V::I32(0), dict(vec![]), V::Arr("v".into(), vec![
            e(1, vec![("label", s("_Open a__b"))]),
            e(2, vec![("type", s("separator"))]),
            e(3, vec![("label", s("Loud")), ("toggle-type", s("checkmark")), ("toggle-state", V::I32(1)), ("enabled", V::Bool(false))]),
            e(4, vec![("label", s("Not seen")), ("visible", V::Bool(false))]),
            e(5, vec![("label", s("More")), ("children-display", s("submenu"))]),
        ])]);
        let entry = |id, label: &str, on, tick, more| Row::Entry { id, label: label.into(), on, tick, more };
        assert_eq!(rows(&l), [entry(1, "Open a_b", true, None, false), Row::Line, entry(3, "Loud", false, Some(true), false), entry(5, "More", true, None, true)]);
        assert!(rows(&V::U8(1)).is_empty());
    }
    #[test]
    fn the_best_picture() {
        let p = |n: i32| V::Struct(vec![V::I32(n), V::I32(n), V::Bytes(vec![255; (n * n * 4) as usize])]);
        let all = V::Arr("(iiay)".into(), vec![p(16), p(22), p(48), p(128), V::Struct(vec![V::I32(40), V::I32(40), V::Bytes(vec![1])])]);
        assert_eq!(best(&all).map(|b| b.0), Some(48));
        assert_eq!(best(&V::Arr("(iiay)".into(), vec![p(16), p(22)])).map(|b| b.0), Some(22));
    }
}
