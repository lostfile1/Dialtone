//! dtsearch - find a program, a setting, an open window or a file by typing
//! some of its name. The Windows key opens it.

mod find;

use dtlaunch::{Picture, Shortcut};
use dtui::{pal, Key, Res, Ui};
use find::{Hit, What};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const W: i32 = 580;
const ROW: i32 = 30;
const TOP: i32 = 48;
const ROWS: usize = 10;

fn main() -> Res<()> {
    dtui::add_own_dir_to_path();
    let ui = Ui::new()?;
    let here = ui.atom("_DIALTONE_SEARCH");
    // the key that opens it closes it as well
    let other = ui.conn.get_selection_owner(here)?.reply()?.owner;
    let on = ui.screen_in_use();
    let w = W.min(on.w - 20);
    let mut h = TOP + 8;
    let (x, y) = (on.x + (on.w - w) / 2, on.y + on.h / 5);
    let win = ui.window(x as i16, y as i16, w as u16, h as u16, pal::FACE, EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::POINTER_MOTION, true)?;
    ui.conn.set_selection_owner(win, here, x11rb::CURRENT_TIME)?;
    if other != 0 {
        ui.conn.sync_all();
        return Ok(());
    }
    ui.close_menus();
    let mut buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let mut held = false;
    for _ in 0..40 {
        // the key may not have been let go of yet
        held = ui.conn.grab_keyboard(true, win, x11rb::CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC)?.reply()?.status == GrabStatus::SUCCESS;
        if held {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    if !held {
        return Ok(());
    }
    let _ = ui.conn.grab_pointer(true, win, EventMask::BUTTON_PRESS | EventMask::POINTER_MOTION, GrabMode::ASYNC, GrabMode::ASYNC, x11rb::NONE, x11rb::NONE, x11rb::CURRENT_TIME)?;
    let keys = ui.keymap()?;
    let supers: Vec<u8> = [0xffeb, 0xffec].iter().filter_map(|k| keys.keycode_for(*k)).collect();
    let programs = find::programs(&ui);
    let (tx, rx) = channel::<Vec<(String, PathBuf, bool)>>();
    std::thread::spawn(move || find::walk(&dtui::home(), &tx));
    let mut files = vec![];
    let mut line = String::new();
    let mut hits = find::first(&programs);
    let (mut sel, mut top) = (0usize, 0usize);
    let mut pics: HashMap<String, Picture> = HashMap::new();
    let mut dirty = true;
    let mut fresh: Option<Instant> = None;
    loop {
        while let Some(ev) = ui.conn.poll_for_event()? {
            match ev {
                Event::Expose(_) => dirty = true,
                Event::SelectionClear(e) if e.selection == here => return Ok(()),
                Event::KeyPress(e) => {
                    dirty = true;
                    let st = u16::from(e.state);
                    let was = line.clone();
                    if supers.contains(&e.detail) {
                        return Ok(());
                    }
                    match keys.lookup(e.detail, st) {
                        Key::Escape if line.is_empty() => return Ok(()),
                        Key::Escape => line.clear(),
                        Key::Enter => {
                            if let Some(h) = hits.get(sel) {
                                return go(&ui, h, st & 5 != 0);
                            }
                        }
                        Key::Down | Key::Tab => sel = (sel + 1).min(hits.len().saturating_sub(1)),
                        Key::Up => sel = sel.saturating_sub(1),
                        Key::PageDown => sel = (sel + ROWS).min(hits.len().saturating_sub(1)),
                        Key::PageUp => sel = sel.saturating_sub(ROWS),
                        Key::Backspace if st & 4 != 0 => line.clear(),
                        Key::Backspace => { line.pop(); }
                        Key::Char(c) if st & 0xc == 0 && line.chars().count() < 80 => line.push(c),
                        _ => {}
                    }
                    if line != was {
                        hits = find::find(&line, &programs, &files);
                        (sel, top) = (0, 0);
                    }
                    top = top.clamp((sel + 1).saturating_sub(ROWS), sel);
                }
                Event::MotionNotify(e) => {
                    let r = (e.event_y as i32 - TOP - 4).div_euclid(ROW);
                    if (0..w).contains(&(e.event_x as i32)) && r >= 0 && (r as usize) < ROWS && top + (r as usize) < hits.len() && sel != top + r as usize {
                        sel = top + r as usize;
                        dirty = true;
                    }
                }
                Event::ButtonPress(e) => {
                    let (x, y) = (e.event_x as i32, e.event_y as i32);
                    if x < 0 || y < 0 || x >= w || y >= h {
                        return Ok(());
                    }
                    match e.detail {
                        4 => top = top.saturating_sub(2),
                        5 => top = (top + 2).min(hits.len().saturating_sub(ROWS)),
                        b => {
                            let r = (y - TOP - 4).div_euclid(ROW);
                            if r >= 0 {
                                if let Some(h) = hits.get(top + r as usize) {
                                    return go(&ui, h, b == 3);
                                }
                            }
                        }
                    }
                    sel = sel.clamp(top, (top + ROWS - 1).min(hits.len().saturating_sub(1)));
                    dirty = true;
                }
                _ => {}
            }
        }
        while let Ok(v) = rx.try_recv() {
            files.extend(v);
            fresh.get_or_insert_with(Instant::now);
        }
        // what came since may fit too; the one that is picked stays picked
        if fresh.is_some_and(|t| t.elapsed() > Duration::from_millis(150)) {
            fresh = None;
            if !line.is_empty() {
                let was = hits.get(sel).map(|h| h.what.clone());
                hits = find::find(&line, &programs, &files);
                sel = if sel == 0 { 0 } else { hits.iter().position(|h| Some(&h.what) == was.as_ref()).unwrap_or(0) };
                top = top.clamp((sel + 1).saturating_sub(ROWS), sel);
                dirty = true;
            }
        }
        if dirty {
            dirty = false;
            let n = hits.len().min(ROWS) as i32;
            let nh = TOP + 8 + n * ROW + if hits.is_empty() && line.is_empty() { 0 } else { 24 };
            if nh != h {
                h = nh;
                ui.conn.configure_window(win, &ConfigureWindowAux::new().height(h as u32).stack_mode(StackMode::ABOVE))?;
                ui.fit_buffer(&mut buf, win, w, h)?;
            }
            let ch = ui.ch as i32;
            ui.bevel(buf, 0, 0, w, h, true, pal::FACE);
            ui.bevel(buf, 10, 10, w - 20, 30, false, pal::PAPER);
            let room = ((w - 50) / ui.cw as i32) as usize;
            if line.is_empty() {
                ui.text(buf, 18, 10 + (30 - ch) / 2, pal::SHADE, pal::PAPER, "Type to find a program, a setting or a file");
                ui.fill(buf, pal::BLACK, 16, 17, 2, 16);
            } else {
                let t: String = line.chars().skip(line.chars().count().saturating_sub(room)).collect();
                ui.text(buf, 18, 10 + (30 - ch) / 2, pal::BLACK, pal::PAPER, &t);
                ui.fill(buf, pal::BLACK, 19 + ui.text_w(&t), 17, 2, 16);
            }
            for (r, hit) in hits.iter().skip(top).take(ROWS).enumerate() {
                let y = TOP + 4 + r as i32 * ROW;
                let on = top + r == sel;
                let (fg, bg) = if on { (pal::WHITE, pal::TITLE) } else { (pal::BLACK, pal::FACE) };
                ui.fill(buf, bg, 8, y, w - 16, ROW);
                let s = Shortcut { name: hit.name.clone(), icon: hit.icon.clone(), ..Shortcut::default() };
                pics.entry(hit.icon.clone()).or_insert_with(|| Picture::of(&s)).draw_small(&ui, buf, 16, y + (ROW - 16) / 2, bg, &s);
                let cols = (w - 60) / ui.cw as i32;
                let name = Ui::cut(&hit.name, (cols * 3 / 5) as usize);
                ui.text(buf, 42, y + (ROW - ch) / 2, fg, bg, &name);
                let left = cols - name.chars().count() as i32 - 2;
                // the end of where it is says more than its beginning
                let n = hit.note.chars().count() as i32;
                let note = if n > left { format!("..{}", hit.note.chars().skip((n - left.max(2) + 2) as usize).collect::<String>()) } else { hit.note.clone() };
                ui.text(buf, w - 16 - ui.text_w(&note), y + (ROW - ch) / 2, if on { fg } else { pal::SHADE }, bg, &note);
            }
            if h > TOP + 8 + n * ROW {
                let t = if hits.is_empty() { "Nothing found.".to_string() } else if matches!(hits[sel.min(hits.len() - 1)].what, What::File(..)) { "Enter opens it, Shift+Enter shows it in its folder".into() } else { "Enter opens it, Esc closes this".into() };
                ui.text(buf, 16, h - 6 - ch, pal::SHADE, pal::FACE, &t);
            }
            ui.conn.copy_area(buf, win, ui.gc, 0, 0, 0, 0, w as u16, h as u16)?;
            ui.flush();
        }
        std::thread::sleep(Duration::from_millis(12));
    }
}

fn go(ui: &Ui, h: &Hit, beside: bool) -> Res<()> {
    let _ = ui.conn.ungrab_keyboard(x11rb::CURRENT_TIME);
    let _ = ui.conn.ungrab_pointer(x11rb::CURRENT_TIME);
    match &h.what {
        What::Run(c) => {
            find::remember(&h.name);
            dtui::spawn(c);
        }
        What::File(p) if beside => dtui::spawn(&format!("dtfiles {}", dtlaunch::quote(&p.parent().unwrap_or(p).display().to_string()))),
        What::File(p) => dtui::spawn(&if p.is_dir() { format!("dtfiles {}", dtlaunch::quote(&p.display().to_string())) } else { dtlaunch::opener(p) }),
        What::Window(w) => {
            let ev = ClientMessageEvent::new(32, *w, ui.atom("_NET_ACTIVE_WINDOW"), [2, x11rb::CURRENT_TIME, 0, 0, 0]);
            let _ = ui.conn.send_event(false, ui.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
        }
    }
    ui.conn.sync_all();
    Ok(())
}

trait SyncAll {
    fn sync_all(&self);
}
impl SyncAll for dtui::Conn {
    fn sync_all(&self) {
        let _ = self.get_input_focus().map(|r| r.reply());
    }
}
