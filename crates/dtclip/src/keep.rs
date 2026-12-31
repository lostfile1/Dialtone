//! What was copied lately. It is only ever in memory.

pub const KEEP: usize = 40;
/// one text or picture, and all together
pub const ONE_MAX: usize = 16 << 20;
const ALL_MAX: usize = 64 << 20;

#[derive(Clone, PartialEq, Debug)]
pub enum What {
    Words(String),
    Picture(Vec<u8>),
}
impl What {
    fn size(&self) -> usize {
        match self {
            What::Words(s) => s.len(),
            What::Picture(p) => p.len(),
        }
    }
}
#[derive(Clone)]
pub struct Thing {
    /// stays the same while others come and go
    pub id: u64,
    pub what: What,
    /// it stays until it is let go
    pub pinned: bool,
}

#[derive(Default)]
pub struct Kept {
    pub v: Vec<Thing>,
    next: u64,
}
impl Kept {
    /// The newest is the first. What is there already comes to the front.
    pub fn add(&mut self, what: What) -> Option<u64> {
        let empty = matches!(&what, What::Words(s) if s.trim().is_empty());
        if empty || what.size() == 0 || what.size() > ONE_MAX {
            return None;
        }
        let had = self.v.iter().position(|t| t.what == what).map(|i| self.v.remove(i));
        let t = had.unwrap_or_else(|| {
            self.next += 1;
            Thing { id: self.next, what, pinned: false }
        });
        let id = t.id;
        self.v.insert(0, t);
        while self.v.len() > KEEP || self.v.iter().map(|t| t.what.size()).sum::<usize>() > ALL_MAX {
            match self.v.iter().rposition(|t| !t.pinned && t.id != id) {
                Some(i) => self.v.remove(i),
                None => break,
            };
        }
        Some(id)
    }
    pub fn get(&self, id: u64) -> Option<&Thing> {
        self.v.iter().find(|t| t.id == id)
    }
    /// Those with some words in them; pinned ones first.
    pub fn found(&self, q: &str) -> Vec<&Thing> {
        let q = q.to_lowercase();
        let mut v: Vec<&Thing> = self.v.iter().filter(|t| q.is_empty() || matches!(&t.what, What::Words(s) if s.to_lowercase().contains(&q))).collect();
        v.sort_by_key(|t| !t.pinned);
        v
    }
}

/// The start of a text, in one line.
pub fn line(s: &str) -> String {
    let mut out = String::new();
    for w in s.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.extend(w.chars().take(200));
        if out.len() > 200 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeping() {
        let mut k = Kept::default();
        let w = |s: &str| What::Words(s.into());
        let a = k.add(w("one")).unwrap();
        k.v[0].pinned = true;
        assert!(k.add(w(" \n")).is_none() && k.add(What::Picture(vec![])).is_none());
        for i in 0..100 {
            k.add(w(&format!("t{i}")));
        }
        assert!(k.v.len() == KEEP && k.get(a).is_some());
        let n = k.v.len();
        k.add(w("t90"));
        assert!(k.v.len() == n && k.v[0].what == w("t90"));
        assert_eq!(k.found("")[0].id, a);
        assert_eq!(k.found("T99").len(), 1);
        for _ in 0..6 {
            k.add(What::Picture(vec![k.v.len() as u8 + k.next as u8; ONE_MAX]));
        }
        assert!(k.v.iter().map(|t| t.what.size()).sum::<usize>() <= ALL_MAX && k.get(a).is_some());
        assert_eq!(line(" a\n\tb  c"), "a b c");
    }
}
