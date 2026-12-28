//! Text that several people edit at once.
//!
//! The world puts every edit in one order and everyone applies that same
//! list, so all copies end up identical whatever the network does. Your own
//! typing shows at once: it sits on top of the shared text as "pending" and
//! is shifted to make room for other people's edits as they arrive.

use serde::{Deserialize, Serialize};

pub const DOC_MAX: usize = 100_000;
pub const INSERT_MAX: usize = 20_000;

/// Replace `del` characters at `pos` with `ins`. Counts are characters.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Splice {
    pub pos: usize,
    pub del: usize,
    pub ins: String,
}

impl Splice {
    fn ins_len(&self) -> usize {
        self.ins.chars().count()
    }

    pub fn apply(&self, t: &mut Vec<char>) {
        let a = self.pos.min(t.len());
        let b = self.pos.saturating_add(self.del).min(t.len());
        t.splice(a..b, self.ins.chars());
    }

    /// The same edit, for a text that `first` has already changed. When both
    /// insert at one spot, `after` says whether ours goes behind.
    pub fn rebase(&self, first: &Splice, after: bool) -> Splice {
        let (a, b, n) = (first.pos, first.pos.saturating_add(first.del), first.ins_len());
        let start = if self.pos < a || (self.pos == a && !after) {
            self.pos
        } else if self.pos >= b {
            self.pos - first.del + n
        } else {
            a + n
        };
        let end = self.pos.saturating_add(self.del);
        let end = if self.del == 0 || end <= a {
            end.min(start.max(end))
        } else if end >= b {
            end - first.del + n
        } else {
            a
        };
        Splice { pos: start, del: if self.del == 0 { 0 } else { end.saturating_sub(start) }, ins: self.ins.clone() }
    }
}

/// Where a cursor ends up once `s` has happened before or around it.
pub fn shift(at: usize, s: &Splice) -> usize {
    if at <= s.pos {
        at
    } else if at >= s.pos.saturating_add(s.del) {
        at - s.del + s.ins_len()
    } else {
        s.pos + s.ins_len()
    }
}

/// The world's side: the text and enough history to place late edits.
#[derive(Default, Debug)]
pub struct DocHost {
    pub text: Vec<char>,
    pub rev: u64,
    log: std::collections::VecDeque<Splice>,
}

const HISTORY: usize = 1000;

impl DocHost {
    pub fn new(text: &str) -> DocHost {
        DocHost { text: text.chars().collect(), ..DocHost::default() }
    }

    /// Take an edit made against revision `rev`. Returns it as applied, or
    /// None if it can't be (then the editor needs a fresh copy).
    pub fn edit(&mut self, rev: u64, mut s: Splice) -> Option<Splice> {
        let behind = self.rev.checked_sub(rev)? as usize;
        if behind > self.log.len() || s.ins.chars().count() > INSERT_MAX {
            return None;
        }
        // wild numbers from a broken client must not overflow the sums below
        s.pos = s.pos.min(2 * DOC_MAX);
        s.del = s.del.min(2 * DOC_MAX);
        for e in self.log.iter().skip(self.log.len() - behind) {
            s = s.rebase(e, true);
        }
        s.pos = s.pos.min(self.text.len());
        s.del = s.del.min(self.text.len() - s.pos);
        if self.text.len() - s.del + s.ins_len() > DOC_MAX {
            return None;
        }
        s.apply(&mut self.text);
        self.rev += 1;
        self.log.push_back(s.clone());
        if self.log.len() > HISTORY {
            self.log.pop_front();
        }
        Some(s)
    }
}

/// An editor's side.
#[derive(Default, Debug)]
pub struct DocView {
    /// what we show: the shared text plus our pending edits
    pub text: Vec<char>,
    pub cursor: usize,
    base: Vec<char>,
    rev: u64,
    pending: Vec<Splice>,
    /// pending[0] is on its way to the world
    sent: bool,
}

impl DocView {
    pub fn new(rev: u64, text: &str) -> DocView {
        let base: Vec<char> = text.chars().collect();
        DocView { text: base.clone(), base, rev, ..DocView::default() }
    }

    pub fn edit(&mut self, pos: usize, del: usize, ins: &str) {
        let s = Splice { pos: pos.min(self.text.len()), del: del.min(self.text.len().saturating_sub(pos)), ins: ins.into() };
        s.apply(&mut self.text);
        self.cursor = s.pos + s.ins_len();
        // fold plain typing into the edit that is still waiting its turn
        let waiting = self.pending.len() > self.sent as usize;
        if let Some(p) = self.pending.last_mut().filter(|_| waiting) {
            if s.del == 0 && s.pos == p.pos + p.ins_len() && p.ins.len() + s.ins.len() < INSERT_MAX {
                p.ins.push_str(&s.ins);
                return;
            }
        }
        self.pending.push(s);
    }

    /// The next edit to send, one at a time.
    pub fn outgoing(&mut self) -> Option<(u64, Splice)> {
        if self.sent || self.pending.is_empty() {
            return None;
        }
        self.sent = true;
        Some((self.rev, self.pending[0].clone()))
    }

    /// An edit the world has put in order. Returns how it changed what we
    /// show, so other people's cursors can be moved along with it.
    pub fn incoming(&mut self, s: &Splice, mine: bool) -> Option<Splice> {
        s.apply(&mut self.base);
        self.rev += 1;
        let mut moved = None;
        if mine {
            if !self.pending.is_empty() {
                self.pending.remove(0);
            }
            self.sent = false;
        } else {
            let mut r = s.clone();
            for p in &mut self.pending {
                let np = p.rebase(&r, true);
                r = r.rebase(p, false);
                *p = np;
            }
            self.cursor = shift(self.cursor, &r);
            moved = Some(r);
        }
        self.text = self.base.clone();
        for p in &self.pending {
            p.apply(&mut self.text);
        }
        self.cursor = self.cursor.min(self.text.len());
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// Several people typing and deleting at random with random delays.
    #[test]
    fn everyone_ends_up_with_the_same_text() {
        let mut seed = 0x1995u64;
        let mut rnd = move |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as usize) % n.max(1)
        };
        for round in 0..300 {
            let n = 2 + round % 4;
            let mut host = DocHost::new("the quick brown fox");
            let mut eds: Vec<DocView> = (0..n).map(|_| DocView::new(0, "the quick brown fox")).collect();
            let mut up: Vec<VecDeque<(u64, Splice)>> = vec![VecDeque::new(); n];
            let mut down: Vec<VecDeque<(Splice, bool)>> = vec![VecDeque::new(); n];
            let mut typed = 0;
            loop {
                let i = rnd(n);
                match rnd(4) {
                    0 if typed < 80 => {
                        typed += 1;
                        let at = rnd(eds[i].text.len() + 1);
                        let del = if rnd(3) == 0 { rnd(5) } else { 0 };
                        let ins = ["a", "bc", "\u{e9}", "", "\n"][rnd(5)];
                        eds[i].edit(at, del, ins);
                    }
                    1 => up[i].extend(eds[i].outgoing()),
                    2 => {
                        if let Some((rev, s)) = up[i].pop_front() {
                            let s = host.edit(rev, s).expect("in range");
                            for (j, d) in down.iter_mut().enumerate() {
                                d.push_back((s.clone(), i == j));
                            }
                        }
                    }
                    _ => {
                        if let Some((s, mine)) = down[i].pop_front() {
                            eds[i].incoming(&s, mine);
                        }
                    }
                }
                let quiet = up.iter().all(|q| q.is_empty()) && down.iter().all(|q| q.is_empty()) && eds.iter().all(|e| e.pending.is_empty());
                if typed >= 80 && quiet {
                    break;
                }
            }
            for e in &eds {
                assert_eq!(e.text, host.text);
            }
        }
    }

    #[test]
    fn typing_in_two_places_keeps_both() {
        let mut host = DocHost::new("hello world");
        let (mut a, mut b) = (DocView::new(0, "hello world"), DocView::new(0, "hello world"));
        a.edit(5, 0, " big");
        b.edit(11, 0, "!");
        let (ra, sa) = a.outgoing().unwrap();
        let (rb, sb) = b.outgoing().unwrap();
        let s1 = host.edit(ra, sa).unwrap();
        a.incoming(&s1, true);
        b.incoming(&s1, false);
        assert_eq!(b.text.iter().collect::<String>(), "hello big world!");
        assert_eq!(b.cursor, 16);
        let s2 = host.edit(rb, sb).unwrap();
        a.incoming(&s2, false);
        b.incoming(&s2, true);
        assert_eq!(a.text, b.text);
        assert_eq!(a.cursor, 9);
    }

    #[test]
    fn hostile_numbers() {
        let mut host = DocHost::new("abc");
        assert!(host.edit(9, Splice::default()).is_none());
        host.edit(0, Splice { pos: usize::MAX, del: usize::MAX, ins: "x".into() }).unwrap();
        host.edit(0, Splice { pos: usize::MAX, del: usize::MAX, ins: "y".into() }).unwrap();
        host.edit(0, Splice { pos: 0, del: usize::MAX, ins: String::new() }).unwrap();
    }
}
