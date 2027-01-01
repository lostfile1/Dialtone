//! What helps to see: how large things and words are, warmer colours in
//! the evening, and the magnifier.

use crate::*;
use dtsaver::night;

const BW: i32 = 130;
const SIDES: i32 = W - M - 3 * BW - 8;
const NIGHTS: [(&str, &str); 3] = [("off", "Never"), ("evening", "Evenings"), ("on", "Always")];

impl App {
    /// The two sides of the page for the screen.
    pub fn draw_sides(&self) {
        for (i, (n, p)) in [("Saver & lock", Page::Screen), ("Seeing", Page::Seeing), ("Keyboard", Page::Keys)].iter().enumerate() {
            self.ui.button(self.buf, SIDES + i as i32 * (BW + 4), TOP - 8, BW, 24, n, self.page == *p);
        }
    }
    pub fn click_sides(&mut self, x: i32, y: i32) -> bool {
        if !(TOP - 8..TOP + 16).contains(&y) || x < SIDES {
            return false;
        }
        let to = [Page::Screen, Page::Seeing, Page::Keys][((x - SIDES) / (BW + 4)).clamp(0, 2) as usize];
        self.turn_to(PAGES.iter().position(|p| p.0 == to).unwrap_or(0));
        true
    }
    pub fn draw_seeing(&self) {
        self.draw_sides();
        let ch = self.ui.ch as i32;
        self.words(M, TOP, "Size of everything");
        self.row(M, TOP + 22, BW, &["Automatic", "Normal", "Double", "Triple"], look::size());
        self.words(M, TOP + 62, "Size of the words");
        self.row(M, TOP + 84, BW, &["Normal", "Larger", "Largest"], dtui::words() as usize);
        self.faint(M, TOP + 116, "Programs that are open change when they are opened again.", 1);
        self.words(M, TOP + 150, "Night light: warmer colours, easier on the eyes in the dark");
        let now = dtui::setting("night").unwrap_or_default();
        let at = NIGHTS.iter().position(|n| n.0 == now).unwrap_or(0);
        self.row(M, TOP + 172, BW, &NIGHTS.map(|n| n.1), at);
        if !night::can(&self.ui) {
            self.faint(M, TOP + 208, "This screen doesn't let its colours be changed. In a window that is always so.", 2);
        } else {
            if at > 0 {
                self.row(M, TOP + 206, BW, &night::WARMTHS, night::warmth());
            }
            if at == 1 {
                let (a, b) = night::hours();
                for (i, (t, h)) in [("From", a), ("To", b)].iter().enumerate() {
                    let x = M + i as i32 * 220;
                    let y = TOP + 242;
                    self.words(x, y + (26 - ch) / 2, t);
                    self.ui.button(self.buf, x + 46, y, 28, 26, "-", false);
                    let s = format!("{h}:00");
                    self.words(x + 74 + (64 - self.ui.text_w(&s)) / 2, y + (26 - ch) / 2, &s);
                    self.ui.button(self.buf, x + 138, y, 28, 26, "+", false);
                }
            }
        }
        self.words(M, TOP + 290, "Magnifier");
        self.ui.button(self.buf, M, TOP + 312, BW, 26, "Show or hide", false);
        self.faint(M + BW + 14, TOP + 312 + (26 - ch) / 2, "It goes with the pointer.", 1);
        self.faint(M, TOP + 350, "Windows key and + makes it larger, Windows key and - smaller and then away. The Windows key by itself opens a search for programs, settings and files.", 3);
    }
    pub fn click_seeing(&mut self, x: i32, y: i32) {
        if self.click_sides(x, y) {
            return;
        }
        if let Some(i) = self.hit(x, y, M, TOP + 22, BW, 4) {
            dtui::set_setting("size", ["auto", "1", "2", "3"][i]);
        } else if let Some(i) = self.hit(x, y, M, TOP + 84, BW, 3) {
            dtui::set_setting("words", &i.to_string());
        } else if let Some(i) = self.hit(x, y, M, TOP + 172, BW, 3) {
            dtui::set_setting("night", NIGHTS[i].0);
        } else if let Some(i) = self.hit(x, y, M, TOP + 206, BW, 3) {
            dtui::set_setting("nightwarm", &i.to_string());
        } else if (TOP + 242..TOP + 268).contains(&y) && dtui::setting("night").as_deref() == Some("evening") {
            let (a, b) = night::hours();
            let (i, x) = ((x - M).div_euclid(220), (x - M).rem_euclid(220));
            let by = if (46..74).contains(&x) { 23 } else if (138..166).contains(&x) { 1 } else { return };
            match i {
                0 => dtui::set_setting("nightfrom", &((a + by) % 24).to_string()),
                1 => dtui::set_setting("nightto", &((b + by) % 24).to_string()),
                _ => return,
            }
        } else if (TOP + 312..TOP + 338).contains(&y) && (M..M + BW).contains(&x) {
            return dtui::spawn("dtlens");
        } else {
            return;
        }
        self.done();
        if self.ui.other_size() {
            dtui::begin_again(&["--seeing"]);
        }
    }
}
