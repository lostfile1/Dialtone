//! Sound for Dialtone: a mixer that feeds whichever player the computer
//! has (PulseAudio, PipeWire or ALSA), so there is no library to install.
//!
//! The player program runs only while something is sounding.

mod fx;
mod mic;
mod song;
mod tunes;

pub use fx::Fx;
pub use mic::Mic;
pub use song::probe;

use std::collections::HashMap;
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const RATE: u32 = 44_100;
/// samples in one piece of output: 20 ms
const BLOCK: usize = RATE as usize / 50;

pub enum Music {
    /// one of the jukebox's own tunes, by id
    Tune(String),
    /// the contents of a sound file
    File(Arc<[u8]>),
}

enum Cmd {
    Fx(Fx, f32, f32),
    Play(Music, Instant),
    Stop,
    Gain(f32),
    /// a piece of someone's voice, at 16000 Hz
    Voice(u32, Vec<i16>, f32, f32),
}

/// Someone talking. What comes over the network comes unevenly, so a
/// little is kept in hand.
struct Talker {
    who: u32,
    pcm: std::collections::VecDeque<f32>,
    /// how far between the first two samples we are
    between: f32,
    going: bool,
    l: f32,
    r: f32,
}

/// begin when this much is in hand, and never fall further behind than this
const IN_HAND: usize = 1600;
const BEHIND: usize = 8000;

impl Talker {
    fn mix(&mut self, out: &mut [f32]) {
        if !self.going {
            if self.pcm.len() < IN_HAND {
                return;
            }
            self.going = true;
        }
        if self.pcm.len() > BEHIND {
            self.pcm.drain(..self.pcm.len() - IN_HAND);
        }
        let step = 16_000.0 / RATE as f32;
        for o in out.chunks_mut(2) {
            let (Some(a), Some(b)) = (self.pcm.front(), self.pcm.get(1)) else {
                // it ran dry: they paused, or the network did
                self.going = false;
                return;
            };
            let v = a + (b - a) * self.between;
            o[0] += v * self.l;
            o[1] += v * self.r;
            self.between += step;
            while self.between >= 1.0 {
                self.between -= 1.0;
                self.pcm.pop_front();
            }
        }
    }
    /// The last words are said even if there are too few to begin with.
    fn done(&self, since: Duration) -> bool {
        self.pcm.len() < 2 || (!self.going && since > Duration::from_millis(400))
    }
}

/// A piece of music being played.
trait Source: Send {
    /// Fill with stereo samples; false when it is over.
    fn fill(&mut self, out: &mut [f32]) -> bool;
}

struct Rendered {
    pcm: Vec<f32>,
    at: usize,
}

impl Source for Rendered {
    fn fill(&mut self, out: &mut [f32]) -> bool {
        let n = out.len().min(self.pcm.len().saturating_sub(self.at));
        out[..n].copy_from_slice(&self.pcm[self.at..self.at + n]);
        self.at += n;
        n > 0
    }
}

/// Every built-in tune: its id and its stereo samples.
pub fn tunes() -> impl Iterator<Item = (&'static str, Vec<f32>)> {
    tunes::TUNES.iter().map(|t| (t.id, t.render()))
}

/// Length of a built-in tune.
pub fn tune_ms(id: &str) -> Option<u32> {
    tunes::TUNES.iter().find(|t| t.id == id).map(|t| t.len_ms())
}

pub struct Engine {
    tx: Sender<Cmd>,
}

impl Engine {
    pub fn new() -> Engine {
        let (tx, rx) = channel();
        std::thread::spawn(move || mix(rx));
        Engine { tx }
    }
    /// `pan` runs from -1 (left) to 1 (right).
    pub fn fx(&self, f: Fx, gain: f32, pan: f32) {
        let _ = self.tx.send(Cmd::Fx(f, gain, pan));
    }
    /// Play a piece that began at `since`, joining it where it is by now.
    pub fn play(&self, m: Music, since: Instant) {
        let _ = self.tx.send(Cmd::Play(m, since));
    }
    /// Something someone said, to be heard as soon as it can be.
    pub fn voice(&self, who: u32, pcm: Vec<i16>, gain: f32, pan: f32) {
        let _ = self.tx.send(Cmd::Voice(who, pcm, gain, pan));
    }
    pub fn stop(&self) {
        let _ = self.tx.send(Cmd::Stop);
    }
    pub fn gain(&self, g: f32) {
        let _ = self.tx.send(Cmd::Gain(g));
    }
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

/// Start the first player that is there. DIALTONE_PLAYER can name another
/// command, which gets 44100 Hz stereo 16-bit samples.
fn start_player() -> Option<Child> {
    let try_it = |c: &mut Command| {
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
        // one that can't reach the sound system gives up at once
        std::thread::sleep(Duration::from_millis(60));
        match child.try_wait() {
            Ok(None) => {
                if let Some(i) = &child.stdin {
                    use std::os::fd::AsRawFd;
                    // a small pipe, so what we mix is heard soon
                    unsafe { libc::fcntl(i.as_raw_fd(), libc::F_SETPIPE_SZ, 8192) };
                }
                Some(child)
            }
            _ => None,
        }
    };
    if let Ok(p) = std::env::var("DIALTONE_PLAYER") {
        return try_it(Command::new("sh").arg("-c").arg(p));
    }
    try_it(Command::new("pacat").args(["--raw", "--rate=44100", "--channels=2", "--format=s16le", "--latency-msec=60", "--client-name=Dialtone", "--stream-name=World"]))
        .or_else(|| try_it(Command::new("pw-cat").args(["-p", "--raw", "--rate=44100", "--channels=2", "--format=s16", "--latency=60ms", "-"])))
        .or_else(|| try_it(Command::new("aplay").args(["-q", "-t", "raw", "-f", "S16_LE", "-r", "44100", "-c", "2", "--buffer-time=80000", "-"])))
}

/// A song got ready: which request it answers, the song, and the moment
/// its position was right for.
type Ready = (u64, Option<Box<dyn Source>>, Instant);

fn open(m: Music, since: Instant, now: Instant) -> Option<Box<dyn Source>> {
    match m {
        Music::Tune(id) => {
            let t = tunes::TUNES.iter().find(|t| t.id == id)?;
            let pcm = t.render();
            let at = (now.saturating_duration_since(since).as_secs_f64() * RATE as f64) as usize * 2;
            Some(Box::new(Rendered { pcm, at }))
        }
        Music::File(data) => song::Song::open(data, now.saturating_duration_since(since)).ok().map(|s| Box::new(s) as Box<dyn Source>),
    }
}

fn mix(rx: Receiver<Cmd>) {
    let mut sounds: HashMap<Fx, Arc<Vec<f32>>> = HashMap::new();
    let mut voices: Vec<(Arc<Vec<f32>>, usize, f32, f32)> = vec![];
    let mut music: Option<Box<dyn Source>> = None;
    let mut talkers: Vec<(Talker, Instant)> = vec![];
    // songs are got ready on the side, so the sound never stumbles
    let (ready_tx, ready_rx) = channel::<Ready>();
    let mut asked = 0u64;
    let mut pending = false;
    let (mut gain, mut want) = (0.0f32, 1.0f32);
    let mut player: Option<Child> = None;
    // no player at all: try again only now and then
    let mut failed: Option<Instant> = None;
    // when the next block is due
    let mut due = Instant::now();
    let mut quiet_since = Instant::now();
    loop {
        let idle = voices.is_empty() && talkers.is_empty() && music.is_none() && !pending;
        let first = if idle && player.is_none() {
            match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            }
        } else {
            None
        };
        let mut next = first;
        loop {
            let c = match next.take() {
                Some(c) => c,
                None => match rx.try_recv() {
                    Ok(c) => c,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        if let Some(mut p) = player {
                            let _ = p.kill();
                            let _ = p.wait();
                        }
                        return;
                    }
                },
            };
            match c {
                Cmd::Fx(f, g, pan) => {
                    let s = sounds.entry(f).or_insert_with(|| Arc::new(fx::render(f))).clone();
                    if voices.len() < 16 {
                        voices.push((s, 0, g * (1.0 - pan).min(1.0), g * (1.0 + pan).min(1.0)));
                    }
                }
                Cmd::Play(m, since) => {
                    music = None;
                    asked += 1;
                    pending = true;
                    let (n, tx) = (asked, ready_tx.clone());
                    std::thread::spawn(move || {
                        // a damaged song must not take the sound with it
                        let s = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let now = Instant::now();
                            (open(m, since, now), now)
                        }));
                        let (s, at) = s.unwrap_or_else(|_| (None, Instant::now()));
                        let _ = tx.send((n, s, at));
                    });
                }
                Cmd::Stop => {
                    music = None;
                    asked += 1;
                    pending = false;
                }
                Cmd::Gain(g) => want = g.clamp(0.0, 1.0),
                Cmd::Voice(who, pcm, g, pan) => {
                    let i = talkers.iter().position(|t| t.0.who == who).unwrap_or_else(|| {
                        talkers.push((Talker { who, pcm: Default::default(), between: 0.0, going: false, l: 0.0, r: 0.0 }, Instant::now()));
                        talkers.len() - 1
                    });
                    let (t, at) = &mut talkers[i];
                    *at = Instant::now();
                    (t.l, t.r) = (g * (1.0 - pan).min(1.0), g * (1.0 + pan).min(1.0));
                    t.pcm.extend(pcm.iter().map(|s| *s as f32 / 32768.0));
                }
            }
        }
        if voices.is_empty() && talkers.is_empty() && music.is_none() && !pending {
            if player.is_some() && quiet_since.elapsed() > Duration::from_secs(5) {
                if let Some(mut p) = player.take() {
                    drop(p.stdin.take());
                    let _ = p.kill();
                    let _ = p.wait();
                }
                continue;
            }
        } else {
            quiet_since = Instant::now();
        }
        if player.is_none() && failed.is_none_or(|t| t.elapsed() > Duration::from_secs(30)) {
            player = start_player();
            failed = if player.is_none() { Some(Instant::now()) } else { None };
            due = Instant::now();
        }
        while let Ok((n, s, at)) = ready_rx.try_recv() {
            // an answer to an older request is no longer wanted
            if n != asked {
                continue;
            }
            pending = false;
            gain = 0.0;
            music = s;
            // what we mix now is heard at `due`: run on to that point
            if let Some(m) = &mut music {
                let late = due.saturating_duration_since(at).as_secs_f64();
                let mut skip = (late * RATE as f64) as usize * 2;
                let mut bin = [0.0f32; 512];
                while skip > 0 {
                    let n = skip.min(bin.len());
                    if !m.fill(&mut bin[..n]) {
                        break;
                    }
                    skip -= n;
                }
            }
        }
        let mut out = [0.0f32; BLOCK * 2];
        if let Some(m) = &mut music {
            let more = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.fill(&mut out))).unwrap_or(false);
            if !more {
                music = None;
            }
            for s in out.chunks_mut(2) {
                // slide to a new loudness rather than jump
                // and give way to people talking
                let want = if talkers.is_empty() { want } else { want * 0.35 };
                gain += (want - gain) * 0.0004;
                s[0] *= gain;
                s[1] *= gain;
            }
        }
        for (s, at, l, r) in &mut voices {
            for (o, v) in out.chunks_mut(2).zip(&s[*at..]) {
                o[0] += v * *l;
                o[1] += v * *r;
            }
            *at += BLOCK;
        }
        voices.retain(|v| v.1 < v.0.len());
        for (t, at) in &mut talkers {
            // a short word may be all there is
            if !t.going && at.elapsed() > Duration::from_millis(150) && t.pcm.len() >= 2 {
                t.going = true;
            }
            t.mix(&mut out);
        }
        talkers.retain(|(t, at)| !t.done(at.elapsed()));
        let bytes: Vec<u8> = out.iter().flat_map(|v| {
            // bend loud peaks over instead of cutting them off flat
            let v = if v.abs() > 0.8 { v.signum() * (0.8 + 0.2 * ((v.abs() - 0.8) / 0.2).tanh()) } else { *v };
            ((v * 32000.0) as i16).to_le_bytes()
        }).collect();
        let broken = match player.as_mut().and_then(|p| p.stdin.as_mut()) {
            Some(i) => i.write_all(&bytes).is_err(),
            None => false,
        };
        if broken {
            if let Some(mut p) = player.take() {
                let _ = p.kill();
                let _ = p.wait();
            }
        }
        // keep to the clock, staying about 40 ms ahead of it
        due += Duration::from_millis(20);
        let now = Instant::now();
        if due + Duration::from_millis(500) < now {
            due = now;
        } else if due > now + Duration::from_millis(40) {
            std::thread::sleep(due - now - Duration::from_millis(40));
        }
    }
}
