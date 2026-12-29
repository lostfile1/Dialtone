//! The sky over a world, and how dark it gets.

use serde::{Deserialize, Serialize};

pub const DAY_MINUTES: u16 = 1440;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub enum Weather {
    #[default]
    Clear,
    Rain,
    Snow,
    Fog,
}

impl Weather {
    pub const ALL: [Weather; 4] = [Weather::Clear, Weather::Rain, Weather::Snow, Weather::Fog];
    pub fn name(self) -> &'static str {
        match self {
            Weather::Clear => "clear",
            Weather::Rain => "rain",
            Weather::Snow => "snow",
            Weather::Fog => "fog",
        }
    }
}

/// How dark it is, from 0 by day to 10 in the middle of the night.
pub fn dark(minute: u16) -> i32 {
    match minute % DAY_MINUTES {
        m @ 330..=419 => 10 - (m as i32 - 330) / 9,
        420..=1139 => 0,
        m @ 1140..=1289 => (m as i32 - 1140) / 15,
        _ => 10,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_day() {
        assert_eq!([0, 200, 330, 419, 420, 720, 1139, 1140, 1289, 1290, 1439].map(dark), [10, 10, 10, 1, 0, 0, 0, 0, 9, 10, 10]);
        for m in 0..DAY_MINUTES {
            assert!((dark(m) - dark(m + 1)).abs() <= 1, "{m}");
        }
    }
}
