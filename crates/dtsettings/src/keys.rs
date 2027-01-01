//! The keyboard: which layout, a second one, and what switches between them.

use crate::*;
use dtui::keys::{self, SWITCHES};

const BW: i32 = 150;

impl App {
    fn layout_at(&self, which: &str) -> (Vec<(String, String)>, Option<usize>) {
        let all = keys::layouts();
        let now = dtui::setting(which).unwrap_or_default();
        let at = all.iter().position(|l| l.0 == now);
        (all, at)
    }
    pub fn draw_keys(&self) {
        self.draw_sides();
        let ch = self.ui.ch as i32;
        let none = ["As the computer has it", "None"];
        for (i, (label, which)) in [("Keyboard layout", "keys"), ("Second layout, to switch to", "keys2")].iter().enumerate() {
            let y = TOP + 6 + i as i32 * 84;
            self.words(M, y, label);
            let (all, at) = self.layout_at(which);
            for (k, t) in ["<<", "<", ">", ">>"].iter().enumerate() {
                self.ui.button(self.buf, M + if k < 2 { k as i32 * 40 } else { 360 + (k as i32 - 2) * 40 }, y + 24, 36, 26, t, false);
            }
            let name = at.map_or(none[i].to_string(), |a| format!("{}  ({})", all[a].1, all[a].0));
            self.ui.bevel(self.buf, M + 82, y + 24, 274, 26, false, pal::PAPER);
            self.ui.text(self.buf, M + 90, y + 24 + (26 - ch) / 2, pal::BLACK, pal::PAPER, &dtui::Ui::cut(&name, (258 / self.ui.cw as i32) as usize));
            self.ui.button(self.buf, M + 450, y + 24, 110, 26, ["Leave alone", "None"][i], false);
        }
        let two = dtui::setting("keys").is_some_and(|k| !k.is_empty()) && dtui::setting("keys2").is_some_and(|k| !k.is_empty());
        self.words(M, TOP + 178, "Switch between the two with");
        self.row(M, TOP + 202, BW, &SWITCHES.map(|s| s.1), dtui::setting("keyswitch").and_then(|s| s.parse().ok()).unwrap_or(0));
        if !two {
            self.faint(M, TOP + 236, "That is for when there are two layouts.", 1);
        }
        let note = if keys::layouts().is_empty() { "The list of layouts (xkb) isn't on this computer, so there is nothing to choose from." } else if !self.keys_work { "The layout could not be set: setxkbmap isn't installed, or this screen doesn't take it." } else { "It changes at once, and is set again each time you log in. \"As the computer has it\" leaves the keyboard alone." };
        self.faint(M, TOP + 270, note, 3);
    }
    pub fn click_keys(&mut self, x: i32, y: i32) {
        if self.click_sides(x, y) {
            return;
        }
        for (i, which) in ["keys", "keys2"].iter().enumerate() {
            let by = TOP + 6 + i as i32 * 84 + 24;
            if !(by..by + 26).contains(&y) {
                continue;
            }
            let (all, at) = self.layout_at(which);
            if all.is_empty() {
                return;
            }
            let step: i32 = match x - M {
                0..=35 => -10,
                40..=75 => -1,
                360..=395 => 1,
                400..=435 => 10,
                450..=559 => {
                    dtui::set_setting(which, "");
                    return self.keys_done();
                }
                _ => return,
            };
            let n = all.len() as i32;
            let to = match at {
                Some(a) => (a as i32 + step).rem_euclid(n),
                // from nothing, the first step is to English (US), which most keyboards are near
                None => all.iter().position(|l| l.0 == "us").unwrap_or(0) as i32,
            };
            dtui::set_setting(which, &all[to as usize].0);
            return self.keys_done();
        }
        if let Some(i) = self.hit(x, y, M, TOP + 202, BW, SWITCHES.len()) {
            dtui::set_setting("keyswitch", &i.to_string());
            self.keys_done();
        }
    }
    fn keys_done(&mut self) {
        // "as the computer has it" is only had again by logging in anew
        self.keys_work = keys::apply() || dtui::setting("keys").is_none_or(|k| k.is_empty());
        self.done();
    }
}
