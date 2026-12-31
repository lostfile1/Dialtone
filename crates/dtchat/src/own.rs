//! A connection of our own to a world, only to talk and listen.

use dtnet::{talk, Me};
use proto::*;
use std::collections::HashMap;
use std::net::TcpStream;
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

pub struct Own {
    out: TcpStream,
    sealer: Sealer,
    pub rx: Receiver<Option<S2C>>,
    pub you: u32,
    /// what the world speaks
    pub ver: u32,
    pub players: HashMap<u32, Player>,
    pub world_key: String,
    /// who wrote to us last, for /r
    pub last_from: Option<(String, String)>,
}

impl Own {
    pub fn send(&mut self, m: &C2S) {
        let _ = self.sealer.send(&mut self.out, m);
    }
}
impl Drop for Own {
    fn drop(&mut self) {
        let _ = self.out.shutdown(std::net::Shutdown::Both);
    }
}

/// Go to a world for its chat. Gives the connection and the world's name.
pub fn join(addr: &str, expect: Option<&str>, id: &Identity) -> Result<(Own, String), String> {
    let mut w = dtnet::dial(addr, expect, Duration::from_secs(8))?;
    let share = dtui::setting("share").as_deref() == Some("on");
    let me = Me { nick: dtnet::nick(), visible_to: if share { dtnet::friends().into_iter().map(|f| f.key).collect() } else { vec![] }, ..Me::default() };
    let S2C::Welcome { ver, you, players, name, .. } = dtnet::login_chat(&mut w, addr, id, &me)? else { return Err("unexpected reply".into()) };
    w.stream.set_read_timeout(None).ok();
    let dtnet::Wire { stream, mut rd, sealer, mut opener, world_key, .. } = w;
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        loop {
            match opener.recv::<S2C>(&mut rd) {
                Ok(m) => {
                    if tx.send(Some(m)).is_err() {
                        return;
                    }
                }
                Err(e) if is_news_to_us(&e) => {}
                Err(_) => break,
            }
        }
        let _ = tx.send(None);
    });
    let players = players.into_iter().map(|p| (p.id, talk::honest(p))).collect();
    Ok((Own { out: stream, sealer, rx, you, ver, players, world_key, last_from: None }, clean_text(&name, 40)))
}
