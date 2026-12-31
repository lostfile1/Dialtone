//! Sounds, the screensaver and its lock, widgets and the pet.

use crate::*;
use dtchime::On;
use dtsaver::{MINUTES, SAVERS};

const BW: i32 = 116;
const WIDGETS: [(&str, &str, &str); 3] = [("weather", "Weather", "For a town you type; from Open-Meteo"), ("music", "Music", "Plays what is in your Music folder"), ("friends", "Friends", "Who is about in your worlds")];
const SOUNDS: [(&str, &str, bool, &str); 4] = [("sounds", "Notices", true, "Messages and mail"), ("loginsound", "Session", true, "When you log in and out"), ("joinsound", "Joining", true, "When you go to a world from the start screen"), ("windowsounds", "Windows", false, "When one opens or closes")];
const HEAR: [(On, &str); 7] = [(On::Login, "Log in"), (On::Logout, "Log out"), (On::Notice, "Notice"), (On::Mail, "Mail"), (On::Open, "Open"), (On::Close, "Close"), (On::Join, "Join")];

#[derive(Default)]
pub struct Extras {
    /// a passphrase being typed, and what was typed the first time
    pass: Option<String>,
    first: Option<String>,
    said: String,
}

fn is(k: &str, unless: bool) -> bool {
    dtui::setting(k).map_or(unless, |v| v != "off")
}
fn flip(k: &str, unless: bool) {
    dtui::set_setting(k, if is(k, unless) { "off" } else { "on" });
}
fn widgets() -> Vec<String> {
    dtui::setting("widgets").unwrap_or_default().split(',').filter(|w| !w.is_empty()).map(String::from).collect()
}

impl App {
    fn choice(&self, x: i32, y: i32, name: &str, on: bool) {
        self.ui.button(self.buf, x, y, BW, 26, &name.chars().take(((BW - 8) / self.ui.cw as i32) as usize).collect::<String>(), on);
    }
    /// One of a row of six, by where the mouse was.
    fn chosen_at(&self, x: i32, y: i32, y0: i32, n: usize) -> Option<usize> {
        let (a, b) = ((x - M).div_euclid(BW + 6), (y - y0).div_euclid(32));
        let i = b * 6 + a;
        (x >= M && y >= y0 && a < 6 && (x - M).rem_euclid(BW + 6) < BW && (y - y0).rem_euclid(32) < 26 && (i as usize) < n).then_some(i as usize)
    }
    fn at(i: usize, y0: i32) -> (i32, i32) {
        (M + i as i32 % 6 * (BW + 6), y0 + i as i32 / 6 * 32)
    }

    // ---- sounds ----
    fn sound_themes() -> Vec<(String, String)> {
        dtchime::THEMES.iter().map(|t| (t.0.into(), t.1.into())).chain(dtchime::own_themes().into_iter().map(|n| (format!("own:{n}"), n))).take(12).collect()
    }
    pub fn draw_sounds(&self) {
        let now = dtchime::chosen();
        self.words(M, TOP, "Sound theme");
        for (i, (id, n)) in Self::sound_themes().iter().enumerate() {
            let (x, y) = Self::at(i, TOP + 22);
            self.choice(x, y, n, *id == now);
        }
        self.words(M, TOP + 100, "Hear it");
        for (i, (_, n)) in HEAR.iter().enumerate() {
            let (x, y) = Self::at(i, TOP + 122);
            self.choice(x, y, n, false);
        }
        self.words(M, TOP + 200, "When there are sounds");
        for (i, (k, n, unless, what)) in SOUNDS.iter().enumerate() {
            let y = TOP + 222 + i as i32 * 32;
            let on = is(k, *unless);
            self.ui.button(self.buf, M, y, 150, 26, &format!("{n}: {}", if on { "on" } else { "off" }), on);
            self.faint(M + 164, y + 6, what, 1);
        }
        self.faint(M, TOP + 366, "Your own: make a folder in Dialtone/Sounds in your home folder and put sounds in it called login, logout, notice, mail, open, close and join, as WAV, Ogg, FLAC or MP3. What you leave out stays silent.", 4);
    }
    pub fn click_sounds(&mut self, x: i32, y: i32) {
        let themes = Self::sound_themes();
        if let Some(i) = self.chosen_at(x, y, TOP + 22, themes.len()) {
            dtui::set_setting("soundtheme", &themes[i].0);
            dtchime::try_out(&themes[i].0, On::Mail);
            return self.done();
        }
        if let Some(i) = self.chosen_at(x, y, TOP + 122, HEAR.len()) {
            return dtchime::try_out(&dtchime::chosen(), HEAR[i].0);
        }
        let i = (y - TOP - 222).div_euclid(32);
        if (M..M + 150).contains(&x) && (0..4).contains(&i) {
            flip(SOUNDS[i as usize].0, SOUNDS[i as usize].2);
            self.done();
        }
    }

    // ---- the screen ----
    pub fn draw_screen(&self) {
        self.draw_sides();
        let e = &self.extras;
        let (now, mins) = (dtsaver::saver(), dtsaver::minutes());
        self.words(M, TOP, "Screensaver");
        for (i, (id, n)) in SAVERS.iter().enumerate() {
            let (x, y) = Self::at(i, TOP + 22);
            self.choice(x, y, n, *id == now);
        }
        self.ui.button(self.buf, M + 5 * (BW + 6), TOP + 54, BW, 26, "Show it now", false);
        self.faint(M, TOP + 90, "World shows the world you are in, as it goes on.", 1);
        self.words(M, TOP + 124, "After this many minutes without the mouse or a key");
        for (i, m) in MINUTES.iter().enumerate() {
            let (x, y) = Self::at(i, TOP + 146);
            self.choice(x, y, &m.to_string(), *m == mins);
        }
        self.words(M, TOP + 200, "Lock");
        let has = dtsaver::has_lock();
        if let Some(p) = &e.pass {
            self.words(M, TOP + 228, if e.first.is_some() { "Same again:" } else { "Passphrase:" });
            self.field(M + 116, TOP + 222, 300, &"*".repeat(p.chars().count().min(30)));
        } else {
            let on = is("lock", false) && has;
            self.ui.button(self.buf, M, TOP + 222, 2 * BW + 6, 26, if has { "Another passphrase..." } else { "Choose a passphrase..." }, false);
            if has {
                self.ui.button(self.buf, M + 2 * (BW + 6), TOP + 222, 2 * BW + 6, 26, &format!("With the saver: {}", if on { "on" } else { "off" }), on);
                self.ui.button(self.buf, M + 4 * (BW + 6), TOP + 222, BW, 26, "Lock now", false);
                self.ui.button(self.buf, M + 5 * (BW + 6), TOP + 222, BW, 26, "No lock", false);
            }
        }
        let t = if e.said.is_empty() { "Ctrl+Alt+L locks the screen at any time. The lock keeps out who passes by; it doesn't protect your files from someone who can restart the computer or reach another console of it. If you forget the passphrase, log in on a console (Ctrl+Alt+F3) and take away ~/.config/dialtone/lock." } else { &e.said };
        self.faint(M, TOP + 262, t, 6);
    }
    pub fn click_screen(&mut self, x: i32, y: i32) {
        if self.extras.pass.is_none() && self.click_sides(x, y) {
            return;
        }
        self.extras.said.clear();
        if let Some(i) = self.chosen_at(x, y, TOP + 22, SAVERS.len()) {
            dtui::set_setting("saver", SAVERS[i].0);
            return self.done();
        }
        if let Some(i) = self.chosen_at(x, y, TOP + 146, MINUTES.len()) {
            dtui::set_setting("savermins", &MINUTES[i].to_string());
            return self.done();
        }
        if (TOP + 54..TOP + 80).contains(&y) && x >= M + 5 * (BW + 6) {
            return dtui::spawn(&format!("dtsaver --show {}", dtsaver::saver()));
        }
        if !(TOP + 222..TOP + 248).contains(&y) || self.extras.pass.is_some() {
            return;
        }
        match (x - M).div_euclid(BW + 6) {
            0 | 1 => (self.extras.pass, self.extras.first) = (Some(String::new()), None),
            2 | 3 if dtsaver::has_lock() => {
                flip("lock", false);
                self.done();
            }
            4 if dtsaver::has_lock() => dtui::spawn("dtsaver --lock"),
            5 if dtsaver::has_lock() => {
                dtsaver::drop_lock();
                self.extras.said = "There is no lock any more.".into();
            }
            _ => {}
        }
    }
    pub fn key_screen(&mut self, k: Key) {
        let e = &mut self.extras;
        let Some(p) = &mut e.pass else { return };
        match k {
            Key::Char(c) if p.chars().count() < 200 => p.push(c),
            Key::Backspace => {
                p.pop();
            }
            Key::Escape => (e.pass, e.first, e.said) = (None, None, "Nothing was changed.".into()),
            Key::Enter if p.chars().count() < 4 => e.said = "Use at least 4 characters.".into(),
            Key::Enter => match e.first.take() {
                None => {
                    e.first = e.pass.replace(String::new());
                    e.said = "Type it once more.".into();
                }
                Some(f) if Some(&f) != e.pass.as_ref() => (e.pass, e.said) = (Some(String::new()), "Those were different. Start again.".into()),
                Some(f) => {
                    e.said = match dtsaver::set_lock(&f) {
                        Ok(()) => {
                            dtui::set_setting("lock", "on");
                            "Kept. The screen locks with the saver now, and with Ctrl+Alt+L.".into()
                        }
                        Err(x) => format!("It could not be kept: {x}"),
                    };
                    e.pass = None;
                }
            },
            _ => {}
        }
    }

    // ---- widgets and the pet ----
    pub fn draw_extras(&self) {
        let (ui, b) = (&self.ui, self.buf);
        let have = widgets();
        self.words(M, TOP, "On the desktop");
        for (i, (k, n, what)) in WIDGETS.iter().enumerate() {
            let y = TOP + 22 + i as i32 * 32;
            let on = have.iter().any(|h| h == k);
            ui.button(b, M, y, 150, 26, &format!("{n}: {}", if on { "on" } else { "off" }), on);
            self.faint(M + 164, y + 6, what, 1);
        }
        let y = TOP + 22 + 96;
        ui.button(b, M, y, 150, 26, "New sticky note", false);
        self.faint(M + 164, y + 6, "They are files in Dialtone/Notes. Drag one by its top.", 1);
        let pet = dtui::setting("pet").unwrap_or_default();
        let coat = dtui::setting("petcoat").and_then(|p| dtui::COATS.iter().position(|x| x.0 == p)).unwrap_or(0);
        self.words(M, TOP + 166, "A pet");
        for i in 0..=dtui::PETS.len() {
            let (x, y) = (M + i as i32 * 81, TOP + 188);
            let name = if i == 0 { "None" } else { dtui::PETS[i - 1].0 };
            let on = if i == 0 { !dtui::PETS.iter().any(|p| p.0.eq_ignore_ascii_case(&pet)) } else { name.eq_ignore_ascii_case(&pet) };
            self.tile(x, y, 77, 66, name, on);
            if i > 0 {
                let face = ui.theme.show(if on { pal::PAPER } else { pal::FACE });
                let px = dtui::pet(i - 1, coat, 0, false);
                let big: Vec<u32> = (0..48 * 36).map(|p| { let c = px[p / 48 / 3 * 16 + p % 48 / 3]; if c >> 24 > 0 { c & 0xffffff } else { face } }).collect();
                ui.picture(b, x + 14, y + 6, 48, &big);
            }
        }
        self.words(M, TOP + 272, "Its coat");
        for (i, (_, c, _)) in dtui::COATS.iter().enumerate() {
            let x = M + 86 + i as i32 * 40;
            ui.bevel(b, x, TOP + 266, 34, 26, i != coat, *c);
            if i == coat {
                ui.fill(b, pal::ACCENT, x, TOP + 294, 34, 3);
            }
        }
        let on = is("petdesk", true);
        ui.button(b, M + 430, TOP + 266, 260, 26, &format!("On the desktop: {}", if on { "yes" } else { "no" }), on);
        self.faint(M, TOP + 312, "It comes with you into worlds, where others see it too. When you aren't in one, it walks and sleeps on your desktop. Click it now and then.", 3);
    }
    pub fn click_extras(&mut self, x: i32, y: i32) {
        let i = (y - TOP - 22).div_euclid(32);
        if (M..M + 150).contains(&x) && (0..4).contains(&i) {
            if i == 3 {
                return dtui::spawn("dtwidgets --note");
            }
            let k = WIDGETS[i as usize].0;
            let mut v = widgets();
            if v.iter().any(|w| w == k) { v.retain(|w| w != k) } else { v.push(k.into()) }
            dtui::set_setting("widgets", &v.join(","));
            // there may be no session that keeps them there
            dtui::spawn("dtwidgets");
            return self.done();
        }
        let i = (x - M).div_euclid(81);
        if (TOP + 188..TOP + 254).contains(&y) && (0..=dtui::PETS.len() as i32).contains(&i) {
            dtui::set_setting("pet", &if i == 0 { "none".into() } else { dtui::PETS[i as usize - 1].0.to_lowercase() });
            dtui::spawn("dtwidgets");
            return self.done();
        }
        if (TOP + 266..TOP + 294).contains(&y) {
            let i = (x - M - 86).div_euclid(40);
            if (0..dtui::COATS.len() as i32).contains(&i) && x >= M + 86 {
                dtui::set_setting("petcoat", dtui::COATS[i as usize].0);
            } else if x >= M + 430 {
                flip("petdesk", true);
            } else {
                return;
            }
            self.done();
        }
    }
}
