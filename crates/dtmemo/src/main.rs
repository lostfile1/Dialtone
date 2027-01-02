//! dtmemo - record the microphone into a file, and list what was recorded.

use dtui::{pal, Key, Res, Ui};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const W: i32 = 440;
const H: i32 = 340;
const ROWS: usize = 7;

fn folder() -> PathBuf {
    dtui::home().join("Music").join("Recordings")
}
/// What listens to the microphone: 44100 Hz, two channels, 16 bits, on its output.
fn hearer() -> Option<Child> {
    let try_it = |c: &mut Command| {
        let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        std::thread::sleep(Duration::from_millis(120));
        matches!(child.try_wait(), Ok(None)).then_some(child)
    };
    if let Ok(p) = std::env::var("DIALTONE_HEAR") {
        return try_it(Command::new("sh").arg("-c").arg(format!("exec {p}")));
    }
    try_it(Command::new("parec").args(["--raw", "--rate=44100", "--channels=2", "--format=s16le", "--client-name=Dialtone", "--stream-name=Sound recorder"]))
        .or_else(|| try_it(Command::new("pw-cat").args(["-r", "--raw", "--rate=44100", "--channels=2", "--format=s16", "-"])))
        .or_else(|| try_it(Command::new("arecord").args(["-q", "-t", "raw", "-f", "S16_LE", "-r", "44100", "-c", "2"])))
}
/// The 44 bytes before the sound of a WAV file with so many bytes of it.
fn head(bytes: u32) -> Vec<u8> {
    let mut h = b"RIFF".to_vec();
    h.extend((36 + bytes).to_le_bytes());
    h.extend(b"WAVEfmt ");
    for n in [16u32, 1 | 2 << 16, 44_100, 44_100 * 4, 4 | 16 << 16] {
        h.extend(n.to_le_bytes());
    }
    h.extend(b"data");
    h.extend(bytes.to_le_bytes());
    h
}
struct Take {
    child: Child,
    file: PathBuf,
    since: Instant,
    /// how loud it is just now, out of 1000, and bytes written
    loud: Arc<AtomicU32>,
    wrote: Arc<AtomicU32>,
    done: Option<std::thread::JoinHandle<()>>,
}
fn begin() -> Result<Take, String> {
    let dir = folder();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{} can't be made: {e}", dir.display()))?;
    let (y, mo, d, h, mi, s, _) = dtui::local(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()));
    let file = dir.join(format!("Recording {y}-{mo:02}-{d:02} {h:02}.{mi:02}.{s:02}.wav"));
    let mut child = hearer().ok_or("No microphone could be listened to: it takes PulseAudio, PipeWire or ALSA (parec, pw-cat or arecord).")?;
    let mut out = child.stdout.take().ok_or("The microphone gave nothing.")?;
    let mut f = File::create(&file).map_err(|e| format!("The file can't be written: {e}"))?;
    f.write_all(&head(0)).map_err(|e| e.to_string())?;
    let (loud, wrote) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
    let (l2, w2) = (loud.clone(), wrote.clone());
    let done = std::thread::spawn(move || {
        let mut b = [0u8; 8192];
        let mut n = 0u32;
        // at most what a WAV file can say it holds
        while let Ok(k) = out.read(&mut b) {
            if k == 0 || n > u32::MAX - 100_000 || f.write_all(&b[..k]).is_err() {
                break;
            }
            n += k as u32;
            let peak = b[..k].chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() as u32).max().unwrap_or(0);
            l2.store(peak * 1000 / 32768, Ordering::Relaxed);
            w2.store(n, Ordering::Relaxed);
        }
        // whole frames only, and the length where a player looks for it
        let n = n - n % 4;
        let _ = f.set_len(44 + n as u64);
        let _ = f.seek(SeekFrom::Start(0)).and_then(|_| f.write_all(&head(n)));
    });
    Ok(Take { child, file, since: Instant::now(), loud, wrote, done: Some(done) })
}
impl Take {
    fn end(mut self) -> PathBuf {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(d) = self.done.take() {
            let _ = d.join();
        }
        self.file.clone()
    }
}
/// What was recorded, the newest first: the file and how long it is.
fn list() -> Vec<(PathBuf, u64)> {
    let mut v: Vec<(PathBuf, u64)> = std::fs::read_dir(folder()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "wav")).filter_map(|p| Some((std::fs::metadata(&p).ok()?.len().saturating_sub(44) / (44_100 * 4), p))).map(|(s, p)| (p, s)).collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.truncate(200);
    v
}
fn name(p: &Path) -> String {
    p.file_stem().map_or(String::new(), |n| n.to_string_lossy().into_owned())
}

fn main() -> Res<()> {
    let ui = Ui::new()?;
    dtui::add_own_dir_to_path();
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS;
    let win = ui.window(0, 0, W as u16, H as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Sound Recorder");
    ui.one_size(win, W, H);
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, W as u16, H as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    let (mut take, mut all, mut sel, mut top, mut note) = (None::<Take>, list(), 0usize, 0usize, String::new());
    let (mut dirty, mut drawn) = (true, Instant::now());
    let open = |p: &Path| dtui::spawn(&format!("dtopen '{}'", p.display().to_string().replace('\'', "'\\''")));
    loop {
        while let Some(ev) = ui.conn.poll_for_event()? {
            let mut flip = false;
            match ev {
                Event::KeyPress(e) => match keys.lookup(e.detail, e.state.into()) {
                    Key::Escape if take.is_none() => return Ok(()),
                    Key::Char(' ' | 'r' | 'R') => flip = true,
                    Key::Up => sel = sel.saturating_sub(1),
                    Key::Down => sel = (sel + 1).min(all.len().saturating_sub(1)),
                    Key::Enter => if let Some(f) = all.get(sel) { open(&f.0) },
                    _ => {}
                },
                Event::ButtonPress(e) if e.detail == 1 => {
                    let (x, y) = (e.event_x as i32, e.event_y as i32);
                    if (14..40).contains(&y) && (16..136).contains(&x) {
                        flip = true;
                    } else if (H - 38..H - 12).contains(&y) && (16..116).contains(&x) {
                        if let Some(f) = all.get(sel) { open(&f.0) }
                    } else if (H - 38..H - 12).contains(&y) && (124..264).contains(&x) {
                        dtui::spawn(&format!("dtfiles '{}'", folder().display().to_string().replace('\'', "'\\''")));
                    } else if y >= 96 && ((y - 96) / 24) < ROWS as i32 {
                        sel = (top + ((y - 96) / 24) as usize).min(all.len().saturating_sub(1));
                    }
                }
                Event::ButtonPress(e) if e.detail == 4 => sel = sel.saturating_sub(1),
                Event::ButtonPress(e) if e.detail == 5 => sel = (sel + 1).min(all.len().saturating_sub(1)),
                Event::Expose(_) => {}
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => {
                    if let Some(t) = take.take() {
                        t.end();
                    }
                    return Ok(());
                }
                _ => continue,
            }
            if flip {
                match take.take() {
                    Some(t) => {
                        let f = t.end();
                        note = format!("Kept as {}.", name(&f));
                        (all, sel) = (list(), 0);
                    }
                    None => match begin() {
                        Ok(t) => (take, note) = (Some(t), String::new()),
                        Err(e) => note = e,
                    },
                }
            }
            dirty = true;
        }
        // the microphone went away
        if take.as_mut().is_some_and(|t| !matches!(t.child.try_wait(), Ok(None))) {
            if let Some(t) = take.take() {
                t.end();
            }
            (note, all, dirty) = ("The microphone stopped; what there was is kept.".into(), list(), true);
        }
        top = top.min(sel).max((sel + 1).saturating_sub(ROWS));
        if take.is_some() && drawn.elapsed() > Duration::from_millis(100) {
            dirty = true;
        }
        if dirty {
            let (b, ch, cw) = (buf, ui.ch as i32, ui.cw as i32);
            ui.fill(b, pal::FACE, 0, 0, W, H);
            ui.button(b, 16, 14, 120, 26, if take.is_some() { "Stop" } else { "Record" }, take.is_some());
            if let Some(t) = &take {
                let s = t.since.elapsed().as_secs();
                ui.fill(b, pal::HOT, 150, 21, 12, 12);
                ui.text(b, 170, 14 + (26 - ch) / 2, pal::BLACK, pal::FACE, &format!("{}:{:02}", s / 60, s % 60));
                ui.bevel(b, 230, 20, W - 246, 14, false, pal::PAPER);
                let loud = t.loud.load(Ordering::Relaxed).min(1000) as i32;
                ui.fill(b, if loud > 900 { pal::HOT } else { ui.theme.title }, 232, 22, (W - 250) * loud / 1000, 10);
                if s > 2 && t.wrote.load(Ordering::Relaxed) == 0 {
                    note = "Nothing comes from the microphone yet. Is one plugged in and not muted?".into();
                }
            }
            for (i, l) in dtui::wrap(&note, ((W - 32) / cw) as usize).iter().take(2).enumerate() {
                ui.text(b, 16, 48 + i as i32 * (ch + 2), pal::SHADE, pal::FACE, l);
            }
            ui.bevel(b, 14, 93, W - 28, ROWS as i32 * 24 + 6, false, pal::PAPER);
            for (row, (p, secs)) in all.iter().enumerate().skip(top).take(ROWS) {
                let y = 96 + (row - top) as i32 * 24;
                let (fg, bg) = if row == sel { (pal::WHITE, ui.theme.title) } else { (pal::BLACK, pal::PAPER) };
                ui.fill(b, bg, 16, y, W - 32, 24);
                let len = format!("{}:{:02}", secs / 60, secs % 60);
                ui.text(b, 24, y + (24 - ch) / 2, fg, bg, &Ui::cut(&name(p), ((W - 120) / cw) as usize));
                ui.text(b, W - 24 - ui.text_w(&len), y + (24 - ch) / 2, fg, bg, &len);
            }
            if all.is_empty() {
                ui.text(b, 24, 102, pal::SHADE, pal::PAPER, "Nothing yet. Space begins and ends.");
            }
            ui.button(b, 16, H - 38, 100, 26, "Play", false);
            ui.button(b, 124, H - 38, 140, 26, "Show in Files", false);
            ui.conn.copy_area(b, win, ui.gc, 0, 0, 0, 0, W as u16, H as u16)?;
            ui.flush();
            (dirty, drawn) = (false, Instant::now());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_wav_says_what_it_holds() {
        let h = head(8);
        assert_eq!(h.len(), 44);
        assert_eq!((&h[..4], &h[8..16], &h[36..40]), (&b"RIFF"[..], &b"WAVEfmt "[..], &b"data"[..]));
        assert_eq!((u32::from_le_bytes([h[4], h[5], h[6], h[7]]), u32::from_le_bytes([h[40], h[41], h[42], h[43]])), (44, 8));
        // one, two channels, 44100 a second, four bytes a frame, sixteen bits
        assert_eq!(&h[20..36], &[1, 0, 2, 0, 0x44, 0xac, 0, 0, 0x10, 0xb1, 2, 0, 4, 0, 16, 0]);
    }
}
