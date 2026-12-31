//! What a terminal sends for each key and for the mouse.

use dtui::Key;

#[derive(Clone, Copy, Default, PartialEq)]
pub struct With {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}
impl With {
    pub fn of(state: u16) -> With {
        With { shift: state & 1 != 0, ctrl: state & 4 != 0, alt: state & 8 != 0 }
    }
    fn number(self) -> u8 {
        1 + self.shift as u8 + 2 * self.alt as u8 + 4 * self.ctrl as u8
    }
}

/// `app`: the program asked for the other kind of arrow keys.
pub fn bytes(k: Key, w: With, app: bool) -> Vec<u8> {
    let n = w.number();
    // letters after ESC [ or ESC O, and numbers before a tilde
    let letter = |c: char| if n > 1 { format!("\x1b[1;{n}{c}") } else if app { format!("\x1bO{c}") } else { format!("\x1b[{c}") };
    let tilde = |v: u8| if n > 1 { format!("\x1b[{v};{n}~") } else { format!("\x1b[{v}~") };
    let esc = |s: &str| if w.alt { format!("\x1b{s}") } else { s.to_string() };
    match k {
        Key::Char(c) => {
            let mut v = if w.alt { vec![0x1b] } else { vec![] };
            let low = c.to_ascii_lowercase();
            match low {
                _ if !w.ctrl => v.extend(c.to_string().bytes()),
                'a'..='z' => v.push(low as u8 & 0x1f),
                ' ' | '@' | '2' => v.push(0),
                '[' | '3' => v.push(0x1b),
                '\\' | '4' => v.push(0x1c),
                ']' | '5' => v.push(0x1d),
                '^' | '6' => v.push(0x1e),
                '_' | '-' | '/' | '7' => v.push(0x1f),
                '?' | '8' => v.push(0x7f),
                _ => v.extend(c.to_string().bytes()),
            }
            return v;
        }
        Key::Enter => esc("\r"),
        Key::Backspace => esc(if w.ctrl { "\x08" } else { "\x7f" }),
        Key::Escape => esc("\x1b"),
        Key::Tab if w.shift => "\x1b[Z".into(),
        Key::Tab => esc("\t"),
        Key::Up => letter('A'),
        Key::Down => letter('B'),
        Key::Right => letter('C'),
        Key::Left => letter('D'),
        Key::Home => letter('H'),
        Key::End => letter('F'),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::F(f @ 1..=4) => {
            let c = (b'P' + f - 1) as char;
            if n > 1 { format!("\x1b[1;{n}{c}") } else { format!("\x1bO{c}") }
        }
        Key::F(f @ 5..=12) => tilde([15, 17, 18, 19, 20, 21, 23, 24][f as usize - 5]),
        _ => String::new(),
    }
    .into_bytes()
}

/// `button`: 0 to 2, 3 for none, 64 and 65 for the wheel. Places from 0.
pub fn mouse(button: u8, x: usize, y: usize, w: With, down: bool, moving: bool, sgr: bool) -> Vec<u8> {
    let b = button + 4 * w.shift as u8 + 8 * w.alt as u8 + 16 * w.ctrl as u8 + 32 * moving as u8;
    if sgr {
        return format!("\x1b[<{b};{};{}{}", x + 1, y + 1, if down { 'M' } else { 'm' }).into_bytes();
    }
    // the old way can't say which button was let go, nor go beyond 223
    let b = if down { b } else { b & !3 | 3 };
    if x > 222 || y > 222 {
        return vec![];
    }
    vec![0x1b, b'[', b'M', 32 + b, 33 + x as u8, 33 + y as u8]
}

/// Text that is pasted, or files dropped.
pub fn pasted(s: &str, bracketed: bool) -> Vec<u8> {
    let s: String = s.replace("\r\n", "\r").replace('\n', "\r").chars().filter(|c| *c == '\r' || *c == '\t' || !c.is_control()).collect();
    if bracketed { format!("\x1b[200~{s}\x1b[201~") } else { s }.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn as_xterm_does() {
        let no = With::default();
        let ctrl = With { ctrl: true, ..no };
        let b = |k, w, a| String::from_utf8(bytes(k, w, a)).unwrap();
        assert_eq!(b(Key::Up, no, false), "\x1b[A");
        assert_eq!(b(Key::Up, no, true), "\x1bOA");
        assert_eq!(b(Key::Left, ctrl, true), "\x1b[1;5D");
        assert_eq!(b(Key::Char('C'), ctrl, false), "\x03");
        assert_eq!(b(Key::Char('é'), With { alt: true, ..no }, false), "\x1bé");
        assert_eq!(b(Key::F(5), no, false), "\x1b[15~");
        assert_eq!(b(Key::F(12), With { shift: true, ..no }, false), "\x1b[24;2~");
        assert_eq!(mouse(0, 4, 9, no, true, false, true), b"\x1b[<0;5;10M");
        assert_eq!(mouse(2, 4, 9, no, false, false, false), b"\x1b[M#%*");
        // what is pasted can't end the paste by itself
        assert_eq!(pasted("a\nb\x1b[201~", true), b"\x1b[200~a\rb[201~\x1b[201~");
    }
}
