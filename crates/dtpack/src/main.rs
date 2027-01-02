//! dtpack - a look into a zip or tar file before it is unpacked: what is in
//! it, one thing out of it, or all of it.
//!
//! dtpack FILE

use dtops::tar::{self, Entry};
use dtops::{Answer, Run, Work};
use dtui::{pal, Key, Res, Ui};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const ROW: i32 = 22;
const TOP: i32 = 44;
const FOOT: i32 = 72;

/// 1536 -> "1.5 KB"
fn size(n: u64) -> String {
    match n {
        0..=999 => format!("{n} B"),
        1000..=999_999 => format!("{:.1} KB", n as f64 / 1e3),
        1_000_000..=999_999_999 => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{:.1} GB", n as f64 / 1e9),
    }
}
/// How deep in it is, and what it is called there.
fn leaf(name: &str) -> (usize, &str) {
    (name.matches('/').count(), name.rsplit('/').next().unwrap_or(name))
}
fn quoted(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', "'\\''"))
}
/// Where one thing is put to be looked at: gone when the computer starts anew.
fn peek_dir() -> PathBuf {
    let run = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    run.join(format!("dialtone-peek-{}", std::process::id()))
}

/// Something that takes a while, done beside the window.
struct Job {
    stop: Arc<AtomicBool>,
    done: Receiver<String>,
}

fn unpack_all(file: PathBuf) -> Job {
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, done) = channel();
    let s = stop.clone();
    std::thread::spawn(move || {
        let to = file.parent().map(Path::to_path_buf).unwrap_or_default();
        let (tell, ask) = (|_: &dtops::Progress| {}, |_: &dtops::Clash| (Answer::Both, true));
        let mut r = Run::new(&s, &tell, &ask);
        r.go(Work::Unpack(vec![file], to));
        let _ = tx.send(match (r.went, r.wrong.first()) {
            _ if s.load(Ordering::Relaxed) => "Stopped. Nothing was kept.".into(),
            (_, Some(w)) => format!("Not all of it: {w}"),
            _ => "Unpacked, into a folder of its own beside the file.".to_string(),
        });
    });
    Job { stop, done }
}
/// One thing, or one folder, beside the file; or to be opened.
fn take_one(file: PathBuf, e: Entry, open: bool) -> Job {
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, done) = channel();
    let s = stop.clone();
    std::thread::spawn(move || {
        let tmp = peek_dir().join(format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos())));
        let said = (|| {
            std::fs::create_dir_all(&tmp).map_err(|e| dtops::plain(&e))?;
            tar::take(&file, std::slice::from_ref(&e.name), &tmp, &s).map_err(|e| dtops::plain(&e))?;
            let got = tmp.join(&e.name);
            if !got.exists() {
                return Err("it did not come out".to_string());
            }
            if open {
                dtui::spawn(&format!("dtopen {}", quoted(&got)));
                return Ok(String::new());
            }
            let to = dtops::free_name(&file.parent().unwrap_or(Path::new(".")).join(leaf(&e.name).1));
            std::fs::rename(&got, &to).map_err(|e| dtops::plain(&e))?;
            let _ = std::fs::remove_dir_all(&tmp);
            Ok(format!("{} is beside the file now.", to.file_name().unwrap_or_default().to_string_lossy()))
        })();
        let _ = tx.send(said.unwrap_or_else(|e| format!("That didn't work: {e}.")));
    });
    Job { stop, done }
}

fn main() -> Res<()> {
    let Some(file) = std::env::args_os().nth(1).map(PathBuf::from).filter(|_| std::env::args().len() == 2) else {
        eprintln!("usage: dtpack FILE   (a zip or tar file, to look into)");
        std::process::exit(2);
    };
    let file = std::fs::canonicalize(&file).unwrap_or(file);
    let mut ui = Ui::new()?;
    dtui::add_own_dir_to_path();
    let (mut w, mut h) = (560, 440);
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let title = file.file_name().map_or("Archive".into(), |n| n.to_string_lossy().into_owned());
    let del = ui.setup_app(win, &title);
    ui.limits(win, (460, 260), None);
    let mut buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let (all, mut note) = match tar::list(&file) {
        Ok(v) => (v, String::new()),
        Err(e) => (vec![], format!("It can't be looked into: {}.", dtops::plain(&e))),
    };
    let total: u64 = all.iter().map(|e| e.size).sum();
    let files = all.iter().filter(|e| !e.dir).count();
    let head = if all.is_empty() { String::new() } else { format!("{files} {} in it, {} when unpacked", if files == 1 { "file" } else { "files" }, size(total)) };
    let (mut sel, mut top, mut job, mut dirty, mut last) = (0usize, 0usize, None::<Job>, true, (0u32, 0usize));
    loop {
        let rows = ((h - TOP - FOOT - 6) / ROW).max(1) as usize;
        while let Some(ev) = ui.conn.poll_for_event()? {
            ui.settings_changed(&ev);
            // 0 nothing, 1 open, 2 this one out, 3 all out
            let mut act = 0;
            match ev {
                Event::KeyPress(e) => match keys.lookup(e.detail, e.state.into()) {
                    Key::Escape => match &job {
                        Some(j) => j.stop.store(true, Ordering::Relaxed),
                        None => {
                            let _ = std::fs::remove_dir_all(peek_dir());
                            return Ok(());
                        }
                    },
                    Key::Up => sel = sel.saturating_sub(1),
                    Key::Down => sel = (sel + 1).min(all.len().saturating_sub(1)),
                    Key::PageUp => sel = sel.saturating_sub(rows),
                    Key::PageDown => sel = (sel + rows).min(all.len().saturating_sub(1)),
                    Key::Home => sel = 0,
                    Key::End => sel = all.len().saturating_sub(1),
                    Key::Enter => act = 1,
                    Key::Char('u' | 'U') => act = 3,
                    Key::Char('t' | 'T') => act = 2,
                    _ => {}
                },
                Event::ButtonPress(e) if e.detail == 1 => {
                    let (x, y) = (e.event_x as i32, e.event_y as i32);
                    let by = h - 64;
                    if (by..by + 26).contains(&y) {
                        act = match x {
                            12..=131 => 3,
                            140..=279 => 2,
                            288..=377 => 1,
                            _ => 0,
                        };
                    } else if y >= TOP + 3 && ((y - TOP - 3) / ROW) < rows as i32 && !all.is_empty() {
                        let at = (top + ((y - TOP - 3) / ROW) as usize).min(all.len() - 1);
                        // a second click on the same one soon after opens it
                        if last.1 == at && e.time.wrapping_sub(last.0) < 400 {
                            act = 1;
                        }
                        (sel, last) = (at, (e.time, at));
                    }
                }
                Event::ButtonPress(e) if e.detail == 4 => top = top.saturating_sub(3),
                Event::ButtonPress(e) if e.detail == 5 => top = (top + 3).min(all.len().saturating_sub(rows)),
                Event::ConfigureNotify(e) if e.window == win => {
                    if (e.width as i32, e.height as i32) != (w, h) {
                        (w, h) = (e.width as i32, e.height as i32);
                        ui.fit_buffer(&mut buf, win, w, h)?;
                    }
                }
                Event::Expose(_) => {}
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => {
                    let _ = std::fs::remove_dir_all(peek_dir());
                    return Ok(());
                }
                _ => continue,
            }
            if act != 0 && job.is_none() {
                match (act, all.get(sel)) {
                    (3, _) if !all.is_empty() => (job, note) = (Some(unpack_all(file.clone())), "Unpacking... Esc stops it.".into()),
                    (1, Some(e)) if e.dir => note = "That is a folder. \"This one out\" unpacks it with all that is in it.".into(),
                    (1, Some(e)) => (job, note) = (Some(take_one(file.clone(), e.clone(), true)), format!("Opening {}...", leaf(&e.name).1)),
                    (2, Some(e)) => (job, note) = (Some(take_one(file.clone(), e.clone(), false)), format!("Unpacking {}...", leaf(&e.name).1)),
                    _ => {}
                }
            }
            if matches!(ev, Event::KeyPress(_)) || act != 0 {
                top = top.min(sel).max((sel + 1).saturating_sub(rows));
            }
            dirty = true;
        }
        if let Some(said) = job.as_ref().and_then(|j| j.done.try_recv().ok()) {
            (job, note, dirty) = (None, said, true);
        }
        if dirty {
            let (b, ch, cw) = (buf, ui.ch as i32, ui.cw as i32);
            ui.fill(b, pal::FACE, 0, 0, w, h);
            ui.text(b, 14, 12 + (20 - ch) / 2, pal::BLACK, pal::FACE, &Ui::cut(&head, ((w - 28) / cw) as usize));
            ui.bevel(b, 12, TOP, w - 24, rows as i32 * ROW + 6, false, pal::PAPER);
            let cols = ((w - 48) / cw).max(12) as usize;
            for (row, e) in all.iter().enumerate().skip(top).take(rows) {
                let y = TOP + 3 + (row - top) as i32 * ROW;
                let (fg, bg) = if row == sel { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::PAPER) };
                ui.fill(b, bg, 14, y, w - 28, ROW);
                let (deep, name) = leaf(&e.name);
                let right = if e.dir { "folder".to_string() } else { size(e.size) };
                let room = cols.saturating_sub(right.len() + 2 + deep.min(12) * 2);
                let shown = if e.dir { format!("{name}/") } else { name.to_string() };
                ui.text(b, 22 + deep.min(12) as i32 * 2 * cw, y + (ROW - ch) / 2, fg, bg, &Ui::cut(&shown, room));
                ui.text(b, w - 22 - ui.text_w(&right), y + (ROW - ch) / 2, if row == sel { fg } else { pal::SHADE }, bg, &right);
            }
            if all.is_empty() && note.is_empty() {
                ui.text(b, 22, TOP + 10, pal::SHADE, pal::PAPER, "There is nothing in it.");
            }
            let by = h - 64;
            ui.button(b, 12, by, 120, 26, "Unpack all", false);
            ui.button(b, 140, by, 140, 26, "This one out", false);
            ui.button(b, 288, by, 90, 26, "Open", false);
            let line = if note.is_empty() { "Enter: open   T: this one out   U: unpack all".to_string() } else { note.clone() };
            ui.text(b, 14, h - 30 + (20 - ch) / 2, if note.is_empty() { pal::SHADE } else { pal::BLACK }, pal::FACE, &Ui::cut(&line, ((w - 28) / cw) as usize));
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
    fn words() {
        assert_eq!([size(5), size(1536), size(2_500_000), size(3_000_000_000)], ["5 B", "1.5 KB", "2.5 MB", "3.0 GB"]);
        assert_eq!([leaf("a.txt"), leaf("Trip/sub/c.txt")], [(0, "a.txt"), (2, "c.txt")]);
        assert_eq!(quoted(Path::new("it's")), "'it'\\''s'");
    }
}
