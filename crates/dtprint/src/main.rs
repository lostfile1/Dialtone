//! dtprint - send a file to a printer, by CUPS (lp). It asks which printer
//! and how many copies.

use dtui::{pal, Key, Res, Ui};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const W: i32 = 440;

/// The printers `lpstat -e` names, and the usual one of `lpstat -d`.
fn printers(names: &str, usual: &str) -> (Vec<String>, usize) {
    let v: Vec<String> = names.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty() && l.len() <= 120 && !l.starts_with('-')).take(40).collect();
    let d = usual.rsplit(':').next().unwrap_or("").trim();
    let at = v.iter().position(|p| p == d).unwrap_or(0);
    (v, at)
}
fn said(c: &mut Command) -> Option<String> {
    let o = c.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

fn main() -> Res<()> {
    let Some(file) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: dtprint FILE");
        std::process::exit(2);
    };
    let name = file.file_name().map_or("?".into(), |n| n.to_string_lossy().into_owned());
    let have = said(Command::new("lpstat").arg("-e"));
    let (all, mut at) = printers(have.as_deref().unwrap_or(""), &said(Command::new("lpstat").arg("-d")).unwrap_or_default());
    let mut note = match &have {
        None => "Printing is done by CUPS, which isn't installed or isn't running. Put in the package cups, start it, and add your printer at http://localhost:631".to_string(),
        Some(_) if all.is_empty() => "No printer is set up yet. Add yours at http://localhost:631 (that is CUPS, in a web browser).".into(),
        Some(_) => String::new(),
    };
    let rows = all.len().clamp(1, 8) as i32;
    let ui = Ui::new()?;
    // room for four lines of what is wrong, however large the words are
    let h = 64 + rows * 24 + 4 * (ui.ch as i32 + 2) + 68;
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS;
    let win = ui.window(0, 0, W as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Print");
    ui.one_size(win, W, h);
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    let (mut copies, mut dirty, mut done) = (1u32, true, None::<std::time::Instant>);
    let list_y = 40;
    let by = h - 38;
    loop {
        while let Some(ev) = ui.conn.poll_for_event()? {
            let mut go = false;
            match ev {
                Event::KeyPress(e) => match keys.lookup(e.detail, e.state.into()) {
                    Key::Escape => return Ok(()),
                    Key::Up => at = at.saturating_sub(1),
                    Key::Down => at = (at + 1).min(all.len().saturating_sub(1)),
                    Key::Char('+' | '=') | Key::Right => copies = (copies + 1).min(99),
                    Key::Char('-') | Key::Left => copies = copies.saturating_sub(1).max(1),
                    Key::Enter => go = true,
                    _ => {}
                },
                Event::ButtonPress(e) if e.detail == 1 => {
                    let (x, y) = (e.event_x as i32, e.event_y as i32);
                    if (list_y..list_y + rows * 24).contains(&y) && ((y - list_y) / 24) < all.len() as i32 {
                        at = ((y - list_y) / 24) as usize;
                    } else if (by - 38..by - 12).contains(&y) && (110..138).contains(&x) {
                        copies = copies.saturating_sub(1).max(1);
                    } else if (by - 38..by - 12).contains(&y) && (186..214).contains(&x) {
                        copies = (copies + 1).min(99);
                    } else if (by..by + 26).contains(&y) {
                        if (W - 200..W - 110).contains(&x) {
                            go = true;
                        } else if (W - 100..W - 16).contains(&x) {
                            return Ok(());
                        }
                    }
                }
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
                _ => {}
            }
            if go && done.is_none() {
                if let Some(p) = all.get(at) {
                    let out = Command::new("lp").args(["-d", p, "-n", &copies.to_string(), "--"]).arg(&file).stdin(Stdio::null()).output();
                    match out {
                        Ok(o) if o.status.success() => {
                            note = format!("Sent to {p}.");
                            done = Some(std::time::Instant::now());
                        }
                        Ok(o) => note = format!("It could not be printed: {}", String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or("the printer said no").chars().take(150).collect::<String>()),
                        Err(_) => note = "It could not be printed: lp isn't there.".into(),
                    }
                }
            }
            dirty = true;
        }
        if done.is_some_and(|t| t.elapsed().as_millis() > 1400) {
            return Ok(());
        }
        if dirty {
            let (b, ch, cw) = (win, ui.ch as i32, ui.cw as i32);
            ui.fill(b, pal::FACE, 0, 0, W, h);
            ui.text(b, 16, 12, pal::BLACK, pal::FACE, &Ui::cut(&format!("Print {name} on:"), ((W - 32) / cw) as usize));
            ui.bevel(b, 14, list_y - 3, W - 28, rows * 24 + 6, false, pal::PAPER);
            for (i, p) in all.iter().enumerate().take(8) {
                let (fg, bg) = if i == at { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::PAPER) };
                ui.fill(b, bg, 16, list_y + i as i32 * 24, W - 32, 24);
                ui.text(b, 24, list_y + i as i32 * 24 + (24 - ch) / 2, fg, bg, &Ui::cut(p, ((W - 48) / cw) as usize));
            }
            ui.text(b, 16, by - 38 + (26 - ch) / 2, pal::BLACK, pal::FACE, "Copies");
            ui.button(b, 110, by - 38, 28, 26, "-", false);
            ui.text(b, 150, by - 38 + (26 - ch) / 2, pal::BLACK, pal::FACE, &format!("{copies:>2}"));
            ui.button(b, 186, by - 38, 28, 26, "+", false);
            for (i, l) in dtui::wrap(&note, ((W - 32) / cw) as usize).iter().take(4).enumerate() {
                ui.text(b, 16, list_y + rows * 24 + 10 + i as i32 * (ch + 2), pal::SHADE, pal::FACE, l);
            }
            if !all.is_empty() {
                ui.button(b, W - 200, by, 90, 26, "Print", false);
            }
            ui.button(b, W - 100, by, 84, 26, "Close", false);
            ui.flush();
            dirty = false;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn which_printers() {
        assert_eq!(printers("Office\nLaser_2\n\n", "system default destination: Laser_2\n"), (vec!["Office".to_string(), "Laser_2".into()], 1));
        assert_eq!(printers("", "no system default destination"), (vec![], 0));
        assert_eq!(printers("-odd\nOne\n", "").0, ["One"]);
    }
}
