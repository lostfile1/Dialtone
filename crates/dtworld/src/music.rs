//! What you hear: footsteps, doors, and the room's jukebox.

use super::*;
use dtsound::{Engine, Fx, Music};
use proto::jukebox::{self, Playing, Track, TUNES};
use std::collections::HashSet;
use std::path::Path;

pub struct Sound {
    engine: Option<Engine>,
    fx: bool,
    /// 0 to 10
    pub vol: i32,
    /// what the room is listening to, and when it began by our clock
    now: Option<(Playing, Instant)>,
    queue: Vec<(Track, String)>,
    tracks: Vec<Track>,
    /// the song our own engine is busy with
    on: Option<String>,
    /// a song arriving: id, size, what we have
    part: Option<(String, u64, Vec<u8>)>,
    asked: HashSet<String>,
    /// songs that turned out not to play
    bad: HashSet<String>,
    gain: f32,
}

const CACHE_MAX: u64 = 400 << 20;

fn song_dir() -> PathBuf {
    dtnet::home().join(".cache/dialtone/music")
}

fn song_path(id: &str) -> Option<PathBuf> {
    (id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())).then(|| song_dir().join(id))
}

/// Keep a song for next time, letting the oldest go when there are many.
fn keep(id: &str, data: &[u8]) {
    let Some(p) = song_path(id) else { return };
    let _ = std::fs::create_dir_all(song_dir());
    let _ = std::fs::write(&p, data);
    let mut all: Vec<_> = std::fs::read_dir(song_dir()).into_iter().flatten().flatten().filter_map(|e| { let m = e.metadata().ok()?; Some((m.modified().ok()?, m.len(), e.path())) }).collect();
    all.sort();
    let mut total: u64 = all.iter().map(|a| a.1).sum();
    for (_, n, old) in all {
        if total <= CACHE_MAX || old == p {
            break;
        }
        let _ = std::fs::remove_file(old);
        total -= n;
    }
}

pub fn clock(ms: u32) -> String {
    format!("{}:{:02}", ms / 60_000, ms / 1000 % 60)
}

impl Sound {
    /// Someone nearby said something.
    pub fn talk(&mut self, who: u32, pcm: Vec<i16>, gain: f32, pan: f32) {
        self.engine().voice(who, pcm, gain, pan);
    }
    pub fn new() -> Sound {
        let mut s = Sound { engine: None, fx: true, vol: 6, now: None, queue: vec![], tracks: vec![], on: None, part: None, asked: HashSet::new(), bad: HashSet::new(), gain: -1.0 };
        s.settings();
        s
    }
    pub fn settings(&mut self) {
        self.fx = dtui::setting("fx").as_deref() != Some("off");
        self.vol = dtui::setting("music").and_then(|v| v.parse().ok()).unwrap_or(6).clamp(0, 10);
    }
    fn engine(&mut self) -> &Engine {
        self.engine.get_or_insert_with(Engine::new)
    }
    pub fn playing(&self) -> bool {
        self.now.is_some()
    }
    /// A new world: nothing we asked the last one for will come.
    pub fn moved_on(&mut self) {
        self.now = None;
        self.queue.clear();
        self.tracks.clear();
        self.asked.clear();
        self.part = None;
        self.hush();
    }
    fn hush(&mut self) {
        if self.on.take().is_some() {
            if let Some(e) = &self.engine {
                e.stop();
            }
        }
    }
}

impl App {
    /// A sound at a place in the room, quieter and to one side when it is
    /// away from us.
    pub fn sound_at(&mut self, f: Fx, x: i32, y: i32, loud: f32) {
        if !self.sound.fx {
            return;
        }
        let (dx, dy) = match &self.screen {
            Screen::World(s) => s.players.get(&s.you).map_or((0, 0), |p| (x - p.x, y - p.y)),
            Screen::Menu => (0, 0),
        };
        let far = ((dx * dx + dy * dy) as f32).sqrt();
        let g = loud * (1.0 - far / 13.0).max(0.0);
        if g > 0.01 {
            self.sound.engine().fx(f, g, (dx as f32 / 11.0).clamp(-0.8, 0.8));
        }
    }

    pub fn sound_here(&mut self, f: Fx, loud: f32) {
        if self.sound.fx {
            self.sound.engine().fx(f, loud, 0.0);
        }
    }

    /// Someone took a step. Every second one sounds, as two feet do.
    pub fn footstep(&mut self, x: i32, y: i32, mine: bool) {
        if (x + y) % 2 != 0 {
            return;
        }
        let Screen::World(s) = &self.screen else { return };
        let Some(t) = s.tiles.get((y * s.w + x).max(0) as usize) else { return };
        let on_rug = s.furniture.iter().any(|f| self.flat(f) && self.furnish.def(&f.kind).is_some_and(|d| d.covers((f.x, f.y), x, y)));
        let f = match *t {
            _ if on_rug => Fx::StepSoft,
            T_FLOOR | T_PATH => Fx::StepHard,
            T_SAND => Fx::StepSand,
            _ => Fx::StepSoft,
        };
        self.sound_at(f, x, y, if mine { 0.28 } else { 0.2 });
    }

    /// The jukebox's floor tile, if this room has one.
    pub fn jukebox(&self) -> Option<(i32, i32)> {
        let Screen::World(s) = &self.screen else { return None };
        s.furniture.iter().find(|f| f.kind == "jukebox").map(|f| (f.x, f.y))
    }

    pub fn music_msg(&mut self, m: S2C) {
        match m {
            S2C::Tracks { tracks } => {
                self.sound.tracks = tracks.into_iter().map(|mut t| { t.name = clean_text(&t.name, 60); t.by = clean_text(&t.by, 30); t }).collect();
                self.sound.tracks.sort_by_key(|t| t.name.to_lowercase());
            }
            S2C::Music { now, queue } => {
                self.sound.queue = queue;
                let before = self.sound.now.take();
                self.sound.now = now.map(|p| {
                    let since = Instant::now().checked_sub(Duration::from_millis(p.at_ms as u64)).unwrap_or_else(Instant::now);
                    // the same song still going: keep our own clock unless
                    // it has really drifted, so the music doesn't stumble
                    match &before {
                        Some((o, s)) if o.track.id == p.track.id && s.max(&since).duration_since(*s.min(&since)) < Duration::from_millis(600) => (p, *s),
                        _ => {
                            self.sound.on = None;
                            (p, since)
                        }
                    }
                });
                match &self.sound.now {
                    None => {
                        // `on` may have been forgotten above, so stop outright
                        self.sound.on = None;
                        if let Some(e) = &self.sound.engine {
                            e.stop();
                        }
                    }
                    Some((p, _)) => {
                        let new = before.is_none_or(|(o, _)| o.track.id != p.track.id);
                        if new {
                            let line = format!("Jukebox: {}, chosen by {}.", clean_text(&p.track.name, 60), clean_text(&p.by, 30));
                            self.log.push((pal::SHADE, line));
                        }
                    }
                }
                self.tune_in();
            }
            S2C::TrackChunk { track, size, data, last } => {
                if size > FILE_MAX {
                    return;
                }
                let part = match &mut self.sound.part {
                    Some(p) if p.0 == track => p,
                    p => p.insert((track.clone(), size, vec![])),
                };
                part.2.extend(unhex(&data).unwrap_or_default());
                let too_much = part.2.len() as u64 > size;
                if !last && !too_much {
                    return;
                }
                let Some((id, _, data)) = self.sound.part.take() else { return };
                // it must be the very file its name promises
                if !too_much && sha256_hex(&data) == id {
                    keep(&id, &data);
                    self.tune_in();
                } else {
                    self.sound.bad.insert(id);
                }
            }
            _ => {}
        }
    }

    /// Make what we play match what the room is playing, fetching the song
    /// (and the one after it) if we don't have it.
    pub fn tune_in(&mut self) {
        if self.sound.vol == 0 {
            return self.sound.hush();
        }
        let next = self.sound.queue.first().map(|q| q.0.id.clone());
        let Some((p, since)) = self.sound.now.clone() else { return };
        let id = p.track.id;
        if self.sound.on.as_ref() != Some(&id) && !self.sound.bad.contains(&id) {
            if jukebox::builtin(&id).is_some() {
                self.sound.engine().play(Music::Tune(id.clone()), since);
                self.sound.on = Some(id.clone());
            } else if let Some(data) = song_path(&id).and_then(|p| std::fs::read(p).ok()) {
                self.sound.engine().play(Music::File(data.into()), since);
                self.sound.on = Some(id.clone());
            } else {
                // silence rather than the song before, while it comes
                if let Some(e) = &self.sound.engine {
                    e.stop();
                }
            }
            self.sound.gain = -1.0;
            self.mind_volume();
        }
        for want in [Some(id), next].into_iter().flatten() {
            let have = song_path(&want).is_none_or(|p| p.exists());
            if !have && self.sound.asked.insert(want.clone()) {
                self.send(C2S::GetTrack { track: want });
            }
        }
    }

    /// The jukebox is louder the nearer you stand.
    pub fn mind_volume(&mut self) {
        if self.sound.on.is_none() {
            return;
        }
        let Some((jx, jy)) = self.jukebox() else { return };
        let Screen::World(s) = &self.screen else { return };
        let Some(p) = s.players.get(&s.you) else { return };
        let far = (((p.x - jx).pow(2) + (p.y - jy).pow(2)) as f32).sqrt();
        let g = self.sound.vol as f32 / 10.0 * (1.15 - far / 16.0).clamp(0.3, 1.0);
        if (g - self.sound.gain).abs() > 0.01 {
            self.sound.gain = g;
            self.sound.engine().gain(g);
        }
    }

    pub fn set_volume(&mut self, v: i32) {
        self.sound.vol = v.clamp(0, 10);
        dtui::set_setting("music", &self.sound.vol.to_string());
        self.tune_in();
        self.mind_volume();
    }

    // ---- the jukebox's window ----
    pub fn open_jukebox(&mut self) {
        if self.jukebox().is_none() {
            return self.say(pal::TITLE, "There is no jukebox in this room. It is in the furniture list.".into());
        }
        self.tried(tour::PLAY);
        self.overlay = Overlay::Jukebox(0);
        self.send(C2S::Tracks);
    }

    fn songs(&self) -> Vec<Track> {
        TUNES.iter().filter_map(|t| jukebox::builtin(t.0)).chain(self.sound.tracks.iter().cloned()).collect()
    }

    pub fn jukebox_list(&self, sel: usize) -> List {
        let playing = self.sound.now.as_ref().map(|(p, since)| (p.track.clone(), (since.elapsed().as_millis() as u32).min(p.track.len_ms)));
        let title = match &playing {
            Some((t, at)) => format!("Jukebox: {}  {} of {}", clean_text(&t.name, 34), clock(*at), clock(t.len_ms)),
            None => "Jukebox".into(),
        };
        let rows: Vec<Row> = self
            .songs()
            .into_iter()
            .map(|t| {
                let turn = self.sound.queue.iter().position(|q| q.0.id == t.id);
                let state = if playing.as_ref().is_some_and(|p| p.0.id == t.id) { "playing  ".to_string() } else if let Some(i) = turn { format!("no. {} to come  ", i + 1) } else { String::new() };
                let by = if t.by.is_empty() { String::new() } else { format!("  ({})", t.by.split('#').next().unwrap_or("")) };
                Row { left: format!("{}{by}", t.name), right: format!("{state}{}", clock(t.len_ms)), icon: Icon::None }
            })
            .collect();
        const VOL: [&str; 11] = [
            "Your volume: off   + and - change it", "Your volume: 1   + and - change it", "Your volume: 2   + and - change it", "Your volume: 3   + and - change it", "Your volume: 4   + and - change it", "Your volume: 5   + and - change it",
            "Your volume: 6   + and - change it", "Your volume: 7   + and - change it", "Your volume: 8   + and - change it", "Your volume: 9   + and - change it", "Your volume: 10   + and - change it",
        ];
        let sel = sel.min(rows.len().saturating_sub(1));
        List { title, rows, sel, empty: "", foot: vec!["Enter: play, or wait its turn   S: skip   Esc: close", "A: add a song from your computer   X: remove a song", VOL[self.sound.vol as usize]] }
    }

    pub fn jukebox_char(&mut self, c: char, sel: usize) {
        match c {
            's' => self.send(C2S::Skip),
            '+' | '=' => self.set_volume(self.sound.vol + 1),
            '-' | '_' => self.set_volume(self.sound.vol - 1),
            'x' => {
                if let Some(t) = self.songs().get(sel) {
                    let track = t.id.clone();
                    self.send(C2S::RemoveTrack { track });
                }
            }
            'a' => {
                self.open_bag();
                self.bag.note = "  - J puts a song in the jukebox".into();
            }
            _ => {}
        }
    }

    pub fn jukebox_choose(&mut self, sel: usize) {
        if let Some(t) = self.songs().get(sel) {
            let track = t.id.clone();
            self.send(C2S::Queue { track });
        }
    }

    /// Bring a song of our own into this world's jukeboxes.
    pub fn add_song(&mut self, path: &Path) {
        if matches!(self.screen, Screen::Menu) {
            return self.say(pal::HOT, "Visit a world first.".into());
        }
        if self.dropping.is_some() {
            return self.say(pal::HOT, "Still sending the last file.".into());
        }
        let (file, data) = match files::load(path) {
            Ok(x) => x,
            Err(e) => return self.say(pal::HOT, e),
        };
        let len_ms = match dtsound::probe(data.clone().into()) {
            Ok(ms) if (1000..=jukebox::LEN_MAX).contains(&ms) => ms,
            Ok(_) => return self.say(pal::HOT, "Songs must be between a second and 20 minutes long.".into()),
            Err(e) => return self.say(pal::HOT, format!("{file} can't be played: {e}.")),
        };
        let name = file.rsplit_once('.').map_or(file.as_str(), |f| f.0).replace('_', " ");
        self.send(C2S::AddTrack { name: name.clone(), size: data.len() as u64, len_ms });
        self.say(pal::TITLE, format!("Sending {name} ({}) to this world...", clock(len_ms)));
        self.dropping = Some(files::Dropping::new(name, data));
    }

    /// Little notes rising from a jukebox that is playing.
    pub fn draw_notes(&self, x: i32, y: i32) {
        if !self.sound.playing() {
            return;
        }
        for k in 0..2 {
            let t = ((self.frame + k * 5) % 10) as i32;
            let (nx, ny) = (x + 6 + k as i32 * 14 + (t % 4) - 1, y - 4 - t * 3);
            let c = [pal::HOT, pal::ACCENT][k as usize];
            self.ui.fill(self.buf, c, nx, ny, 4, 3);
            self.ui.fill(self.buf, c, nx + 3, ny - 6, 1, 7);
            self.ui.fill(self.buf, c, nx + 3, ny - 6, 3, 2);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn tune_lengths_agree() {
        for t in super::TUNES {
            let real = dtsound::tune_ms(t.0).expect(t.0);
            assert!(real.abs_diff(t.2) <= 1, "{} is really {real}", t.0);
        }
    }
}
