//! What a greeter and LightDM say to each other: a number for the kind of
//! message, how long the rest is, and then numbers (four bytes, the big end
//! first) and strings (their length, then their bytes).

pub const CONNECT: u32 = 0;
pub const AUTHENTICATE: u32 = 1;
pub const CONTINUE: u32 = 3;
pub const START_SESSION: u32 = 4;
pub const CANCEL: u32 = 5;

pub const CONNECTED: u32 = 0;
pub const PROMPT: u32 = 1;
pub const END: u32 = 2;
pub const SESSION_RESULT: u32 = 3;
pub const CONNECTED_V2: u32 = 7;

/// How PAM wants something asked: hidden, shown, or only said.
pub const SECRET: u32 = 1;
pub const SHOWN: u32 = 2;
pub const ERROR: u32 = 3;

/// a message is never longer; LightDM's own are a kilobyte at most
const MAX: usize = 1 << 16;

#[derive(Default)]
pub struct Out(Vec<u8>);
impl Out {
    pub fn int(mut self, n: u32) -> Out {
        self.0.extend(n.to_be_bytes());
        self
    }
    pub fn string(mut self, s: &str) -> Out {
        self.0.extend((s.len() as u32).to_be_bytes());
        self.0.extend(s.as_bytes());
        self
    }
    /// The whole message, with its kind and length before it.
    pub fn message(self, id: u32) -> Vec<u8> {
        let mut m = id.to_be_bytes().to_vec();
        m.extend((self.0.len() as u32).to_be_bytes());
        m.extend(self.0);
        m
    }
}

pub struct In<'a>(pub &'a [u8]);
impl In<'_> {
    pub fn int(&mut self) -> u32 {
        if self.0.len() < 4 {
            self.0 = &[];
            return 0;
        }
        let n = u32::from_be_bytes([self.0[0], self.0[1], self.0[2], self.0[3]]);
        self.0 = &self.0[4..];
        n
    }
    pub fn string(&mut self) -> String {
        let n = self.int() as usize;
        if self.0.len() < n {
            self.0 = &[];
            return String::new();
        }
        let s = String::from_utf8_lossy(&self.0[..n]).into_owned();
        self.0 = &self.0[n..];
        s
    }
    pub fn over(&self) -> bool {
        self.0.is_empty()
    }
}

/// Take the first whole message off what has come so far: its kind and the rest.
/// `Err` if what is there can't be one.
pub fn next(buf: &mut Vec<u8>) -> Result<Option<(u32, Vec<u8>)>, ()> {
    if buf.len() < 8 {
        return Ok(None);
    }
    let mut h = In(&buf[..8]);
    let (id, len) = (h.int(), h.int() as usize);
    if len > MAX {
        return Err(());
    }
    if buf.len() < 8 + len {
        return Ok(None);
    }
    let rest = buf[8..8 + len].to_vec();
    buf.drain(..8 + len);
    Ok(Some((id, rest)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn there_and_back() {
        let m = Out::default().int(7).string("ann").message(AUTHENTICATE);
        assert_eq!(m, [0, 0, 0, 1, 0, 0, 0, 11, 0, 0, 0, 7, 0, 0, 0, 3, b'a', b'n', b'n']);
        let mut buf = m[..10].to_vec();
        assert_eq!(next(&mut buf), Ok(None));
        buf.extend(&m[10..]);
        buf.extend([0, 0, 0, 5, 0, 0, 0, 0, 9]);
        let (id, rest) = next(&mut buf).unwrap().unwrap();
        let mut r = In(&rest);
        assert_eq!((id, r.int(), r.string(), r.over()), (AUTHENTICATE, 7, "ann".to_string(), true));
        assert_eq!(next(&mut buf), Ok(Some((CANCEL, vec![]))));
        assert_eq!((next(&mut buf), buf.len()), (Ok(None), 1));
        // what is cut short gives nothing, and never reads past the end
        let mut r = In(&[0, 0, 0, 9, b'x']);
        assert_eq!((r.string(), r.int(), r.over()), (String::new(), 0, true));
        assert_eq!(next(&mut vec![0, 0, 0, 1, 255, 255, 255, 255]), Err(()));
    }
}
