//! What the music player tells of itself, and how it is told what to do:
//! for the panel, and for a second one that hands its songs to the first.

use crate::Ui;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::wrapper::ConnectionExt as _;

/// Whoever plays has this selection.
pub const PLAYER: &str = "_DIALTONE_TUNES";
/// On the root: 1 or 0 for whether it plays, a space, and what.
pub const PLAYS: &str = "_DT_TUNES_PLAYS";
/// On its window: a line for each thing to do.
pub const DO: &str = "_DT_TUNES_DO";

impl Ui {
    pub fn player(&self) -> Option<Window> {
        self.conn.get_selection_owner(self.atom(PLAYER)).ok()?.reply().ok().map(|r| r.owner).filter(|o| *o != 0)
    }
    /// Whether it is playing, and what.
    pub fn plays(&self) -> Option<(bool, String)> {
        self.player()?;
        let v = self.conn.get_property(false, self.root, self.atom(PLAYS), AtomEnum::ANY, 0, 512).ok()?.reply().ok()?.value;
        let t = String::from_utf8_lossy(&v).into_owned();
        let (on, what) = t.split_once(' ')?;
        Some((on == "1", what.to_string()))
    }
    pub fn say_plays(&self, on: bool, what: &str) {
        let _ = self.conn.change_property8(PropMode::REPLACE, self.root, self.atom(PLAYS), self.atom("UTF8_STRING"), format!("{} {}", on as u8, Ui::cut(what, 200)).as_bytes());
    }
    /// `toggle`, `next`, `before`, `stop`, `show`, or `open` and a file.
    /// False if nobody is there.
    pub fn tell_player(&self, what: &str) -> bool {
        let Some(w) = self.player() else { return false };
        let _ = self.conn.change_property8(PropMode::APPEND, w, self.atom(DO), self.atom("UTF8_STRING"), format!("{what}\n").as_bytes());
        let _ = self.conn.flush();
        true
    }
}
