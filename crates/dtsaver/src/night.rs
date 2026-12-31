//! Warmer colours in the evening, by how bright each colour of the screen
//! may get.

use dtui::Ui;
use x11rb::protocol::randr::ConnectionExt as _;

pub const WARMTHS: [&str; 3] = ["A little", "Warm", "Very warm"];

/// How much of red, green and blue is left at a warmth.
fn left(step: usize) -> [f64; 3] {
    [[1.0, 0.88, 0.74], [1.0, 0.78, 0.55], [1.0, 0.66, 0.36]][step.min(2)]
}
pub fn warmth() -> usize {
    dtui::setting("nightwarm").and_then(|v| v.parse().ok()).unwrap_or(1).min(2)
}
/// From when to when, in hours.
pub fn hours() -> (u32, u32) {
    let get = |k: &str, d: u32| dtui::setting(k).and_then(|v| v.parse().ok()).filter(|h| *h < 24).unwrap_or(d);
    (get("nightfrom", 20), get("nightto", 7))
}
fn within(now: u32, (from, to): (u32, u32)) -> bool {
    if from <= to { (from..to).contains(&now) } else { now >= from || now < to }
}
fn hour() -> u32 {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut m: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut m);
        m.tm_hour as u32
    }
}
/// Should the colours be warm now?
fn wanted() -> Option<usize> {
    let on = match dtui::setting("night").as_deref() {
        Some("on") => true,
        Some("evening") => within(hour(), hours()),
        _ => false,
    };
    on.then(warmth)
}

/// Can this screen do it? One in a window can't.
pub fn can(ui: &Ui) -> bool {
    crtcs(ui).iter().any(|c| c.1 > 1)
}
fn crtcs(ui: &Ui) -> Vec<(u32, u16)> {
    let c = ui.conn.raw();
    let Some(r) = c.randr_get_screen_resources_current(ui.root).ok().and_then(|r| r.reply().ok()) else { return vec![] };
    r.crtcs.iter().filter_map(|x| Some((*x, c.randr_get_crtc_gamma_size(*x).ok()?.reply().ok()?.size))).collect()
}

#[derive(Default)]
pub struct Night {
    now: [f64; 3],
    set: bool,
    screens: usize,
}
impl Night {
    /// Go some way towards what it should be. True while there is more to go.
    pub fn tick(&mut self, ui: &Ui) -> bool {
        let want = wanted().map_or([1.0; 3], left);
        if !self.set {
            // nothing is touched for those who don't use it
            if want == [1.0; 3] {
                return false;
            }
            (self.now, self.set) = ([1.0; 3], true);
        }
        let n = ui.screens.len();
        if self.now == want && self.screens == n {
            return false;
        }
        self.screens = n;
        for (a, b) in self.now.iter_mut().zip(want) {
            *a = if (*a - b).abs() < 0.03 { b } else { *a + (b - *a).signum() * 0.03 };
        }
        let c = ui.conn.raw();
        for (crtc, size) in crtcs(ui).into_iter().filter(|c| c.1 > 1) {
            let ramp = |f: f64| (0..size as u64).map(|i| (i as f64 * 65535.0 / (size - 1) as f64 * f) as u16).collect::<Vec<_>>();
            let _ = c.randr_set_crtc_gamma(crtc, &ramp(self.now[0]), &ramp(self.now[1]), &ramp(self.now[2]));
        }
        ui.flush();
        if self.now == [1.0; 3] {
            self.set = false;
        }
        self.now != want
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn evenings_go_past_midnight() {
        assert!(within(23, (20, 7)) && within(3, (20, 7)) && !within(7, (20, 7)) && !within(12, (20, 7)));
        assert!(within(3, (1, 5)) && !within(5, (1, 5)) && !within(4, (4, 4)));
    }
}
