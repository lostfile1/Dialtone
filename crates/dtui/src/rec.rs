//! What the screen recorder tells of itself, for the panel.

use crate::Ui;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::wrapper::ConnectionExt as _;

/// Whoever records has this selection.
pub const RECORDS: &str = "_DIALTONE_RECORDS";
/// Something here on its window means: stop.
pub const STOP: &str = "_DT_REC_STOP";

impl Ui {
    pub fn recorder(&self) -> Option<Window> {
        self.conn.get_selection_owner(self.atom(RECORDS)).ok()?.reply().ok().map(|r| r.owner).filter(|o| *o != 0)
    }
    /// False if nobody records.
    pub fn stop_recorder(&self) -> bool {
        let Some(w) = self.recorder() else { return false };
        let _ = self.conn.change_property8(PropMode::REPLACE, w, self.atom(STOP), AtomEnum::STRING, b"1");
        let _ = self.conn.flush();
        true
    }
}
