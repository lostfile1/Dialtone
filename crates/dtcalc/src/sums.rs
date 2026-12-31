//! Working out what was typed.

/// `last` is what "ans" stands for.
pub fn work_out(s: &str, last: f64) -> Result<f64, String> {
    let mut p = Parts { t: s.replace('×', "*").replace('÷', "/").replace('−', "-").replace('√', "sqrt ").replace('π', "pi").chars().filter(|c| !c.is_whitespace() || *c == ' ').collect(), at: 0, last, deep: 0 };
    let v = p.sum()?;
    p.skip();
    match p.t.get(p.at) {
        Some(')') => Err("There is a ) too many.".into()),
        Some(c) => Err(format!("What does \"{c}\" mean here?")),
        None if v.is_nan() => Err("That has no answer.".into()),
        None if v.is_infinite() => Err("That is too large, or divides by nothing.".into()),
        None => Ok(v),
    }
}

struct Parts {
    t: Vec<char>,
    at: usize,
    last: f64,
    deep: usize,
}
impl Parts {
    fn skip(&mut self) {
        while self.t.get(self.at) == Some(&' ') {
            self.at += 1;
        }
    }
    fn next(&mut self) -> Option<char> {
        self.skip();
        self.t.get(self.at).copied()
    }
    fn take(&mut self, c: char) -> bool {
        let is = self.next() == Some(c);
        self.at += is as usize;
        is
    }
    fn sum(&mut self) -> Result<f64, String> {
        self.deep += 1;
        if self.deep > 200 {
            return Err("There are too many brackets.".into());
        }
        let mut v = self.product()?.0;
        loop {
            let by = if self.take('+') { 1.0 } else if self.take('-') { -1.0 } else { break };
            // 200 + 10% adds a tenth of the 200
            let (r, percent) = self.product()?;
            v += by * if percent { v * r } else { r };
        }
        self.deep -= 1;
        Ok(v)
    }
    /// And whether it was nothing but a percentage.
    fn product(&mut self) -> Result<(f64, bool), String> {
        let (mut v, mut percent) = self.sign()?;
        loop {
            if self.take('*') {
                v *= self.sign()?.0;
            } else if self.take('/') {
                let d = self.sign()?.0;
                if d == 0.0 {
                    return Err("Nothing can be divided by 0.".into());
                }
                v /= d;
            } else if self.next().is_some_and(|c| c == '(' || c.is_alphabetic()) {
                // 2pi and 3(4+1)
                v *= self.power()?.0;
            } else {
                return Ok((v, percent));
            }
            percent = false;
        }
    }
    fn sign(&mut self) -> Result<(f64, bool), String> {
        let mut minus = false;
        while let Some(c @ ('-' | '+')) = self.next() {
            minus ^= c == '-';
            self.at += 1;
        }
        let (v, p) = self.power()?;
        Ok((if minus { -v } else { v }, p))
    }
    fn power(&mut self) -> Result<(f64, bool), String> {
        let (v, p) = self.one()?;
        if self.take('^') {
            self.deep += 1;
            if self.deep > 200 {
                return Err("That is too much at once.".into());
            }
            let r = self.sign()?.0;
            self.deep -= 1;
            return Ok((v.powf(r), false));
        }
        Ok((v, p))
    }
    fn one(&mut self) -> Result<(f64, bool), String> {
        let mut v = match self.next() {
            None => return Err("Something is missing at the end.".into()),
            Some('(') => {
                self.at += 1;
                let v = self.sum()?;
                // one left open is closed by the end
                if !self.take(')') && self.next().is_some() {
                    return Err("A ) is missing.".into());
                }
                v
            }
            Some(c) if c.is_ascii_digit() || c == '.' => self.number()?,
            Some(c) if c.is_alphabetic() => self.word()?,
            Some(c) => return Err(format!("What does \"{c}\" mean here?")),
        };
        let mut percent = false;
        loop {
            if self.take('%') {
                v /= 100.0;
                percent = true;
            } else if self.take('!') {
                if v < 0.0 || v.fract() != 0.0 || v > 170.0 {
                    return Err("! is for whole numbers up to 170.".into());
                }
                v = (1..=v as u32).map(f64::from).product();
            } else {
                return Ok((v, percent));
            }
        }
    }
    fn number(&mut self) -> Result<f64, String> {
        let rest: String = self.t[self.at..].iter().collect::<String>().to_lowercase();
        for (sign, base) in [("0x", 16), ("0b", 2), ("0o", 8)] {
            if let Some(r) = rest.strip_prefix(sign) {
                let d: String = r.chars().take_while(|c| c.is_digit(base)).collect();
                self.at += 2 + d.len();
                return u64::from_str_radix(&d, base).map(|v| v as f64).map_err(|_| "That number isn't whole.".into());
            }
        }
        let from = self.at;
        while self.t.get(self.at).is_some_and(|c| c.is_ascii_digit() || ".,_'".contains(*c)) {
            self.at += 1;
        }
        // 3e8, but not 3e alone, which is three times e
        if self.t.get(self.at).is_some_and(|c| matches!(c, 'e' | 'E')) {
            let sign = self.t.get(self.at + 1).is_some_and(|c| matches!(c, '+' | '-')) as usize;
            if self.t.get(self.at + 1 + sign).is_some_and(|c| c.is_ascii_digit()) {
                self.at += 1 + sign;
                while self.t.get(self.at).is_some_and(|c| c.is_ascii_digit()) {
                    self.at += 1;
                }
            }
        }
        let s: String = self.t[from..self.at].iter().filter(|c| !"_'".contains(**c)).collect();
        // a comma is a point where that is usual, and else stands between thousands
        let s = match (s.matches(',').count(), s.contains('.')) {
            (1, false) if s.split(',').next_back().is_none_or(|r| r.len() != 3) => s.replace(',', "."),
            _ => s.replace(',', ""),
        };
        s.parse().map_err(|_| format!("{s} isn't a number."))
    }
    fn word(&mut self) -> Result<f64, String> {
        let w: String = self.t[self.at..].iter().take_while(|c| c.is_alphabetic()).collect::<String>().to_lowercase();
        let n = w.chars().count();
        match w.as_str() {
            "pi" => { self.at += n; return Ok(std::f64::consts::PI) }
            "e" => { self.at += n; return Ok(std::f64::consts::E) }
            "ans" => { self.at += n; return Ok(self.last) }
            _ => {}
        }
        let f: fn(f64) -> f64 = match w.as_str() {
            "sqrt" => f64::sqrt,
            "cbrt" => f64::cbrt,
            "sin" => |x| tidy(x.to_radians().sin()),
            "cos" => |x| tidy(x.to_radians().cos()),
            "tan" => |x| if (x.rem_euclid(180.0) - 90.0).abs() < 1e-12 { f64::NAN } else { tidy(x.to_radians().tan()) },
            "asin" => |x| x.asin().to_degrees(),
            "acos" => |x| x.acos().to_degrees(),
            "atan" => |x| x.atan().to_degrees(),
            "ln" => f64::ln,
            "log" => f64::log10,
            "abs" => f64::abs,
            "round" => f64::round,
            "floor" => f64::floor,
            _ => return Err(format!("There is no {w} here.")),
        };
        self.at += n;
        Ok(f(self.power()?.0))
    }
}
/// The sine of 180 degrees is nothing, not almost nothing.
fn tidy(v: f64) -> f64 {
    if v.abs() < 1e-15 { 0.0 } else { v }
}

/// As people write it.
pub fn shown(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let a = v.abs();
    if !(1e-9..1e15).contains(&a) {
        let s = format!("{v:.10e}");
        let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
        let m = if m.contains('.') { m.trim_end_matches('0').trim_end_matches('.') } else { m };
        return format!("{m}e{e}");
    }
    // twelve digits hide what counting in twos leaves over
    let places = (11 - a.log10().floor() as i32).clamp(0, 20) as usize;
    let s = format!("{v:.places$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    if s == "-0" { "0".into() } else { s.into() }
}
/// Whole numbers as computers count.
pub fn other_ways(v: f64) -> Option<String> {
    (v.fract() == 0.0 && (0.0..=9e15).contains(&v)).then(|| format!("hex {:X}   bin {}", v as u64, if v < 65536.0 { format!("{:b}", v as u64) } else { "-".into() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sums() {
        for (s, r) in [("1+2*3", "7"), ("0.1+0.2", "0.3"), ("(1+2)*3", "9"), ("2^3^2", "512"), ("-2^2", "-4"), ("200+10%", "220"), ("200-10%", "180"), ("50*10%", "5"), ("10%", "0.1"), ("2pi", "6.28318530718"), ("3(4+1)", "15"), ("√16+1", "5"), ("sqrt(2)^2", "2"), ("sin 30", "0.5"), ("sin 180", "0"), ("cos(60", "0.5"), ("5!", "120"), ("1,000,000+1", "1000001"), ("1,5*2", "3"), ("0xff+0b11", "258"), ("3e8*2", "600000000"), ("10÷4×2", "5"), ("ans*2", "42"), ("1/3", "0.333333333333"), ("2^60", "1.1529215046e18"), ("2 - -3", "5"), ("1e-12", "1e-12"), ("100000000000000", "100000000000000"), ("log 1000", "3")] {
            assert_eq!(work_out(s, 21.0).map(shown).as_deref(), Ok(r), "{s}");
        }
        for s in ["", "1/0", "2+", "(", "1 2", "foo 3", "sqrt(-1)", "tan 90", "2)", "1..2", "200!", "3$", "9^9^9^9"] {
            assert!(work_out(s, 0.0).is_err(), "{s}");
        }
        assert!(work_out(&"(".repeat(100_000), 0.0).is_err() && work_out(&"2^".repeat(100_000), 0.0).is_err());
    }
}
