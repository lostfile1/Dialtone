//! Notices and sounds, the name in worlds, and backing up who one is.

use crate::*;

/// What the passphrase box is being used for.
#[derive(Clone, PartialEq)]
enum Ask {
    Nothing,
    Backup,
    /// typed once; now the same again
    Again(String),
    Restore,
}

pub struct General {
    nick: String,
    ask: Ask,
    pass: String,
    said: String,
}

const SWITCHES: [(&str, &str, &str); 6] = [
    ("popups", "Pop-ups", "Small notices beside the panel"),
    ("watch", "Worlds", "Say what waits for you there, also when you are out"),
    ("news", "Updates", "Say when a new version is out"),
    ("fx", "Effects", "Footsteps, doors and rain in worlds"),
    ("music", "Music", "The jukebox"),
    ("voices", "Voices", "People talking out loud"),
];
const NICK_Y: i32 = TOP + 22 + 6 * 32 + 30;
const KEY_Y: i32 = NICK_Y + 78;

fn on(k: &str) -> bool {
    if k == "music" { dtui::setting(k).as_deref() != Some("0") } else { dtui::setting(k).as_deref() != Some("off") }
}

impl General {
    pub fn new() -> General {
        General { nick: dtnet::nick(), ask: Ask::Nothing, pass: String::new(), said: "Your key is you. Lose it and nobody can give it back.".into() }
    }
}

impl App {
    pub fn draw_general(&self) {
        let (ui, b, g) = (&self.ui, self.buf, &self.general);
        self.words(M, TOP, "Notices, and sounds in worlds");
        for (i, (k, n, what)) in SWITCHES.iter().enumerate() {
            let y = TOP + 22 + i as i32 * 32;
            ui.button(b, M, y, 140, 26, &format!("{n}: {}", if on(k) { "on" } else { "off" }), on(k));
            self.faint(M + 154, y + 6, what, 1);
        }
        self.words(M, NICK_Y - 22, "Nickname in worlds (type to change)");
        if g.ask == Ask::Nothing {
            self.field(M, NICK_Y, 300, &g.nick);
        } else {
            ui.bevel(b, M, NICK_Y, 300, 26, false, pal::FACE);
            ui.text(b, M + 8, NICK_Y + (26 - ui.ch as i32) / 2, pal::SHADE, pal::FACE, &g.nick);
        }
        self.faint(M + 314, NICK_Y + 6, "Your key tag is added after it.", 1);
        self.words(M, KEY_Y - 22, "Your key, items, friends and letters");
        if g.ask == Ask::Nothing {
            ui.button(b, M, KEY_Y, 150, 26, "Back up...", false);
            ui.button(b, M + 158, KEY_Y, 150, 26, "Restore...", false);
        } else {
            let prompt = if matches!(g.ask, Ask::Again(_)) { "Same again:" } else { "Passphrase:" };
            self.words(M, KEY_Y + 6, prompt);
            self.field(M + 110, KEY_Y, 300, &"*".repeat(g.pass.chars().count().min(30)));
        }
        self.faint(M, KEY_Y + 36, &g.said, 4);
    }
    pub fn click_general(&mut self, x: i32, y: i32) {
        let i = (y - TOP - 22).div_euclid(32);
        if (M..M + 140).contains(&x) && (0..SWITCHES.len() as i32).contains(&i) {
            let k = SWITCHES[i as usize].0;
            dtui::set_setting(k, match (k, on(k)) { ("music", true) => "0", ("music", false) => "6", (_, true) => "off", _ => "on" });
            return self.done();
        }
        let g = &mut self.general;
        if g.ask == Ask::Nothing && (KEY_Y..KEY_Y + 26).contains(&y) && (M..M + 308).contains(&x) {
            let file = dtnet::backup_path().display().to_string();
            (g.ask, g.said) = if x < M + 154 {
                (Ask::Backup, format!("Choose a passphrase of 8 or more characters, then Enter. It will go in {file}. Esc cancels."))
            } else {
                (Ask::Restore, format!("Reads {file} and makes you the person in it. The key you have now is kept beside it. Esc cancels."))
            };
        }
    }
    pub fn key_general(&mut self, k: Key) {
        let g = &mut self.general;
        if g.ask == Ask::Nothing {
            let before = g.nick.clone();
            match k {
                Key::Char(c) if (c.is_ascii_alphanumeric() || c == '_' || c == '-') && g.nick.len() < 16 => g.nick.push(c),
                Key::Backspace => {
                    g.nick.pop();
                }
                _ => {}
            }
            if g.nick != before && !g.nick.is_empty() {
                let _ = std::fs::create_dir_all(dtui::config_dir());
                let _ = std::fs::write(dtui::config_dir().join("nick"), &g.nick);
            }
            return;
        }
        match k {
            Key::Char(c) if g.pass.len() < 200 => g.pass.push(c),
            Key::Backspace => {
                g.pass.pop();
            }
            Key::Escape => (g.ask, g.pass, g.said) = (Ask::Nothing, String::new(), "Cancelled.".into()),
            Key::Enter => {
                let typed = std::mem::take(&mut g.pass);
                let path = dtnet::backup_path();
                (g.ask, g.said) = match std::mem::replace(&mut g.ask, Ask::Nothing) {
                    Ask::Backup if typed.chars().count() < 8 => (Ask::Backup, "Use at least 8 characters.".into()),
                    Ask::Backup => (Ask::Again(typed), "Type it once more. There is no way to recover it.".into()),
                    Ask::Again(first) if first != typed => (Ask::Backup, "Those were different. Start again.".into()),
                    Ask::Again(first) => (Ask::Nothing, match dtnet::identity().and_then(|id| dtnet::backup(&id, &first, &path)) {
                        Ok(()) => format!("Saved to {}. Keep a copy somewhere else.", path.display()),
                        Err(e) => format!("Could not back up: {e}"),
                    }),
                    Ask::Restore => (Ask::Nothing, match dtnet::restore(&path, &typed) {
                        Ok(id) => {
                            g.nick = dtnet::nick();
                            format!("You are now {}. Restart any open world browser.", dtnet::true_name(&g.nick, &id.public_hex()))
                        }
                        Err(e) => format!("Nothing was changed: {e}"),
                    }),
                    Ask::Nothing => (Ask::Nothing, String::new()),
                };
            }
            _ => {}
        }
    }
}
