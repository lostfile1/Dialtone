//! What other programs have to say: the service that `notify-send`,
//! browsers, mail and chat programs leave their notices with.

use dtbus::{strings, Bus, V};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

const NAME: &str = "org.freedesktop.Notifications";
const AT: &str = "/org/freedesktop/Notifications";

#[derive(Clone, Debug, Default)]
pub struct Note {
    pub id: u32,
    pub title: String,
    pub text: String,
    /// the name of an icon or a file
    pub icon: String,
    /// or the picture itself
    pub image: Option<(usize, usize, Vec<u32>)>,
    /// what can be done about it; "default" is a click on it
    pub acts: Vec<(String, String)>,
    /// stays until it is seen
    pub urgent: bool,
    pub quiet: bool,
    /// not to be kept in the list
    pub passing: bool,
    /// how long it wants to be shown
    pub ms: Option<u64>,
}
pub enum Told {
    New(Note),
    Close(u32),
}
pub enum Ask {
    Act(u32, String),
    /// it is gone: 1 by itself, 2 by hand, 3 because the program said so
    Gone(u32, u32),
}

/// Plain words out of the few marks that are allowed in there.
pub fn plain(t: &str) -> String {
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find(['<', '&']) {
        out += &rest[..i];
        rest = &rest[i..];
        if rest.starts_with('<') {
            // a mark begins with a letter or a slash; else it is only a sign
            let mark = rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/');
            match rest.find('>').filter(|_| mark) {
                Some(j) => {
                    if rest[..j].eq_ignore_ascii_case("<br") || rest[..j].eq_ignore_ascii_case("<br/") {
                        out.push('\n');
                    }
                    rest = &rest[j + 1..];
                }
                None => {
                    out.push('<');
                    rest = &rest[1..];
                }
            }
            continue;
        }
        let known = [("&lt;", '<'), ("&gt;", '>'), ("&amp;", '&'), ("&quot;", '"'), ("&apos;", '\''), ("&#39;", '\''), ("&nbsp;", ' ')];
        match known.iter().find(|k| rest.starts_with(k.0)) {
            Some((k, c)) => {
                out.push(*c);
                rest = &rest[k.len()..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}
fn short(t: &str, n: usize) -> String {
    t.chars().map(|c| if c.is_control() && c != '\n' { ' ' } else { c }).take(n).collect()
}

/// A picture sent along: width, height, bytes to a row, see-through or not,
/// bits, channels and the points.
fn image(v: &V) -> Option<(usize, usize, Vec<u32>)> {
    let i = v.items();
    let n = |k: usize| i.get(k)?.int().and_then(|n| usize::try_from(n).ok());
    let (w, h, row, ch, b) = (n(0)?, n(1)?, n(2)?, n(5)?, i.get(6)?.bytes()?);
    if w == 0 || h == 0 || w > 1024 || h > 1024 || n(4)? != 8 || !matches!(ch, 3 | 4) || row < w * ch {
        return None;
    }
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let p = b.get(y * row + x * ch..y * row + x * ch + ch)?;
            px.push((if ch == 4 { p[3] as u32 } else { 255 }) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32);
        }
    }
    Some((w, h, px))
}

/// From what the protocol says to what we show.
fn read(a: &[V], id: u32) -> Note {
    let t = |i: usize| a.get(i).map(V::text).unwrap_or_default();
    let hints = a.get(6).cloned().unwrap_or(V::U8(0));
    let is = |k: &str| hints.get(k).and_then(V::bool) == Some(true);
    let acts: Vec<String> = a.get(5).map(|v| v.items().iter().map(V::text).collect()).unwrap_or_default();
    let image = ["image-data", "image_data", "icon_data"].iter().find_map(|k| image(hints.get(k)?));
    let file = |p: String| p.strip_prefix("file://").map(String::from).unwrap_or(p);
    let icon = ["image-path", "image_path"].iter().find_map(|k| hints.get(k)).map(V::text).into_iter().chain([t(2), hints.get("desktop-entry").map(V::text).unwrap_or_default()]).map(file).find(|i| !i.is_empty()).unwrap_or_default();
    let app = short(&t(0), 60);
    let title = short(&plain(&t(3)), 120).replace('\n', " ");
    Note {
        id,
        title: if title.trim().is_empty() { if app.is_empty() { "Notice".into() } else { app } } else { title },
        text: short(&plain(&t(4)), 1000).trim().to_string(),
        icon,
        image,
        acts: acts.chunks_exact(2).take(6).map(|c| (c[0].clone(), short(&c[1], 24))).collect(),
        urgent: hints.get("urgency").and_then(V::int) == Some(2),
        quiet: is("suppress-sound"),
        passing: is("transient"),
        ms: a.get(7).and_then(V::int).filter(|n| *n > 0).map(|n| (n as u64).clamp(1000, 60_000)),
    }
}

pub fn start() -> (Sender<Ask>, Receiver<Told>) {
    let (tx, asks) = channel::<Ask>();
    let (told, rx) = channel();
    std::thread::spawn(move || {
        let mut next = 1u32;
        loop {
            let mut bus = Bus::session();
            // another desktop's own may have it; then this is not ours to do
            if let Some(b) = bus.as_mut().filter(|b| !b.dead()) {
                if b.own(NAME) {
                    while !b.dead() {
                        for a in asks.try_iter() {
                            match a {
                                Ask::Act(id, k) => b.signal(AT, NAME, "ActionInvoked", vec![V::U32(id), V::Str(k)]),
                                Ask::Gone(id, why) => b.signal(AT, NAME, "NotificationClosed", vec![V::U32(id), V::U32(why)]),
                            }
                        }
                        let Some(m) = b.next(Duration::from_millis(100)) else { continue };
                        if m.kind != dtbus::Kind::Call {
                            continue;
                        }
                        if m.is(NAME, "Notify") {
                            let old = m.arg(1).int().unwrap_or(0) as u32;
                            let id = if old > 0 { old } else { next };
                            if old == 0 {
                                next = next.wrapping_add(1).max(1);
                            }
                            b.reply(&m, vec![V::U32(id)]);
                            if told.send(Told::New(read(&m.args, id))).is_err() {
                                return;
                            }
                        } else if m.is(NAME, "CloseNotification") {
                            b.reply(&m, vec![]);
                            let _ = told.send(Told::Close(m.arg(0).int().unwrap_or(0) as u32));
                        } else if m.is(NAME, "GetCapabilities") {
                            b.reply(&m, vec![strings(&["body", "actions", "persistence", "icon-static"])]);
                        } else if m.is(NAME, "GetServerInformation") {
                            b.reply(&m, ["Dialtone", "Dialtone", env!("CARGO_PKG_VERSION"), "1.2"].map(|t| V::Str(t.into())).to_vec());
                        } else {
                            b.refuse(&m, "UnknownMethod");
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(10));
            while asks.try_recv().is_ok() {}
        }
    });
    (tx, rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dtbus::{dict, s};
    #[test]
    fn words() {
        assert_eq!(plain("<b>Hi</b> &amp; <a href=\"x>y\">there</a> 1 < 2 &foo; a<br/>b &lt;b&gt;"), "Hi & y\">there 1 < 2 &foo; a\nb <b>");
        assert_eq!(plain("<"), "<");
        assert_eq!(plain("é<é>&"), "é<é>&");
    }
    #[test]
    fn a_note() {
        let img = V::Struct(vec![V::I32(2), V::I32(1), V::I32(8), V::Bool(true), V::I32(8), V::I32(4), V::Bytes(vec![1, 2, 3, 255, 4, 5, 6, 0])]);
        let a = [s("Chat"), V::U32(0), s("chat"), s(""), s("Hello <i>you</i>"), strings(&["default", "Open", "no", "Not now", "odd"]), dict(vec![("urgency", V::U8(2)), ("image-data", img)]), V::I32(100)];
        let n = read(&a, 4);
        assert_eq!((n.title.as_str(), n.text.as_str(), n.acts.len(), n.urgent, n.ms), ("Chat", "Hello you", 2, true, Some(1000)));
        assert_eq!(n.image, Some((2, 1, vec![0xff010203, 0x00040506])));
        // nonsense is taken calmly
        assert_eq!(read(&[], 1).title, "Notice");
        let bad = V::Struct(vec![V::I32(900), V::I32(900), V::I32(3600), V::Bool(true), V::I32(8), V::I32(4), V::Bytes(vec![1])]);
        assert!(image(&bad).is_none() && image(&V::U8(1)).is_none());
    }
}
