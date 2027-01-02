//! dtreport - when a program of Dialtone failed: what is known of it, to
//! keep or to send.
//!
//! dtreport [FILE]    this report, or the last there is

use dtui::{pal, Clip, Key, Res, Ui};
use std::path::PathBuf;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const W: i32 = 640;
const H: i32 = 430;
const LIST: i32 = 112;
const PAGE: &str = "https://github.com/lostfile1/Dialtone/issues";
const BUTTONS: [&str; 4] = ["Save a copy", "Copy the text", "Where to send it", "Close"];

/// What of this computer may matter.
fn system(ui: &Ui) -> String {
    let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
    let os = read("/etc/os-release").lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).map_or("Linux".into(), |n| n.trim_matches('"').to_string());
    let s = ui.conn.setup();
    let v = s.release_number;
    format!(
        "System: {os}, kernel {}, {}\nScreen: {} {}.{}.{}, {} by {} points, {} bits, size {}, words {}\n",
        read("/proc/sys/kernel/osrelease").trim(), std::env::consts::ARCH,
        String::from_utf8_lossy(&s.vendor), v / 10_000_000, v / 100_000 % 100, v / 1000 % 100,
        ui.sw, ui.sh, ui.depth, ui.conn.size(), dtui::words()
    )
}

fn main() -> Res<()> {
    let ui = Ui::new()?;
    let file = std::env::args_os().nth(1).map(PathBuf::from).or_else(|| dtkeep::trouble::all().into_iter().next());
    let text = file.as_ref().and_then(|f| std::fs::read(f).ok()).map(|b| String::from_utf8_lossy(&b).into_owned());
    let who = text.as_ref().and_then(|t| Some(t.lines().next()?.rsplit_once(", ")?.1.to_string()));
    let name = who.as_ref().map(|w| match w.as_str() {
        "dtworld" => "The world browser", "dtchat" => "Chat", "dtmail" => "Mail", "dtcal" => "Calendar", "dtfiles" => "Files", "dtnote" => "Notepad", "dtpaint" => "Paint", "dttunes" => "Music", "dtview" => "The picture viewer",
        "dtterm" => "The terminal", "dtcalc" => "The calculator", "dttop" => "The system monitor", "dtpanel" => "The panel", "dtwm" => "The window manager", "dtdesk" => "The desktop", "dtsettings" => "Settings", "dtfurn" => "The furniture maker", w => w,
    }.to_string());
    let all = text.map(|t| format!("{t}\n\n{}", system(&ui))).unwrap_or_default();
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS;
    let win = ui.window(0, 0, W as u16, H as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Problem Report");
    ui.one_size(win, W, H);
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, W as u16, H as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    let mut clip = Clip::default();
    let cols = ((W - 48) / ui.cw as i32) as usize;
    let lines: Vec<String> = all.lines().flat_map(|l| dtui::wrap(l, cols)).collect();
    let row = ui.ch as i32 + 2;
    let rows = ((H - LIST - 60) / row) as usize;
    let (mut top, mut said) = (0usize, String::new());
    let bw = (W - 32 - 3 * 8) / 4;
    loop {
        let head = match &name {
            Some(n) => format!("{n} stopped, and that should not happen. This is what is known about it. If you send it to whoever makes Dialtone, it can be put right. Nothing is sent by itself; read it first if you like."),
            None => "Nothing has gone wrong that was written down. If a program of Dialtone stops, this is where it can be read.".into(),
        };
        ui.fill(buf, pal::FACE, 0, 0, W, H);
        for (i, l) in dtui::wrap(&head, ((W - 32) / ui.cw as i32) as usize).iter().take(4).enumerate() {
            ui.text(buf, 16, 14 + i as i32 * (ui.ch as i32 + 3), pal::BLACK, pal::FACE, l);
        }
        ui.bevel(buf, 16, LIST - 10, W - 32, rows as i32 * row + 12, false, pal::PAPER);
        for (i, l) in lines.iter().skip(top).take(rows).enumerate() {
            ui.text(buf, 24, LIST - 4 + i as i32 * row, pal::BLACK, pal::PAPER, l);
        }
        for (i, t) in BUTTONS.iter().enumerate().filter(|b| name.is_some() || b.0 == 3) {
            ui.button(buf, 16 + i as i32 * (bw + 8), H - 40, bw, 28, t, false);
        }
        if !said.is_empty() && name.is_some() {
            ui.text(buf, 16, LIST - 14 - ui.ch as i32, ui.theme.words(ui.theme.title2, pal::FACE).0, pal::FACE, &said);
        }
        ui.conn.copy_area(buf, win, ui.gc, 0, 0, 0, 0, W as u16, H as u16)?;
        ui.flush();
        let most = lines.len().saturating_sub(rows);
        match ui.conn.wait_for_event()? {
            Event::KeyPress(e) => match keys.lookup(e.detail, e.state.into()) {
                Key::Escape | Key::Enter => return Ok(()),
                Key::Char('c') if u16::from(e.state) & 4 != 0 => clip.copy(&ui, win, all.clone(), e.time),
                Key::Down => top = (top + 1).min(most),
                Key::Up => top = top.saturating_sub(1),
                Key::PageDown => top = (top + rows).min(most),
                Key::PageUp => top = top.saturating_sub(rows),
                _ => {}
            },
            Event::ButtonPress(e) => match e.detail {
                4 => top = top.saturating_sub(3),
                5 => top = (top + 3).min(most),
                1 if e.event_y as i32 >= H - 42 => {
                    match (e.event_x as i32 - 16).div_euclid(bw + 8) {
                        3 => return Ok(()),
                        _ if name.is_none() => {}
                        0 => {
                            let d = [dtui::home().join("Documents"), dtui::home()].into_iter().find(|d| d.is_dir()).unwrap_or("/tmp".into());
                            let n = file.as_ref().and_then(|f| f.file_name()).unwrap_or("problem.txt".as_ref()).to_string_lossy().into_owned();
                            said = match std::fs::write(d.join(format!("Dialtone problem {n}")), &all) {
                                Ok(()) => format!("It is in {} now.", d.file_name().unwrap_or_default().to_string_lossy()),
                                Err(e) => format!("It could not be saved: {e}"),
                            };
                        }
                        1 => {
                            clip.copy(&ui, win, all.clone(), e.time);
                            said = "It can be pasted now, while this is open.".into();
                        }
                        2 => {
                            dtui::spawn(&format!("dtopen {PAGE}"));
                            said = "Opening it. Paste or attach the text there.".into();
                        }
                        _ => {}
                    }
                }
                _ => {}
            },
            Event::SelectionRequest(e) => clip.lend(&ui, &e),
            Event::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
            _ => {}
        }
    }
}
