//! Talking out loud to those near you, and whom you'd rather not hear.
//! The microphone is off until V is pressed, and off again whenever you
//! leave a world.

use super::*;
use dtsound::Mic;
use proto::voice::{unpack, Coder, VOICE_REACH};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Voice {
    mic: Option<Mic>,
    coder: Coder,
    /// V went down, and is being held to talk
    down: Option<Instant>,
    /// V was pressed to turn it off, and isn't let go yet
    let_go: bool,
    /// keycode of V, to see when it is let go
    code: Option<u8>,
    /// who said something, and when
    said: HashMap<u32, Instant>,
    /// keys and names of those we ignore
    ignored: BTreeMap<String, String>,
    deaf: bool,
}

fn path() -> PathBuf {
    config_dir().join("ignored")
}

impl Voice {
    pub fn new(keys: &dtui::Keymap) -> Voice {
        let ignored = std::fs::read_to_string(path()).unwrap_or_default().lines().filter_map(|l| l.split_once('\t')).map(|(k, n)| (k.to_string(), n.to_string())).collect();
        Voice { code: keys.keycode_for('v' as u32), ignored, deaf: dtui::setting("voices").as_deref() == Some("off"), ..Default::default() }
    }
    pub fn on(&self) -> bool {
        self.mic.is_some()
    }
    pub fn ignores(&self, key: &str) -> bool {
        self.ignored.contains_key(key)
    }
}

impl App {
    fn mic(&mut self, on: bool) {
        if on == self.voice.on() {
            return;
        }
        if on {
            self.voice.mic = Mic::start();
            self.voice.coder = Coder::default();
            if !self.voice.on() {
                self.voice.down = None;
                self.say(pal::HOT, "No microphone could be used. It needs parec (pulseaudio-utils), pw-cat or arecord (alsa-utils), and a microphone.".into());
                return;
            }
            self.say(pal::HOT, "Your microphone is ON: people near you hear you. V turns it off. Headphones keep others from hearing themselves.".into());
        } else {
            self.voice.mic = None;
            self.voice.down = None;
            self.say(pal::TITLE, "Your microphone is off.".into());
        }
        self.name_window();
    }
    /// The title says so too, so that it can be seen on the panel when the
    /// window is hidden.
    pub fn name_window(&self) {
        if let Screen::World(s) = &self.screen {
            self.ui.set_title(self.win, &format!("{}{} - Dialtone", if self.voice.on() { "MIC ON - " } else { "" }, s.name));
        }
    }
    /// V: a tap turns it on or off; held down, it is on until let go.
    pub fn voice_key(&mut self) {
        // while held, the key repeats
        if self.voice.down.is_some() || self.voice.let_go {
            return;
        }
        if self.voice.on() {
            self.voice.let_go = true;
            return self.mic(false);
        }
        self.voice.down = Some(Instant::now());
        self.mic(true);
    }
    /// Leaving a world, or being cut off from it.
    pub fn voice_moved_on(&mut self) {
        self.voice.mic = None;
        self.voice.down = None;
        self.voice.said.clear();
    }
    /// After arriving in one: tell it whether we care to hear others.
    pub fn voice_arrived(&mut self) {
        if self.voice.deaf {
            self.send(C2S::Listen { on: false });
        }
    }
    pub fn voice_settings(&mut self) {
        let deaf = dtui::setting("voices").as_deref() == Some("off");
        if deaf != self.voice.deaf {
            self.voice.deaf = deaf;
            self.send(C2S::Listen { on: !deaf });
        }
    }

    pub fn pump_voice(&mut self) -> bool {
        let n = self.voice.said.len();
        self.voice.said.retain(|_, t| t.elapsed() < Duration::from_millis(400));
        let mut changed = n != self.voice.said.len();
        if self.voice.down.is_some() || self.voice.let_go {
            let held = self.voice.code.is_some_and(|c| self.ui.conn.query_keymap().ok().and_then(|q| q.reply().ok()).is_some_and(|r| r.keys[c as usize / 8] >> (c % 8) & 1 == 1));
            if !held {
                self.voice.let_go = false;
                if self.voice.down.take().is_some_and(|d| d.elapsed() > Duration::from_millis(400)) {
                    self.mic(false);
                }
            }
        }
        let mut out = vec![];
        let mut broke = false;
        if let Some(m) = &self.voice.mic {
            loop {
                match m.heard.try_recv() {
                    Ok(p) => out.push(self.voice.coder.pack(&p)),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(_) => {
                        broke = true;
                        break;
                    }
                }
            }
        }
        if broke {
            self.mic(false);
            self.say(pal::HOT, "The microphone stopped working.".into());
        }
        if !out.is_empty() {
            if let Screen::World(s) = &self.screen {
                changed |= self.voice.said.insert(s.you, Instant::now()).is_none();
            }
            for data in out {
                self.send(C2S::Voice { data });
            }
        }
        changed
    }

    pub fn voice_msg(&mut self, id: u32, data: &str) {
        let Screen::World(s) = &self.screen else { return };
        let (Some(p), Some(me)) = (s.players.get(&id), s.players.get(&s.you)) else { return };
        if self.voice.deaf || self.voice.ignores(&p.key) {
            return;
        }
        let (dx, dy) = ((p.x - me.x) as f32, (p.y - me.y) as f32);
        // full up close, fading to nothing where it can't be heard any more
        let far = (dx * dx + dy * dy).sqrt();
        let gain = (1.15 - far / (VOICE_REACH as f32 + 1.0)).clamp(0.0, 1.0);
        let Some(pcm) = unpack(data) else { return };
        self.voice.said.insert(id, Instant::now());
        self.sound.talk(id, pcm, gain, (dx / 12.0).clamp(-0.7, 0.7));
    }
    pub fn talking(&self, id: u32) -> bool {
        self.voice.said.contains_key(&id)
    }

    /// Little arcs beside the head of someone who is talking, and a plain
    /// sign while our own microphone is on.
    pub fn draw_talk(&self, x: i32, y: i32) {
        for k in 0..2 + (self.frame % 2) as i32 {
            let (r, h) = (k * 5, 6 + k * 5);
            self.ui.fill(self.buf, pal::WHITE, x + 25 + r, y + 10 - h / 2, 2, h);
            self.ui.fill(self.buf, pal::DARK, x + 27 + r, y + 10 - h / 2, 1, h);
        }
    }
    pub fn draw_mic(&self) {
        if !self.voice.on() {
            return;
        }
        let (ui, b) = (&self.ui, self.buf);
        let t = if self.voice.down.is_some() { "MIC ON" } else { "MIC ON - V: off" };
        let w = ui.text_w(t) + 30;
        let x = self.w - w - 6;
        ui.bevel(b, x, 5, w, ui.ch as i32 + 8, true, pal::HOT);
        let live = matches!(&self.screen, Screen::World(s) if self.talking(s.you));
        ui.fill(b, if live { pal::WHITE } else { pal::DARK }, x + 9, 12, 8, 8);
        ui.text(b, x + 23, 9, pal::WHITE, pal::HOT, t);
    }

    // ---- ignoring ----
    pub fn ignore(&mut self, key: &str, name: &str) {
        let i = &mut self.voice.ignored;
        let on = i.remove(key).is_none();
        if on {
            i.insert(key.into(), name.into());
        }
        let text: String = i.iter().map(|(k, n)| format!("{k}\t{n}\n")).collect();
        let _ = dtnet::write_file(&path(), &text);
        self.say(pal::TITLE, if on { format!("You won't see or hear {name} any more, in any world. /ignore again undoes it.") } else { format!("You can see and hear {name} again.") });
    }
    /// `/ignore NAME`, or with no name the list.
    pub fn ignore_command(&mut self, who: &str) {
        let p = who.trim().to_lowercase();
        if p.is_empty() {
            let l: Vec<&str> = self.voice.ignored.values().map(String::as_str).collect();
            let t = if l.is_empty() { "You ignore nobody. /ignore NAME does.".to_string() } else { format!("Ignored: {}", l.join(", ")) };
            return self.say(pal::TITLE, t);
        }
        let mut hits: Vec<(String, String)> = match &self.screen {
            Screen::World(s) => s.players.values().filter(|o| o.id != s.you && o.name.to_lowercase().starts_with(&p)).map(|o| (o.key.clone(), o.name.clone())).collect(),
            Screen::Menu => vec![],
        };
        hits.extend(self.voice.ignored.iter().filter(|(_, n)| n.to_lowercase().starts_with(&p)).map(|(k, n)| (k.clone(), n.clone())));
        hits.sort();
        hits.dedup_by(|a, b| a.0 == b.0);
        match &hits[..] {
            [(k, n)] => self.ignore(&k.clone(), &n.clone()),
            [] => self.say(pal::HOT, format!("Nobody in this room is called {who}.")),
            _ => self.say(pal::HOT, "More than one person matches; add the #key part.".into()),
        }
    }
}
