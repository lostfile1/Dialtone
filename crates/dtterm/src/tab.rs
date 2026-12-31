//! One terminal: the program in it, and what it has written.

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Osc52, Term, TermMode};
use alacritty_terminal::tty;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::Arc;

pub const HISTORY: usize = 10_000;

#[derive(Clone)]
pub struct Ear {
    tab: u64,
    tell: Sender<(u64, Event)>,
}
impl EventListener for Ear {
    fn send_event(&self, e: Event) {
        let _ = self.tell.send((self.tab, e));
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Size {
    pub cols: usize,
    pub rows: usize,
    pub cell: (u16, u16),
}
impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}
impl Size {
    fn pty(self) -> WindowSize {
        WindowSize { num_lines: self.rows as u16, num_cols: self.cols as u16, cell_width: self.cell.0, cell_height: self.cell.1 }
    }
}

pub struct Tab {
    pub id: u64,
    pub term: Arc<FairMutex<Term<Ear>>>,
    to: EventLoopSender,
    pub title: Option<String>,
    /// wrote or rang while another was in front
    pub news: bool,
    size: Size,
    shell: u32,
    line: Option<OwnedFd>,
}

impl Tab {
    pub fn new(id: u64, size: Size, command: Option<Vec<String>>, dir: Option<PathBuf>, win: u32, tell: Sender<(u64, Event)>) -> std::io::Result<Tab> {
        let ear = Ear { tab: id, tell };
        // nothing that runs in it may read what was copied elsewhere; it
        // may copy something itself
        let config = Config { scrolling_history: HISTORY, osc52: Osc52::OnlyCopy, ..Config::default() };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, ear.clone())));
        let shell = command.map(|mut c| tty::Shell::new(c.remove(0), c));
        let env = [("TERM", "xterm-256color"), ("COLORTERM", "truecolor"), ("TERM_PROGRAM", "dtterm")].map(|(k, v)| (k.to_string(), v.to_string())).into();
        let pty = tty::new(&tty::Options { shell, working_directory: dir, drain_on_exit: true, env }, size.pty(), win as u64)?;
        let shell = pty.child().id();
        let line = match unsafe { libc::fcntl(pty.file().as_raw_fd(), libc::F_DUPFD_CLOEXEC, 3) } {
            n if n >= 0 => Some(unsafe { OwnedFd::from_raw_fd(n) }),
            _ => None,
        };
        let l = EventLoop::new(term.clone(), ear, pty, true, false)?;
        let to = l.channel();
        l.spawn();
        Ok(Tab { id, term, to, title: None, news: false, size, shell, line })
    }
    pub fn write(&self, b: Vec<u8>) {
        if !b.is_empty() {
            let _ = self.to.send(Msg::Input(b.into()));
        }
    }
    pub fn resize(&mut self, s: Size) {
        if s != self.size {
            self.size = s;
            self.term.lock().resize(s);
            let _ = self.to.send(Msg::Resize(s.pty()));
        }
    }
    pub fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }
    /// The program in it that has the keys, unless that is the shell or
    /// what it was opened for.
    pub fn busy(&self) -> Option<String> {
        let g = unsafe { libc::tcgetpgrp(self.line.as_ref()?.as_raw_fd()) };
        if g <= 0 || g as u32 == self.shell {
            return None;
        }
        Some(std::fs::read_to_string(format!("/proc/{g}/comm")).ok()?.trim().to_string())
    }
    /// Where it is, for another that begins there.
    pub fn dir(&self) -> Option<PathBuf> {
        let g = self.line.as_ref().map_or(0, |l| unsafe { libc::tcgetpgrp(l.as_raw_fd()) });
        [g.max(0) as u32, self.shell].iter().filter(|p| **p > 0).find_map(|p| std::fs::read_link(format!("/proc/{p}/cwd")).ok())
    }
    pub fn name(&self) -> String {
        let t = self.title.clone().or_else(|| self.busy()).unwrap_or_else(|| std::fs::read_to_string(format!("/proc/{}/comm", self.shell)).map_or("Terminal".into(), |s| s.trim().into()));
        t.chars().map(|c| if c.is_control() { ' ' } else { c }).take(100).collect()
    }
}
impl Drop for Tab {
    fn drop(&mut self) {
        let _ = self.to.send(Msg::Shutdown);
    }
}
