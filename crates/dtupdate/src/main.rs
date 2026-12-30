//! dtupdate - puts in a newer Dialtone: finds it, says what is new, fetches
//! it, checks that it came whole, and has it installed.

use dtnet::news::{self, Ready};
use dtui::{pal, Key, Res, Ui};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

enum Told {
    Found(Result<Option<Ready>, String>, Vec<String>),
    SoFar(u64),
    /// fetched and unpacked, in this folder
    Here(Result<PathBuf, String>),
    /// the installer has finished; did it do it?
    Done(bool),
}

#[derive(PartialEq)]
enum At {
    Looking,
    /// nothing newer, or something in the way
    Nothing,
    Offer,
    Getting(u64),
    Installing,
    Done,
}

struct Win {
    ui: Ui,
    win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    at: At,
    ready: Option<Ready>,
    notes: Vec<String>,
    top: usize,
    msg: String,
    /// where the programs are, if that is a place we can put them again
    prefix: Option<PathBuf>,
    tx: Sender<Told>,
}

/// `/usr/local`, if the programs are in its `bin` as the installer puts them.
fn prefix(exe: &Path) -> Option<PathBuf> {
    let bin = exe.parent()?;
    (bin.file_name()? == "bin" && bin.join("dialtone-session").exists()).then(|| bin.parent().map(Path::to_path_buf)).flatten()
}

fn quoted(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', "'\\''"))
}

fn place() -> PathBuf {
    dtnet::home().join(".cache/dialtone/update")
}

/// Fetch and unpack it into an empty folder of ours.
fn fetch(r: &Ready, tx: &Sender<Told>) -> Result<PathBuf, String> {
    let dir = place();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let file = news::get(r, &dir, |n| {
        let _ = tx.send(Told::SoFar(n));
    })?;
    let ok = Command::new("tar").arg("xzf").arg(&file).arg("-C").arg(&dir).arg("--no-same-owner").status().is_ok_and(|s| s.success());
    let _ = std::fs::remove_file(&file);
    let to = dir.join(r.file.trim_end_matches(".tar.gz"));
    if !ok || !to.join("install.sh").exists() {
        return Err("It could not be unpacked. Is the disk full?".into());
    }
    Ok(to)
}

/// Run its installer where the user can give their password. It leaves a
/// mark when it has done its work.
fn install(ui: &Ui, dir: &Path, prefix: &Path, version: &str, tx: Sender<Told>) -> Result<(), String> {
    let mark = place().join("done");
    let script = place().join("run.sh");
    let text = format!(
        "#!/bin/sh\ncd {}\necho 'Putting in Dialtone {version}.'\necho 'This changes programs for everyone on this computer, so it asks for your password.'\necho\nif [ \"$(id -u)\" = 0 ]; then PREFIX={p} ./install.sh; else sudo PREFIX={p} ./install.sh; fi && touch {}\necho\nprintf 'Press Enter to close this window. '\nread -r _\n",
        quoted(dir),
        quoted(&mark),
        p = quoted(prefix),
    );
    std::fs::write(&script, text).map_err(|e| e.to_string())?;
    let run = ui.theme.terminal_with(&format!("sh {}", quoted(&script)));
    let mut c = Command::new("sh").arg("-c").arg(run).spawn().map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        // it is done as soon as the mark is there, not when the window closes
        while c.try_wait().is_ok_and(|s| s.is_none()) && !mark.exists() {
            std::thread::sleep(Duration::from_millis(200));
        }
        let _ = tx.send(Told::Done(mark.exists()));
        let _ = c.wait();
        let _ = std::fs::remove_dir_all(place());
    });
    Ok(())
}

fn main() -> Res<()> {
    let ui = Ui::new()?;
    // one at a time
    let me = ui.atom("_DIALTONE_UPDATE");
    let other = ui.conn.get_selection_owner(me)?.reply()?.owner;
    if other != 0 {
        let m = ClientMessageEvent::new(32, other, ui.atom("_NET_ACTIVE_WINDOW"), [1, 0, 0, 0, 0]);
        ui.conn.send_event(false, ui.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, m)?;
        ui.conn.get_input_focus()?.reply()?;
        return Ok(());
    }
    let (w, h) = (560, 420);
    let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY;
    let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
    let del = ui.setup_app(win, "Update Dialtone");
    ui.conn.set_selection_owner(win, me, x11rb::CURRENT_TIME)?;
    let buf = ui.conn.generate_id()?;
    ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
    ui.conn.map_window(win)?;
    let keys = ui.keymap()?;
    ui.watch_settings();
    let (tx, rx) = channel();
    let prefix = std::env::current_exe().ok().and_then(|p| prefix(&p));
    let mut a = Win { ui, win, buf, w, h, at: At::Looking, ready: None, notes: vec![], top: 0, msg: String::new(), prefix, tx };
    a.look();
    let mut dirty = true;
    loop {
        while let Some(ev) = a.ui.conn.poll_for_event()? {
            dirty |= a.ui.settings_changed(&ev);
            match ev {
                Event::KeyPress(e) => {
                    match keys.lookup(e.detail, e.state.into()) {
                        Key::Escape if !matches!(a.at, At::Getting(_)) => return Ok(()),
                        Key::Enter => {
                            if a.go() {
                                return Ok(());
                            }
                        }
                        Key::Up => a.top = a.top.saturating_sub(1),
                        Key::Down => a.top += 1,
                        Key::PageUp => a.top = a.top.saturating_sub(10),
                        Key::PageDown => a.top += 10,
                        _ => {}
                    }
                    dirty = true;
                }
                Event::ButtonPress(e) => {
                    dirty = true;
                    match e.detail {
                        4 => a.top = a.top.saturating_sub(3),
                        5 => a.top += 3,
                        1 if a.button().is_some_and(|b| (b.0..b.0 + b.2).contains(&(e.event_x as i32)) && (b.1..b.1 + 28).contains(&(e.event_y as i32))) => {
                            if a.go() {
                                return Ok(());
                            }
                        }
                        _ => {}
                    }
                }
                Event::ConfigureNotify(e) if (e.width as i32, e.height as i32) != (a.w, a.h) => {
                    (a.w, a.h) = (e.width as i32, e.height as i32);
                    let _ = a.ui.conn.free_pixmap(a.buf);
                    a.buf = a.ui.conn.generate_id()?;
                    a.ui.conn.create_pixmap(a.ui.depth, a.buf, a.win, e.width.max(1), e.height.max(1))?;
                    dirty = true;
                }
                Event::Expose(_) => dirty = true,
                Event::ClientMessage(e) if e.data.as_data32()[0] == del => return Ok(()),
                _ => {}
            }
        }
        dirty |= a.hear(&rx);
        if dirty {
            a.draw();
            a.ui.flush();
            dirty = false;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

impl Win {
    fn look(&mut self) {
        self.at = At::Looking;
        self.msg.clear();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = news::ready();
            let notes = match &r {
                Ok(Some(r)) => news::notes(&r.version),
                _ => vec![],
            };
            let _ = tx.send(Told::Found(r, notes));
        });
    }
    fn hear(&mut self, rx: &Receiver<Told>) -> bool {
        let mut any = false;
        while let Ok(t) = rx.try_recv() {
            any = true;
            match t {
                Told::Found(Ok(Some(r)), notes) => {
                    (self.ready, self.notes, self.at) = (Some(r), notes, At::Offer);
                    if self.prefix.is_none() {
                        self.msg = "This copy wasn't put in with install.sh, so it can't update itself. Get the new one from the Releases page.".into();
                    }
                }
                Told::Found(Ok(None), _) => (self.at, self.msg) = (At::Nothing, "You have the newest version.".into()),
                Told::Found(Err(e), _) => (self.at, self.msg) = (At::Nothing, e),
                Told::SoFar(n) => self.at = At::Getting(n),
                Told::Here(Err(e)) => (self.at, self.msg) = (At::Offer, e),
                Told::Here(Ok(dir)) => {
                    let (Some(p), Some(r)) = (self.prefix.clone(), self.ready.clone()) else { continue };
                    match install(&self.ui, &dir, &p, &r.version, self.tx.clone()) {
                        Ok(()) => (self.at, self.msg) = (At::Installing, String::new()),
                        Err(e) => (self.at, self.msg) = (At::Offer, format!("The installer could not be started: {e}")),
                    }
                }
                Told::Done(true) => self.at = At::Done,
                Told::Done(false) => (self.at, self.msg) = (At::Offer, "It was not put in. What you have is as it was.".into()),
            }
        }
        any
    }

    /// The button: what it says now.
    fn word(&self) -> Option<&'static str> {
        match self.at {
            At::Offer if self.prefix.is_some() => Some("Update"),
            At::Nothing => Some("Look again"),
            At::Done | At::Offer => Some("Close"),
            _ => None,
        }
    }
    fn button(&self) -> Option<(i32, i32, i32)> {
        let w = self.ui.text_w(self.word()?) + 40;
        Some((self.w - w - 14, self.h - 40, w))
    }
    /// Press it. True to close.
    fn go(&mut self) -> bool {
        match self.at {
            At::Nothing => self.look(),
            At::Offer if self.prefix.is_some() => {
                let Some(r) = self.ready.clone() else { return false };
                (self.at, self.msg) = (At::Getting(0), String::new());
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let d = fetch(&r, &tx);
                    let _ = tx.send(Told::Here(d));
                });
            }
            At::Done | At::Offer => return true,
            _ => {}
        }
        false
    }

    fn draw(&mut self) {
        let (ui, b, w, h) = (&self.ui, self.buf, self.w, self.h);
        let (ch, cw) = (ui.ch as i32, ui.cw as i32);
        let per = ((w - 40) / cw).max(10) as usize;
        ui.fill(b, pal::FACE, 0, 0, w, h);
        let v = self.ready.as_ref().map_or("", |r| r.version.as_str());
        let head = match &self.at {
            At::Looking => "Looking for a newer version...".into(),
            At::Nothing => format!("You have Dialtone {}.", news::HERE),
            At::Offer => format!("Dialtone {v} is out. You have {}.", news::HERE),
            At::Getting(n) => format!("Fetching Dialtone {v}: {:.1} MB", *n as f64 / 1e6),
            At::Installing => "Give your password in the window that opened.".into(),
            At::Done => format!("Dialtone {v} is in."),
        };
        ui.text(b, 14, 14, pal::BLACK, pal::FACE, &head);
        let mut y = 14 + ch + 8;
        let msg = if self.at == At::Done { "Log out and in again to use it. What is open now goes on as it was until then. A world of yours on a server is updated there: /update in its chat, or sudo dialtone-world update." } else { &self.msg };
        for l in dtui::wrap(msg, per).iter().take(4).filter(|l| !l.is_empty()) {
            ui.text(b, 14, y, if self.at == At::Done { pal::BLACK } else { pal::HOT }, pal::FACE, l);
            y += ch + 2;
        }
        if self.at != At::Done && !self.notes.is_empty() {
            let (top, bottom) = (y + 4, h - 50);
            ui.bevel(b, 10, top, w - 20, (bottom - top).max(10), false, pal::PAPER);
            let lines: Vec<(bool, String)> = self.notes.iter().flat_map(|l| {
                let big = l.starts_with("## ");
                dtui::wrap(l.trim_start_matches("## "), per).into_iter().map(move |l| (big, l))
            }).collect();
            let rows = ((bottom - top - 12) / (ch + 2)).max(1) as usize;
            self.top = self.top.min(lines.len().saturating_sub(rows));
            for (i, (big, l)) in lines.iter().skip(self.top).take(rows).enumerate() {
                ui.text(b, 18, top + 6 + i as i32 * (ch + 2), if *big { pal::TITLE } else { pal::BLACK }, pal::PAPER, l);
            }
            if lines.len() > self.top + rows {
                ui.text(b, 14, h - 34, pal::SHADE, pal::FACE, "Down or the wheel: more");
            }
        }
        if let (Some((x, y, bw)), Some(t)) = (self.button(), self.word()) {
            ui.button(b, x, y, bw, 28, t, false);
        }
        let _ = self.ui.conn.copy_area(b, self.win, self.ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
    }
}
