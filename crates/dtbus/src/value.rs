//! Values as D-Bus writes them, and reading them back.

/// One value of any kind.
#[derive(Clone, Debug, PartialEq)]
pub enum V {
    U8(u8),
    Bool(bool),
    I16(i16),
    U16(u16),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
    F64(f64),
    Str(String),
    Path(String),
    Sig(String),
    /// an array of bytes, kept together
    Bytes(Vec<u8>),
    /// the kind of what is in it, for when nothing is
    Arr(String, Vec<V>),
    Struct(Vec<V>),
    /// one entry of a dictionary
    Pair(Box<V>, Box<V>),
    Var(Box<V>),
}

pub fn s(t: impl Into<String>) -> V {
    V::Str(t.into())
}
pub fn path(t: impl Into<String>) -> V {
    V::Path(t.into())
}
pub fn var(v: V) -> V {
    V::Var(Box::new(v))
}
/// A dictionary from names to values of any kind.
pub fn dict(v: Vec<(&str, V)>) -> V {
    V::Arr("{sv}".into(), v.into_iter().map(|(k, v)| V::Pair(Box::new(s(k)), Box::new(var(v)))).collect())
}
pub fn strings(v: &[&str]) -> V {
    V::Arr("s".into(), v.iter().map(|t| s(*t)).collect())
}

impl V {
    pub fn sig(&self) -> String {
        match self {
            V::U8(_) => "y".into(),
            V::Bool(_) => "b".into(),
            V::I16(_) => "n".into(),
            V::U16(_) => "q".into(),
            V::I32(_) => "i".into(),
            V::U32(_) => "u".into(),
            V::I64(_) => "x".into(),
            V::U64(_) => "t".into(),
            V::F64(_) => "d".into(),
            V::Str(_) => "s".into(),
            V::Path(_) => "o".into(),
            V::Sig(_) => "g".into(),
            V::Bytes(_) => "ay".into(),
            V::Arr(of, _) => format!("a{of}"),
            V::Struct(v) => format!("({})", v.iter().map(V::sig).collect::<String>()),
            V::Pair(k, v) => format!("{{{}{}}}", k.sig(), v.sig()),
            V::Var(_) => "v".into(),
        }
    }
    /// What is in a variant, or the value itself.
    pub fn open(&self) -> &V {
        match self {
            V::Var(v) => v.open(),
            v => v,
        }
    }
    pub fn str(&self) -> Option<&str> {
        match self.open() {
            V::Str(t) | V::Path(t) | V::Sig(t) => Some(t),
            _ => None,
        }
    }
    pub fn text(&self) -> String {
        self.str().unwrap_or_default().into()
    }
    pub fn int(&self) -> Option<i64> {
        Some(match self.open() {
            V::U8(n) => *n as i64,
            V::I16(n) => *n as i64,
            V::U16(n) => *n as i64,
            V::I32(n) => *n as i64,
            V::U32(n) => *n as i64,
            V::I64(n) => *n,
            V::U64(n) => i64::try_from(*n).ok()?,
            _ => return None,
        })
    }
    pub fn bool(&self) -> Option<bool> {
        match self.open() {
            V::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn bytes(&self) -> Option<&[u8]> {
        match self.open() {
            V::Bytes(b) => Some(b),
            _ => None,
        }
    }
    /// What an array or a structure holds.
    pub fn items(&self) -> &[V] {
        match self.open() {
            V::Arr(_, v) | V::Struct(v) => v,
            _ => &[],
        }
    }
    /// What a dictionary has under a name.
    pub fn get(&self, key: &str) -> Option<&V> {
        self.items().iter().find_map(|p| match p {
            V::Pair(k, v) if k.str() == Some(key) => Some(v.open()),
            _ => None,
        })
    }
}

fn align(kind: u8) -> usize {
    match kind {
        b'y' | b'g' | b'v' => 1,
        b'n' | b'q' => 2,
        b'x' | b't' | b'd' | b'(' | b'{' => 8,
        _ => 4,
    }
}

pub fn pad(out: &mut Vec<u8>, to: usize) {
    while out.len() % to != 0 {
        out.push(0);
    }
}

pub fn write(out: &mut Vec<u8>, v: &V) {
    let num = |out: &mut Vec<u8>, b: &[u8]| {
        pad(out, b.len());
        out.extend(b);
    };
    match v {
        V::U8(n) => out.push(*n),
        V::Bool(b) => num(out, &(*b as u32).to_le_bytes()),
        V::I16(n) => num(out, &n.to_le_bytes()),
        V::U16(n) => num(out, &n.to_le_bytes()),
        V::I32(n) => num(out, &n.to_le_bytes()),
        V::U32(n) => num(out, &n.to_le_bytes()),
        V::I64(n) => num(out, &n.to_le_bytes()),
        V::U64(n) => num(out, &n.to_le_bytes()),
        V::F64(n) => num(out, &n.to_le_bytes()),
        V::Str(t) | V::Path(t) => {
            // a zero would end it early, and the bus would hang up on us
            let t: String = t.chars().filter(|c| *c != '\0').collect();
            num(out, &(t.len() as u32).to_le_bytes());
            out.extend(t.as_bytes());
            out.push(0);
        }
        V::Sig(t) => {
            out.push(t.len() as u8);
            out.extend(t.as_bytes());
            out.push(0);
        }
        V::Bytes(b) => {
            num(out, &(b.len() as u32).to_le_bytes());
            out.extend(b);
        }
        V::Arr(of, items) => {
            num(out, &[0; 4]);
            let at = out.len() - 4;
            pad(out, align(of.as_bytes().first().copied().unwrap_or(b'y')));
            let from = out.len();
            for i in items {
                write(out, i);
            }
            let n = (out.len() - from) as u32;
            out[at..at + 4].copy_from_slice(&n.to_le_bytes());
        }
        V::Struct(items) => {
            pad(out, 8);
            for i in items {
                write(out, i);
            }
        }
        V::Pair(k, v) => {
            pad(out, 8);
            write(out, k);
            write(out, v);
        }
        V::Var(v) => {
            write(out, &V::Sig(v.sig()));
            write(out, v);
        }
    }
}

/// The first whole kind in a signature, and the rest.
fn first(sig: &str) -> Option<(&str, &str)> {
    let b = sig.as_bytes();
    let n = match b.first()? {
        b'a' => 1 + first(&sig[1..])?.0.len(),
        open @ (b'(' | b'{') => {
            let mut deep = 0;
            let close = if *open == b'(' { b')' } else { b'}' };
            1 + b.iter().position(|c| {
                if c == open { deep += 1 }
                if *c == close { deep -= 1 }
                deep == 0
            })?
        }
        c if c.is_ascii_alphabetic() => 1,
        _ => return None,
    };
    sig.is_char_boundary(n).then(|| sig.split_at(n))
}

pub struct Reader<'a> {
    pub b: &'a [u8],
    pub at: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize, to: usize) -> Option<&'a [u8]> {
        let at = self.at.next_multiple_of(to);
        let end = at.checked_add(n)?;
        let r = self.b.get(at..end)?;
        self.at = end;
        Some(r)
    }
    pub fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4, 4)?.try_into().ok()?))
    }
    fn text(&mut self, n: usize) -> Option<String> {
        let t = String::from_utf8_lossy(self.take(n, 1)?).into_owned();
        self.take(1, 1)?;
        Some(t)
    }
    /// All the values that a signature speaks of.
    pub fn all(&mut self, mut sig: &str, deep: u32) -> Option<Vec<V>> {
        let mut out = vec![];
        while !sig.is_empty() {
            let (a, rest) = first(sig)?;
            out.push(self.one(a, deep)?);
            sig = rest;
        }
        Some(out)
    }
    fn one(&mut self, sig: &str, deep: u32) -> Option<V> {
        if deep > 40 {
            return None;
        }
        Some(match sig.as_bytes()[0] {
            b'y' => V::U8(self.take(1, 1)?[0]),
            b'b' => V::Bool(self.u32()? != 0),
            b'n' => V::I16(i16::from_le_bytes(self.take(2, 2)?.try_into().ok()?)),
            b'q' => V::U16(u16::from_le_bytes(self.take(2, 2)?.try_into().ok()?)),
            b'i' => V::I32(self.u32()? as i32),
            // a file that comes along is only a number here
            b'u' | b'h' => V::U32(self.u32()?),
            b'x' => V::I64(i64::from_le_bytes(self.take(8, 8)?.try_into().ok()?)),
            b't' => V::U64(u64::from_le_bytes(self.take(8, 8)?.try_into().ok()?)),
            b'd' => V::F64(f64::from_le_bytes(self.take(8, 8)?.try_into().ok()?)),
            b's' => { let n = self.u32()? as usize; V::Str(self.text(n)?) }
            b'o' => { let n = self.u32()? as usize; V::Path(self.text(n)?) }
            b'g' => { let n = self.take(1, 1)?[0] as usize; V::Sig(self.text(n)?) }
            b'v' => {
                let n = self.take(1, 1)?[0] as usize;
                let t = self.text(n)?;
                let (a, rest) = first(&t)?;
                if !rest.is_empty() {
                    return None;
                }
                var(self.one(a, deep + 1)?)
            }
            b'a' => {
                let n = self.u32()? as usize;
                let of = &sig[1..];
                if of == "y" {
                    return Some(V::Bytes(self.take(n, 1)?.to_vec()));
                }
                self.take(0, align(of.as_bytes()[0]))?;
                let end = self.at.checked_add(n).filter(|e| *e <= self.b.len())?;
                let mut v = vec![];
                while self.at < end {
                    let was = self.at;
                    v.push(self.one(of, deep + 1)?);
                    if self.at == was {
                        return None;
                    }
                }
                V::Arr(of.into(), v)
            }
            b'(' => {
                self.take(0, 8)?;
                V::Struct(self.all(&sig[1..sig.len() - 1], deep + 1)?)
            }
            b'{' => {
                self.take(0, 8)?;
                let mut v = self.all(&sig[1..sig.len() - 1], deep + 1)?;
                let (b, a) = (v.pop()?, v.pop()?);
                V::Pair(Box::new(a), Box::new(b))
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn there_and_back() {
        let all = vec![
            V::U8(7),
            V::Bool(true),
            V::I16(-3),
            V::U64(1 << 40),
            V::F64(0.5),
            s("héllo"),
            V::Bytes(vec![1, 2, 3]),
            dict(vec![("a", V::I32(-1)), ("b", strings(&["x", "yy"])), ("c", V::Arr("(iiay)".into(), vec![V::Struct(vec![V::I32(2), V::I32(1), V::Bytes(vec![0; 8])])]))]),
            V::Arr("{sa{sv}}".into(), vec![V::Pair(Box::new(s("k")), Box::new(dict(vec![("n", V::U32(9))])))]),
            V::Arr("(t)".into(), vec![]),
            path("/a/b"),
        ];
        let sig: String = all.iter().map(V::sig).collect();
        assert_eq!(sig, "ybntdsaya{sv}a{sa{sv}}a(t)o");
        let mut b = vec![];
        all.iter().for_each(|v| write(&mut b, v));
        let got = Reader { b: &b, at: 0 }.all(&sig, 0).unwrap();
        assert_eq!(got, all);
        assert_eq!(got[7].get("a").and_then(V::int), Some(-1));
        // cut short or spoilt, it is refused and nothing worse
        for n in 0..b.len() {
            let _ = Reader { b: &b[..n], at: 0 }.all(&sig, 0);
            let mut c = b.clone();
            c[n] ^= 0xff;
            let _ = Reader { b: &c, at: 0 }.all(&sig, 0);
        }
        for bad in ["a", "(", "(i", "a{", "()", "{}", "a()", "é", "}"] {
            let _ = Reader { b: &b, at: 0 }.all(bad, 0);
        }
    }
}
