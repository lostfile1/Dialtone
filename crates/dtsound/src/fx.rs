//! Short sounds for things that happen in a world, all made here.

use crate::RATE;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Fx {
    StepSoft,
    StepHard,
    StepSand,
    Door,
    Portal,
    Thud,
    Lift,
    Take,
}

#[cfg(test)]
pub const ALL: [Fx; 8] = [Fx::StepSoft, Fx::StepHard, Fx::StepSand, Fx::Door, Fx::Portal, Fx::Thud, Fx::Lift, Fx::Take];

fn noise(i: usize, salt: u32) -> f32 {
    let mut h = (i as u32).wrapping_add(salt).wrapping_mul(0x9e3779b1);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85ebca77);
    h ^= h >> 13;
    h as f32 / u32::MAX as f32 * 2.0 - 1.0
}

pub fn render(fx: Fx) -> Vec<f32> {
    use std::f32::consts::TAU;
    let sr = RATE as f32;
    let secs = match fx {
        Fx::StepSoft | Fx::StepHard => 0.07,
        Fx::StepSand => 0.11,
        Fx::Door => 0.42,
        Fx::Portal => 0.9,
        Fx::Thud => 0.18,
        Fx::Lift => 0.12,
        Fx::Take => 0.3,
    };
    let n = (secs * sr) as usize;
    let mut low = 0.0f32;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / sr;
        let x = t / secs;
        // noise through a filter that lets through only below a pitch
        let mut hush = |cut: f32, salt: u32| {
            low += (noise(i, salt) - low) * (cut * TAU / sr).min(1.0);
            low
        };
        let v = match fx {
            Fx::StepSoft => hush(900.0, 1) * 1.6 * (1.0 - x).powi(2),
            Fx::StepHard => (hush(2600.0, 2) * 0.7 + (160.0 * t * TAU).sin() * 0.7) * (1.0 - x).powi(3),
            Fx::StepSand => hush(3800.0, 3) * 0.7 * (x * std::f32::consts::PI).sin(),
            Fx::Door => {
                // a latch, a creak, then the door meeting its frame
                let latch = if t < 0.03 { noise(i, 4) * (1.0 - t / 0.03) * 0.5 } else { 0.0 };
                let creak = if t < 0.3 { let f = 210.0 + 60.0 * (t * 19.0).sin(); ((f * t).fract() * 2.0 - 1.0) * 0.12 * (t / 0.3 * std::f32::consts::PI).sin() } else { 0.0 };
                let shut = if t > 0.3 { let u = t - 0.3; ((95.0 * u * TAU).sin() * 0.8 + hush(700.0, 5)) * (1.0 - u / 0.12).max(0.0).powi(2) } else { 0.0 };
                latch + creak + shut
            }
            Fx::Portal => {
                let f = 180.0 + 900.0 * x * x;
                let swirl = (f * t * TAU + (t * 24.0).sin() * 3.0).sin() * 0.28;
                (swirl + hush(500.0 + 3000.0 * x, 6) * 0.5) * (x * std::f32::consts::PI).sin()
            }
            Fx::Thud => ((75.0 * t * TAU).sin() + hush(500.0, 7)) * (1.0 - x).powi(2) * 0.9,
            Fx::Lift => ((160.0 + 500.0 * x) * t * TAU).sin() * 0.35 * (x * std::f32::consts::PI).sin(),
            Fx::Take => {
                let f = if t < 0.09 { 659.0 } else { 988.0 };
                let u = if t < 0.09 { t } else { t - 0.09 };
                ((f * t).fract() - 0.5).signum() * 0.16 * (-u * 11.0).exp() * (1.0 - x)
            }
        };
        // a couple of milliseconds in and out, so nothing clicks
        let edge = (i.min(n - i) as f32 / (0.002 * sr)).min(1.0);
        out.push(v * edge);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn effects_are_audible_and_tame() {
        for f in super::ALL {
            let p = super::render(f);
            let peak = p.iter().fold(0.0f32, |a, b| a.max(b.abs()));
            assert!(peak > 0.08 && peak < 1.5, "{f:?} peaks at {peak}");
        }
    }
}
