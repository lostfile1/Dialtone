//! A piece of text being written: the cursor, what is selected, undo, and
//! the clipboard. Notepad and the sticky notes both use it.

use crate::{Key, Ui};
use x11rb::protocol::xproto::*;
use x11rb::wrapper::ConnectionExt as _;

/// Letters it holds at most; the X server draws a line in one request.
pub const TEXT_MAX: usize = 2_000_000;
const UNDO_MAX: usize = 500;

/// What to put back: where, how many letters came, and what was there.
struct Step {
    at: usize,
    came: usize,
    was: Vec<char>,
    cursor: usize,
    /// typed on straight after the one before
    joined: bool,
}

#[derive(Default)]
pub struct Text {
    pub text: Vec<char>,
    pub cursor: usize,
    pub anchor: Option<usize>,
    pub changed: bool,
    undo: Vec<Step>,
    redo: Vec<Step>,
}

/// Where each row starts and ends, broken after spaces where that helps.
pub fn rows(t: &[char], cols: usize) -> Vec<(usize, usize)> {
    let cols = cols.max(2);
    let mut out = vec![];
    let mut a = 0;
    loop {
        let end = t[a..].iter().position(|c| *c == '\n').map_or(t.len(), |n| a + n);
        while end - a > cols {
            let cut = (a + 1..=a + cols).rev().find(|i| t[i - 1] == ' ').unwrap_or(a + cols);
            out.push((a, cut));
            a = cut;
        }
        out.push((a, end));
        if end == t.len() {
            return out;
        }
        a = end + 1;
    }
}
pub fn row_of(rows: &[(usize, usize)], at: usize) -> usize {
    rows.partition_point(|r| r.0 <= at).saturating_sub(1)
}

impl Text {
    pub fn new(s: &str) -> Text {
        Text { text: clean(s), ..Text::default() }
    }
    pub fn all(&self) -> String {
        self.text.iter().collect()
    }
    pub fn selection(&self) -> Option<(usize, usize)> {
        let a = self.anchor?.min(self.text.len());
        (a != self.cursor).then_some((a.min(self.cursor), a.max(self.cursor)))
    }
    pub fn picked(&self) -> Option<String> {
        self.selection().map(|(a, b)| self.text[a..b].iter().collect())
    }
    fn swap(&mut self, at: usize, n: usize, new: Vec<char>, joined: bool) -> Step {
        let s = Step { at, came: new.len(), was: self.text[at..at + n].to_vec(), cursor: self.cursor, joined };
        self.text.splice(at..at + n, new);
        s
    }
    /// Take `n` letters out at `at` and put these there.
    pub fn edit(&mut self, at: usize, n: usize, new: &str) {
        let new = clean(new);
        if n == 0 && new.is_empty() || self.text.len() - n + new.len() > TEXT_MAX {
            return;
        }
        let one = new.len() == 1 && n == 0 && new[0].is_alphanumeric();
        let joined = one && self.undo.last().is_some_and(|u| u.was.is_empty() && u.came == 1 && u.at + 1 == at && self.text[u.at].is_alphanumeric());
        let len = new.len();
        let s = self.swap(at, n, new, joined);
        self.undo.push(s);
        if self.undo.len() > UNDO_MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.cursor = at + len;
        self.anchor = None;
        self.changed = true;
    }
    /// In place of what is selected, or at the cursor.
    pub fn put(&mut self, s: &str) {
        let (a, b) = self.selection().unwrap_or((self.cursor, self.cursor));
        self.edit(a, b - a, s);
    }
    fn back(&mut self, redo: bool) -> bool {
        let mut any = false;
        loop {
            let Some(s) = (if redo { self.redo.pop() } else { self.undo.pop() }) else { return any };
            let more = if redo { self.redo.last().is_some_and(|n| n.joined) } else { s.joined };
            let mut o = self.swap(s.at, s.came, s.was, s.joined);
            self.cursor = if redo { s.at + o.came } else { s.cursor };
            o.cursor = if redo { s.at } else { o.cursor };
            if redo { self.undo.push(o) } else { self.redo.push(o) }
            any = true;
            if !more {
                self.anchor = None;
                self.changed = true;
                return true;
            }
        }
    }
    pub fn undo(&mut self) -> bool {
        self.back(false)
    }
    pub fn redo(&mut self) -> bool {
        self.back(true)
    }
    /// The next place this stands after the cursor, starting over at the
    /// end; it gets selected.
    pub fn find(&mut self, what: &str) -> bool {
        let low = |c: &char| c.to_lowercase().next().unwrap_or(*c);
        let w: Vec<char> = what.chars().map(|c| low(&c)).collect();
        if w.is_empty() || w.len() > self.text.len() {
            return false;
        }
        let t: Vec<char> = self.text.iter().map(low).collect();
        let last = t.len() - w.len();
        let from = self.selection().map_or(self.cursor, |s| s.0 + 1);
        let hit = (from..=last).chain(0..from.min(last + 1)).find(|i| t[*i..].starts_with(&w));
        if let Some(i) = hit {
            (self.anchor, self.cursor) = (Some(i), i + w.len());
        }
        hit.is_some()
    }
    /// Move about and type. False if the key means nothing here.
    pub fn key(&mut self, k: Key, extend: bool, ctrl: bool, cols: usize, page: usize) -> bool {
        let rows = rows(&self.text, cols);
        let (at, n) = (self.cursor, self.text.len());
        let r = row_of(&rows, at);
        let go = |r: usize| { let (a, b) = rows[r.min(rows.len() - 1)]; (a + at - rows[row_of(&rows, at)].0).min(b) };
        let picked = self.selection();
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let to = match k {
            Key::Left if ctrl => {
                let mut i = at;
                while i > 0 && !word(self.text[i - 1]) { i -= 1 }
                while i > 0 && word(self.text[i - 1]) { i -= 1 }
                i
            }
            Key::Right if ctrl => {
                let mut i = at;
                while i < n && !word(self.text[i]) { i += 1 }
                while i < n && word(self.text[i]) { i += 1 }
                i
            }
            Key::Left if !extend && picked.is_some() => picked.unwrap().0,
            Key::Right if !extend && picked.is_some() => picked.unwrap().1,
            Key::Left => at.saturating_sub(1),
            Key::Right => (at + 1).min(n),
            Key::Up => go(r.saturating_sub(1)),
            Key::Down => go(r + 1),
            Key::PageUp => go(r.saturating_sub(page)),
            Key::PageDown => go(r + page),
            Key::Home => if ctrl { 0 } else { rows[r].0 },
            Key::End => if ctrl { n } else { rows[r].1 },
            Key::Char(_) if ctrl => return false,
            Key::Char(c) => return { self.put(&c.to_string()); true },
            Key::Enter => return { self.put("\n"); true },
            Key::Tab => return { self.put("    "); true },
            Key::Backspace | Key::Delete if picked.is_some() => return { self.put(""); true },
            Key::Backspace if at > 0 => return { self.edit(at - 1, 1, ""); true },
            Key::Delete if at < n => return { self.edit(at, 1, ""); true },
            _ => return false,
        };
        self.move_to(to, extend);
        true
    }
    pub fn move_to(&mut self, to: usize, extend: bool) {
        if extend {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
        self.cursor = to.min(self.text.len());
    }
}

/// Without what can't be drawn or would do something odd.
fn clean(s: &str) -> Vec<char> {
    s.replace("\r\n", "\n").replace('\t', "    ").chars().filter(|c| *c == '\n' || !c.is_control()).collect()
}

/// What we copied, for as long as it is ours.
#[derive(Default)]
pub struct Clip(pub String);

impl Clip {
    pub fn copy(&mut self, ui: &Ui, win: Window, s: String, time: u32) {
        self.0 = s;
        let _ = ui.conn.set_selection_owner(win, ui.atom("CLIPBOARD"), time);
    }
    /// Ask for the clipboard; the answer is a SelectionNotify.
    pub fn ask(ui: &Ui, win: Window, time: u32) {
        let _ = ui.conn.convert_selection(win, ui.atom("CLIPBOARD"), ui.atom("UTF8_STRING"), ui.atom("_DT_PASTE"), time);
    }
    pub fn answer(ui: &Ui, e: &SelectionNotifyEvent) -> Option<String> {
        if e.property == x11rb::NONE {
            return None;
        }
        let v = ui.conn.get_property(true, e.requestor, e.property, AtomEnum::ANY, 0, 256 * 1024).ok()?.reply().ok().filter(|r| r.format == 8)?;
        Some(String::from_utf8_lossy(&v.value).into_owned())
    }
    /// Another program, or we ourselves, wants what we copied.
    pub fn lend(&self, ui: &Ui, e: &SelectionRequestEvent) {
        let c = &ui.conn;
        let (targets, utf8, string) = (ui.atom("TARGETS"), ui.atom("UTF8_STRING"), u32::from(AtomEnum::STRING));
        let property = if e.property == x11rb::NONE { e.target } else { e.property };
        let ok = if e.target == targets {
            c.change_property32(PropMode::REPLACE, e.requestor, property, AtomEnum::ATOM, &[targets, utf8, string]).is_ok()
        } else if e.target == utf8 {
            c.change_property8(PropMode::REPLACE, e.requestor, property, utf8, self.0.as_bytes()).is_ok()
        } else if e.target == string {
            let b: Vec<u8> = self.0.chars().map(|c| u8::try_from(c as u32).unwrap_or(b'?')).collect();
            c.change_property8(PropMode::REPLACE, e.requestor, property, string, &b).is_ok()
        } else {
            false
        };
        let ev = SelectionNotifyEvent { response_type: SELECTION_NOTIFY_EVENT, sequence: 0, time: e.time, requestor: e.requestor, selection: e.selection, target: e.target, property: if ok { property } else { x11rb::NONE } };
        let _ = c.send_event(false, e.requestor, EventMask::NO_EVENT, ev);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn typed(t: &mut Text, s: &str) {
        for c in s.chars() {
            t.key(if c == '\n' { Key::Enter } else { Key::Char(c) }, false, false, 20, 5);
        }
    }
    #[test]
    fn writing_and_undoing() {
        let mut t = Text::default();
        typed(&mut t, "one two\nthree");
        t.key(Key::Left, true, true, 20, 5);
        assert_eq!(t.picked().as_deref(), Some("three"));
        typed(&mut t, "x");
        assert_eq!(t.all(), "one two\nx");
        // a word is undone as one
        assert!(t.undo());
        assert_eq!(t.all(), "one two\nthree");
        t.undo();
        assert_eq!(t.all(), "one two\n");
        t.undo();
        t.undo();
        assert_eq!(t.all(), "one ");
        while t.undo() {}
        assert_eq!((t.all().as_str(), t.cursor), ("", 0));
        while t.redo() {}
        assert_eq!((t.all().as_str(), t.cursor), ("one two\nx", 9));
    }
    #[test]
    fn rows_and_moving() {
        let mut t = Text::new("aaa bbb ccc\n\nlonglonglong");
        let r = rows(&t.text, 8);
        assert_eq!(r, [(0, 8), (8, 11), (12, 12), (13, 21), (21, 25)]);
        assert_eq!([row_of(&r, 0), row_of(&r, 8), row_of(&r, 12), row_of(&r, 25)], [0, 1, 2, 4]);
        t.cursor = 2;
        t.key(Key::Down, false, false, 8, 3);
        assert_eq!(t.cursor, 10);
        t.key(Key::Down, false, false, 8, 3);
        assert_eq!(t.cursor, 12);
        t.key(Key::End, false, true, 8, 3);
        assert!(t.cursor == 25 && !t.key(Key::Delete, false, false, 8, 3));
        assert!(t.find("BBB") && t.selection() == Some((4, 7)) && t.find("long") && t.cursor == 17 && t.find("LONG") && t.cursor == 21 && !t.find("zz"));
        assert_eq!(rows(&[], 8), [(0, 0)]);
        assert_eq!(Text::new("a\r\n\tb\u{7}").all(), "a\n    b");
    }
}
