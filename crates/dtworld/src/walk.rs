//! How people get from one tile to the next. The world only says which tile
//! they are on; here they glide there, and their legs keep up with the ground.

use std::time::{Duration, Instant};

const TS: f32 = 32.0;
/// between our own steps while a key is down, and before the second one, so
/// that a tap is one step
pub const PACE: Duration = Duration::from_millis(100);
pub const TAP: Duration = Duration::from_millis(180);

/// One going somewhere, in pixels.
#[derive(Clone, Copy)]
struct Glide {
    from: (f32, f32),
    to: (f32, f32),
}
impl Glide {
    fn at(&self, t: f32) -> (f32, f32) {
        (self.from.0 + (self.to.0 - self.from.0) * t, self.from.1 + (self.to.1 - self.from.1) * t)
    }
}
fn apart(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).abs() + (a.1 - b.1).abs()
}

/// How someone moves.
#[derive(Clone, Copy)]
pub struct Motion {
    /// which way they face: 0 down, 1 left, 2 right, 3 up
    pub dir: u8,
    me: Glide,
    pet: Glide,
    since: Instant,
    takes: Duration,
    /// how far they had walked when this step began
    gone: f32,
}
impl Motion {
    /// They went from one tile to another. `was` is how they moved until now.
    pub fn step(was: Option<&Motion>, from: (i32, i32), to: (i32, i32), now: Instant) -> Motion {
        let px = |p: (i32, i32)| (p.0 as f32 * TS, p.1 as f32 * TS);
        let dir = if to.0 < from.0 { 1 } else if to.0 > from.0 { 2 } else if to.1 < from.1 { 3 } else if to.1 > from.1 { 0 } else { was.map_or(0, |m| m.dir) };
        let gap = was.map_or(Duration::MAX, |m| now.saturating_duration_since(m.since));
        // as long as the last ones took to come, so that a row of steps is
        // one even walk, also when the line lets two come together and the
        // next one late
        let takes = match was {
            Some(m) if gap < Duration::from_millis(500) => ((m.takes + gap.mul_f32(1.1)) / 2).max(Duration::from_millis(90)),
            _ => Duration::from_millis(180),
        };
        let (at, pet, gone) = was.map_or((px(from), (px(from).0 + TS, px(from).1), 0.0), |m| (m.at(now), m.pet(now), m.gone(now)));
        // who is far from there didn't walk
        let me = if apart(at, px(to)) > 3.0 * TS { px(to) } else { at };
        let behind = if apart(px(from), px(to)) > TS { px(to) } else { px(from) };
        let pet = if apart(pet, behind) > 3.0 * TS { behind } else { pet };
        Motion { dir, me: Glide { from: me, to: px(to) }, pet: Glide { from: pet, to: behind }, since: now, takes, gone: gone % (4.0 * TS) }
    }
    fn part(&self, now: Instant) -> f32 {
        (now.saturating_duration_since(self.since).as_secs_f32() / self.takes.as_secs_f32()).min(1.0)
    }
    pub fn at(&self, now: Instant) -> (f32, f32) {
        self.me.at(self.part(now))
    }
    pub fn pet(&self, now: Instant) -> (f32, f32) {
        self.pet.at(self.part(now))
    }
    fn gone(&self, now: Instant) -> f32 {
        self.gone + apart(self.me.from, self.me.to) * self.part(now)
    }
    pub fn going(&self, now: Instant) -> bool {
        self.part(now) < 1.0
    }
    /// Which leg is out: 0 none, 1 the left, 2 the right. Each foot takes
    /// one tile, and standing still brings both together.
    pub fn leg(&self, now: Instant) -> u8 {
        if !self.going(now) {
            return 0;
        }
        match (self.gone(now) / (TS / 2.0)) as i32 % 4 { 0 => 1, 2 => 2, _ => 0 }
    }
    /// Since they stopped.
    pub fn still(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.since + self.takes)
    }
}

/// The arrow keys that are down, the last pressed at the end. A key that is
/// held sends itself over and over at a speed of its own; we walk at ours.
#[derive(Default)]
pub struct Held {
    keys: Vec<(u8, dtui::Key)>,
    next: Option<Instant>,
    /// let go, unless the same key comes again at once
    up: Option<(u8, Instant)>,
}
impl Held {
    /// True if this is a new press, and a step to take now.
    pub fn down(&mut self, code: u8, k: dtui::Key, now: Instant) -> bool {
        if self.up.is_some_and(|u| u.0 == code) {
            self.up = None;
        }
        if self.keys.iter().any(|h| h.0 == code) {
            return false;
        }
        self.keys.push((code, k));
        self.next = Some(now + TAP);
        true
    }
    pub fn up(&mut self, code: u8, now: Instant) {
        self.mind(now, Duration::ZERO);
        if self.keys.iter().any(|h| h.0 == code) {
            self.up = Some((code, now));
        }
    }
    fn mind(&mut self, now: Instant, after: Duration) {
        if let Some((code, _)) = self.up.filter(|u| now.saturating_duration_since(u.1) >= after) {
            self.keys.retain(|h| h.0 != code);
            self.up = None;
        }
    }
    pub fn clear(&mut self) {
        *self = Held::default();
    }
    /// The way to take a step now, if it is time.
    pub fn step(&mut self, now: Instant, pace: Duration) -> Option<dtui::Key> {
        self.mind(now, Duration::from_millis(12));
        // a key that was let go takes no more steps
        let k = self.keys.iter().rev().find(|h| self.up.is_none_or(|u| u.0 != h.0))?.1.clone();
        let due = self.next.is_none_or(|n| now >= n);
        if due {
            self.next = Some(now + pace);
        }
        due.then_some(k)
    }
}

impl crate::Session {
    /// Where someone is now, in pixels.
    pub fn at(&self, p: &proto::Player) -> (i32, i32) {
        let there = (p.x * crate::TS, p.y * crate::TS);
        // they may have been put somewhere without walking
        self.motion.get(&p.id).filter(|m| whole(m.me.to) == there).map_or(there, |m| whole(m.at(self.moment)))
    }
    /// And their pet: beside them until they have gone somewhere.
    pub fn pet_at(&self, p: &proto::Player) -> (i32, i32) {
        self.motion.get(&p.id).map_or(((p.x + 1) * crate::TS, p.y * crate::TS), |m| whole(m.pet(self.moment)))
    }
}
fn whole(p: (f32, f32)) -> (i32, i32) {
    (p.0.round() as i32, p.1.round() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gliding() {
        let ms = Duration::from_millis;
        let t = Instant::now();
        let mut m = Motion::step(None, (0, 0), (1, 0), t);
        assert!(m.at(t) == (0.0, 0.0) && m.dir == 2 && m.going(t));
        assert!(m.at(t + ms(300)) == (32.0, 0.0) && m.leg(t + ms(300)) == 0 && !m.going(t + ms(300)));
        // a row of steps never jumps, stops or goes back, and uses both legs
        let (mut x, mut legs, mut now) = (0.0, [0; 3], t);
        for i in 1..200 {
            now += ms(10);
            if i % 10 == 0 {
                m = Motion::step(Some(&m), (i / 10, 0), (i / 10 + 1, 0), now);
            }
            let (nx, _) = m.at(now);
            assert!(nx >= x && nx - x < 6.0, "{i}: {x} {nx}");
            assert!(i < 40 || m.going(now), "{i}");
            x = nx;
            legs[m.leg(now) as usize] += 1;
        }
        assert!(legs.iter().all(|n| *n > 30), "{legs:?}");
        assert!(m.pet(now).0 < x - 16.0);
        // far away at once
        let m = Motion::step(Some(&m), (20, 0), (90, 40), now);
        assert_eq!((m.at(now), m.pet(now)), ((90.0 * 32.0, 40.0 * 32.0), (90.0 * 32.0, 40.0 * 32.0)));
    }
    #[test]
    fn holding() {
        let ms = Duration::from_millis;
        let t = Instant::now();
        let mut h = Held::default();
        assert!(h.down(1, dtui::Key::Left, t) && h.step(t + ms(150), PACE).is_none());
        // the key says it again: up and down at one time
        h.up(1, t + ms(160));
        assert!(!h.down(1, dtui::Key::Left, t + ms(160)));
        assert!(matches!(h.step(t + ms(181), PACE), Some(dtui::Key::Left)) && h.step(t + ms(200), PACE).is_none());
        // another one on top, and back to the first
        assert!(h.down(2, dtui::Key::Up, t + ms(210)) && matches!(h.step(t + ms(400), PACE), Some(dtui::Key::Up)));
        h.up(2, t + ms(410));
        assert!(matches!(h.step(t + ms(510), PACE), Some(dtui::Key::Left)));
        h.up(1, t + ms(520));
        assert!(h.step(t + ms(900), PACE).is_none());
    }
}
