//! dtpeople - the people you know: your friends from every world in one
//! list, with a note for each, and a letter to any of them.
//!
//! The same list as F in a world, and the one Mail, Chat and presents use.

use dtnet::Friend;
use dtui::{pal, Clip, Key, Res, Ui};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const ROW: i32 = 24;
const TOP: i32 = 44;
const FOOT: i32 = 100;
const BUTTONS: [(&str, i32); 5] = [("Write a letter", 136), ("Note", 60), ("Add...", 70), ("Copy key", 90), ("Remove", 76)];

/// What is being typed below the list.
#[derive(Clone, PartialEq)]
enum Ask {
    No,
    Note(String),
    /// a new friend's key, then with that their name
    Key,
    Name(String),
    /// sure? who
    Remove(String),
}

/// Those whose name or note has the words, in the order of the list.
fn found<'a>(all: &'a [Friend], notes: &[(String, String)], find: &str) -> Vec<&'a Friend> {
    let f = find.to_lowercase();
    all.iter().filter(|p| f.is_empty() || p.name.to_lowercase().contains(&f) || notes.iter().any(|n| n.0 == p.key && n.1.to_lowercase().contains(&f))).collect()
}

fn main() -> Res<()> {
    let mut ui = Ui::new()?;
    dtui::add_own_dir_to_path();
    let (mut w, mut h) = (540, 440);
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Contacts");
    ui.limits(win, (480, 300), None);
    let mut buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let me = dtnet::identity().map(|i| i.public_hex()).unwrap_or_default();
    let my_name = dtnet::true_name(&dtnet::nick(), &me);
    let load = || {
        let mut v = dtnet::friends();
        v.sort_by_key(|f| f.name.to_lowercase());
        (v, dtnet::notes())
    };
    let ((mut all, mut notes), mut seen) = (load(), dtnet::lists_changed());
    let (mut sel, mut top, mut find, mut ask, mut typed, mut said) = (0usize, 0usize, String::new(), Ask::No, String::new(), String::new());
    let (mut clip, mut dirty, mut looked) = (Clip::default(), true, Instant::now());
    loop {
        let rows = ((h - TOP - FOOT - 6) / ROW).max(1) as usize;
        while let Some(ev) = ui.conn.poll_for_event()? {
            ui.settings_changed(&ev);
            let shown = found(&all, &notes, &find);
            let who = shown.get(sel).map(|f| (*f).clone());
            // 1 letter, 2 note, 3 add, 4 copy key, 5 remove, 6 copy my own
            let mut act = 0;
            match &ev {
                Event::KeyPress(e) => {
                    let ctrl = u16::from(e.state) & 4 != 0;
                    let k = keys.lookup(e.detail, e.state.into());
                    if ask != Ask::No {
                        match k {
                            Key::Escape => (ask, typed) = (Ask::No, String::new()),
                            Key::Backspace => {
                                typed.pop();
                            }
                            Key::Char('v' | 'V') if ctrl => Clip::ask(&ui, win, e.time),
                            Key::Char(c) if !ctrl && typed.chars().count() < 120 => typed.push(c),
                            Key::Enter => {
                                let t = std::mem::take(&mut typed);
                                match std::mem::replace(&mut ask, Ask::No) {
                                    Ask::Note(key) => {
                                        notes = dtnet::set_note(&key, &t);
                                        said = if t.trim().is_empty() { "The note is gone.".into() } else { "Noted.".into() };
                                    }
                                    Ask::Key => match dtnet::key_in(&t) {
                                        Some(k) if k == me => said = "That is your own key.".into(),
                                        Some(k) if all.iter().any(|f| f.key == k) => said = "You have them already.".into(),
                                        Some(k) => ask = Ask::Name(k),
                                        None => said = "That is no key: a key has 64 letters and digits.".into(),
                                    },
                                    Ask::Name(key) => {
                                        let name = dtnet::true_name(&t, &key);
                                        dtnet::change_friends(|v| v.push(Friend { key: key.clone(), name: name.clone() }));
                                        (all, notes) = load();
                                        find.clear();
                                        sel = all.iter().position(|f| f.key == key).unwrap_or(0);
                                        said = format!("{name} is in your list now.");
                                    }
                                    Ask::Remove(key) => {
                                        if t.trim().eq_ignore_ascii_case("yes") {
                                            dtnet::change_friends(|v| v.retain(|f| f.key != key));
                                            notes = dtnet::set_note(&key, "");
                                            (all, notes) = (load().0, notes);
                                            said = "Taken off your list.".into();
                                        } else {
                                            said = "They stay.".into();
                                        }
                                    }
                                    Ask::No => {}
                                }
                            }
                            _ => {}
                        }
                    } else {
                        match k {
                            Key::Escape if !find.is_empty() => find.clear(),
                            Key::Escape => return Ok(()),
                            Key::Char('q' | 'w') if ctrl => return Ok(()),
                            Key::Up => sel = sel.saturating_sub(1),
                            Key::Down => sel += 1,
                            Key::PageUp => sel = sel.saturating_sub(rows),
                            Key::PageDown => sel += rows,
                            Key::Home => sel = 0,
                            Key::End => sel = usize::MAX,
                            Key::Enter => act = 1,
                            Key::Delete => act = 5,
                            Key::Char('c' | 'C') if ctrl => act = 4,
                            Key::Char('n' | 'N') if ctrl => act = 2,
                            Key::Backspace => {
                                find.pop();
                            }
                            // anything else that is typed looks for someone
                            Key::Char(c) if !ctrl && find.chars().count() < 30 => {
                                find.push(c);
                                sel = 0;
                            }
                            _ => {}
                        }
                    }
                }
                Event::ButtonPress(e) if e.detail == 1 => {
                    let (x, y) = (e.event_x as i32, e.event_y as i32);
                    let by = h - FOOT + 8;
                    if (by..by + 26).contains(&y) {
                        let mut bx = 12;
                        for (i, b) in BUTTONS.iter().enumerate() {
                            if (bx..bx + b.1).contains(&x) {
                                act = i as i32 + 1;
                            }
                            bx += b.1 + 6;
                        }
                    } else if (h - 32..h - 6).contains(&y) && x >= w - 132 {
                        act = 6;
                    } else if y >= TOP + 3 && (y - TOP - 3) / ROW < rows as i32 {
                        sel = top + ((y - TOP - 3) / ROW) as usize;
                    }
                }
                Event::ButtonPress(e) if e.detail == 4 => top = top.saturating_sub(3),
                Event::ButtonPress(e) if e.detail == 5 => top = (top + 3).min(shown.len().saturating_sub(rows)),
                Event::ConfigureNotify(e) if e.window == win => {
                    if (e.width as i32, e.height as i32) != (w, h) {
                        (w, h) = (e.width as i32, e.height as i32);
                        ui.fit_buffer(&mut buf, win, w, h)?;
                    }
                }
                Event::SelectionRequest(e) => clip.lend(&ui, e),
                Event::SelectionNotify(e) => {
                    if let Some(t) = Clip::answer(&ui, e) {
                        typed.extend(t.chars().filter(|c| !c.is_control()).take(120usize.saturating_sub(typed.chars().count())));
                    }
                }
                Event::Expose(_) => {}
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
                _ => continue,
            }
            let time = match &ev {
                Event::KeyPress(e) => e.time,
                Event::ButtonPress(e) => e.time,
                _ => 0,
            };
            if act != 0 {
                said.clear();
                (ask, typed) = (Ask::No, String::new());
            }
            match (act, who) {
                (3, _) => ask = Ask::Key,
                (6, _) => {
                    clip.copy(&ui, win, me.clone(), time);
                    said = "Your key is copied. Whoever gets it can add you.".into();
                }
                (1, Some(f)) => {
                    dtui::spawn(&format!("dtmail --to {}", f.key));
                    said = format!("A letter to {}.", f.name);
                }
                (2, Some(f)) => (typed, ask) = (notes.iter().find(|n| n.0 == f.key).map(|n| n.1.clone()).unwrap_or_default(), Ask::Note(f.key)),
                (4, Some(f)) => {
                    clip.copy(&ui, win, f.key.clone(), time);
                    said = format!("The key of {} is copied.", f.name);
                }
                (5, Some(f)) => ask = Ask::Remove(f.key),
                (1 | 2 | 4 | 5, None) => said = "Nobody is chosen.".into(),
                _ => {}
            }
            let n = found(&all, &notes, &find).len();
            sel = sel.min(n.saturating_sub(1));
            if matches!(ev, Event::KeyPress(_)) || act != 0 {
                top = top.min(sel).max((sel + 1).saturating_sub(rows));
            }
            top = top.min(n.saturating_sub(rows.min(n)));
            dirty = true;
        }
        // someone was befriended in a world meanwhile
        if looked.elapsed() > Duration::from_secs(2) {
            looked = Instant::now();
            let now = dtnet::lists_changed();
            if now != seen {
                (seen, (all, notes), dirty) = (now, load(), true);
            }
        }
        if dirty {
            let (b, ch, cw) = (buf, ui.ch as i32, ui.cw as i32);
            let cols = |px: i32| (px / cw).max(0) as usize;
            let shown = found(&all, &notes, &find);
            ui.fill(b, pal::FACE, 0, 0, w, h);
            let head = if !find.is_empty() {
                format!("\"{find}\": {} of {}   (Esc: all)", shown.len(), all.len())
            } else if all.is_empty() {
                "Nobody yet".to_string()
            } else {
                format!("{} {}   Type to find one", all.len(), if all.len() == 1 { "friend" } else { "friends" })
            };
            ui.text(b, 14, 12 + (20 - ch) / 2, pal::BLACK, pal::FACE, &Ui::cut(&head, cols(w - 28)));
            ui.bevel(b, 12, TOP, w - 24, rows as i32 * ROW + 6, false, pal::PAPER);
            let name_w = (w - 48) * 2 / 5;
            for (row, f) in shown.iter().enumerate().skip(top).take(rows) {
                let y = TOP + 3 + (row - top) as i32 * ROW;
                let (fg, bg, dim) = if row == sel { (pal::WHITE, ui.theme.title, pal::WHITE) } else { (pal::BLACK, pal::PAPER, pal::SHADE) };
                ui.fill(b, bg, 14, y, w - 28, ROW);
                ui.text(b, 22, y + (ROW - ch) / 2, fg, bg, &Ui::cut(&f.name, cols(name_w)));
                let note = notes.iter().find(|n| n.0 == f.key).map_or("", |n| n.1.as_str());
                ui.text(b, 22 + name_w + 10, y + (ROW - ch) / 2, dim, bg, &Ui::cut(note, cols(w - 48 - name_w - 10)));
            }
            if all.is_empty() {
                for (i, l) in dtui::wrap("Friends you make in worlds come here: click someone there and choose to befriend them. Or press Add and put in the key they gave you.", cols(w - 60)).iter().take(rows).enumerate() {
                    ui.text(b, 22, TOP + 8 + i as i32 * (ch + 3), pal::SHADE, pal::PAPER, l);
                }
            }
            let by = h - FOOT + 8;
            let mut bx = 12;
            for l in BUTTONS {
                ui.button(b, bx, by, l.1, 26, l.0, false);
                bx += l.1 + 6;
            }
            // what is asked, or what was said, or how it works
            let y = by + 34;
            match &ask {
                Ask::No => {
                    let t = if said.is_empty() { "Enter: a letter   Ctrl+N: note   Del: remove   Ctrl+C: their key".to_string() } else { said.clone() };
                    for (i, l) in dtui::wrap(&t, cols(w - 28)).iter().take(1).enumerate() {
                        ui.text(b, 14, y + 4 + i as i32 * (ch + 2), if said.is_empty() { pal::SHADE } else { pal::BLACK }, pal::FACE, &Ui::cut(l, cols(w - 28)));
                    }
                }
                a => {
                    let label = match a {
                        Ask::Note(_) => "Note:",
                        Ask::Key => "Their key:",
                        Ask::Name(_) => "Their name:",
                        _ => "Type yes:",
                    };
                    let lw = ui.text_w(label) + 10;
                    ui.text(b, 14, y + (24 - ch) / 2, pal::BLACK, pal::FACE, label);
                    ui.bevel(b, 14 + lw, y, w - 28 - lw, 24, false, pal::FIELD);
                    let room = cols(w - 28 - lw - 20);
                    let tail: String = typed.chars().skip(typed.chars().count().saturating_sub(room)).collect();
                    ui.text(b, 14 + lw + 8, y + (24 - ch) / 2, pal::BLACK, pal::FIELD, &tail);
                    ui.fill(b, pal::HOT, 14 + lw + 8 + ui.text_w(&tail), y + 4, 2, 16);
                }
            }
            // who you are, for others to add
            let mine = format!("You are {my_name}");
            ui.text(b, 14, h - 32 + (26 - ch) / 2, pal::SHADE, pal::FACE, &Ui::cut(&mine, cols(w - 160)));
            ui.button(b, w - 132, h - 32, 120, 26, "Copy my key", false);
            ui.conn.copy_area(b, win, ui.gc, 0, 0, 0, 0, w as u16, h as u16)?;
            ui.flush();
            dirty = false;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finding() {
        let p = |k: &str, n: &str| Friend { key: k.into(), name: n.into() };
        let all = [p("a", "Ann#1"), p("b", "bob#2"), p("c", "Cy#3")];
        let notes = [("b".to_string(), "plays chess, from Annecy".to_string())];
        let f = |t: &str| found(&all, &notes, t).iter().map(|p| p.key.as_str()).collect::<String>();
        assert_eq!([f(""), f("ann"), f("CHESS"), f("zz")], ["abc", "ab", "b", ""]);
    }
}
