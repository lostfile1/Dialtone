//! dtsettings - Dialtone desktop settings: colours, clock, nickname.
//! Changes are written to ~/.config/dialtone/ and take effect at once.

use dtui::{pal, Key, Res, Theme, Ui, THEMES};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const W: i32 = 420;
const H: i32 = 380;
const ROW: i32 = 30;
const THEME_Y: i32 = 40;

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
    let clock_y = THEME_Y + THEMES.len() as i32 * ROW + 40;
    let nick_y = clock_y + 70;
    loop {
        // draw
        ui.fill(win, pal::FACE, 0, 0, W, H);
        ui.text(win, 14, 14, pal::BLACK, pal::FACE, "Desktop colours");
        for (i, (id, name, c)) in THEMES.iter().enumerate() {
            let y = THEME_Y + i as i32 * ROW;
            let on = *id == current;
            ui.bevel(win, 14, y, W - 28, ROW - 4, !on, if on { pal::PAPER } else { pal::FACE });
            for (k, col) in c.iter().enumerate() {
                ui.fill(win, pal::DARK, 22 + k as i32 * 22, y + 5, 18, ROW - 14);
                ui.fill(win, *col, 23 + k as i32 * 22, y + 6, 16, ROW - 16);
            }
            ui.text(win, 122, y + (ROW - 4 - ui.ch as i32) / 2, pal::BLACK, if on { pal::PAPER } else { pal::FACE }, name);
        }
        ui.text(win, 14, clock_y - 22, pal::BLACK, pal::FACE, "Clock");
        ui.button(win, 14, clock_y, 120, 26, "24 hour", ui.theme.clock24);
        ui.button(win, 142, clock_y, 120, 26, "12 hour", !ui.theme.clock24);
        ui.text(win, 14, nick_y - 22, pal::BLACK, pal::FACE, "Nickname in worlds (type to change)");
        ui.bevel(win, 14, nick_y, W - 28, 26, false, pal::WHITE);
        ui.text(win, 22, nick_y + (26 - ui.ch as i32) / 2, pal::BLACK, pal::WHITE, &format!("{nick}_"));
        ui.text(win, 14, nick_y + 36, pal::SHADE, pal::FACE, "Your key tag is always added after it.");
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
                } else if y >= clock_y && y < clock_y + 26 && x >= 14 && x < 262 {
                    dtui::set_setting("clock", if x < 138 { "24" } else { "12" });
                    changed = true;
                }
            }
            Event::KeyPress(e) => {
                let before = nick.clone();
                match keys.lookup(e.detail, u16::from(e.state) & 1 != 0) {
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
