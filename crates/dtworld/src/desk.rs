//! The window for things people work on together: whiteboards and shared
//! documents. It stays open while you walk around the world.

use super::*;
use proto::doc::{shift, DocView};

/// Drawing colours; the same eight as the wardrobe's dyes, but readable on
/// white.
pub const INK: [u32; 8] = [0x1c1a18, 0xc03028, 0x2050c0, 0x208040, 0xe08020, 0x7a30a0, 0x18a0a0, 0xe0408a];
const WIDTHS: [u8; 3] = [2, 5, 12];
const BAR: i32 = 36;
const FOOT: i32 = 22;

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Pen,
    Text,
    Rubber,
}

pub struct Board {
    strokes: Vec<Stroke>,
    /// ours, drawn but not yet confirmed by the world
    hopeful: Vec<Stroke>,
    tool: Tool,
    color: u8,
    width: u8,
    /// the line under the pen right now
    line: Vec<(i16, i16)>,
    typing: Option<(i16, i16, String)>,
    wipe_asked: bool,
}

pub struct Paper {
    doc: DocView,
    /// first row shown
    top: usize,
    /// other people's cursors
    others: HashMap<u32, usize>,
    told: usize,
    last_sent: Instant,
    follow: bool,
}

pub enum Work {
    Board(Board),
    Paper(Paper),
}

pub struct Open {
    id: String,
    name: String,
    can_edit: bool,
    people: Vec<(u32, String)>,
    work: Work,
}

pub struct Desk {
    pub win: Window,
    buf: Pixmap,
    pen: Gcontext,
    w: i32,
    h: i32,
    pub open: Option<Open>,
    note: String,
    pub dirty: bool,
}

impl Desk {
    pub fn new(ui: &Ui) -> Res<Desk> {
        let (w, h) = (700, 530);
        let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::BUTTON_MOTION | EventMask::STRUCTURE_NOTIFY;
        let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
        ui.setup_app(win, "Board");
        let buf = ui.conn.generate_id()?;
        ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
        let pen = ui.conn.generate_id()?;
        ui.conn.create_gc(pen, win, &CreateGCAux::new().cap_style(CapStyle::ROUND).join_style(JoinStyle::ROUND).graphics_exposures(0))?;
        Ok(Desk { win, buf, pen, w, h, open: None, note: String::new(), dirty: false })
    }

    /// Where the board sits in the window: x, y, width, height.
    fn sheet(&self) -> (i32, i32, i32, i32) {
        let (rw, rh) = ((self.w - 16).max(32), (self.h - BAR - FOOT - 12).max(20));
        let w = rw.min(rh * BOARD_W / BOARD_H);
        let h = w * BOARD_H / BOARD_W;
        ((self.w - w) / 2, BAR + 4 + (rh - h) / 2, w, h)
    }

    fn to_board(&self, x: i32, y: i32) -> (i16, i16) {
        let (sx, sy, sw, sh) = self.sheet();
        (((x - sx) * BOARD_W / sw).clamp(0, BOARD_W) as i16, ((y - sy) * BOARD_H / sh).clamp(0, BOARD_H) as i16)
    }

    fn cols(&self, ui: &Ui) -> usize {
        ((self.w - 44) / ui.cw as i32).max(8) as usize
    }
    fn rows(&self, ui: &Ui) -> usize {
        ((self.h - BAR - FOOT - 22) / (ui.ch as i32 + 3)).max(1) as usize
    }
}

/// Break text into the rows we show: (first, past last) of each.
fn layout(t: &[char], cols: usize) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut a = 0;
    loop {
        let end = t[a..].iter().position(|c| *c == '\n').map(|n| a + n).unwrap_or(t.len());
        while end - a > cols {
            // break after the last space that fits
            let cut = (a + 1..=a + cols).rev().find(|i| t[i - 1] == ' ').unwrap_or(a + cols);
            out.push((a, cut));
            a = cut;
        }
        out.push((a, end));
        if end == t.len() {
            return out;
        }
        a = end + 1;
    }
}

fn row_of(rows: &[(usize, usize)], at: usize) -> usize {
    rows.iter().rposition(|r| r.0 <= at).unwrap_or(0)
}

/// Is (x, y) within `near` of a stroke?
fn touches(s: &Stroke, x: i16, y: i16, near: f32) -> bool {
    let (x, y) = (x as f32, y as f32);
    if let Some(t) = &s.text {
        let (tx, ty) = (s.pts[0].0 as f32, s.pts[0].1 as f32);
        return x >= tx && x <= tx + t.len() as f32 * 13.0 && y >= ty && y <= ty + 22.0;
    }
    let near = near + s.width as f32 / 2.0;
    let dot = [s.pts[0], s.pts[0]];
    let pairs: &[(i16, i16)] = if s.pts.len() == 1 { &dot } else { &s.pts };
    pairs.windows(2).any(|p| {
        let (ax, ay, bx, by) = (p[0].0 as f32, p[0].1 as f32, p[1].0 as f32, p[1].1 as f32);
        let (dx, dy) = (bx - ax, by - ay);
        let len = dx * dx + dy * dy;
        let t = if len == 0.0 { 0.0 } else { (((x - ax) * dx + (y - ay) * dy) / len).clamp(0.0, 1.0) };
        (ax + t * dx - x).hypot(ay + t * dy - y) <= near
    })
}

const BOARD_BUTTONS: [&str; 6] = ["Pen", "Text", "Rubber", "Undo", "Wipe", "Save PNG"];

impl App {
    /// Where the toolbar's words are: x and width of button `i`.
    fn tool_x(&self, i: usize) -> (i32, i32) {
        let w = |i: usize| self.ui.text_w(BOARD_BUTTONS[i]) + 14;
        (8 + (0..i).map(|j| w(j) + 4).sum::<i32>(), w(i))
    }
    fn swatch_x(&self, i: usize) -> i32 {
        let (x, w) = self.tool_x(BOARD_BUTTONS.len() - 1);
        x + w + 12 + i as i32 * 22
    }

    fn sit_down(&mut self, id: String, name: String, can_edit: bool, work: Work) {
        let name = clean_text(&name, 40);
        self.ui.set_title(self.desk.win, &format!("{name} - {}", if matches!(work, Work::Board(_)) { "Whiteboard" } else { "Document" }));
        let fresh = self.desk.open.is_none();
        let people = self.desk.open.take().filter(|o| o.id == id).map(|o| o.people).unwrap_or_default();
        self.desk.open = Some(Open { id, name, can_edit, people, work });
        self.desk.note.clear();
        self.desk.dirty = true;
        if fresh {
            let _ = self.ui.conn.map_window(self.desk.win);
        }
        self.activate(self.desk.win);
    }

    pub fn close_desk(&mut self) {
        if self.desk.open.take().is_some() {
            self.send(C2S::CloseThing);
            let _ = self.ui.conn.unmap_window(self.desk.win);
        }
    }

    pub fn resize_desk(&mut self, w: i32, h: i32) -> Res<()> {
        if (w, h) != (self.desk.w, self.desk.h) {
            (self.desk.w, self.desk.h) = (w, h);
            let _ = self.ui.conn.free_pixmap(self.desk.buf);
            self.desk.buf = self.ui.conn.generate_id()?;
            self.ui.conn.create_pixmap(self.ui.depth, self.desk.buf, self.desk.win, w.max(1) as u16, h.max(1) as u16)?;
            self.desk.dirty = true;
        }
        Ok(())
    }

    // ---- from the world ----
    pub fn desk_msg(&mut self, m: S2C) {
        self.desk.dirty = true;
        let me = self.me.clone();
        match m {
            S2C::Board { id, name, can_edit, strokes } => {
                let strokes = strokes.into_iter().filter(|s| s.ok()).collect();
                // a refresh of the board already open keeps the tool in hand
                let (tool, color, width) = match &self.desk.open {
                    Some(Open { work: Work::Board(b), .. }) => (b.tool, b.color, b.width),
                    _ => (Tool::Pen, 0, WIDTHS[1]),
                };
                self.sit_down(id, name, can_edit, Work::Board(Board { strokes, hopeful: vec![], tool, color, width, line: vec![], typing: None, wipe_asked: false }));
            }
            S2C::Doc { id, name, can_edit, rev, text } => {
                let mut doc = DocView::new(rev, &text);
                let mut top = 0;
                if let Some(Open { id: old, work: Work::Paper(p), .. }) = &self.desk.open {
                    if *old == id {
                        doc.cursor = p.doc.cursor.min(doc.text.len());
                        top = p.top;
                    }
                }
                self.sit_down(id, name, can_edit, Work::Paper(Paper { doc, top, others: HashMap::new(), told: usize::MAX, last_sent: Instant::now(), follow: false }));
            }
            S2C::ThingGone { id } => {
                if self.desk.open.as_ref().is_some_and(|o| o.id == id) {
                    let n = self.desk.open.take().map(|o| o.name).unwrap_or_default();
                    let _ = self.ui.conn.unmap_window(self.desk.win);
                    self.say(pal::HOT, format!("{n} was cleared away."));
                }
            }
            m => {
                let Some(o) = self.desk.open.as_mut() else { return };
                match (m, &mut o.work) {
                    (S2C::Seats { id, people, can_edit }, w) if id == o.id => {
                        o.people = people.into_iter().map(|(i, n)| (i, clean_text(&n, 30))).collect();
                        o.can_edit = can_edit;
                        if let Work::Paper(p) = w {
                            p.others.retain(|k, _| o.people.iter().any(|q| q.0 == *k));
                            // newcomers need to hear where we are
                            p.told = usize::MAX;
                        }
                    }
                    (S2C::Drawn { id, stroke }, Work::Board(b)) if id == o.id => {
                        if stroke.by == me && !b.hopeful.is_empty() {
                            b.hopeful.remove(0);
                        }
                        if stroke.ok() {
                            b.strokes.push(stroke);
                        }
                    }
                    (S2C::Erased { id, stroke }, Work::Board(b)) if id == o.id => b.strokes.retain(|s| s.id != stroke),
                    (S2C::Wiped { id }, Work::Board(b)) if id == o.id => b.strokes.clear(),
                    (S2C::Edited { id, splice, mine }, Work::Paper(p)) if id == o.id => {
                        if let Some(moved) = p.doc.incoming(&splice, mine) {
                            for c in p.others.values_mut() {
                                *c = shift(*c, &moved);
                            }
                        }
                    }
                    (S2C::Cursor { id, who, pos }, Work::Paper(p)) if id == o.id => {
                        p.others.insert(who, pos);
                    }
                    _ => {}
                }
            }
        }
    }

    /// Send what is waiting: one text edit at a time, and our cursor.
    pub fn pump_desk(&mut self) {
        let Some(Open { work: Work::Paper(p), .. }) = self.desk.open.as_mut() else { return };
        if p.last_sent.elapsed() < Duration::from_millis(40) {
            return;
        }
        let mut out = vec![];
        if let Some((rev, splice)) = p.doc.outgoing() {
            out.push(C2S::Edit { rev, splice });
        }
        if p.told != p.doc.cursor && p.last_sent.elapsed() > Duration::from_millis(150) {
            p.told = p.doc.cursor;
            out.push(C2S::Cursor { pos: p.doc.cursor });
        }
        if !out.is_empty() {
            p.last_sent = Instant::now();
        }
        for m in out {
            self.send(m);
        }
    }

    // ---- mouse ----
    pub fn desk_press(&mut self, x: i32, y: i32, button: u8) {
        self.desk.dirty = true;
        let cols = self.desk.cols(&self.ui);
        let rows = self.desk.rows(&self.ui);
        let bar_hit = (0..BOARD_BUTTONS.len()).find(|i| { let (bx, bw) = self.tool_x(*i); x >= bx && x < bx + bw });
        let swatch = (0..INK.len() + WIDTHS.len()).find(|i| { let sx = self.swatch_x(*i); x >= sx && x < sx + 20 });
        let pt = self.desk.to_board(x, y);
        let (cw, ch) = (self.ui.cw as i32, self.ui.ch as i32);
        let Some(o) = self.desk.open.as_mut() else { return };
        match &mut o.work {
            Work::Paper(p) => {
                let lines = layout(&p.doc.text, cols);
                match button {
                    4 => p.top = p.top.saturating_sub(3),
                    5 => p.top = (p.top + 3).min(lines.len().saturating_sub(rows)),
                    _ if y < BAR => {
                        if x >= 8 && x < 8 + 10 * cw + 14 {
                            self.save_desk();
                        }
                    }
                    _ => {
                        let r = (p.top + ((y - BAR - 8).max(0) / (ch + 3)) as usize).min(lines.len() - 1);
                        let c = ((x - 20 + cw / 2).max(0) / cw) as usize;
                        p.doc.cursor = (lines[r].0 + c).min(lines[r].1);
                    }
                }
            }
            Work::Board(_) => {
                if button != 1 {
                    return;
                }
                self.finish_text();
                let Some(Open { can_edit, work: Work::Board(b2), .. }) = self.desk.open.as_mut() else { return };
                let b = b2;
                let can_edit = *can_edit;
                let was_asked = std::mem::take(&mut b.wipe_asked);
                self.desk.note.clear();
                if y < BAR {
                    match (bar_hit, swatch) {
                        (Some(0), _) => b.tool = Tool::Pen,
                        (Some(1), _) => b.tool = Tool::Text,
                        (Some(2), _) => b.tool = Tool::Rubber,
                        (Some(3), _) => {
                            // your own last mark, never someone else's
                            if let Some(i) = b.strokes.iter().rposition(|s| s.by == self.me) {
                                let id = b.strokes[i].id;
                                self.send(C2S::Erase { stroke: id });
                            }
                        }
                        (Some(4), _) if !can_edit => {}
                        (Some(4), _) if was_asked => self.send(C2S::Wipe),
                        (Some(4), _) => {
                            b.wipe_asked = true;
                            self.desk.note = "Wipe it clean for everyone? Press Wipe again.".into();
                        }
                        (Some(_), _) => self.save_desk(),
                        (_, Some(i)) if i < INK.len() => b.color = i as u8,
                        (_, Some(i)) => b.width = WIDTHS[i - INK.len()],
                        _ => {}
                    }
                    return;
                }
                if !can_edit {
                    return;
                }
                match b.tool {
                    Tool::Pen => b.line = vec![pt],
                    Tool::Text => b.typing = Some((pt.0.min(BOARD_W as i16 - 20), pt.1.min(BOARD_H as i16 - 24), String::new())),
                    Tool::Rubber => self.rub(pt),
                }
            }
        }
    }

    pub fn desk_drag(&mut self, x: i32, y: i32) {
        let pt = self.desk.to_board(x, y);
        let Some(Open { can_edit: true, work: Work::Board(b), .. }) = self.desk.open.as_mut() else { return };
        match b.tool {
            Tool::Pen if !b.line.is_empty() => {
                let l = b.line[b.line.len() - 1];
                if (l.0 - pt.0).abs() + (l.1 - pt.1).abs() >= 3 {
                    b.line.push(pt);
                    self.desk.dirty = true;
                    // a very long line goes out in pieces
                    if b.line.len() >= POINTS_MAX {
                        self.lift_pen();
                        if let Some(Open { work: Work::Board(b), .. }) = self.desk.open.as_mut() {
                            b.line = vec![pt];
                        }
                    }
                }
            }
            Tool::Rubber => self.rub(pt),
            _ => {}
        }
    }

    pub fn lift_pen(&mut self) {
        let Some(Open { work: Work::Board(b), .. }) = self.desk.open.as_mut() else { return };
        if b.line.is_empty() {
            return;
        }
        let s = Stroke { id: 0, by: String::new(), color: b.color, width: b.width, pts: std::mem::take(&mut b.line), text: None };
        b.hopeful.push(s.clone());
        self.desk.dirty = true;
        self.send(C2S::Draw { stroke: s });
    }

    fn finish_text(&mut self) {
        let Some(Open { work: Work::Board(b), .. }) = self.desk.open.as_mut() else { return };
        let Some((x, y, t)) = b.typing.take().filter(|t| !t.2.trim().is_empty()) else { return };
        let s = Stroke { id: 0, by: String::new(), color: b.color, width: b.width, pts: vec![(x, y)], text: Some(t) };
        b.hopeful.push(s.clone());
        self.send(C2S::Draw { stroke: s });
    }

    fn rub(&mut self, (x, y): (i16, i16)) {
        let Some(Open { work: Work::Board(b), .. }) = self.desk.open.as_mut() else { return };
        let gone: Vec<u32> = b.strokes.iter().filter(|s| touches(s, x, y, 8.0)).map(|s| s.id).collect();
        b.strokes.retain(|s| !gone.contains(&s.id));
        self.desk.dirty |= !gone.is_empty();
        for stroke in gone {
            self.send(C2S::Erase { stroke });
        }
    }

    // ---- keys ----
    pub fn desk_key(&mut self, k: Key, ctrl: bool, time: u32) {
        self.desk.dirty = true;
        let cols = self.desk.cols(&self.ui);
        let page = self.desk.rows(&self.ui);
        let Some(o) = self.desk.open.as_mut() else { return };
        let can_edit = o.can_edit;
        match &mut o.work {
            Work::Board(b) => match (k, b.typing.as_mut()) {
                (Key::Char(c), Some(t)) if !ctrl && t.2.len() < 120 => t.2.push(c),
                (Key::Backspace, Some(t)) => {
                    t.2.pop();
                }
                (Key::Enter, Some(_)) => self.finish_text(),
                (Key::Escape, Some(_)) => b.typing = None,
                (Key::Escape, None) => self.activate(self.win),
                _ => {}
            },
            Work::Paper(p) => {
                let d = &mut p.doc;
                p.follow = true;
                let at = d.cursor;
                let lines = layout(&d.text, cols);
                let r = row_of(&lines, at);
                let col = at - lines[r].0;
                let go = |r: usize| { let r = r.min(lines.len() - 1); (lines[r].0 + col).min(lines[r].1) };
                match k {
                    Key::Left => d.cursor = at.saturating_sub(1),
                    Key::Right => d.cursor = (at + 1).min(d.text.len()),
                    Key::Up => d.cursor = go(r.saturating_sub(1)),
                    Key::Down => d.cursor = go(r + 1),
                    Key::PageUp => d.cursor = go(r.saturating_sub(page)),
                    Key::PageDown => d.cursor = go(r + page),
                    Key::Home => d.cursor = if ctrl { 0 } else { lines[r].0 },
                    Key::End => d.cursor = if ctrl { d.text.len() } else { lines[r].1 },
                    Key::Escape => self.activate(self.win),
                    Key::Char('s') if ctrl => self.save_desk(),
                    _ if !can_edit => self.desk.note = "You can read this one, but not change it.".into(),
                    Key::Char('v') if ctrl => {
                        // ask whoever holds the clipboard; it answers later
                        let _ = self.ui.conn.convert_selection(self.desk.win, self.ui.atom("CLIPBOARD"), self.ui.atom("UTF8_STRING"), self.ui.atom("_DT_PASTE"), time);
                    }
                    Key::Char(c) if !ctrl => d.edit(at, 0, &c.to_string()),
                    Key::Enter => d.edit(at, 0, "\n"),
                    Key::Tab => d.edit(at, 0, "    "),
                    Key::Backspace if at > 0 => d.edit(at - 1, 1, ""),
                    Key::Delete if at < d.text.len() => d.edit(at, 1, ""),
                    _ => {}
                }
            }
        }
    }

    /// The clipboard has answered.
    pub fn pasted(&mut self, property: Atom) {
        if property == x11rb::NONE {
            return;
        }
        let Some(v) = self.ui.conn.get_property(true, self.desk.win, property, AtomEnum::ANY, 0, 64 * 1024).ok().and_then(|c| c.reply().ok()).filter(|r| r.format == 8) else { return };
        let text: String = String::from_utf8_lossy(&v.value).replace("\r\n", "\n").replace('\t', "    ").chars().filter(|c| *c == '\n' || !c.is_control()).take(proto::doc::INSERT_MAX).collect();
        if let Some(Open { can_edit: true, work: Work::Paper(p), .. }) = self.desk.open.as_mut() {
            let at = p.doc.cursor;
            p.doc.edit(at, 0, &text);
            p.follow = true;
            self.desk.dirty = true;
        }
    }

    // ---- keeping a copy ----
    fn save_desk(&mut self) {
        let Some(o) = &self.desk.open else { return };
        let dir = dtnet::home().join("Dialtone").join("Saved");
        let r = match &o.work {
            Work::Paper(p) => {
                let path = dtnet::fresh_path(&dir, &format!("{}.txt", o.name));
                std::fs::write(&path, p.doc.text.iter().collect::<String>()).map(|_| path).map_err(|e| e.to_string())
            }
            Work::Board(b) => {
                let path = dtnet::fresh_path(&dir, &format!("{}.png", o.name));
                self.snapshot(b).and_then(|rgb| dtnet::save_png(&path, BOARD_W as u32, BOARD_H as u32, &rgb)).map(|_| path)
            }
        };
        self.desk.note = match r {
            Ok(p) => format!("Saved {}", p.display()),
            Err(e) => format!("Could not save: {e}"),
        };
    }

    /// Draw the board at full size and read the picture back.
    fn snapshot(&self, b: &Board) -> Result<Vec<u8>, String> {
        let c = &self.ui.conn;
        let e = |x: &dyn std::fmt::Display| x.to_string();
        let setup = c.setup();
        if self.ui.depth < 24 || setup.image_byte_order != ImageOrder::LSB_FIRST || !setup.pixmap_formats.iter().any(|f| f.depth == self.ui.depth && f.bits_per_pixel == 32) {
            return Err("this screen's colour format isn't supported".into());
        }
        let p = c.generate_id().map_err(|x| e(&x))?;
        c.create_pixmap(self.ui.depth, p, self.desk.win, BOARD_W as u16, BOARD_H as u16).map_err(|x| e(&x))?;
        self.ui.fill(p, pal::WHITE, 0, 0, BOARD_W, BOARD_H);
        for s in b.strokes.iter().chain(&b.hopeful) {
            self.draw_stroke(p, s, 0, 0, BOARD_W);
        }
        let img = c.get_image(ImageFormat::Z_PIXMAP, p, 0, 0, BOARD_W as u16, BOARD_H as u16, !0).map_err(|x| e(&x))?.reply().map_err(|x| e(&x));
        let _ = c.free_pixmap(p);
        Ok(img?.data.chunks_exact(4).flat_map(|q| [q[2], q[1], q[0]]).collect())
    }

    // ---- drawing ----
    fn draw_stroke(&self, d: Drawable, s: &Stroke, ox: i32, oy: i32, w: i32) {
        let at = |p: &(i16, i16)| (ox + p.0 as i32 * w / BOARD_W, oy + p.1 as i32 * w / BOARD_W);
        let ink = INK[s.color as usize % INK.len()];
        if let Some(t) = &s.text {
            let (x, y) = at(&s.pts[0]);
            return self.ui.text(d, x, y, ink, pal::WHITE, t);
        }
        let width = (s.width as i32 * w / BOARD_W).max(1);
        let _ = self.ui.conn.change_gc(self.desk.pen, &ChangeGCAux::new().foreground(ink).line_width(width as u32));
        let mut pts: Vec<Point> = s.pts.iter().map(|p| { let (x, y) = at(p); Point { x: x as i16, y: y as i16 } }).collect();
        if pts.len() == 1 {
            pts.push(pts[0]);
        }
        let _ = self.ui.conn.poly_line(CoordMode::ORIGIN, d, self.desk.pen, &pts);
    }

    pub fn draw_desk(&mut self) {
        if !std::mem::take(&mut self.desk.dirty) {
            return;
        }
        let (cols, vis) = (self.desk.cols(&self.ui), self.desk.rows(&self.ui));
        if let Some(Open { work: Work::Paper(p), .. }) = self.desk.open.as_mut() {
            let lines = layout(&p.doc.text, cols);
            if std::mem::take(&mut p.follow) {
                let r = row_of(&lines, p.doc.cursor);
                p.top = p.top.min(r).max((r + 1).saturating_sub(vis));
            }
            p.top = p.top.min(lines.len() - 1);
        }
        let Some(o) = &self.desk.open else { return };
        let ui = &self.ui;
        let (b, w, h) = (self.desk.buf, self.desk.w, self.desk.h);
        let (ch, cw) = (ui.ch as i32, ui.cw as i32);
        ui.fill(b, pal::FACE, 0, 0, w, h);
        match &o.work {
            Work::Board(bd) => {
                let (x, y, sw, sh) = self.desk.sheet();
                ui.bevel(b, x - 3, y - 3, sw + 6, sh + 6, false, pal::WHITE);
                for s in bd.strokes.iter().chain(&bd.hopeful) {
                    self.draw_stroke(b, s, x, y, sw);
                }
                if !bd.line.is_empty() {
                    self.draw_stroke(b, &Stroke { id: 0, by: String::new(), color: bd.color, width: bd.width, pts: bd.line.clone(), text: None }, x, y, sw);
                }
                if let Some((tx, ty, t)) = &bd.typing {
                    self.draw_stroke(b, &Stroke { id: 0, by: String::new(), color: bd.color, width: 1, pts: vec![(*tx, *ty)], text: Some(format!("{t}_")) }, x, y, sw);
                }
                // the frame and toolbar go on top of anything that spilled
                ui.fill(b, pal::FACE, 0, 0, w, BAR);
                ui.fill(b, pal::FACE, 0, h - FOOT, w, FOOT);
                ui.fill(b, pal::FACE, x + sw + 3, BAR, w, h);
                for (i, label) in BOARD_BUTTONS.iter().enumerate() {
                    let (bx, bw) = self.tool_x(i);
                    let down = matches!((i, bd.tool), (0, Tool::Pen) | (1, Tool::Text) | (2, Tool::Rubber)) || (i == 4 && bd.wipe_asked);
                    ui.button(b, bx, 6, bw, BAR - 12, label, down);
                }
                for (i, c) in INK.iter().enumerate() {
                    let sx = self.swatch_x(i);
                    ui.fill(b, if bd.color as usize == i { pal::HOT } else { pal::DARK }, sx, 8, 20, 20);
                    ui.fill(b, *c, sx + 3, 11, 14, 14);
                }
                for (i, n) in WIDTHS.iter().enumerate() {
                    let sx = self.swatch_x(INK.len() + i);
                    ui.bevel(b, sx, 8, 20, 20, bd.width != *n, pal::FACE);
                    let n = *n as i32;
                    ui.fill(b, pal::BLACK, sx + 10 - n / 2, 18 - n / 2, n, n);
                }
            }
            Work::Paper(p) => {
                ui.button(b, 8, 6, 10 * cw + 14, BAR - 12, "Save copy", false);
                ui.bevel(b, 8, BAR, w - 16, h - BAR - FOOT - 6, false, pal::PAPER);
                let lines = layout(&p.doc.text, cols);
                let spot = |at: usize| {
                    let r = row_of(&lines, at);
                    (r >= p.top && r < p.top + vis).then(|| (20 + (at - lines[r].0).min(cols) as i32 * cw, BAR + 8 + (r - p.top) as i32 * (ch + 3)))
                };
                for (i, (s, e)) in lines.iter().skip(p.top).take(vis).enumerate() {
                    ui.text(b, 20, BAR + 8 + i as i32 * (ch + 3), pal::BLACK, pal::PAPER, &p.doc.text[*s..*e].iter().collect::<String>());
                }
                if let Some((x, y)) = spot(p.doc.cursor) {
                    ui.fill(b, pal::BLACK, x - 1, y - 1, 2, ch + 2);
                }
                for (who, at) in &p.others {
                    let Some((_, name)) = o.people.iter().find(|q| q.0 == *who) else { continue };
                    if let Some((x, y)) = spot((*at).min(p.doc.text.len())) {
                        let ink = INK[1 + *who as usize % (INK.len() - 1)];
                        ui.fill(b, ink, x - 1, y - 1, 2, ch + 2);
                        ui.fill(b, ink, x - 1, y - 4, 6, 4);
                        // their name, small enough to stay out of the way
                        let nick = name.split('#').next().unwrap_or("");
                        ui.text(b, (x + 6).min(w - 14 - ui.text_w(nick)), y - ch + 1, pal::WHITE, ink, nick);
                    }
                }
                let words = p.doc.text.split(|c| c.is_whitespace()).filter(|x| !x.is_empty()).count();
                let info = format!("{words} words");
                ui.text(b, w - 14 - ui.text_w(&info), 6 + (BAR - 12 - ch) / 2, pal::SHADE, pal::FACE, &info);
            }
        }
        let names: Vec<&str> = o.people.iter().map(|p| p.1.split('#').next().unwrap_or("")).collect();
        let foot = if !self.desk.note.is_empty() { self.desk.note.clone() } else { format!("{}Here: {}", if o.can_edit { "" } else { "Read only.  " }, names.join(", ")) };
        ui.text(b, 12, h - FOOT + 3, pal::BLACK, pal::FACE, &foot.chars().take(((w - 24) / cw).max(4) as usize).collect::<String>());
        let _ = ui.conn.copy_area(b, self.desk.win, ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn l(s: &str, c: usize) -> Vec<(usize, usize)> {
        layout(&s.chars().collect::<Vec<_>>(), c)
    }
    #[test]
    fn rows() {
        assert_eq!(l("", 10), vec![(0, 0)]);
        assert_eq!(l("ab\n", 10), vec![(0, 2), (3, 3)]);
        assert_eq!(l("hello big world", 10), vec![(0, 10), (10, 15)]);
        assert_eq!(l("aaaaaaaaaaaa", 5), vec![(0, 5), (5, 10), (10, 12)]);
        assert_eq!(row_of(&l("ab\ncd", 10), 3), 1);
    }
}
