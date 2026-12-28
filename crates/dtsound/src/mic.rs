//! The microphone, by way of whichever recorder the computer has. It runs
//! only while it is asked for, and only speech gets through: silence and
//! steady noise are left out.

use std::collections::VecDeque;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

/// samples in one piece: 40 ms at 16000 a second
pub const MIC_FRAME: usize = 640;

pub struct Mic {
    child: Child,
    /// pieces of speech, as they come
    pub heard: Receiver<Vec<i16>>,
}

impl Drop for Mic {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Mic {
    /// Start listening. None if there is no recorder, or it can't.
    /// DIALTONE_MIC can name a command that gives 16000 Hz mono samples.
    pub fn start() -> Option<Mic> {
        let try_it = |c: &mut Command| {
            let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
            std::thread::sleep(Duration::from_millis(80));
            match child.try_wait() {
                Ok(None) => Some(child),
                _ => None,
            }
        };
        let mut child = if let Ok(p) = std::env::var("DIALTONE_MIC") {
            try_it(Command::new("sh").arg("-c").arg(format!("exec {p}")))?
        } else {
            try_it(Command::new("parec").args(["--raw", "--rate=16000", "--channels=1", "--format=s16le", "--latency-msec=30", "--client-name=Dialtone", "--stream-name=Voice"]))
                .or_else(|| try_it(Command::new("pw-cat").args(["-r", "--raw", "--rate=16000", "--channels=1", "--format=s16", "--latency=30ms", "-"])))
                .or_else(|| try_it(Command::new("arecord").args(["-q", "-t", "raw", "-f", "S16_LE", "-r", "16000", "-c", "1", "--buffer-time=80000", "-"])))?
        };
        let mut out = child.stdout.take()?;
        let (tx, heard) = channel();
        std::thread::spawn(move || {
            let mut gate = Gate::default();
            let mut buf = [0u8; MIC_FRAME * 2];
            while out.read_exact(&mut buf).is_ok() {
                let pcm: Vec<i16> = buf.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
                for p in gate.pass(pcm) {
                    if tx.send(p).is_err() {
                        return;
                    }
                }
            }
        });
        Some(Mic { child, heard })
    }
}

/// Tells speech from the noise of the room.
#[derive(Default)]
struct Gate {
    /// how loud the room is by itself
    floor: f32,
    /// pieces to go on for after the last loud one
    left: u32,
    /// what came just before, so that no word loses its beginning
    before: VecDeque<Vec<i16>>,
    dc: f32,
}

const LINGER: u32 = 10;

impl Gate {
    fn pass(&mut self, mut pcm: Vec<i16>) -> Vec<Vec<i16>> {
        // take out any constant offset and rumble
        let mut sum = 0.0;
        for s in &mut pcm {
            self.dc += (*s as f32 - self.dc) * 0.02;
            let v = *s as f32 - self.dc;
            sum += v * v;
            *s = v.clamp(-32768.0, 32767.0) as i16;
        }
        let loud = (sum / pcm.len().max(1) as f32).sqrt();
        if self.floor == 0.0 {
            self.floor = loud.clamp(20.0, 400.0);
        }
        // follow the room down quickly and up slowly
        self.floor += (loud - self.floor) * if loud < self.floor { 0.2 } else { 0.004 };
        if loud > (self.floor * 2.8).max(160.0) {
            self.left = LINGER;
        }
        if self.left > 0 {
            self.left -= 1;
            let mut out: Vec<Vec<i16>> = self.before.drain(..).collect();
            out.push(pcm);
            return out;
        }
        self.before.push_back(pcm);
        if self.before.len() > 2 {
            self.before.pop_front();
        }
        vec![]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_speech_gets_through() {
        let mut g = Gate::default();
        let mut seed = 1u32;
        let mut noise = |level: f32, tone: f32, at: usize| -> Vec<i16> {
            (0..MIC_FRAME).map(|i| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let n = (seed >> 16) as f32 / 32768.0 - 1.0;
                let t = (at * MIC_FRAME + i) as f32 / 16_000.0;
                (500.0 + n * level + (t * 200.0 * std::f32::consts::TAU).sin() * tone) as i16
            }).collect()
        };
        // a fan, with the microphone off centre
        let quiet: usize = (0..100).map(|i| g.pass(noise(120.0, 0.0, i)).len()).sum();
        assert!(quiet <= 12, "{quiet}");
        // speech begins: the moment before comes with it
        assert_eq!(g.pass(noise(120.0, 3000.0, 100)).len(), 3);
        let said: usize = (0..25).map(|i| g.pass(noise(120.0, 3000.0, 101 + i)).len()).sum();
        assert_eq!(said, 25);
        // and ends soon after
        let after: usize = (0..50).map(|i| g.pass(noise(120.0, 0.0, 200 + i)).len()).sum();
        assert!((5..=LINGER as usize).contains(&after), "{after}");
    }
}
