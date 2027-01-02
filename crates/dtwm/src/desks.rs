//! Several desktops, windows that take half or a quarter of the screen when
//! they are dragged to its edge, and the menu of a title bar.

use super::*;

/// one for every number key
pub const DESKS_MAX: usize = 9;
/// how thick the lines are that show where a window would go
const LINE: i32 = 4;
/// how near the edge the pointer has to be
const NEAR: i32 = 3;

/// A part of the screen that a window can take.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    All,
    Left,
    Right,
    TopLeft,
    TopRight,
    LowLeft,
    LowRight,
}
impl Part {
    /// With its frame.
    pub fn of(self, r: Area) -> Area {
        let (hw, hh) = (r.w / 2, r.h / 2);
        let (x, w) = match self {
            Part::All => (r.x, r.w),
            Part::Left | Part::TopLeft | Part::LowLeft => (r.x, hw),
            _ => (r.x + hw, r.w - hw),
        };
        let (y, h) = match self {
            Part::TopLeft | Part::TopRight => (r.y, hh),
            Part::LowLeft | Part::LowRight => (r.y + hh, r.h - hh),
            _ => (r.y, r.h),
        };
        Area { x, y, w, h }
    }
    /// Which one the pointer asks for, at the edge of a screen.
    pub fn at(s: Area, x: i32, y: i32) -> Option<Part> {
        let (l, r) = (x < s.x + NEAR, x >= s.right() - NEAR);
        let corner = s.h / 6;
        let (up, low) = (y < s.y + corner, y >= s.bottom() - corner);
        Some(match (l, r) {
            (true, _) if up => Part::TopLeft,
            (true, _) if low => Part::LowLeft,
            (true, _) => Part::Left,
            (_, true) if up => Part::TopRight,
            (_, true) if low => Part::LowRight,
            (_, true) => Part::Right,
            _ if y < s.y + NEAR => Part::All,
            _ => return None,
        })
    }
    /// Where an arrow key takes a window that is here.
    pub fn next(from: Option<Part>, key: Way) -> Option<Part> {
        use Part::*;
        match (key, from) {
            (Way::Left, Some(TopRight)) => Some(TopLeft),
            (Way::Left, Some(LowRight)) => Some(LowLeft),
            (Way::Right, Some(TopLeft)) => Some(TopRight),
            (Way::Right, Some(LowLeft)) => Some(LowRight),
            (Way::Left, _) => Some(Left),
            (Way::Right, _) => Some(Right),
            (Way::Up, Some(Left | LowLeft)) => Some(if from == Some(Left) { TopLeft } else { Left }),
            (Way::Up, Some(Right | LowRight)) => Some(if from == Some(Right) { TopRight } else { Right }),
            (Way::Up, _) => Some(All),
            (Way::Down, Some(Left | TopLeft)) => Some(if from == Some(Left) { LowLeft } else { Left }),
            (Way::Down, Some(Right | TopRight)) => Some(if from == Some(Right) { LowRight } else { Right }),
            (Way::Down, _) => None,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Pick {
    Part(Part),
    Free,
    Minimize,
    Full,
    Desk(usize),
    Everywhere,
    Close,
    Line,
}
/// The menu of a window, while it is open.
pub struct Menu {
    pub win: Window,
    of: Window,
    rows: Vec<(String, Pick)>,
    hot: Option<usize>,
}
const ROW: i32 = 24;
const GAP: i32 = 8;
const MENU_W: i32 = 218;

pub fn how_many() -> usize {
    dtui::setting("desks").and_then(|s| s.parse().ok()).unwrap_or(4).clamp(1, DESKS_MAX)
}

impl Wm {
    /// Is a window on the desktop that is up?
    pub fn on_this(&self, i: usize) -> bool {
        self.clients[i].desk.is_none_or(|d| d == self.desk)
    }
    pub fn seen(&self, i: usize) -> bool {
        !self.clients[i].hidden && self.on_this(i)
    }
    /// The one to go to when another has gone.
    pub fn topmost(&self) -> Option<usize> {
        (0..self.clients.len()).rev().find(|i| self.seen(*i))
    }
    pub fn focus_nothing(&mut self) {
        self.active = None;
        let _ = self.ui.conn.set_input_focus(InputFocus::POINTER_ROOT, self.ui.root, x11rb::CURRENT_TIME);
    }

    pub fn say_desks(&self) {
        let c = &self.ui.conn;
        for (a, n) in [(self.a_desks, self.desks), (self.a_desk, self.desk)] {
            let _ = c.change_property32(PropMode::REPLACE, self.ui.root, a, AtomEnum::CARDINAL, &[n as u32]);
        }
    }
    pub fn say_desk_of(&self, i: usize) {
        let c = &self.clients[i];
        let _ = self.ui.conn.change_property32(PropMode::REPLACE, c.win, self.a_wm_desk, AtomEnum::CARDINAL, &[c.desk.map_or(u32::MAX, |d| d as u32)]);
    }
    /// Where a window says it belongs, if it does.
    pub fn wish_of(&self, win: Window) -> Option<usize> {
        match self.prop(win, self.a_wm_desk).first() {
            Some(&u32::MAX) => None,
            Some(&d) if (d as usize) < self.desks => Some(d as usize),
            _ => Some(self.desk),
        }
    }

    /// Put up another desktop.
    pub fn go_to(&mut self, to: usize) {
        if to >= self.desks || to == self.desk {
            return;
        }
        self.drop_drag();
        let was: Vec<bool> = (0..self.clients.len()).map(|i| self.seen(i)).collect();
        self.last[self.desk] = self.active;
        self.desk = to;
        // first what comes, then what goes, so that the ground isn't seen
        for show in [true, false] {
            for i in (0..self.clients.len()).filter(|i| was[*i] != show && self.seen(*i) == show) {
                let f = self.clients[i].frame;
                let _ = if show { self.ui.conn.map_window(f) } else { self.ui.conn.unmap_window(f) };
            }
        }
        self.say_desks();
        let keep = self.active.and_then(|w| self.by_win(w)).filter(|i| self.seen(*i));
        let next = self.last[to].and_then(|w| self.by_win(w)).filter(|i| self.seen(*i)).or(keep).or_else(|| self.topmost());
        match next {
            Some(i) => self.focus(i),
            None => {
                self.focus_nothing();
                self.publish();
            }
        }
    }
    /// Put a window on another desktop, or on all of them.
    pub fn send_to(&mut self, i: usize, desk: Option<usize>) {
        let was = self.seen(i);
        self.clients[i].desk = desk;
        self.say_desk_of(i);
        if self.seen(i) != was {
            let f = self.clients[i].frame;
            let _ = if was { self.ui.conn.unmap_window(f) } else { self.ui.conn.map_window(f) };
        }
        if was && !self.seen(i) && self.active == Some(self.clients[i].win) {
            match self.topmost() {
                Some(j) => return self.focus(j),
                None => self.focus_nothing(),
            }
        }
        self.publish();
    }
    /// Go to the one beside this, with the window in use if it is to come.
    pub fn step(&mut self, by: i32, along: bool) {
        let to = (self.desk as i32 + by).rem_euclid(self.desks as i32) as usize;
        if along && to != self.desk {
            if let Some(i) = self.active.and_then(|w| self.by_win(w)) {
                // it is there before we are, so that it stays in sight
                if self.clients[i].desk.is_some() {
                    self.clients[i].desk = Some(to);
                    self.say_desk_of(i);
                    let win = self.clients[i].win;
                    self.last[to] = Some(win);
                    let keep = self.active;
                    self.go_to(to);
                    // the desktop we left has to look for another
                    let left = (to as i32 - by).rem_euclid(self.desks as i32) as usize;
                    if self.last[left] == keep {
                        self.last[left] = None;
                    }
                    return;
                }
            }
        }
        self.go_to(to);
    }
    /// The number of them was changed in Settings.
    pub fn count_desks(&mut self) {
        let n = how_many();
        if n == self.desks {
            return;
        }
        if self.desk >= n {
            self.go_to(n - 1);
        }
        self.desks = n;
        for i in 0..self.clients.len() {
            if self.clients[i].desk.is_some_and(|d| d >= n) {
                self.send_to(i, Some(n - 1));
            }
        }
        self.say_desks();
        self.publish();
    }

    // ---- parts of the screen ----

    pub fn put_in(&mut self, i: usize, part: Part) {
        // not one that says how large it can be at most
        if self.clients[i].full.is_some() {
            return;
        }
        let c = &self.clients[i];
        let a = part.of(self.ui.free(self.ui.screen_at(c.x + c.w / 2, c.y + c.h / 2)));
        if c.most.is_some_and(|m| m.0 < a.w - 2 * B || m.1 < a.h - T - 2 * B) || c.least.0 > a.w - 2 * B || c.least.1 > a.h - T - 2 * B {
            return;
        }
        self.place(i, part, a);
    }
    fn place(&mut self, i: usize, part: Part, a: Area) {
        let c = &mut self.clients[i];
        if c.saved.is_none() {
            c.saved = Some((c.x, c.y, c.w, c.h));
        }
        c.part = part;
        (c.x, c.y, c.w, c.h) = (a.x, a.y, a.w - 2 * B, a.h - T - 2 * B);
        self.say_state(i);
        self.apply(i);
        self.draw(i);
    }
    /// Back to how it was before.
    pub fn free_again(&mut self, i: usize) {
        let c = &mut self.clients[i];
        if c.full.is_none() {
            if let Some(at) = c.saved.take() {
                (c.x, c.y, c.w, c.h) = at;
                self.say_state(i);
                self.apply(i);
                self.draw(i);
            }
        }
    }
    pub fn arrow(&mut self, i: usize, way: Way) {
        let from = self.clients[i].saved.map(|_| self.clients[i].part);
        match Part::next(from, way) {
            Some(p) if Some(p) != from => self.put_in(i, p),
            Some(_) => {}
            None if from.is_some() => self.free_again(i),
            None => self.minimize(i),
        }
    }

    /// Show where the window being dragged would go.
    pub fn hint(&mut self, x: i32, y: i32) {
        let part = if self.snaps { Part::at(self.ui.screen_at(x, y), x, y) } else { None };
        if part == self.hinted.map(|h| h.0) {
            return;
        }
        self.hinted = part.map(|p| (p, p.of(self.ui.free(self.ui.screen_at(x, y)))));
        let c = &self.ui.conn;
        for w in self.lines.drain(..) {
            let _ = c.destroy_window(w);
        }
        if let Some((_, a)) = self.hinted {
            for (x, y, w, h) in [(a.x, a.y, a.w, LINE), (a.x, a.bottom() - LINE, a.w, LINE), (a.x, a.y, LINE, a.h), (a.right() - LINE, a.y, LINE, a.h)] {
                if let Ok(l) = self.ui.window(x as i16, y as i16, w as u16, h as u16, self.ui.theme.accent, EventMask::NO_EVENT, true) {
                    let _ = c.map_window(l);
                    self.lines.push(l);
                }
            }
        }
    }
    pub fn drop_drag(&mut self) {
        self.drag = Drag::None;
        self.hinted = None;
        for w in self.lines.drain(..) {
            let _ = self.ui.conn.destroy_window(w);
        }
    }
    /// The button was let go.
    pub fn let_go(&mut self) {
        if let (Drag::Move { frame, .. }, Some((part, a))) = (&self.drag, self.hinted) {
            if let Some(i) = self.by_frame(*frame) {
                let from = self.lifted_from;
                self.place(i, part, a);
                // and back to where it was taken up, not to the edge
                if let (Some((x, y)), Some(s)) = (from, &mut self.clients[i].saved) {
                    (s.0, s.1) = (x, y);
                }
            }
        }
        self.drop_drag();
    }

    // ---- the menu of a window ----

    pub fn open_menu(&mut self, i: usize, x: i32, y: i32) {
        self.close_menu();
        self.ui.close_menus();
        let c = &self.clients[i];
        let mut rows: Vec<(String, Pick)> = vec![];
        if c.full.is_some() {
            rows.push(("Leave full screen".into(), Pick::Full));
        } else {
            if c.saved.is_some() {
                rows.push(("As it was".into(), Pick::Free));
            }
            rows.extend([("Fill the screen".into(), Pick::Part(Part::All)), ("Left half".into(), Pick::Part(Part::Left)), ("Right half".into(), Pick::Part(Part::Right)), ("Full screen".into(), Pick::Full)]);
        }
        rows.push(("Tuck away".into(), Pick::Minimize));
        if self.desks > 1 {
            rows.push((String::new(), Pick::Line));
            rows.extend((0..self.desks).filter(|d| c.desk != Some(*d)).map(|d| (format!("To desktop {}", d + 1), Pick::Desk(d))));
            if c.desk.is_some() {
                rows.push(("On every desktop".into(), Pick::Everywhere));
            }
        }
        rows.push((String::new(), Pick::Line));
        rows.push(("Close".into(), Pick::Close));
        let h: i32 = rows.iter().map(|r| if r.1 == Pick::Line { GAP } else { ROW }).sum::<i32>() + 8;
        let (mx, my) = self.ui.screen_at(x, y).hold(x, y, MENU_W, h);
        let of = c.win;
        let mask = EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION | EventMask::KEY_PRESS;
        let Ok(win) = self.ui.window(mx as i16, my as i16, MENU_W as u16, h as u16, pal::FACE, mask, true) else { return };
        let c = &self.ui.conn;
        let _ = c.map_window(win);
        let _ = c.grab_pointer(true, win, EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION, GrabMode::ASYNC, GrabMode::ASYNC, x11rb::NONE, x11rb::NONE, x11rb::CURRENT_TIME);
        self.ui.hold_keys(win, true);
        self.menu = Some(Menu { win, of, rows, hot: None });
        self.draw_menu();
    }
    pub fn close_menu(&mut self) {
        if let Some(m) = self.menu.take() {
            self.ui.hold_keys(m.win, false);
            let _ = self.ui.conn.ungrab_pointer(x11rb::CURRENT_TIME);
            let _ = self.ui.conn.destroy_window(m.win);
        }
    }
    pub fn draw_menu(&self) {
        let Some(m) = &self.menu else { return };
        let ui = &self.ui;
        let h = m.rows.iter().map(|r| if r.1 == Pick::Line { GAP } else { ROW }).sum::<i32>() + 8;
        ui.bevel(m.win, 0, 0, MENU_W, h, true, pal::FACE);
        let mut y = 4;
        for (i, (t, p)) in m.rows.iter().enumerate() {
            if *p == Pick::Line {
                ui.fill(m.win, pal::SHADE, 8, y + 3, MENU_W - 16, 1);
                ui.fill(m.win, pal::LIGHT, 8, y + 4, MENU_W - 16, 1);
                y += GAP;
                continue;
            }
            let (fg, bg) = if m.hot == Some(i) { (pal::WHITE, pal::TITLE) } else { (pal::BLACK, pal::FACE) };
            ui.fill(m.win, bg, 4, y, MENU_W - 8, ROW);
            ui.text(m.win, 14, y + (ROW - ui.ch as i32) / 2, fg, bg, t);
            y += ROW;
        }
    }
    fn menu_row(&self, x: i32, y: i32) -> Option<usize> {
        let m = self.menu.as_ref()?;
        let mut top = 4;
        for (i, r) in m.rows.iter().enumerate() {
            let h = if r.1 == Pick::Line { GAP } else { ROW };
            if (0..MENU_W).contains(&x) && (top..top + h).contains(&y) {
                return (r.1 != Pick::Line).then_some(i);
            }
            top += h;
        }
        None
    }
    /// True if an event was for the menu.
    pub fn menu_event(&mut self, ev: &Event) -> bool {
        let Some(m) = &self.menu else { return false };
        match ev {
            Event::Expose(e) if e.window == m.win => self.draw_menu(),
            Event::MotionNotify(e) => {
                let hot = self.menu_row(e.event_x as i32, e.event_y as i32);
                if hot != self.menu.as_ref().unwrap().hot {
                    self.menu.as_mut().unwrap().hot = hot;
                    self.draw_menu();
                }
            }
            Event::ButtonPress(e) => {
                let (x, y) = (e.event_x as i32, e.event_y as i32);
                match self.menu_row(x, y) {
                    Some(i) => self.pick(i),
                    None if (0..MENU_W).contains(&x) && y >= 0 => {}
                    None => self.close_menu(),
                }
            }
            // held down, moved to a row and let go
            Event::ButtonRelease(e) => {
                if let Some(i) = self.menu_row(e.event_x as i32, e.event_y as i32) {
                    self.pick(i);
                }
            }
            Event::KeyPress(e) => {
                let n = m.rows.len() as i32;
                let step = |by: i32| {
                    let mut i = m.hot.map_or(if by > 0 { -1 } else { n }, |h| h as i32);
                    loop {
                        i = (i + by).rem_euclid(n);
                        if m.rows[i as usize].1 != Pick::Line {
                            return i as usize;
                        }
                    }
                };
                match self.map.lookup(e.detail, e.state.into()) {
                    dtui::Key::Escape => self.close_menu(),
                    dtui::Key::Enter => {
                        if let Some(h) = m.hot {
                            self.pick(h);
                        }
                    }
                    k @ (dtui::Key::Up | dtui::Key::Down) => {
                        let hot = step(if k == dtui::Key::Down { 1 } else { -1 });
                        self.menu.as_mut().unwrap().hot = Some(hot);
                        self.draw_menu();
                    }
                    _ => {}
                }
            }
            _ => return false,
        }
        true
    }
    fn pick(&mut self, row: usize) {
        let Some((of, p)) = self.menu.as_ref().map(|m| (m.of, m.rows[row].1)) else { return };
        self.close_menu();
        let Some(i) = self.by_win(of) else { return };
        match p {
            Pick::Part(p) => self.put_in(i, p),
            Pick::Free => self.free_again(i),
            Pick::Minimize => self.minimize(i),
            Pick::Full => self.set_full(i, self.clients[i].full.is_none()),
            Pick::Desk(d) => self.send_to(i, Some(d)),
            Pick::Everywhere => self.send_to(i, None),
            Pick::Close => self.close(of),
            Pick::Line => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parts_cover_the_screen() {
        let r = Area { x: 1280, y: 30, w: 1367, h: 737 };
        for v in [vec![Part::All], vec![Part::Left, Part::Right], vec![Part::TopLeft, Part::TopRight, Part::LowLeft, Part::LowRight]] {
            assert_eq!(v.iter().map(|p| { let a = p.of(r); a.w * a.h }).sum::<i32>(), r.w * r.h);
            assert_eq!(v.iter().map(|p| p.of(r).right()).max(), Some(r.right()));
            assert_eq!(v.iter().map(|p| p.of(r).bottom()).max(), Some(r.bottom()));
        }
        let at = |x, y| Part::at(r, x, y);
        assert_eq!([at(1280, 400), at(2646, 400), at(1900, 30), at(1281, 40), at(2645, 760), at(1900, 400), at(1900, 766)], [Some(Part::Left), Some(Part::Right), Some(Part::All), Some(Part::TopLeft), Some(Part::LowRight), None, None]);
        assert_eq!(Part::next(Some(Part::Left), Way::Up), Some(Part::TopLeft));
        assert_eq!(Part::next(None, Way::Down), None);
    }
}
