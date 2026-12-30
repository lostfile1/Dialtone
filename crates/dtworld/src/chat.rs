//! The chat window: a real window of its own beside the world, with the
//! log, who is in the room, and a line to type on. Closing it only hides
//! it; Enter in the world window brings it back.

use super::*;

pub struct Chat {
    pub win: Window,
    pub buf: Pixmap,
    pub w: i32,
    pub h: i32,
    pub open: bool,
    placed: bool,
    pub input: String,
    /// lines scrolled back from the newest
    back: usize,
}

impl Chat {
    pub fn new(ui: &Ui, h: i32) -> Res<Chat> {
        let w = 340;
        let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY;
        let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
        ui.setup_app(win, "Chat");
        let buf = ui.conn.generate_id()?;
        ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
        Ok(Chat { win, buf, w, h, open: false, placed: false, input: String::new(), back: 0 })
    }
}

impl App {
    /// Ask the window manager to bring one of our windows to the front.
    pub fn activate(&self, win: Window) {
        let ev = ClientMessageEvent::new(32, win, self.ui.atom("_NET_ACTIVE_WINDOW"), [1, x11rb::CURRENT_TIME, 0, 0, 0]);
        let _ = self.ui.conn.send_event(false, self.ui.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
    }

    /// Show the chat window; `focus` puts the keyboard there.
    pub fn open_chat(&mut self, focus: bool) {
        if !self.chat.open {
            self.chat.open = true;
            if !self.chat.placed {
                // beside the world if there is room, else over its corner
                self.chat.placed = true;
                if let Some(r) = self.ui.conn.translate_coordinates(self.win, self.ui.root, 0, 0).ok().and_then(|c| c.reply().ok()) {
                    self.pos = (r.dst_x as i32, r.dst_y as i32);
                }
                let on = self.ui.free(self.ui.screen_at(self.pos.0 + self.w / 2, self.pos.1 + self.h / 2));
                let (sw, sh) = (on.right(), on.bottom());
                let x = self.pos.0 + self.w + 8;
                let room = sw - x - 12;
                let (x, w) = if room >= 280 { (x, room.min(460)) } else { ((sw - 352).max(on.x + 1), 340) };
                let y = (self.pos.1 - 28).clamp(on.y + 1, (sh - 200).max(on.y + 1));
                let h = self.h.min(sh - y - 36).max(160);
                let _ = self.ui.conn.configure_window(self.chat.win, &ConfigureWindowAux::new().x(x).y(y).width(w as u32).height(h as u32));
            }
            let _ = self.ui.conn.map_window(self.chat.win);
        }
        self.activate(if focus { self.chat.win } else { self.win });
    }

    pub fn close_chat(&mut self) {
        self.chat.open = false;
        let _ = self.ui.conn.unmap_window(self.chat.win);
    }

    pub fn resize_chat(&mut self, w: i32, h: i32) -> Res<()> {
        if (w, h) != (self.chat.w, self.chat.h) {
            (self.chat.w, self.chat.h) = (w, h);
            let _ = self.ui.conn.free_pixmap(self.chat.buf);
            self.chat.buf = self.ui.conn.generate_id()?;
            self.ui.conn.create_pixmap(self.ui.depth, self.chat.buf, self.chat.win, w.max(1) as u16, h.max(1) as u16)?;
        }
        Ok(())
    }

    pub fn scroll_chat(&mut self, by: i32) {
        self.chat.back = (self.chat.back as i32 + by).max(0) as usize;
    }

    pub fn chat_key(&mut self, k: Key, ctrl: bool) {
        match k {
            Key::Char('v' | 'V') if ctrl => self.ask_paste(self.chat.win),
            Key::Char(c) if !ctrl && self.chat.input.len() < 900 => self.chat.input.push(c),
            Key::Backspace => {
                self.chat.input.pop();
            }
            Key::Enter => {
                let text = std::mem::take(&mut self.chat.input);
                self.chat.back = 0;
                if !text.trim().is_empty() {
                    self.pending.push(text);
                }
            }
            // back to walking about
            Key::Escape => self.activate(self.win),
            Key::Up => self.scroll_chat(1),
            Key::Down => self.scroll_chat(-1),
            Key::PageUp => self.scroll_chat(10),
            Key::PageDown => self.scroll_chat(-10),
            Key::F(n) => self.function(n),
            _ => {}
        }
    }

    pub fn draw_chat(&mut self) {
        if !self.chat.open {
            return;
        }
        let (b, w, h) = (self.chat.buf, self.chat.w, self.chat.h);
        let (ch, cw) = (self.ui.ch as i32, self.ui.cw as i32);
        let per = ((w - 28) / cw).max(8) as usize;
        // who is in the room
        let mut names: Vec<String> = match &self.screen {
            Screen::World(s) => s.players.values().map(|p| p.name.split('#').next().unwrap_or("").to_string()).collect(),
            Screen::Menu => vec![],
        };
        names.sort();
        let mut here: Vec<String> = dtui::wrap(&format!("Here: {}", names.join(", ")), per);
        here.truncate(2);
        // the line being typed may wrap; show its last three rows
        let typed = dtui::wrap(&format!("{}_", self.chat.input), per);
        let typed = &typed[typed.len().saturating_sub(3)..];
        let in_h = typed.len() as i32 * (ch + 2) + 8;
        let top = 6 + here.len() as i32 * (ch + 2) + 4;
        let log_h = (h - top - in_h - 14).max(ch + 10);
        let rows = ((log_h - 10) / (ch + 2)).max(1) as usize;
        let mut lines: Vec<(u32, String, Option<(usize, u32)>)> = vec![];
        for (col, text) in &self.log {
            let (text, mut badge) = ranks::split_badge(text);
            lines.extend(dtui::wrap(text, per).into_iter().map(|l| (*col, l, badge.take())));
        }
        self.chat.back = self.chat.back.min(lines.len().saturating_sub(rows));
        let end = lines.len() - self.chat.back;
        let start = end.saturating_sub(rows);

        let ui = &self.ui;
        ui.fill(b, pal::FACE, 0, 0, w, h);
        for (i, l) in here.iter().enumerate() {
            ui.text(b, 12, 6 + i as i32 * (ch + 2), pal::BLACK, pal::FACE, l);
        }
        ui.bevel(b, 6, top, w - 12, log_h, false, pal::PAPER);
        for (i, (col, text, badge)) in lines[start..end].iter().enumerate() {
            let y = top + 5 + i as i32 * (ch + 2);
            ui.text(b, 14, y, *col, pal::PAPER, text);
            if let Some((n, col)) = badge {
                ui.text(b, 14, y, *col, pal::PAPER, &text.chars().take(*n).collect::<String>());
            }
        }
        if self.chat.back > 0 {
            let more = format!(" {} newer below ", self.chat.back);
            ui.text(b, w - 14 - ui.text_w(&more), top + log_h - ch - 4, pal::BLACK, ui.theme.accent, &more);
        }
        let iy = top + log_h + 6;
        ui.bevel(b, 6, iy, w - 12, in_h, false, pal::FIELD);
        for (i, l) in typed.iter().enumerate() {
            ui.text(b, 14, iy + 4 + i as i32 * (ch + 2), pal::BLACK, pal::FIELD, l);
        }
        let _ = ui.conn.copy_area(b, self.chat.win, ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
    }
}
