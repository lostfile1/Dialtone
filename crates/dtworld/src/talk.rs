//! The line to the chat, which is a program of its own. We tell it what is
//! said here and who is here, and it hands us what the user types.

use super::*;
use dtnet::talk::{here, send, socket, FromChat, ToChat};
use std::io::BufRead;
use std::os::unix::net::UnixStream;

/// Stands before what is only for the chat, and not for the line below the
/// world. Nothing anyone sends can hold it.
const ONLY: char = '\u{2}';
pub fn only(line: String) -> String {
    if line.starts_with(ONLY) { line } else { format!("{ONLY}{line}") }
}
pub fn for_all(line: &str) -> bool {
    !line.starts_with(ONLY)
}

#[derive(Default)]
pub struct Talk {
    link: Option<(UnixStream, Receiver<FromChat>)>,
    /// its window, once it has said so
    pub win: Option<Window>,
    /// how much of the log it has
    pub sent: usize,
    world: Option<String>,
    people: Vec<(String, String)>,
    /// something to type on, once it is there
    want: Option<Option<String>>,
    /// what the world said about channels, for the chat
    pub passed: Vec<S2C>,
    tried: Option<Instant>,
    looked: Option<Instant>,
    /// when a command was last typed there
    pub asked: Option<Instant>,
}

impl Talk {
    /// Is what the world says now likely an answer to a command?
    pub fn answers(&self) -> bool {
        self.asked.is_some_and(|t| t.elapsed() < Duration::from_millis(1500))
    }
}

impl App {
    /// Ask the window manager to bring a window to the front.
    pub fn activate(&self, win: Window) {
        let ev = ClientMessageEvent::new(32, win, self.ui.atom("_NET_ACTIVE_WINDOW"), [1, x11rb::CURRENT_TIME, 0, 0, 0]);
        let _ = self.ui.conn.send_event(false, self.ui.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
    }
    /// Go to the chat, starting it if need be, with this typed already.
    pub fn open_chat(&mut self, typed: Option<String>) {
        if self.talk.link.is_none() {
            dtui::spawn("dtchat");
        }
        self.talk.want = Some(typed);
        self.talk.tried = None;
    }

    /// Keep the chat up to date. True if it gave us something to do.
    pub fn mind_chat(&mut self) -> bool {
        if self.talk.link.is_none() {
            let wait = if self.talk.want.is_some() { 60 } else { 700 };
            if self.talk.tried.is_some_and(|t| t.elapsed() < Duration::from_millis(wait)) {
                return false;
            }
            self.talk.tried = Some(Instant::now());
            let Ok(s) = UnixStream::connect(socket()) else { return false };
            let Ok(rd) = s.try_clone() else { return false };
            // it reads all the time; if it hangs, we must not
            let _ = s.set_write_timeout(Some(Duration::from_millis(300)));
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                for l in std::io::BufReader::new(rd).lines().map_while(Result::ok) {
                    if serde_json::from_str(&l).is_ok_and(|m| tx.send(m).is_err()) {
                        return;
                    }
                }
            });
            let sent = self.log.len().saturating_sub(300);
            self.talk = Talk { link: Some((s, rx)), sent, want: self.talk.want.take(), ..Talk::default() };
        }
        let mut say = vec![];
        let world = match &self.screen {
            Screen::World(s) => Some((s.name.clone(), s.world_key.clone(), s.ver)),
            Screen::Menu => None,
        };
        let key = world.as_ref().map(|w| w.1.clone());
        if key != self.talk.world {
            say.push(match world {
                Some((name, key, ver)) => ToChat::World { name, key, addr: self.addr.clone(), win: self.win, ver },
                None => ToChat::Gone,
            });
            self.talk.world = key;
            self.talk.looked = None;
        }
        say.extend(std::mem::take(&mut self.talk.passed).into_iter().map(|m| ToChat::Passed { m }));
        let from = self.talk.sent.min(self.log.len());
        if from < self.log.len() {
            say.push(ToChat::Lines { lines: self.log[from..].iter().map(|(c, l)| (*c, l.trim_start_matches(ONLY).to_string())).collect() });
            self.talk.sent = self.log.len();
        }
        if self.talk.looked.is_none_or(|t| t.elapsed() > Duration::from_millis(400)) {
            self.talk.looked = Some(Instant::now());
            if let Screen::World(s) = &self.screen {
                let all = here(s.players.values());
                if all != self.talk.people {
                    self.talk.people = all.clone();
                    let (names, keys) = all.into_iter().unzip();
                    say.push(ToChat::People { names, keys });
                }
            }
        }
        // only when it has a window to bring up
        if self.talk.win.is_some() {
            if let Some(typed) = self.talk.want.take() {
                say.push(ToChat::Raise { typed });
                self.activate(self.talk.win.unwrap());
            }
        }
        let Some((s, rx)) = &mut self.talk.link else { return false };
        let mut ok = say.iter().all(|m| send(s, m).is_ok());
        let mut any = false;
        let mut ask = vec![];
        loop {
            match rx.try_recv() {
                Ok(FromChat::Here { win }) => self.talk.win = Some(win),
                Ok(FromChat::Line { text }) => {
                    self.pending.push(text);
                    any = true;
                }
                Ok(FromChat::Passed { m }) => {
                    if matches!(m, C2S::Say { .. } | C2S::Mark { .. } | C2S::Read { .. } | C2S::Unsay { .. } | C2S::Channels | C2S::Clubs) {
                        ask.push(m);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        let ver = if let Screen::World(s) = &self.screen { s.ver } else { 0 };
        if ver >= 11 {
            ask.into_iter().filter(|m| ver >= 13 || !matches!(m, C2S::Mark { .. })).for_each(|m| self.send(m));
        }
        if !ok {
            self.talk = Talk { want: self.talk.want.take(), tried: Some(Instant::now()), ..Talk::default() };
        }
        any
    }
}
