//! How loud it is, by way of whichever sound system there is: PulseAudio
//! or PipeWire through `pactl`, PipeWire through `wpctl`, or ALSA through
//! `amixer`. They are asked in a thread of their own.

use std::io::BufRead;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Sound {
    /// out of a hundred; more if another program made it so
    pub loud: i32,
    pub mute: bool,
    pub mic: Option<(i32, bool)>,
    /// where it can come out: what it is called there, and here
    pub outs: Vec<(String, String)>,
    pub out: usize,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Ask {
    Step(i32),
    Set(i32),
    Mute,
    MicSet(i32),
    MicMute,
    Out(String),
    Look,
}

#[derive(Clone, Copy)]
enum Way {
    Pactl,
    Wpctl,
    Amixer,
}

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).env("LC_ALL", "C").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// The first number with a percent sign behind it.
fn percent(t: &str) -> Option<i32> {
    t.split(|c: char| c.is_whitespace() || "[]/,".contains(c)).find_map(|w| w.strip_suffix('%')?.parse().ok())
}

/// What `pactl list sinks` or `sources` tells: name, words, how loud, mute.
fn listed(t: &str) -> Vec<(String, String, i32, bool)> {
    let mut v: Vec<(String, String, i32, bool)> = vec![];
    for l in t.lines() {
        // only the first level of each belongs to the thing itself
        let Some(l) = l.strip_prefix('\t').filter(|l| !l.starts_with(['\t', ' '])) else { continue };
        if let Some(n) = l.strip_prefix("Name: ") {
            v.push((n.into(), n.into(), 0, false));
        }
        let Some(x) = v.last_mut() else { continue };
        if let Some(d) = l.strip_prefix("Description: ") {
            x.1 = d.into();
        } else if let Some(n) = l.strip_prefix("Volume: ") {
            x.2 = percent(n).unwrap_or(0);
        } else if let Some(m) = l.strip_prefix("Mute: ") {
            x.3 = m.trim() == "yes";
        }
    }
    v
}
/// `Volume: 0.45 [MUTED]`
fn wpctl(t: &str) -> Option<(i32, bool)> {
    let n: f32 = t.split_whitespace().nth(1)?.parse().ok()?;
    Some(((n * 100.0).round() as i32, t.contains("MUTED")))
}
fn amixer(t: &str) -> Option<(i32, bool)> {
    let l = t.lines().rfind(|l| l.contains('%'))?;
    Some((percent(l)?, l.contains("[off]")))
}

fn look(way: Way) -> Option<Sound> {
    match way {
        Way::Pactl => {
            let info = run("pactl", &["info"])?;
            let main = |k: &str| info.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string()).unwrap_or_default();
            let (sink, source) = (main("Default Sink: "), main("Default Source: "));
            let outs = listed(&run("pactl", &["list", "sinks"])?);
            let i = outs.iter().position(|o| o.0 == sink).or((!outs.is_empty()).then_some(0))?;
            // what only repeats an output is no microphone
            let mic = if source.ends_with(".monitor") { None } else { run("pactl", &["list", "sources"]).and_then(|t| listed(&t).into_iter().find(|s| s.0 == source)) };
            Some(Sound { loud: outs[i].2, mute: outs[i].3, mic: mic.map(|m| (m.2, m.3)), out: i, outs: outs.into_iter().map(|o| (o.0, o.1)).collect() })
        }
        Way::Wpctl => {
            let (loud, mute) = wpctl(&run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"])?)?;
            Some(Sound { loud, mute, mic: run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SOURCE@"]).and_then(|t| wpctl(&t)), ..Sound::default() })
        }
        Way::Amixer => {
            let (loud, mute) = amixer(&run("amixer", &["sget", "Master"])?)?;
            Some(Sound { loud, mute, mic: run("amixer", &["sget", "Capture"]).and_then(|t| amixer(&t)), ..Sound::default() })
        }
    }
}

fn act(way: Way, a: &Ask, now: &Sound) {
    // from where it is, and never past what the maker meant as loudest
    let to = |n: i32| format!("{}%", n.clamp(0, 100));
    let (mic, n) = match a {
        Ask::Step(by) => (false, to(now.loud + by)),
        Ask::Set(n) => (false, to(*n)),
        Ask::MicSet(n) => (true, to(*n)),
        Ask::Out(name) => {
            run("pactl", &["set-default-sink", name]);
            // what is playing already goes along
            for l in run("pactl", &["list", "short", "sink-inputs"]).unwrap_or_default().lines() {
                if let Some(id) = l.split_whitespace().next() {
                    run("pactl", &["move-sink-input", id, name]);
                }
            }
            return;
        }
        Ask::Mute | Ask::MicMute => {
            let mic = *a == Ask::MicMute;
            match way {
                Way::Pactl if mic => run("pactl", &["set-source-mute", "@DEFAULT_SOURCE@", "toggle"]),
                Way::Pactl => run("pactl", &["set-sink-mute", "@DEFAULT_SINK@", "toggle"]),
                Way::Wpctl => run("wpctl", &["set-mute", if mic { "@DEFAULT_AUDIO_SOURCE@" } else { "@DEFAULT_AUDIO_SINK@" }, "toggle"]),
                Way::Amixer => run("amixer", &["sset", if mic { "Capture" } else { "Master" }, "toggle"]),
            };
            return;
        }
        Ask::Look => return,
    };
    match way {
        Way::Pactl if mic => run("pactl", &["set-source-volume", "@DEFAULT_SOURCE@", &n]),
        Way::Pactl => run("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &n]),
        Way::Wpctl => run("wpctl", &["set-volume", if mic { "@DEFAULT_AUDIO_SOURCE@" } else { "@DEFAULT_AUDIO_SINK@" }, &n]),
        Way::Amixer => run("amixer", &["sset", if mic { "Capture" } else { "Master" }, &n]),
    };
}

/// Tell when something about the sound changes, for as long as pactl runs.
fn hear(tx: Sender<Ask>) {
    std::thread::spawn(move || {
        let Ok(mut c) = Command::new("pactl").arg("subscribe").env("LC_ALL", "C").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { return };
        if let Some(o) = c.stdout.take() {
            for l in std::io::BufReader::new(o).lines().map_while(Result::ok) {
                if [" sink #", " source #", " server"].iter().any(|w| l.contains(w)) && tx.send(Ask::Look).is_err() {
                    break;
                }
            }
        }
        let _ = c.kill();
        let _ = c.wait();
    });
}

pub fn start() -> (Sender<Ask>, Receiver<Option<Sound>>) {
    let (tx, asks) = channel::<Ask>();
    let (told, rx) = channel();
    let me = tx.clone();
    std::thread::spawn(move || {
        let find = || [Way::Pactl, Way::Wpctl, Way::Amixer].into_iter().find_map(|w| look(w).map(|s| (w, s)));
        let mut had = None;
        loop {
            // the sound system may come up after us, or go and come back
            let Some((way, mut now)) = find() else {
                if had.is_some() && told.send(None).is_err() {
                    return;
                }
                had = None;
                std::thread::sleep(Duration::from_secs(8));
                while asks.try_recv().is_ok() {}
                continue;
            };
            let pushes = matches!(way, Way::Pactl);
            if pushes {
                hear(me.clone());
            }
            loop {
                if had.as_ref() != Some(&now) {
                    had = Some(now.clone());
                    if told.send(had.clone()).is_err() {
                        return;
                    }
                }
                let first = asks.recv_timeout(Duration::from_secs(if pushes { 30 } else { 3 })).unwrap_or(Ask::Look);
                let mut all = vec![first];
                all.extend(asks.try_iter());
                // of a slider on the move only the last place counts
                let mut todo: Vec<Ask> = vec![];
                for a in all {
                    match (todo.last_mut(), &a) {
                        (Some(l @ Ask::Set(_)), Ask::Set(_)) | (Some(l @ Ask::MicSet(_)), Ask::MicSet(_)) | (Some(l @ Ask::Look), Ask::Look) => *l = a,
                        (Some(Ask::Step(n)), Ask::Step(m)) => *n += m,
                        _ => todo.push(a),
                    }
                }
                todo.iter().for_each(|a| act(way, a, &now));
                match look(way) {
                    Some(s) => now = s,
                    None => break,
                }
            }
        }
    });
    (tx, rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_they_say() {
        let t = "Sink #0\n\tState: IDLE\n\tName: alsa.hdmi\n\tDescription: HDMI, big screen\n\tMute: no\n\tVolume: front-left: 32768 /  50% / -18.06 dB,   front-right: 32768 /  50% / -18.06 dB\n\t        balance 0.00\n\tBase Volume: 65536 / 100% / 0.00 dB\n\tProperties:\n\t\tdevice.description = \"x\"\n\tPorts:\n\t\tName: no\nSink #1\n\tName: b\n\tMute: yes\n\tVolume: mono: 1 / 7% / 1\n";
        assert_eq!(listed(t), [("alsa.hdmi".into(), "HDMI, big screen".into(), 50, false), ("b".into(), "b".into(), 7, true)]);
        assert_eq!(wpctl("Volume: 0.45 [MUTED]\n"), Some((45, true)));
        assert_eq!(wpctl("Volume: 1.00"), Some((100, false)));
        assert_eq!(amixer("Simple mixer control 'Master',0\n  Limits: 0 - 65536\n  Front Left: Playback 9 [40%] [on]\n  Front Right: Playback 9 [41%] [off]\n"), Some((41, true)));
        assert_eq!(amixer("nothing"), None);
    }
}
