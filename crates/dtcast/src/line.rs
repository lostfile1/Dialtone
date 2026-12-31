//! The lines to the world: one to watch, and one to show.

use dtcast::grab::{cut, pack, tile, Grabber, Shot, What};
use dtnet::Wire;
use proto::cast::{tiles, Ask, Reply, PART_MAX};
use proto::*;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub enum News {
    /// whose it is, whether it is ours, may we show, may we say who may, may all
    Now { by: Option<String>, mine: bool, show: bool, runs: bool, open: bool },
    Size(usize, usize),
    /// which tile, and its points
    Tile(usize, Vec<u32>),
    Watched(u32),
    /// what we showed has ended, and why if not because we said so
    Ended(String),
    /// this screen is out of reach for good
    Gone(String),
    Trouble(String),
    Fine,
}

fn dial(addr: &str) -> Result<Wire, String> {
    let id = dtnet::identity().map_err(|e| e.to_string())?;
    let mut w = dtnet::dial(addr, None, Duration::from_secs(6))?;
    dtnet::login_sync(&mut w, addr, &id, &dtnet::Me { nick: dtnet::nick(), ..Default::default() })?;
    let _ = w.stream.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = w.stream.set_write_timeout(Some(Duration::from_secs(20)));
    Ok(w)
}
fn ask(w: &mut Wire, ask: Ask) -> Result<Reply, String> {
    w.send(&C2S::Cast { ask })?;
    match w.recv()? {
        S2C::Cast { reply } => Ok(reply),
        S2C::Error { text } => Err(clean_text(&text, 200)),
        _ => Err("the world sent something odd".into()),
    }
}

/// Watch for as long as the window is there. What the person asks for
/// besides showing something goes the same way.
pub fn watch(addr: String, pass: String, asks: Receiver<Ask>, tell: Sender<News>) {
    let (mut wire, mut id, mut after, mut size) = (None, u64::MAX, 0, (0, 0));
    loop {
        let r = (|| -> Result<bool, String> {
            if wire.is_none() {
                wire = Some(dial(&addr)?);
                let _ = tell.send(News::Fine);
            }
            let w = wire.as_mut().unwrap();
            for a in asks.try_iter() {
                if let Reply::No { why } = ask(w, a)? {
                    let _ = tell.send(News::Trouble(clean_text(&why, 200)));
                }
            }
            match ask(w, Ask::Watch { pass: pass.clone(), id, after })? {
                Reply::No { why } => {
                    let _ = tell.send(News::Gone(clean_text(&why, 200)));
                    return Ok(false);
                }
                Reply::Now { by, mine, show, runs, open, id: now, w, h, upto, tiles: new } => {
                    if now != id && now != 0 && (1..=cast::W_MAX).contains(&w) && (1..=cast::H_MAX).contains(&h) {
                        size = (w, h);
                        let _ = tell.send(News::Size(w, h));
                    }
                    (id, after) = (now, upto);
                    for (i, t) in new {
                        if (i as usize) < tiles(size.0, size.1) {
                            let (_, _, tw, th) = tile(i as usize, size.0, size.1);
                            if let Some(p) = unhex(&t).and_then(|t| dtwall::tile(&t, tw, th)) {
                                let _ = tell.send(News::Tile(i as usize, p.px));
                            }
                        }
                    }
                    if tell.send(News::Now { by: by.map(|b| clean_text(&b, 30)), mine, show, runs, open }).is_err() {
                        return Ok(false);
                    }
                }
                _ => {}
            }
            Ok(true)
        })();
        match r {
            Ok(true) => {}
            Ok(false) => return,
            Err(e) => {
                wire = None;
                if tell.send(News::Trouble(format!("The world doesn't answer ({e}). Trying again..."))).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_secs(3));
            }
        }
    }
}

/// Take it down, or leave that to the one that comes next.
pub const END: u8 = 1;
pub const NEXT: u8 = 2;

/// Show something until told to stop.
pub fn show(addr: String, pass: String, what: What, stop: Arc<AtomicU8>, tell: Sender<News>) {
    let still = matches!(what, What::Picture(_));
    let end = (|| -> Result<(), String> {
        let g = Grabber::new(what)?;
        let mut w = dial(&addr)?;
        let mut old: Option<Shot> = None;
        let mut told = Instant::now();
        while stop.load(Ordering::Relaxed) == 0 {
            let began = Instant::now();
            let new = if still && old.is_some() { None } else { g.take()? };
            if let Some(new) = new {
                let fresh = old.as_ref().is_none_or(|o| (o.w, o.h) != (new.w, new.h));
                let mut part: Vec<(u16, String)> = vec![];
                let (mut size, mut first) = (0, fresh);
                for i in 0..tiles(new.w, new.h) {
                    let px = cut(&new, i);
                    if !fresh && old.as_ref().is_some_and(|o| cut(o, i) == px) {
                        continue;
                    }
                    let (_, _, tw, th) = tile(i, new.w, new.h);
                    let Some(t) = pack(&px, tw, th) else { continue };
                    let t = hex(&t);
                    if size + t.len() > PART_MAX {
                        put(&mut w, &pass, &new, first, std::mem::take(&mut part), &tell)?;
                        (size, first) = (0, false);
                    }
                    size += t.len();
                    part.push((i as u16, t));
                }
                if !part.is_empty() {
                    put(&mut w, &pass, &new, first, part, &tell)?;
                    told = Instant::now();
                }
                old = Some(new);
            }
            // that we are still here, also while nothing moves
            if told.elapsed() > Duration::from_secs(3) {
                if let Some(o) = &old {
                    put(&mut w, &pass, o, false, vec![], &tell)?;
                }
                told = Instant::now();
            }
            // four a second, and never more than half of the time
            let wait = Duration::from_millis(250).saturating_sub(began.elapsed()).max(began.elapsed().min(Duration::from_secs(1)));
            std::thread::sleep(wait);
        }
        if stop.load(Ordering::Relaxed) == NEXT {
            return Ok(());
        }
        ask(&mut w, Ask::Stop { pass: pass.clone() }).map(|_| ())
    })();
    if stop.load(Ordering::Relaxed) == NEXT {
        return;
    }
    let _ = tell.send(News::Ended(end.err().unwrap_or_default()));
}
fn put(w: &mut Wire, pass: &str, s: &Shot, fresh: bool, tiles: Vec<(u16, String)>, tell: &Sender<News>) -> Result<(), String> {
    match ask(w, Ask::Show { pass: pass.into(), w: s.w, h: s.h, fresh, tiles })? {
        Reply::Shown { watch } => tell.send(News::Watched(watch)).map_err(|e| e.to_string()),
        Reply::No { why } => Err(clean_text(&why, 200)),
        _ => Ok(()),
    }
}
