//! Moving real files: to one person (sealed, so the world can't read them)
//! and on or off the ground of a world (which stores them).

use super::*;
use std::fs::File;
use std::io::Write;
use std::path::Path;

/// A file we are sending to someone.
pub struct Outgoing {
    xfer: Option<u32>,
    to_key: String,
    to_name: String,
    name: String,
    data: Vec<u8>,
    pos: usize,
    eph: Option<EphKey>,
    my_eph: String,
    sealer: Option<Sealer>,
}

pub struct Incoming {
    xfer: u32,
    from_key: String,
    from_name: String,
    name: String,
    size: u64,
    their_eph: String,
    /// set once we accept
    sink: Option<(Opener, Partial)>,
}

/// A file being put on the ground.
pub struct Dropping {
    name: String,
    data: Vec<u8>,
    pos: usize,
    ready: bool,
}

impl Dropping {
    pub fn new(name: String, data: Vec<u8>) -> Dropping {
        Dropping { name, data, pos: 0, ready: false }
    }
}

/// A file being picked up off the ground.
pub struct Ground(Partial);

/// A download in progress. If it is dropped unfinished, so is the file.
struct Partial {
    file: File,
    path: PathBuf,
    size: u64,
    got: u64,
    done: bool,
}

impl Partial {
    /// Start a file in ~/Downloads that never overwrites another.
    fn new(name: &str, size: u64) -> Option<Partial> {
        let path = dtnet::fresh_path(&dtnet::home().join("Downloads"), name);
        let file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).ok()?;
        Some(Partial { file, path, size, got: 0, done: false })
    }
    /// Add a piece. Some(true) when complete, None if something is wrong.
    fn add(&mut self, b: &[u8], last: bool) -> Option<bool> {
        self.got += b.len() as u64;
        if self.got > self.size || self.file.write_all(b).is_err() || (last && self.got != self.size) {
            return None;
        }
        self.done = last;
        Some(last)
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        if !self.done {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

pub fn load(path: &Path) -> Result<(String, Vec<u8>), String> {
    let m = std::fs::metadata(path).map_err(|e| format!("Can't read {}: {e}", path.display()))?;
    if !m.is_file() || m.len() == 0 || m.len() > FILE_MAX {
        return Err(format!("It must be a file of 1 byte to {}.", human(FILE_MAX)));
    }
    let data = std::fs::read(path).map_err(|e| format!("Can't read {}: {e}", path.display()))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into()).chars().take(100).collect();
    Ok((name, data))
}

impl App {
    pub fn offer_file(&mut self, to: u32, path: &Path) {
        let Screen::World(s) = &self.screen else { return };
        let Some((to_key, to_name)) = s.players.get(&to).map(|p| (p.key.clone(), p.name.clone())) else { return };
        let (name, data) = match load(path) {
            Ok(x) => x,
            Err(e) => return self.say(pal::HOT, e),
        };
        if self.outgoing.len() >= 4 {
            return self.say(pal::HOT, "Four files are already on their way; wait for one to finish.".into());
        }
        let eph = EphKey::new();
        let my_eph = eph.public_hex();
        let size = data.len() as u64;
        let sig = self.ident.sign(&file_offer_msg(&my_eph, &name, size, &self.me, &to_key));
        self.send(C2S::FileOffer { to, name: name.clone(), size, eph: my_eph.clone(), sig });
        self.say_chat(pal::TITLE, format!("Offered {name} ({}) to {to_name}. Waiting for them to accept.", human(size)));
        self.outgoing.push(Outgoing { xfer: None, to_key, to_name, name, data, pos: 0, eph: Some(eph), my_eph, sealer: None });
    }

    /// Say yes to the oldest offer still waiting.
    pub fn accept_file(&mut self) {
        let Some(i) = self.incoming.iter().position(|i| i.sink.is_none()) else {
            return self.say(pal::HOT, "Nobody is offering you a file right now.".into());
        };
        let eph = EphKey::new();
        let my_eph = eph.public_hex();
        let inc = &mut self.incoming[i];
        let (xfer, name) = (inc.xfer, clean_text(&inc.name, 60));
        let session = eph.session(&inc.their_eph, &my_eph, false);
        match (session, Partial::new(&inc.name, inc.size)) {
            (Some((_, opener)), Some(p)) => {
                inc.sink = Some((opener, p));
                let sig = self.ident.sign(&file_accept_msg(&my_eph, &inc.their_eph, &inc.from_key, &self.me));
                self.send(C2S::FileAnswer { xfer, accept: true, eph: my_eph, sig });
                self.say(pal::TITLE, format!("Receiving {name}..."));
            }
            _ => {
                self.incoming.remove(i);
                self.refuse(xfer);
                self.say(pal::HOT, "Could not start the transfer.".into());
            }
        }
    }

    pub fn decline_file(&mut self) {
        // the one waiting, or else cancel the one arriving
        let i = self.incoming.iter().position(|i| i.sink.is_none()).unwrap_or(0);
        if i < self.incoming.len() {
            let inc = self.incoming.remove(i);
            self.refuse(inc.xfer);
            self.say(pal::TITLE, format!("Declined {}.", clean_text(&inc.name, 60)));
        }
    }

    fn refuse(&mut self, xfer: u32) {
        self.send(C2S::FileAnswer { xfer, accept: false, eph: String::new(), sig: String::new() });
    }

    pub fn drop_file(&mut self, path: &Path) {
        if matches!(self.screen, Screen::Menu) {
            return self.say(pal::HOT, "Visit a world first, then drop files there.".into());
        }
        if self.dropping.is_some() {
            return self.say(pal::HOT, "Still putting down the last one.".into());
        }
        match load(path) {
            Ok((name, data)) => {
                self.send(C2S::DropFile { name: name.clone(), size: data.len() as u64 });
                self.dropping = Some(Dropping::new(name, data));
            }
            Err(e) => self.say(pal::HOT, e),
        }
    }

    /// File messages from the world.
    pub fn file_msg(&mut self, m: S2C) {
        match m {
            S2C::FileOffer { xfer, from, name, size, eph, sig } => {
                let Screen::World(s) = &self.screen else { return };
                let Some((from_key, from_name)) = s.players.get(&from).map(|p| (p.key.clone(), p.name.clone())) else { return self.refuse(xfer) };
                // the offer must be signed by the sender's identity key, for us
                let good = size > 0 && size <= FILE_MAX && verify(&from_key, &file_offer_msg(&eph, &name, size, &from_key, &self.me), &sig);
                if !good || self.incoming.len() >= 8 {
                    self.refuse(xfer);
                    if !good {
                        self.say_chat(pal::HOT, format!("Ignored a file offer from {from_name}: its signature was wrong."));
                    }
                    return;
                }
                if self.voice.ignores(&from_key) {
                    return self.refuse(xfer);
                }
                self.alerts.push((format!("File from {from_name}"), format!("{} ({}). Accept or decline in chat.", clean_text(&name, 60), human(size)), self.talk_window()));
                self.say_chat(pal::HOT, format!("{from_name} wants to give you \"{}\" ({}). Type /accept or /decline.", clean_text(&name, 60), human(size)));
                self.incoming.push(Incoming { xfer, from_key, from_name, name, size, their_eph: eph, sink: None });
            }
            // the world answers offers in the order we made them
            S2C::FileSent { xfer } => {
                if let Some(o) = self.outgoing.iter_mut().find(|o| o.xfer.is_none()) {
                    o.xfer = Some(xfer);
                }
            }
            S2C::FileAnswer { xfer, accept, eph, sig } => {
                let Some(i) = self.outgoing.iter().position(|o| o.xfer == Some(xfer) && o.sealer.is_none()) else { return };
                let o = &mut self.outgoing[i];
                let (to_name, name) = (o.to_name.clone(), o.name.clone());
                let ok = accept && verify(&o.to_key, &file_accept_msg(&eph, &o.my_eph, &self.me, &o.to_key), &sig);
                let session = if ok { o.eph.take().and_then(|e| e.session(&o.my_eph, &eph, true)) } else { None };
                match session {
                    Some((sealer, _)) => {
                        o.sealer = Some(sealer);
                        self.say_chat(pal::TITLE, format!("{to_name} accepted {name}. Sending..."));
                    }
                    None => {
                        self.outgoing.remove(i);
                        self.say_chat(pal::TITLE, format!("{to_name} did not take {name}."));
                    }
                }
            }
            S2C::FileChunk { xfer, data, last } => {
                let Some(i) = self.incoming.iter().position(|i| i.xfer == xfer) else { return };
                let from = self.incoming[i].from_name.clone();
                let Some((opener, part)) = self.incoming[i].sink.as_mut() else { return };
                match unhex(&data).and_then(|ct| opener.open(&ct)).and_then(|p| part.add(&p, last)) {
                    Some(false) => {}
                    Some(true) => {
                        let note = format!("Saved {} from {}.", part.path.display(), from);
                        let path = part.path.clone();
                        self.incoming.remove(i);
                        self.say(pal::TITLE, note);
                        self.file_arrived(&path);
                    }
                    None => {
                        self.incoming.remove(i);
                        self.refuse(xfer);
                        self.say_chat(pal::HOT, "A file arrived damaged and was thrown away.".into());
                    }
                }
            }
            S2C::FileEnd { xfer, why } => {
                let slot = if xfer == 0 { None } else { Some(xfer) };
                let out = self.outgoing.iter().position(|o| o.xfer == slot).map(|i| self.outgoing.remove(i).name);
                let inc = self.incoming.iter().position(|i| i.xfer == xfer).map(|i| self.incoming.remove(i).name);
                if let Some(n) = out.or(inc) {
                    self.say_chat(pal::HOT, format!("{} was not transferred: {}.", clean_text(&n, 60), clean_text(&why, 100)));
                }
            }
            S2C::DropReady => {
                if let Some(d) = &mut self.dropping {
                    d.ready = true;
                }
            }
            S2C::DropEnd { why } => {
                if let Some(d) = self.dropping.take() {
                    self.say(pal::HOT, format!("{} was not taken here: {}.", d.name, clean_text(&why, 100)));
                } else {
                    self.say(pal::HOT, format!("The dropped file was lost: {}.", clean_text(&why, 100)));
                }
            }
            S2C::GroundFile { name, size } => {
                self.ground = if size <= FILE_MAX { Partial::new(&name, size).map(Ground) } else { None };
                if self.ground.is_none() {
                    self.say(pal::HOT, "Could not save that file.".into());
                }
            }
            S2C::GroundChunk { data, last } => {
                let Some(Ground(part)) = self.ground.as_mut() else { return };
                let r = unhex(&data).and_then(|b| part.add(&b, last));
                let path = part.path.display().to_string();
                match r {
                    Some(false) => {}
                    Some(true) => {
                        self.ground = None;
                        self.say(pal::TITLE, format!("Picked up a copy: {path}"));
                        self.file_arrived(Path::new(&path));
                    }
                    None => {
                        self.ground = None;
                        self.say(pal::HOT, "That file did not arrive whole.".into());
                    }
                }
            }
            _ => {}
        }
    }

    /// Push the next pieces of whatever we are sending.
    pub fn pump_files(&mut self) -> bool {
        let mut out: Vec<C2S> = vec![];
        let mut notes = vec![];
        for o in &mut self.outgoing {
            let (Some(xfer), Some(sealer)) = (o.xfer, o.sealer.as_mut()) else { continue };
            for _ in 0..3 {
                if o.pos >= o.data.len() {
                    break;
                }
                let end = (o.pos + FILE_CHUNK).min(o.data.len());
                let Some(ct) = sealer.seal(&o.data[o.pos..end]) else { break };
                o.pos = end;
                out.push(C2S::FileChunk { xfer, data: hex(&ct), last: end == o.data.len() });
            }
            if o.pos >= o.data.len() {
                notes.push(format!("Sent {} to {}.", o.name, o.to_name));
            }
        }
        self.outgoing.retain(|o| o.pos < o.data.len());
        if let Some(d) = self.dropping.as_mut().filter(|d| d.ready) {
            for _ in 0..3 {
                let end = (d.pos + FILE_CHUNK).min(d.data.len());
                if d.pos < end {
                    out.push(C2S::DropChunk { data: hex(&d.data[d.pos..end]), last: end == d.data.len() });
                    d.pos = end;
                }
            }
            if d.pos >= d.data.len() {
                self.dropping = None;
            }
        }
        let any = !out.is_empty();
        for m in out {
            self.send(m);
        }
        for n in notes {
            self.say(pal::TITLE, n);
        }
        any
    }

    pub fn drop_transfers(&mut self) {
        self.outgoing.clear();
        self.incoming.clear();
        self.dropping = None;
        self.ground = None;
    }
}
