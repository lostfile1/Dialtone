//! The game window at a chess table, a card table and a sketching easel.

use super::games::{Play, H, W};
use super::*;
use dtsound::Fx;
use proto::cards::{self, rank_name, suit, wild, SUITS};
use proto::chess;
use proto::club::{Ask, Phase, View, GUESS_MAX};

/// where the column of seats and buttons starts
const SIDE: i32 = 452;
const CELL: i32 = 50;
const BX: i32 = 18;
const BY: i32 = 18;
/// the drawing on the easel, at half its size
const EX: i32 = 14;
const EY: i32 = 38;
const CW: i32 = 52;
const CH: i32 = 72;
const FELT: u32 = 0x2c7a4a;

pub struct Club {
    pub piece: u32,
    view: View,
    got: Instant,
    /// the chess piece in hand, and where it wants to go while we ask what
    /// it should become
    pick: Option<u8>,
    promote: Option<(u8, u8)>,
    /// the eight in hand while we ask for a suit
    eight: Option<u8>,
    strokes: Vec<Stroke>,
    said: Vec<(u32, String)>,
    input: String,
    pen: Vec<(i16, i16)>,
    color: u8,
    width: u8,
}

type Button = (i32, i32, i32, String, Act);

#[derive(Clone)]
enum Act {
    Send(Ask),
    Color(u8),
    Width(u8),
    Into(u8),
    Suit(u8),
}

fn short(n: &str) -> String {
    n.split('#').next().unwrap_or("").chars().take(16).collect()
}

/// Each piece as blocks in a square of 32, light part only.
fn shape(k: u8) -> &'static [(i32, i32, i32, i32)] {
    match k {
        chess::PAWN => &[(13, 7, 6, 2), (11, 9, 10, 5), (14, 14, 4, 6), (11, 20, 10, 3), (8, 24, 16, 3)],
        chess::ROOK => &[(8, 5, 4, 4), (14, 5, 4, 4), (20, 5, 4, 4), (8, 9, 16, 3), (11, 13, 10, 8), (8, 22, 16, 2), (6, 25, 20, 3)],
        chess::KNIGHT => &[(14, 3, 3, 4), (11, 6, 11, 5), (7, 10, 10, 4), (14, 11, 10, 9), (17, 8, 7, 5), (10, 21, 14, 2), (7, 24, 18, 4)],
        chess::BISHOP => &[(14, 2, 4, 3), (12, 6, 8, 3), (10, 9, 12, 6), (12, 15, 8, 2), (14, 18, 4, 3), (10, 22, 12, 2), (7, 25, 18, 3)],
        chess::QUEEN => &[(5, 6, 3, 9), (10, 4, 3, 11), (15, 3, 2, 12), (19, 4, 3, 11), (24, 6, 3, 9), (7, 14, 18, 5), (10, 20, 12, 2), (8, 23, 16, 2), (6, 26, 20, 2)],
        _ => &[(14, 1, 4, 8), (11, 3, 10, 3), (7, 10, 18, 7), (10, 17, 12, 3), (10, 21, 12, 2), (6, 25, 20, 3)],
    }
}

impl Club {
    fn buttons(&self) -> Vec<Button> {
        let mut v: Vec<Button> = vec![];
        let b = |x: i32, y: i32, w: i32, t: &str, a: Act| (x, y, w, t.to_string(), a);
        match &self.view {
            View::Chess { game, seats, you, end, gave_up } => {
                match you {
                    None => {
                        for (i, t) in ["Sit: white (starts)", "Sit: black"].iter().enumerate().filter(|s| seats[s.0].is_none()) {
                            v.push(b(SIDE, 112 + i as i32 * 30, 250, t, Act::Send(Ask::Sit { seat: i as u8 })));
                        }
                    }
                    Some(me) => {
                        let other = &seats[1 - *me as usize];
                        match other.as_deref() {
                            None => v.push(b(SIDE, 112, 250, "Play the computer", Act::Send(Ask::Computer { seat: 0 }))),
                            Some("The computer") => v.push(b(SIDE, 112, 250, "Send computer away", Act::Send(Ask::Computer { seat: 0 }))),
                            _ => {}
                        }
                        let under_way = game.last.is_some() && end.is_none() && gave_up.is_none() && other.is_some();
                        v.push(b(SIDE, 142, 250, if under_way { "Give up" } else { "Set out again" }, Act::Send(Ask::Again)));
                        v.push(b(SIDE, 172, 250, "Stand up", Act::Send(Ask::Stand)));
                    }
                }
                if self.promote.is_some() {
                    for (i, (t, k)) in [("Queen", chess::QUEEN), ("Knight", chess::KNIGHT), ("Rook", chess::ROOK), ("Bishop", chess::BISHOP)].iter().enumerate() {
                        v.push(b(SIDE + i as i32 % 2 * 128, 304 + i as i32 / 2 * 30, 122, t, Act::Into(*k)));
                    }
                }
            }
            View::Cards { table, seats, bots, you, .. } => {
                let playing = table.as_ref().is_some_and(|t| t.won.is_none());
                for i in 0..cards::SEATS {
                    let y = 26 + i as i32 * 46;
                    let i8 = i as u8;
                    if you.is_none() && (seats[i].is_none() || bots[i]) {
                        v.push(b(SIDE + 190, y + 4, 96, if bots[i] { "Take over" } else { "Sit here" }, Act::Send(Ask::Sit { seat: i8 })));
                    } else if you.is_some() && seats[i].is_none() {
                        v.push(b(SIDE + 190, y + 4, 96, "Computer", Act::Send(Ask::Computer { seat: i8 })));
                    } else if you.is_some() && bots[i] && !playing {
                        v.push(b(SIDE + 190, y + 4, 96, "Send away", Act::Send(Ask::Computer { seat: i8 })));
                    }
                }
                if let Some(me) = you {
                    if self.eight.is_some() {
                        for (i, s) in SUITS.iter().enumerate() {
                            v.push(b(SIDE + i as i32 % 2 * 146, 232 + i as i32 / 2 * 30, 140, s, Act::Suit(i as u8)));
                        }
                    } else {
                        if !playing {
                            v.push(b(SIDE, 232, 140, "Deal", Act::Send(Ask::Again)));
                        } else if table.as_ref().is_some_and(|t| t.turn == *me) {
                            v.push(b(SIDE, 232, 140, if table.as_ref().unwrap().drew { "Pass" } else { "Draw a card" }, Act::Send(Ask::Draw)));
                        }
                        v.push(b(SIDE + 146, 232, 140, "Stand up", Act::Send(Ask::Stand)));
                    }
                }
            }
            View::Sketch { you, drawer, phase, can_skip, .. } => {
                let mine = *phase == Phase::Drawing && you.is_some() && you == drawer;
                if mine {
                    for i in 0..COLORS as i32 {
                        v.push(b(EX + i * 26, EY + 306, 24, "", Act::Color(i as u8)));
                    }
                    for (i, w) in [4u8, 10, 24].iter().enumerate() {
                        v.push(b(EX + 216 + i as i32 * 30, EY + 306, 28, "", Act::Width(*w)));
                    }
                    v.push(b(EX + 314, EY + 306, 64, "Wipe", Act::Send(Ask::Wipe)));
                    if *can_skip {
                        v.push(b(EX + 382, EY + 306, 98, "Other word", Act::Send(Ask::Skip)));
                    }
                }
                match you {
                    None => v.push(b(510, H - 38, 230, "Join in", Act::Send(Ask::Sit { seat: 0 }))),
                    Some(_) => {
                        if matches!(phase, Phase::Idle | Phase::Done) {
                            v.push(b(510, H - 70, 230, if *phase == Phase::Idle { "Start" } else { "Play again" }, Act::Send(Ask::Again)));
                        }
                        v.push(b(510, H - 38, 230, "Stop playing", Act::Send(Ask::Stand)));
                    }
                }
            }
            _ => {}
        }
        v
    }

    fn name(&self) -> &'static str {
        match self.view {
            View::Chess { .. } => "Chess",
            View::Cards { .. } => "Eights",
            _ => "Sketch and guess",
        }
    }

    /// Where our cards lie: x of the first, and how far apart.
    fn hand(n: usize) -> (i32, i32) {
        let step = if n > 1 { ((W - 40 - CW) / (n as i32 - 1)).min(CW + 6) } else { 0 };
        ((W - CW - step * (n as i32 - 1).max(0)) / 2, step)
    }
    /// Column and row on the screen, turned so our side is nearest.
    fn seen(you: Option<u8>, i: i32) -> (i32, i32) {
        let (r, c) = (i / 8, i % 8);
        if you == Some(chess::BLACK) { (7 - c, 7 - r) } else { (c, r) }
    }
}

fn ok(v: &View) -> bool {
    match v {
        View::Chess { game, .. } => game.ok(),
        View::Cards { table, .. } => table.as_ref().is_none_or(|t| t.ok()),
        View::Sketch { people, drawer, you, .. } => people.len() <= 32 && [drawer, you].iter().all(|i| i.is_none_or(|i| (i as usize) < people.len())),
        View::Strokes { strokes } => strokes.iter().all(|s| s.ok()),
        View::Stroke { stroke } => stroke.ok(),
        _ => true,
    }
}

impl App {
    pub fn club_msg(&mut self, piece: u32, view: View) {
        if self.games.want != Some(piece) || !ok(&view) {
            return;
        }
        self.games.dirty = true;
        let same = matches!(&self.games.open, Some(Play::Club(c)) if c.piece == piece);
        if !same {
            if !matches!(view, View::Chess { .. } | View::Cards { .. } | View::Sketch { .. }) {
                return;
            }
            let c = Club { piece, view, got: Instant::now(), pick: None, promote: None, eight: None, strokes: vec![], said: vec![], input: String::new(), pen: vec![], color: 0, width: 4 };
            let name = c.name();
            self.games.open = Some(Play::Club(Box::new(c)));
            return self.show_game(name);
        }
        let Some(Play::Club(c)) = &mut self.games.open else { return };
        let (mut sound, mut turn) = (None, false);
        match view {
            View::Strokes { strokes } => c.strokes = strokes,
            View::Stroke { stroke } => c.strokes.push(stroke),
            View::Wiped => {
                c.strokes.clear();
                c.pen.clear();
            }
            View::Said { from, text } => {
                let text = clean_text(&text, 120);
                if from.is_empty() {
                    sound = text.ends_with("has it!").then_some(Fx::Take);
                }
                c.said.push(if from.is_empty() { (pal::HOT, text) } else { (pal::BLACK, format!("{}: {text}", short(&from))) });
                if c.said.len() > 60 {
                    c.said.remove(0);
                }
            }
            v => {
                match (&c.view, &v) {
                    (View::Chess { game: a, .. }, View::Chess { game: b, you, seats, end, .. }) => {
                        if a.last != b.last && b.last.is_some() {
                            sound = Some(Fx::Click);
                        }
                        if a != b {
                            (c.pick, c.promote) = (None, None);
                        }
                        turn = a.turn != b.turn && *you == Some(b.turn) && end.is_none() && seats.iter().all(|s| s.is_some());
                    }
                    (View::Cards { table: a, .. }, View::Cards { table: b, you, .. }) => {
                        if a.as_ref().map(|t| t.top) != b.as_ref().map(|t| t.top) {
                            sound = Some(Fx::Click);
                        }
                        c.eight = c.eight.filter(|e| b.as_ref().is_some_and(|t| t.hand.contains(e) && Some(t.turn) == *you && t.won.is_none()));
                        turn = b.as_ref().is_some_and(|t| t.won.is_none() && Some(t.turn) == *you && a.as_ref().is_none_or(|o| o.turn != t.turn));
                    }
                    (View::Sketch { phase: a, .. }, View::Sketch { phase: b, you, drawer, .. }) => {
                        turn = a != b && *b == Phase::Drawing && you.is_some() && you == drawer;
                        if *b != Phase::Drawing {
                            c.pen.clear();
                        }
                    }
                    _ => {}
                }
                (c.view, c.got) = (v, Instant::now());
            }
        }
        let name = c.name();
        if let Some(s) = sound {
            self.sound_here(s, 0.6);
        }
        if turn && !self.games.focus {
            self.alerts.push((name.into(), "It's your turn.".into(), dtui::Go::Window(self.games.win)));
        }
    }

    pub fn club_key(&mut self, k: Key) {
        let Some(Play::Club(c)) = &mut self.games.open else { return };
        match (&c.view, k) {
            (View::Sketch { .. }, Key::Char(ch)) if c.input.chars().count() < GUESS_MAX => c.input.push(ch),
            (View::Sketch { .. }, Key::Backspace) => {
                c.input.pop();
            }
            (View::Sketch { .. }, Key::Enter) => {
                let text = std::mem::take(&mut c.input);
                if !text.trim().is_empty() {
                    self.send(C2S::Club { ask: Ask::Guess { text } });
                }
            }
            (View::Cards { table: Some(t), you, .. }, Key::Char('d' | ' ')) if Some(t.turn) == *you && t.won.is_none() => self.send(C2S::Club { ask: Ask::Draw }),
            _ => {}
        }
    }

    pub fn club_click(&mut self, x: i32, y: i32) {
        let Some(Play::Club(c)) = &mut self.games.open else { return };
        let hit = c.buttons().into_iter().find(|b| x >= b.0 && x < b.0 + b.2 && y >= b.1 && y < b.1 + 26).map(|b| b.4);
        let mut send = None;
        match hit {
            Some(Act::Send(a)) => send = Some(a),
            Some(Act::Color(i)) => c.color = i,
            Some(Act::Width(w)) => c.width = w,
            Some(Act::Into(into)) => send = c.promote.take().map(|(from, to)| Ask::Move { from, to, into }),
            Some(Act::Suit(call)) => send = c.eight.take().map(|card| Ask::Card { card, call }),
            None => match &c.view {
                View::Chess { game, seats, you, end, gave_up } => {
                    c.promote = None;
                    let (col, row) = ((x - BX).div_euclid(CELL), (y - BY).div_euclid(CELL));
                    let on = (0..8).contains(&col) && (0..8).contains(&row);
                    if on && *you == Some(game.turn) && end.is_none() && gave_up.is_none() && seats.iter().all(|s| s.is_some()) {
                        let (vc, vr) = Club::seen(*you, row * 8 + col);
                        let sq = (vr * 8 + vc) as u8;
                        let moves = game.moves();
                        match moves.iter().find(|m| Some(m.from) == c.pick && m.to == sq) {
                            Some(m) if m.into != 0 => c.promote = Some((m.from, m.to)),
                            Some(m) => send = Some(Ask::Move { from: m.from, to: m.to, into: 0 }),
                            None => c.pick = moves.iter().any(|m| m.from == sq).then_some(sq),
                        }
                    }
                }
                View::Cards { table: Some(t), you, .. } => {
                    let (x0, step) = Club::hand(t.hand.len());
                    let top = H - CH - 16;
                    if y >= top - 10 && y < top + CH && Some(t.turn) == *you && t.won.is_none() {
                        // the one on top where they overlap
                        let i = (0..t.hand.len()).rev().find(|i| { let cx = x0 + *i as i32 * step; x >= cx && x < cx + CW });
                        if let Some(card) = i.map(|i| t.hand[i]).filter(|k| t.fits(*k)) {
                            if wild(card) {
                                c.eight = Some(card);
                            } else {
                                send = Some(Ask::Card { card, call: 0 });
                            }
                        }
                    }
                }
                View::Sketch { you, drawer, phase, .. } if *phase == Phase::Drawing && you.is_some() && you == drawer => c.pen = Self::on_easel(x, y).into_iter().collect(),
                _ => {}
            },
        }
        if let Some(ask) = send {
            if matches!(ask, Ask::Wipe) {
                c.strokes.clear();
            }
            self.send(C2S::Club { ask });
        }
        self.games.dirty = true;
    }

    fn on_easel(x: i32, y: i32) -> Option<(i16, i16)> {
        let (px, py) = ((x - EX) * 2, (y - EY) * 2);
        ((0..=BOARD_W).contains(&px) && (0..=BOARD_H).contains(&py)).then_some((px as i16, py as i16))
    }
    /// The pen moves. What is drawn goes out in short pieces, so that the
    /// others see it grow.
    pub fn club_drag(&mut self, x: i32, y: i32) {
        let Some(Play::Club(c)) = &mut self.games.open else { return };
        if c.pen.is_empty() {
            return;
        }
        match Self::on_easel(x, y) {
            Some(p) if c.pen.last() != Some(&p) => {
                c.pen.push(p);
                self.games.dirty = true;
                if c.pen.len() >= 14 {
                    self.club_ink(true);
                }
            }
            None => self.club_ink(false),
            _ => {}
        }
    }
    pub fn club_ink(&mut self, more: bool) {
        let Some(Play::Club(c)) = &mut self.games.open else { return };
        if c.pen.is_empty() {
            return;
        }
        let pts = std::mem::take(&mut c.pen);
        if more {
            c.pen.extend(pts.last());
        }
        let stroke = Stroke { id: 0, by: String::new(), color: c.color, width: c.width, pts, text: None };
        c.strokes.push(stroke.clone());
        self.games.dirty = true;
        self.send(C2S::Club { ask: Ask::Stroke { stroke } });
    }
    /// The clock on the easel runs by itself.
    pub fn club_tick(&mut self) {
        if let Some(Play::Club(c)) = &self.games.open {
            if matches!(c.view, View::Sketch { phase: Phase::Drawing, .. }) && c.got.elapsed().as_millis() % 1000 < 40 {
                self.games.dirty = true;
            }
        }
    }

    // ---- drawing ----
    pub fn draw_club(&self, c: &Club) {
        let (ui, d) = (&self.ui, self.games.buf);
        match &c.view {
            View::Chess { .. } => self.draw_chess(c),
            View::Cards { .. } => self.draw_cards(c),
            _ => self.draw_easel(c),
        }
        for (x, y, w, t, a) in c.buttons() {
            match a {
                Act::Color(i) => {
                    ui.fill(d, if c.color == i { pal::HOT } else { pal::DARK }, x, y, w, 26);
                    ui.fill(d, desk::INK[i as usize], x + 3, y + 3, w - 6, 20);
                }
                Act::Width(p) => {
                    ui.bevel(d, x, y, w, 26, c.width != p, if c.width == p { pal::PAPER } else { pal::FACE });
                    let r = (p as i32 / 2).max(2);
                    self.disc(x + w / 2 - r, y + 13 - r, 2 * r, pal::BLACK);
                }
                _ => ui.button(d, x, y, w, 26, &t, false),
            }
        }
    }

    fn draw_man(&self, p: u8, x: i32, y: i32) {
        let (ui, d) = (&self.ui, self.games.buf);
        let white = p >> 3 == chess::WHITE;
        let (face, edge, light) = if white { (0xf6f0e0, 0x2a2420, 0xffffff) } else { (0x3a3444, 0x0c0a10, 0x7a7090) };
        let m = (CELL - 32) / 2;
        let s = shape(p & 7);
        for (a, b, w, h) in s {
            ui.fill(d, edge, x + m + a - 2, y + m + b - 2, w + 4, h + 4);
        }
        for (a, b, w, h) in s {
            ui.fill(d, face, x + m + a, y + m + b, *w, *h);
        }
        for (a, b, _, h) in s.iter().filter(|r| r.2 > 5) {
            ui.fill(d, light, x + m + a, y + m + b, 2, *h);
        }
        match p & 7 {
            chess::KNIGHT => ui.fill(d, edge, x + m + 13, y + m + 8, 2, 2),
            chess::BISHOP => ui.fill(d, edge, x + m + 15, y + m + 8, 2, 5),
            _ => {}
        }
    }

    fn draw_chess(&self, c: &Club) {
        let View::Chess { game, seats, you, end, gave_up } = &c.view else { return };
        let (ui, d, ch) = (&self.ui, self.games.buf, self.ui.ch as i32);
        ui.bevel(d, BX - 5, BY - 5, CELL * 8 + 10, CELL * 8 + 10, true, 0x5a3a20);
        let mine = *you == Some(game.turn) && end.is_none() && gave_up.is_none() && seats.iter().all(|s| s.is_some());
        let moves = if mine { game.moves() } else { vec![] };
        let check = game.in_check(game.turn);
        for i in 0..64u8 {
            let (sc, sr) = Club::seen(*you, i as i32);
            let (x, y) = (BX + sc * CELL, BY + sr * CELL);
            let light = (i / 8 + i % 8) % 2 == 0;
            let was = game.last.is_some_and(|l| l.0 == i || l.1 == i);
            let p = game.cells[i as usize];
            let king = check && p == chess::KING | game.turn << 3;
            ui.fill(d, if king { 0xd86a5a } else if c.pick == Some(i) { ui.theme.accent } else { match (light, was) { (true, false) => 0xe8dcbc, (true, true) => 0xd8d488, (false, false) => 0x7a8ea8, (false, true) => 0x8a9a6c } }, x, y, CELL, CELL);
            if p != 0 {
                self.draw_man(p, x, y);
            }
            if moves.iter().any(|m| Some(m.from) == c.pick && m.to == i) {
                if p == 0 {
                    self.disc(x + CELL / 2 - 7, y + CELL / 2 - 7, 14, ui.theme.accent);
                } else {
                    for (a, b, w, h) in [(0, 0, CELL, 3), (0, CELL - 3, CELL, 3), (0, 0, 3, CELL), (CELL - 3, 0, 3, CELL)] {
                        ui.fill(d, pal::HOT, x + a, y + b, w, h);
                    }
                }
            }
        }
        for (i, label) in ["White", "Black"].iter().enumerate() {
            let y = 18 + i as i32 * 44;
            let on = game.turn == i as u8 && end.is_none() && gave_up.is_none();
            let bg = if on { pal::PAPER } else { pal::FACE };
            ui.bevel(d, SIDE, y, W - SIDE - 14, 38, !on, bg);
            self.disc(SIDE + 8, y + 9, 20, 0x2a2420);
            self.disc(SIDE + 10, y + 11, 16, if i == 0 { 0xf6f0e0 } else { 0x3a3444 });
            let who = seats[i].as_deref().map(short).unwrap_or_else(|| format!("{label}: free seat"));
            ui.text(d, SIDE + 36, y + (38 - ch) / 2, pal::BLACK, bg, &format!("{who}{}", if *you == Some(i as u8) { " (you)" } else { "" }));
        }
        let name = |s: u8| seats[s as usize].as_deref().map(short).unwrap_or_else(|| ["White", "Black"][s as usize].into());
        let won = |s: u8| match you { Some(m) if *m == s => "You won!".into(), Some(_) => "You lost this one.".to_string(), None => format!("{} won.", name(s)) };
        let note = match (gave_up, end) {
            (Some(s), _) => format!("{} gave up. {}", name(*s), won(1 - s)),
            (_, Some(chess::End::Mate(s))) => format!("Checkmate. {}", won(*s)),
            (_, Some(chess::End::Stalemate)) => "A draw: there is no move left, but no check either.".into(),
            (_, Some(chess::End::Repeated)) => "A draw: the same position came up three times.".into(),
            (_, Some(chess::End::Fifty)) => "A draw: fifty moves with nothing taken and no pawn moved.".into(),
            (_, Some(chess::End::TooFew)) => "A draw: too few pieces are left to win with.".into(),
            _ if c.promote.is_some() => "What should your pawn become?".into(),
            _ if seats.iter().any(|s| s.is_none()) => if you.is_some() { "Waiting for someone to take the other seat.".into() } else { "Take a seat to play, or stay and watch.".into() },
            _ if mine && check => "Your turn. You are in check!".into(),
            _ if mine => "Your turn.".into(),
            _ => format!("{} to move{}.", ["White", "Black"][game.turn as usize], if check { ", in check" } else { "" }),
        };
        for (i, l) in dtui::wrap(&note, ((W - SIDE - 20) / ui.cw as i32) as usize).iter().enumerate() {
            ui.text(d, SIDE + 2, 216 + i as i32 * (ch + 2), ui.theme.title, pal::FACE, l);
        }
        if c.promote.is_none() {
            for (i, l) in dtui::wrap("Click a piece, then where it goes. To castle, move the king two squares.", ((W - SIDE - 20) / ui.cw as i32) as usize).iter().enumerate() {
                ui.text(d, SIDE + 2, 370 + i as i32 * (ch + 2), pal::SHADE, pal::FACE, l);
            }
        }
    }

    fn pip(&self, s: u8, x: i32, y: i32, z: i32) {
        let (ui, d) = (&self.ui, self.games.buf);
        let col = if s == 1 || s == 2 { 0xc82838 } else { 0x1c1a20 };
        let poly = |p: &[(i32, i32)]| {
            let pts: Vec<Point> = p.iter().map(|(a, b)| Point { x: (x + a * z / 12) as i16, y: (y + b * z / 12) as i16 }).collect();
            let _ = ui.conn.change_gc(ui.gc, &ChangeGCAux::new().foreground(col));
            let _ = ui.conn.fill_poly(d, ui.gc, PolyShape::COMPLEX, CoordMode::ORIGIN, &pts);
        };
        let disc = |a: i32, b: i32, r: i32| self.disc(x + a * z / 12, y + b * z / 12, r * z / 12, col);
        match s {
            0 => {
                disc(3, 0, 6);
                disc(0, 4, 6);
                disc(6, 4, 6);
                poly(&[(6, 4), (8, 12), (4, 12)]);
            }
            1 => poly(&[(6, 0), (11, 6), (6, 12), (1, 6)]),
            2 => {
                disc(0, 1, 6);
                disc(6, 1, 6);
                poly(&[(0, 5), (12, 5), (6, 12)]);
            }
            _ => {
                disc(0, 4, 6);
                disc(6, 4, 6);
                poly(&[(6, 0), (12, 7), (0, 7)]);
                poly(&[(6, 5), (8, 12), (4, 12)]);
            }
        }
    }
    /// A card, or its back.
    fn card(&self, k: Option<u8>, x: i32, y: i32) {
        let (ui, d) = (&self.ui, self.games.buf);
        ui.fill(d, 0x1c1a20, x, y, CW, CH);
        let Some(k) = k else {
            ui.fill(d, pal::WHITE, x + 1, y + 1, CW - 2, CH - 2);
            ui.fill(d, ui.theme.title, x + 4, y + 4, CW - 8, CH - 8);
            for i in 0..5 {
                ui.fill(d, ui.theme.title2, x + 9, y + 9 + i * 12, CW - 18, 5);
            }
            return;
        };
        let bg = if wild(k) { 0xfdf0c4 } else { pal::WHITE };
        ui.fill(d, bg, x + 1, y + 1, CW - 2, CH - 2);
        let col = if matches!(suit(k), 1 | 2) { 0xc82838 } else { 0x1c1a20 };
        ui.text(d, x + 5, y + 4, col, bg, rank_name(k));
        self.pip(suit(k), x + 5, y + 6 + ui.ch as i32, 10);
        self.pip(suit(k), x + CW / 2 - 9, y + CH / 2 - 2, 24);
    }

    fn draw_cards(&self, c: &Club) {
        let View::Cards { table, seats, wins, you, .. } = &c.view else { return };
        let (ui, d, ch) = (&self.ui, self.games.buf, self.ui.ch as i32);
        let (tw, th) = (SIDE - 26, H - CH - 50);
        ui.bevel(d, 10, 10, tw + 4, th + 4, false, FELT);
        // the others sit round the table, the next one to our left
        let me = you.unwrap_or(0) as usize;
        for k in 0..cards::SEATS {
            let i = (me + k) % cards::SEATS;
            let Some(name) = &seats[i] else { continue };
            let n = table.as_ref().and_then(|t| t.counts[i]);
            if k == 0 && you.is_some() {
                continue;
            }
            let (cx, cy) = [(12 + tw / 2, th - 74), (70, th / 2 - 30), (12 + tw / 2, 40), (tw - 50, th / 2 - 30)][k];
            let label = short(name);
            let turn = table.as_ref().is_some_and(|t| t.won.is_none() && t.turn as usize == i);
            ui.text(d, cx - ui.text_w(&label) / 2, cy - ch - 4, if turn { pal::BLACK } else { pal::WHITE }, if turn { ui.theme.accent } else { FELT }, &label);
            if let Some(n) = n {
                for j in 0..n.min(9) as i32 {
                    let x = cx - (n.min(9) as i32 * 9 + 13) / 2 + j * 9;
                    ui.fill(d, 0x1c1a20, x, cy, 22, 30);
                    ui.fill(d, pal::WHITE, x + 1, cy + 1, 20, 28);
                    ui.fill(d, ui.theme.title, x + 3, cy + 3, 16, 24);
                }
                let t = n.to_string();
                ui.text(d, cx - ui.text_w(&t) / 2, cy + 34, pal::WHITE, FELT, &t);
            }
        }
        if let Some(t) = table {
            let (mx, my) = (12 + tw / 2, 10 + th / 2 - CH / 2);
            if t.stock > 0 {
                self.card(None, mx - CW - 12, my);
            } else {
                ui.bevel(d, mx - CW - 12, my, CW, CH, false, FELT);
            }
            self.card(Some(t.top), mx + 8, my);
            if wild(t.top) {
                let s = format!(" {} ", SUITS[t.suit as usize]);
                ui.text(d, mx + 8 + CW / 2 - ui.text_w(&s) / 2, my + CH + 5, pal::BLACK, pal::PAPER, &s);
            }
            let (x0, step) = Club::hand(t.hand.len());
            let turn = Some(t.turn) == *you && t.won.is_none();
            for (i, k) in t.hand.iter().enumerate() {
                let can = turn && t.fits(*k);
                let x = x0 + i as i32 * step;
                let y = H - CH - 16 - if c.eight == Some(*k) { 14 } else { 0 };
                self.card(Some(*k), x, y);
                if can {
                    ui.fill(d, ui.theme.accent, x, y + CH + 2, CW - 2, 4);
                }
            }
        } else {
            let s = "Eights, for two to four";
            ui.text(d, 12 + (tw - ui.text_w(s)) / 2, th / 2, pal::WHITE, FELT, s);
        }
        for i in 0..cards::SEATS {
            let y = 26 + i as i32 * 46;
            let on = table.as_ref().is_some_and(|t| t.won.is_none() && t.turn as usize == i);
            let bg = if on { pal::PAPER } else { pal::FACE };
            ui.bevel(d, SIDE, y - 2, 186, 38, !on, bg);
            let name = seats[i].as_deref().map(short).unwrap_or_else(|| "Free seat".into());
            ui.text(d, SIDE + 8, y + 2, if seats[i].is_some() { pal::BLACK } else { pal::SHADE }, bg, &format!("{name}{}", if you == &Some(i as u8) { " (you)" } else { "" }).chars().take((170 / ui.cw as i32) as usize).collect::<String>());
            if seats[i].is_some() {
                ui.text(d, SIDE + 8, y + 3 + ch, pal::SHADE, bg, &format!("won {}", wins[i]));
            }
        }
        let note: String = match table {
            _ if c.eight.is_some() => "Which suit should follow your eight?".into(),
            None if you.is_some() => "Deal when there are two or more. The computer can take a seat.".into(),
            None => "Take a seat to play.".into(),
            Some(t) => match (t.won, you) {
                (Some(w), Some(m)) if w == *m => "You won this round!".into(),
                (Some(w), _) => format!("{} won this round.", seats[w as usize].as_deref().map(short).unwrap_or_else(|| "Somebody".into())),
                (None, Some(m)) if *m == t.turn => if t.drew { "Put down what fits, or pass.".into() } else if t.hand.iter().any(|k| t.fits(*k)) { "Your turn. Cards with a mark fit.".into() } else { "Your turn. Nothing fits: draw a card.".into() },
                (None, Some(m)) if t.counts[*m as usize].is_none() => "You are in from the next round.".into(),
                (None, _) => format!("{} is thinking.", seats[t.turn as usize].as_deref().map(short).unwrap_or_else(|| "Somebody".into())),
            },
        };
        let per = ((W - SIDE - 14) / ui.cw as i32) as usize;
        let y = if c.eight.is_some() { 296 } else { 266 };
        for (i, l) in dtui::wrap(&note, per).iter().enumerate() {
            ui.text(d, SIDE + 2, y + i as i32 * (ch + 2), ui.theme.title, pal::FACE, l);
        }
        if c.eight.is_none() {
            for (i, l) in dtui::wrap("Match the suit or the number. Eights always fit.", per).iter().enumerate() {
                ui.text(d, SIDE + 2, 306 + i as i32 * (ch + 1), pal::SHADE, pal::FACE, l);
            }
        }
    }

    fn draw_easel(&self, c: &Club) {
        let View::Sketch { people, drawer, you, phase, word, secs, turns_left, .. } = &c.view else { return };
        let (ui, d, ch) = (&self.ui, self.games.buf, self.ui.ch as i32);
        let mine = you.is_some() && you == drawer && *phase == Phase::Drawing;
        let left = (*secs as i64 - c.got.elapsed().as_secs() as i64).max(0);
        let artist = drawer.and_then(|i| people.get(i as usize)).map(|p| short(&p.name)).unwrap_or_default();
        let top = match phase {
            Phase::Idle => "One draws a word, the others guess it.".into(),
            Phase::Drawing if mine => format!("Draw this: {word}"),
            Phase::Drawing => format!("{artist} draws:  {word}"),
            Phase::Between => format!("It was: {word}"),
            Phase::Done => match people.iter().max_by_key(|p| p.score) {
                Some(p) => format!("That's it. {} wins with {}!", short(&p.name), p.score),
                None => String::new(),
            },
        };
        ui.text(d, EX, 12, if mine { pal::HOT } else { ui.theme.title }, pal::FACE, &clean_text(&top, 54));
        if *phase == Phase::Drawing {
            let t = format!("{left} s");
            ui.text(d, EX + 480 - ui.text_w(&t), 12, if left < 15 { pal::HOT } else { pal::BLACK }, pal::FACE, &t);
        }
        ui.bevel(d, EX - 4, EY - 4, 488, 308, false, pal::WHITE);
        ui.fill(d, pal::WHITE, EX, EY, 480, 300);
        let _ = ui.conn.set_clip_rectangles(ClipOrdering::UNSORTED, ui.gc, 0, 0, &[Rectangle { x: EX as i16, y: EY as i16, width: 480, height: 300 }]);
        let line = |color: u8, width: u8, pts: &[(i16, i16)]| {
            let w = (width as i32 / 2).max(2);
            let p: Vec<Point> = pts.iter().map(|p| Point { x: (EX + p.0 as i32 / 2) as i16, y: (EY + p.1 as i32 / 2) as i16 }).collect();
            let _ = ui.conn.change_gc(ui.gc, &ChangeGCAux::new().foreground(desk::INK[color as usize % 8]).line_width(w as u32).cap_style(CapStyle::ROUND).join_style(JoinStyle::ROUND));
            if let [one] = p[..] {
                self.disc(one.x as i32 - w / 2, one.y as i32 - w / 2, w, desk::INK[color as usize % 8]);
            } else {
                let _ = ui.conn.poly_line(CoordMode::ORIGIN, d, ui.gc, &p);
            }
        };
        for s in &c.strokes {
            line(s.color, s.width, &s.pts);
        }
        if !c.pen.is_empty() {
            line(c.color, c.width, &c.pen);
        }
        let _ = ui.conn.change_gc(ui.gc, &ChangeGCAux::new().line_width(0).clip_mask(x11rb::NONE));
        // who plays, and what was said
        let sx = 510;
        ui.text(d, sx, 12, pal::BLACK, pal::FACE, &if matches!(phase, Phase::Drawing | Phase::Between) && *turns_left > 1 { format!("Players   {} turns to go", *turns_left - 1) } else { "Players".to_string() });
        let ph = 8 * (ch + 1) + 8;
        ui.bevel(d, sx - 2, 30, W - sx - 10, ph, false, pal::PAPER);
        if people.is_empty() {
            ui.text(d, sx + 6, 36, pal::SHADE, pal::PAPER, "Nobody yet.");
        }
        for (i, p) in people.iter().enumerate().take(8) {
            let y = 35 + i as i32 * (ch + 1);
            let mark = if *drawer == Some(i as u8) && *phase != Phase::Done { "~" } else if p.got { "+" } else { " " };
            let col = if *you == Some(i as u8) { pal::HOT } else { pal::BLACK };
            ui.text(d, sx + 6, y, col, pal::PAPER, &format!("{mark} {}", short(&p.name)));
            let s = p.score.to_string();
            ui.text(d, W - 22 - ui.text_w(&s), y, col, pal::PAPER, &s);
        }
        let y0 = 30 + ph + 8;
        let y1 = H - if you.is_some() && matches!(phase, Phase::Idle | Phase::Done) { 78 } else { 46 };
        ui.bevel(d, sx - 2, y0, W - sx - 10, y1 - y0, false, pal::PAPER);
        let per = ((W - sx - 26) / ui.cw as i32) as usize;
        let fit = ((y1 - y0 - 8) / (ch + 1)) as usize;
        let lines: Vec<(u32, String)> = c.said.iter().rev().take(fit).rev().flat_map(|(k, t)| dtui::wrap(t, per).into_iter().map(|l| (*k, l))).collect();
        for (i, (k, l)) in lines[lines.len().saturating_sub(fit)..].iter().enumerate() {
            ui.text(d, sx + 6, y0 + 5 + i as i32 * (ch + 1), *k, pal::PAPER, l);
        }
        if !mine && you.is_some() {
            let label = if *phase == Phase::Drawing { "Your guess:" } else { "Say:" };
            let y = EY + 306;
            ui.text(d, EX, y + 6, pal::BLACK, pal::FACE, label);
            let fx = EX + ui.text_w(label) + 10;
            ui.bevel(d, fx, y, EX + 484 - fx, 28, false, pal::FIELD);
            let room = ((EX + 470 - fx) / ui.cw as i32) as usize;
            let n = c.input.chars().count();
            ui.text(d, fx + 7, y + 6, pal::BLACK, pal::FIELD, &format!("{}_", c.input.chars().skip((n + 1).saturating_sub(room)).collect::<String>()));
            ui.text(d, EX, y + 36, pal::SHADE, pal::FACE, "Type, then Enter. Sooner is worth more.");
        }
    }
}
