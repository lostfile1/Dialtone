//! The recording itself: one thread takes pictures, one packs them, one
//! hears, and one writes.

use crate::mkv::{Mkv, RATE};
use dtcast::grab::{Grabber, Shot, What};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, sync_channel, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const FPS: u32 = 25;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sound {
    None,
    /// what the computer plays
    Heard,
    Mic,
}
enum Piece {
    Picture(u64, Vec<u8>),
    Pcm(u64, Vec<u8>),
}
pub struct Job {
    pub stop: Arc<AtomicBool>,
    pub bytes: Arc<AtomicU64>,
    pub since: Instant,
    pub done: std::sync::mpsc::Receiver<Result<Made, String>>,
    /// the pictures are taken, and it is being made smaller
    pub packing: Arc<AtomicBool>,
}
pub struct Made {
    pub file: PathBuf,
    /// what else there is to know about it
    pub note: String,
}

fn hearer(s: Sound) -> Option<Child> {
    let try_it = |c: &mut Command| {
        let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        std::thread::sleep(Duration::from_millis(100));
        matches!(child.try_wait(), Ok(None)).then_some(child)
    };
    if let Ok(p) = std::env::var("DIALTONE_HEAR") {
        return try_it(Command::new("sh").arg("-c").arg(format!("exec {p}")));
    }
    let heard = s == Sound::Heard;
    let mut pw = Command::new("pw-cat");
    pw.args(["-r", "--raw", "--rate=44100", "--channels=2", "--format=s16", "--latency=40ms"]);
    if heard {
        pw.args(["-P", "stream.capture.sink=true"]);
    }
    try_it(Command::new("parec").args(["--raw", "--rate=44100", "--channels=2", "--format=s16le", "--latency-msec=40", "--client-name=Dialtone", "--stream-name=Recording", if heard { "--device=@DEFAULT_MONITOR@" } else { "--device=@DEFAULT_SOURCE@" }]))
        .or_else(|| try_it(pw.arg("-")))
}

/// Even sizes, for that is what most video needs; a window that changed its
/// own is shown as far as it fits.
fn even(s: Shot, w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let p = if x < s.w && y < s.h { s.px[y * s.w + x] } else { 0 };
            out.extend([(p >> 16) as u8, (p >> 8) as u8, p as u8]);
        }
    }
    out
}

pub fn start(what: What, sound: Sound, to: PathBuf) -> Result<Job, String> {
    let mut g = Grabber::new(what)?;
    g.whole = true;
    let first = g.take()?.ok_or("it can't be seen")?;
    let (w, h) = ((first.w & !1).max(2), (first.h & !1).max(2));
    if w > 16_000 || h > 16_000 {
        return Err("it is too large".into());
    }
    let mut ear = if sound == Sound::None { None } else { hearer(sound) };
    let deaf = sound != Sound::None && ear.is_none();
    let f = std::fs::OpenOptions::new().write(true).create_new(true).open(&to).map_err(|e| e.to_string())?;
    let mut out = Mkv::new(f, w as u32, h as u32, ear.is_some()).map_err(|e| e.to_string())?;
    let since = Instant::now();
    let (stop, bytes, packing) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
    let (tx, rx) = channel::<Piece>();
    let (done_tx, done) = channel();
    // the pictures, one waiting at most: a slow computer takes fewer
    let (raw_tx, raw_rx) = sync_channel::<(u64, Vec<u8>)>(1);
    let s = stop.clone();
    std::thread::spawn(move || {
        let mut old: Vec<u32> = vec![];
        let mut last = None;
        let mut next = Instant::now();
        let mut lost = 0;
        while !s.load(Ordering::Relaxed) {
            match g.take() {
                Ok(Some(p)) => {
                    // where nothing moves there is nothing to add
                    if p.px != old {
                        old = p.px.clone();
                        let rgb = even(p, w, h);
                        last = Some(rgb.clone());
                        if raw_tx.send((since.elapsed().as_millis() as u64, rgb)).is_err() {
                            break;
                        }
                    }
                    lost = 0;
                }
                Ok(None) => lost += 1,
                Err(_) => break, // the window was closed
            }
            if lost > FPS * 600 {
                break;
            }
            next += Duration::from_secs(1) / FPS;
            match next.checked_duration_since(Instant::now()) {
                Some(d) => std::thread::sleep(d),
                None => next = Instant::now(),
            }
        }
        s.store(true, Ordering::Relaxed);
        // the last one once more, or the end would be cut off
        if let Some(l) = last {
            let _ = raw_tx.send((since.elapsed().as_millis() as u64, l));
        }
    });
    let ptx = tx.clone();
    std::thread::spawn(move || {
        while let Ok((at, rgb)) = raw_rx.recv() {
            let mut jpg = vec![];
            let mut e = jpeg_encoder::Encoder::new(&mut jpg, 88);
            e.set_sampling_factor(jpeg_encoder::SamplingFactor::F_1_1);
            if e.encode(&rgb, w as u16, h as u16, jpeg_encoder::ColorType::Rgb).is_ok() && ptx.send(Piece::Picture(at, jpg)).is_err() {
                return;
            }
        }
    });
    if let Some(mut o) = ear.as_mut().and_then(|c| c.stdout.take()) {
        let s = stop.clone();
        std::thread::spawn(move || hear(&mut o, since, &s, tx));
    } else {
        drop(tx);
    }
    let (s, b, p) = (stop.clone(), bytes.clone(), packing.clone());
    std::thread::spawn(move || {
        let r = (|| {
            loop {
                let x = rx.recv_timeout(Duration::from_millis(200));
                // someone has to end the one that hears, for it may wait
                // for a sound that never comes
                if s.load(Ordering::Relaxed) {
                    if let Some(c) = &mut ear {
                        let _ = c.kill();
                    }
                }
                let x = match x {
                    Ok(x) => x,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(_) => break,
                };
                let (t, at, d) = match &x { Piece::Picture(a, d) => (1, *a, d), Piece::Pcm(a, d) => (2, *a, d) };
                b.fetch_add(d.len() as u64, Ordering::Relaxed);
                if let Err(e) = out.put(t, at, d) {
                    s.store(true, Ordering::Relaxed);
                    return Err(format!("It stopped: {e}. What there was up to then is in {}.", to.display()));
                }
            }
            out.end().map_err(|e| e.to_string())
        })();
        if let Some(c) = &mut ear {
            let _ = c.kill();
            let _ = c.wait();
        }
        let r = r.map(|_| {
            p.store(true, Ordering::Relaxed);
            let (file, mut note) = smaller(&to);
            if deaf {
                note = format!("{note} There is no sound: no recorder for it was found.").trim().into();
            }
            Made { file, note }
        });
        let _ = done_tx.send(r);
    });
    Ok(Job { stop, bytes, since, done, packing })
}

fn hear(o: &mut impl Read, since: Instant, stop: &AtomicBool, tx: Sender<Piece>) {
    // 40 ms at a time
    let mut buf = vec![0u8; RATE as usize / 25 * 4];
    let mut said: Option<u64> = None;
    let mut n = 0u64;
    while !stop.load(Ordering::Relaxed) && o.read_exact(&mut buf).is_ok() {
        // the first says when it began, the rest follow by their number;
        // unless the sound stood still, and we are far behind
        let now = (since.elapsed().as_millis() as u64).saturating_sub(40);
        let from = *said.get_or_insert(now);
        let mut at = from + n * 40;
        if now > at + 400 {
            (said, n, at) = (Some(now), 0, now);
        }
        n += 1;
        if tx.send(Piece::Pcm(at, buf.clone())).is_err() {
            return;
        }
    }
}

/// As an MP4, which plays anywhere and is a lot smaller, if there is
/// something to make one with.
fn smaller(f: &Path) -> (PathBuf, String) {
    let to = f.with_extension("mp4");
    let tmp = f.with_extension("part.mp4");
    let ok = Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-i"]).arg(f)
        .args(["-vf", "fps=25", "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart"]).arg(&tmp)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    match ok {
        Ok(s) if s.success() && tmp.metadata().is_ok_and(|m| m.len() > 0) && !to.exists() && std::fs::rename(&tmp, &to).is_ok() => {
            let _ = std::fs::remove_file(f);
            (to, String::new())
        }
        Ok(_) => {
            let _ = std::fs::remove_file(&tmp);
            (f.into(), "It could not be made smaller.".into())
        }
        Err(_) => (f.into(), "With ffmpeg installed it would be a much smaller MP4.".into()),
    }
}
