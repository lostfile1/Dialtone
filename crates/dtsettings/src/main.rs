//! dtsettings - Dialtone desktop settings: colours, clock, nickname, and
//! backing up or restoring who you are.
//! Changes are written to ~/.config/dialtone/ and take effect at once.

use dtui::{pal, Key, Res, Theme, Ui, THEMES};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const W: i32 = 420;
const H: i32 = 540;
const ROW: i32 = 26;
const THEME_Y: i32 = 40;

/// What the passphrase box is being used for.
#[derive(Clone, PartialEq)]
enum Ask {
    Nothing,
    Backup,
    /// typed once; now the same again
    Again(String),
    Restore,
}

fn main() -> Res<()> {
    let mut ui = Ui::new()?;
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS;
    let win = ui.window(0, 0, W as u16, H as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Settings");
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    let nick_path = dtui::config_dir().join("nick");
    let mut nick = std::fs::read_to_string(&nick_path).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| std::env::var("USER").unwrap_or_else(|_| "guest".into()));
    let mut current = dtui::setting("theme").unwrap_or_else(|| "teal".into());
    let clock_y = THEME_Y + THEMES.len() as i32 * ROW + 34;
    let note_y = clock_y + 58;
    let world_y = note_y + 32;
    let nick_y = world_y + 62;
    let music = || dtui::setting("music").as_deref() != Some("0");
    let on = |k: &str| dtui::setting(k).as_deref() != Some("off");
    let key_y = nick_y + 76;
    let mut ask = Ask::Nothing;
    let mut pass = String::new();
    let mut said = "Your key is you. Lose it and nobody can give it back.".to_string();
    loop {
        // draw
        ui.fill(win, pal::FACE, 0, 0, W, H);
        ui.text(win, 14, 14, pal::BLACK, pal::FACE, "Desktop colours");
        for (i, (id, name, c)) in THEMES.iter().enumerate() {
            let y = THEME_Y + i as i32 * ROW;
            let on = *id == current;
            ui.bevel(win, 14, y, W - 28, ROW - 4, !on, if on { pal::PAPER } else { pal::FACE });
            for (k, col) in c.iter().enumerate() {
                ui.fill(win, pal::DARK, 22 + k as i32 * 22, y + 4, 18, ROW - 12);
                ui.fill(win, *col, 23 + k as i32 * 22, y + 5, 16, ROW - 14);
            }
            ui.text(win, 122, y + (ROW - 4 - ui.ch as i32) / 2, pal::BLACK, if on { pal::PAPER } else { pal::FACE }, name);
        }
        ui.text(win, 14, clock_y - 22, pal::BLACK, pal::FACE, "Clock");
        ui.button(win, 14, clock_y, 120, 26, "24 hour", ui.theme.clock24);
        ui.button(win, 142, clock_y, 120, 26, "12 hour", !ui.theme.clock24);
        ui.text(win, 14, note_y - 22, pal::BLACK, pal::FACE, "Notices and world sounds");
        ui.button(win, 14, note_y, 124, 26, if on("popups") { "Pop-ups: on" } else { "Pop-ups: off" }, on("popups"));
        ui.button(win, 146, note_y, 124, 26, if on("sounds") { "Sounds: on" } else { "Sounds: off" }, on("sounds"));
        ui.button(win, 278, note_y, 128, 26, if on("news") { "Updates: on" } else { "Updates: off" }, on("news"));
        ui.button(win, 14, world_y, 124, 26, if on("fx") { "Effects: on" } else { "Effects: off" }, on("fx"));
        ui.button(win, 146, world_y, 124, 26, if music() { "Music: on" } else { "Music: off" }, music());
        ui.button(win, 278, world_y, 128, 26, if on("voices") { "Voices: on" } else { "Voices: off" }, on("voices"));
        ui.text(win, 14, nick_y - 22, pal::BLACK, pal::FACE, "Nickname in worlds (type to change)");
        ui.bevel(win, 14, nick_y, W - 28, 26, false, pal::WHITE);
        ui.text(win, 22, nick_y + (26 - ui.ch as i32) / 2, pal::BLACK, pal::WHITE, &format!("{nick}_"));
        ui.text(win, 14, nick_y + 32, pal::SHADE, pal::FACE, "Your key tag is always added after it.");
        ui.text(win, 14, key_y - 22, pal::BLACK, pal::FACE, "Your key, items, friends and letters");
        if ask == Ask::Nothing {
            ui.button(win, 14, key_y, 150, 26, "Back up...", false);
            ui.button(win, 172, key_y, 150, 26, "Restore...", false);
        } else {
            let prompt = match ask {
                Ask::Again(_) => "Same again:",
                _ => "Passphrase:",
            };
            ui.text(win, 14, key_y + (26 - ui.ch as i32) / 2, pal::BLACK, pal::FACE, prompt);
            let x = 14 + 12 * ui.cw as i32;
            ui.bevel(win, x, key_y, W - x - 14, 26, false, pal::WHITE);
            ui.text(win, x + 8, key_y + (26 - ui.ch as i32) / 2, pal::BLACK, pal::WHITE, &format!("{}_", "*".repeat(pass.chars().count().min(30))));
        }
        for (i, l) in dtui::wrap(&said, ((W - 28) / ui.cw as i32) as usize).iter().take(3).enumerate() {
            ui.text(win, 14, key_y + 34 + i as i32 * (ui.ch as i32 + 1), pal::SHADE, pal::FACE, l);
        }
        ui.flush();

        let mut changed = false;
        match ui.conn.wait_for_event()? {
            Event::ButtonPress(e) => {
                let (x, y) = (e.event_x as i32, e.event_y as i32);
                let i = (y - THEME_Y) / ROW;
                if y >= THEME_Y && (i as usize) < THEMES.len() {
                    current = THEMES[i as usize].0.to_string();
                    dtui::set_setting("theme", &current);
                    changed = true;
                } else if y >= clock_y && y < clock_y + 26 && (14..262).contains(&x) {
                    dtui::set_setting("clock", if x < 138 { "24" } else { "12" });
                    changed = true;
                } else if y >= note_y && y < note_y + 26 && (14..406).contains(&x) {
                    let k = match x { ..=141 => "popups", 142..=273 => "sounds", _ => "news" };
                    dtui::set_setting(k, if on(k) { "off" } else { "on" });
                    changed = true;
                } else if y >= world_y && y < world_y + 26 && (14..406).contains(&x) {
                    match x {
                        ..=141 => dtui::set_setting("fx", if on("fx") { "off" } else { "on" }),
                        142..=273 => dtui::set_setting("music", if music() { "0" } else { "6" }),
                        _ => dtui::set_setting("voices", if on("voices") { "off" } else { "on" }),
                    }
                    changed = true;
                } else if ask == Ask::Nothing && y >= key_y && y < key_y + 26 && (14..322).contains(&x) {
                    let file = dtnet::backup_path().display().to_string();
                    if x < 168 {
                        ask = Ask::Backup;
                        said = format!("Choose a passphrase of 8 or more characters, then Enter. It will go in {file}. Esc cancels.");
                    } else {
                        ask = Ask::Restore;
                        said = format!("Reads {file} and makes you the person in it. The key you have now is kept beside it. Esc cancels.");
                    }
                }
            }
            Event::KeyPress(e) if ask != Ask::Nothing => match keys.lookup(e.detail, u16::from(e.state)) {
                Key::Char(c) if pass.len() < 200 => pass.push(c),
                Key::Backspace => {
                    pass.pop();
                }
                Key::Escape => {
                    (ask, pass, said) = (Ask::Nothing, String::new(), "Cancelled.".into());
                }
                Key::Enter => {
                    let typed = std::mem::take(&mut pass);
                    let path = dtnet::backup_path();
                    (ask, said) = match ask {
                        Ask::Backup if typed.chars().count() < 8 => (Ask::Backup, "Use at least 8 characters.".into()),
                        Ask::Backup => (Ask::Again(typed), "Type it once more. There is no way to recover it.".into()),
                        Ask::Again(first) if first != typed => (Ask::Backup, "Those were different. Start again.".into()),
                        Ask::Again(first) => (Ask::Nothing, match dtnet::identity().and_then(|id| dtnet::backup(&id, &first, &path)) {
                            Ok(()) => format!("Saved to {}. Keep a copy somewhere else.", path.display()),
                            Err(e) => format!("Could not back up: {e}"),
                        }),
                        Ask::Restore => (Ask::Nothing, match dtnet::restore(&path, &typed) {
                            Ok(id) => {
                                nick = dtnet::nick();
                                format!("You are now {}. Restart any open world browser.", dtnet::true_name(&nick, &id.public_hex()))
                            }
                            Err(e) => format!("Nothing was changed: {e}"),
                        }),
                        Ask::Nothing => (Ask::Nothing, String::new()),
                    };
                }
                _ => {}
            },
            Event::KeyPress(e) => {
                let before = nick.clone();
                match keys.lookup(e.detail, u16::from(e.state)) {
                    Key::Char(c) if (c.is_ascii_alphanumeric() || c == '_' || c == '-') && nick.len() < 16 => nick.push(c),
                    Key::Backspace => {
                        nick.pop();
                    }
                    _ => {}
                }
                if nick != before && !nick.is_empty() {
                    let _ = std::fs::create_dir_all(dtui::config_dir());
                    let _ = std::fs::write(&nick_path, &nick);
                }
            }
            Event::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
            _ => {}
        }
        if changed {
            ui.theme = Theme::load();
            ui.announce_settings();
        }
    }
}
