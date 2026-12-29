//! The game window: checkers at a table, and Crosstalk on the arcade
//! cabinet.

use super::*;
use dtsound::Fx;
use proto::arcade::{self, Kind, Run, Tape};
use proto::checkers::{self, End, Game};

pub const W: i32 = 760;
pub const H: i32 = 440;
/// a square of the board
const CELL: i32 = 46;
const BX: i32 = 14;
const BY: i32 = 18;
/// the arcade screen: where, and how many times life size
const AX: i32 = 12;
const AY: i32 = 22;
const Z: i32 = 3;
const SIDE: i32 = 408;

const TONES: [u32; 2] = [0x30e0d0, 0xf0589a];

pub struct Board {
    piece: u32,
    game: Game,
    seats: [Option<String>; 2],
    you: Option<u8>,
    end: Option<End>,
    /// the piece we have picked up
    pick: Option<u8>,
}

pub struct Arcade {
    run: Option<Run>,
    tape: Tape,
    /// we have put in a coin and wait for the game to start
    waiting: bool,
    last: Instant,
    owed: Duration,
    /// switch was pressed since the last tick
    flip: bool,
    /// the score of the game just finished
    over: Option<u32>,
    /// Until when keys still in flight from the last game are ignored.
    rest: Instant,
    /// flashes: where, colour, ticks left
    sparks: Vec<(i32, u32, u32)>,
    new: Option<u32>,
}

pub enum Play {
    Table(Board),
    Arcade(Box<Arcade>),
    /// chess, cards or sketching
    Club(Box<club::Club>),
}

pub struct Games {
    pub win: Window,
    pub buf: Pixmap,
    pub open: Option<Play>,
    /// the table we asked to see; news of any other is out of date
    pub want: Option<u32>,
    scores: Vec<arcade::Score>,
    pub dirty: bool,
    pub focus: bool,
    /// key codes for left, right, a and d
    codes: [Option<u8>; 4],
}

impl Games {
    pub fn new(ui: &Ui, keys: &dtui::Keymap) -> Res<Games> {
        let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::BUTTON1_MOTION | EventMask::FOCUS_CHANGE;
        let win = ui.window(0, 0, W as u16, H as u16, pal::FACE, mask, false)?;
        ui.setup_app(win, "Game");
        let buf = ui.conn.generate_id()?;
        ui.conn.create_pixmap(ui.depth, buf, win, W as u16, H as u16)?;
        let codes = [0xff51, 0xff53, 0x61, 0x64].map(|s| keys.keycode_for(s));
        Ok(Games { win, buf, open: None, want: None, scores: vec![], dirty: false, focus: false, codes })
    }
}

impl App {
    /// The checkers table or arcade cabinet at a tile, if there is one.
    pub fn game_at(&self, x: i32, y: i32) -> Option<(String, u32, i32, i32)> {
        let Screen::World(s) = &self.screen else { return None };
        s.furniture.iter().find(|f| (matches!(f.kind.as_str(), "checkers" | "chess" | "cards") && (f.x, f.y) == (x, y)) || (matches!(f.kind.as_str(), "arcade" | "easel") && f.x == x && (f.y == y || f.y - 1 == y))).map(|f| (f.kind.clone(), f.id, f.x, f.y))
    }

    /// One right beside where we stand.
    pub fn game_near(&self) -> Option<(String, u32, i32, i32)> {
        let Screen::World(s) = &self.screen else { return None };
        let p = s.players.get(&s.you)?;
        [(0, -1), (1, 0), (-1, 0), (0, 1)].iter().find_map(|(dx, dy)| self.game_at(p.x + dx, p.y + dy).filter(|g| (g.2, g.3) == (p.x + dx, p.y + dy)))
    }

    pub fn open_game(&mut self, kind: &str, piece: u32) {
        self.tried(tour::PLAY);
        if kind == "checkers" {
            self.close_game();
            self.games.want = Some(piece);
            self.send(C2S::Table { piece });
            return;
        }
        if proto::club::KINDS.contains(&kind) {
            self.close_game();
            self.games.want = Some(piece);
            self.send(C2S::Club { ask: proto::club::Ask::Look { piece } });
            return;
        }
        self.close_game();
        self.send(C2S::Scores);
        self.games.open = Some(Play::Arcade(Box::new(Arcade { run: None, tape: Tape::default(), waiting: false, last: Instant::now(), owed: Duration::ZERO, flip: false, over: None, rest: Instant::now(), sparks: vec![], new: None })));
        self.show_game("Crosstalk");
    }

    pub fn show_game(&mut self, title: &str) {
        self.ui.set_title(self.games.win, title);
        let _ = self.ui.conn.map_window(self.games.win);
        self.activate(self.games.win);
        self.games.dirty = true;
    }

    pub fn close_game(&mut self) {
        if self.games.want.take().is_some() {
            self.send(C2S::LeaveTable);
        }
        if self.games.open.take().is_some() {
            let _ = self.ui.conn.unmap_window(self.games.win);
        }
        self.games.focus = false;
    }

    /// We went through a door: the world has already taken us from the
    /// table, so there is nothing to tell it.
    pub fn games_left_behind(&mut self) {
        self.games.want = None;
        self.close_game();
    }

    // ---- from the world ----
    pub fn game_msg(&mut self, m: S2C) {
        self.games.dirty = true;
        match m {
            S2C::Table { piece, game, seats, you, end } => {
                if self.games.want != Some(piece) || !game.ok() {
                    return;
                }
                let seats = seats.map(|s| s.map(|n| clean_text(&n, 30)));
                let fresh = !matches!(&self.games.open, Some(Play::Table(b)) if b.piece == piece);
                let (mut moved, mut my_turn) = (false, false);
                let mut pick = None;
                if let Some(Play::Table(b)) = &self.games.open {
                    moved = game.last.is_some() && b.game != game;
                    my_turn = end.is_none() && you == Some(game.turn) && b.game.turn != game.turn && seats.iter().all(|s| s.is_some());
                    pick = b.pick.filter(|_| b.game == game);
                }
                // in the middle of captures the piece stays in hand
                if you == Some(game.turn) {
                    pick = game.chain.or(pick);
                }
                self.games.open = Some(Play::Table(Board { piece, game, seats, you, end, pick }));
                if fresh {
                    self.show_game("Checkers");
                }
                if moved {
                    self.sound_here(Fx::Click, 0.6);
                }
                if my_turn && !self.games.focus {
                    self.alerts.push(("Checkers".into(), "It's your turn.".into(), dtui::Go::Window(self.games.win)));
                }
            }
            S2C::TableGone => {
                self.games.want = None;
                self.close_game();
                self.say(pal::SHADE, "The game was taken away.".into());
            }
            S2C::Club { piece, view } => self.club_msg(piece, view),
            S2C::Coin { seed } => {
                if let Some(Play::Arcade(a)) = &mut self.games.open {
                    if a.waiting {
                        **a = Arcade { run: Some(Run::new(seed)), tape: Tape::default(), waiting: false, last: Instant::now(), owed: Duration::ZERO, flip: false, over: None, rest: Instant::now(), sparks: vec![], new: None };
                    }
                }
            }
            S2C::Scores { best, new } => {
                self.games.scores = best.into_iter().take(arcade::SCORES_MAX).map(|mut s| { s.name = dtnet::true_name(&s.name, &s.key); s }).collect();
                if let Some(Play::Arcade(a)) = &mut self.games.open {
                    a.new = new.or(a.new);
                }
            }
            _ => {}
        }
    }

    // ---- playing ----
    pub fn game_key(&mut self, k: Key) {
        self.games.dirty = true;
        if k == Key::Escape {
            return self.close_game();
        }
        if matches!(self.games.open, Some(Play::Club(_))) {
            return self.club_key(k);
        }
        let Some(Play::Arcade(a)) = &mut self.games.open else { return };
        let go = matches!(k, Key::Char(' ') | Key::Up | Key::Enter | Key::Char('w') | Key::Char('W'));
        if a.run.is_some() {
            a.flip |= go;
        } else if go && !a.waiting && k != Key::Up && Instant::now() >= a.rest {
            a.waiting = true;
            self.send(C2S::Coin);
        }
    }

    /// Run the arcade game up to now.
    pub fn pump_game(&mut self) {
        let Some(Play::Arcade(a)) = &mut self.games.open else { return };
        let now = Instant::now();
        let gone = now.duration_since(a.last);
        a.last = now;
        // in another window the game waits for you
        if a.run.is_none() || !self.games.focus {
            return;
        }
        a.owed += gone.min(Duration::from_millis(100));
        let tick = Duration::from_millis(arcade::TICK_MS);
        if a.owed < tick {
            return;
        }
        let mut input = 0;
        if let Some(r) = self.ui.conn.query_keymap().ok().and_then(|c| c.reply().ok()) {
            let down = |i: usize| self.games.codes[i].is_some_and(|c| r.keys[c as usize / 8] >> (c % 8) & 1 == 1);
            input |= if down(0) || down(2) { arcade::LEFT } else { 0 };
            input |= if down(1) || down(3) { arcade::RIGHT } else { 0 };
        }
        let mut heard = vec![];
        let mut done = None;
        while a.owed >= tick {
            a.owed -= tick;
            let Some(r) = &mut a.run else { break };
            // a switch lasts one tick, then lets go for one
            let i = input | if std::mem::take(&mut a.flip) { arcade::SWITCH } else { 0 };
            a.tape.add(i);
            r.step(i);
            for s in &mut a.sparks {
                s.2 -= 1;
            }
            a.sparks.retain(|s| s.2 > 0);
            for e in &r.events {
                match e {
                    arcade::Event::Caught(c, x) => {
                        heard.push(if *c == 0 { Fx::ToneLow } else { Fx::ToneHigh });
                        a.sparks.push((*x, TONES[*c as usize], 10));
                    }
                    arcade::Event::Gold(x) => {
                        heard.push(Fx::Take);
                        a.sparks.push((*x, pal::ACCENT, 14));
                    }
                    arcade::Event::Hurt => heard.push(Fx::Crash),
                    arcade::Event::Missed | arcade::Event::Level => {}
                }
            }
            if r.over() {
                done = Some(r.score);
                break;
            }
        }
        self.games.dirty = true;
        if let Some(score) = done {
            a.over = Some(score);
            a.rest = now + Duration::from_millis(900);
            a.run = None;
            let tape = std::mem::take(&mut a.tape);
            self.send(C2S::Tape { tape });
        }
        for f in heard {
            self.sound_here(f, 0.6);
        }
    }

    /// Row and column on the screen, turned so our side is nearest.
    fn seen(b: &Board, r: i32, c: i32) -> (i32, i32) {
        if b.you == Some(checkers::DARK) { (7 - r, 7 - c) } else { (r, c) }
    }

    fn table_buttons(b: &Board) -> Vec<(i32, &'static str)> {
        let mut v = vec![];
        match b.you {
            None => {
                if b.seats[0].is_none() {
                    v.push((112, "Sit: red (starts)"));
                }
                if b.seats[1].is_none() {
                    v.push((142, "Sit: white"));
                }
            }
            Some(me) => {
                match b.seats[1 - me as usize].as_deref() {
                    None => v.push((112, "Play the computer")),
                    Some("The computer") => v.push((112, "Send computer away")),
                    _ => {}
                }
                let under_way = b.game != Game::default() && b.end.is_none() && b.seats[1 - me as usize].is_some();
                v.push((142, if under_way { "Give up" } else { "Set out again" }));
                v.push((172, "Stand up"));
            }
        }
        v
    }

    pub fn game_click(&mut self, x: i32, y: i32) {
        self.games.dirty = true;
        if matches!(self.games.open, Some(Play::Club(_))) {
            return self.club_click(x, y);
        }
        match &mut self.games.open {
            Some(Play::Arcade(a)) => {
                if a.run.is_none() && !a.waiting && Instant::now() >= a.rest {
                    a.waiting = true;
                    self.send(C2S::Coin);
                }
            }
            Some(Play::Table(b)) => {
                if x >= SIDE {
                    let hit = Self::table_buttons(b).into_iter().find(|(by, _)| (SIDE..SIDE + 230).contains(&x) && (*by..by + 26).contains(&y));
                    let m = match hit.map(|h| h.1) {
                        Some("Sit: red (starts)") => C2S::Sit { side: 0 },
                        Some("Sit: white") => C2S::Sit { side: 1 },
                        Some("Stand up") => C2S::StandUp,
                        Some("Play the computer" | "Send computer away") => C2S::Computer,
                        Some(_) => C2S::Again,
                        None => return,
                    };
                    return self.send(m);
                }
                let (r, c) = Self::seen(b, (y - BY).div_euclid(CELL), (x - BX).div_euclid(CELL));
                let Some(sq) = checkers::square(r, c) else { return };
                if b.you != Some(b.game.turn) || b.end.is_some() || b.seats.iter().any(|s| s.is_none()) {
                    return;
                }
                let moves = b.game.moves();
                if let Some(m) = moves.iter().find(|m| Some(m.from) == b.pick && m.to == sq).copied() {
                    b.pick = None;
                    self.send(C2S::Play { from: m.from, to: m.to });
                } else if moves.iter().any(|m| m.from == sq) {
                    b.pick = Some(sq);
                } else if b.game.chain.is_none() {
                    b.pick = None;
                }
            }
            _ => {}
        }
    }

    // ---- drawing ----
    pub fn draw_game(&mut self) {
        if !std::mem::take(&mut self.games.dirty) {
            return;
        }
        let Some(p) = &self.games.open else { return };
        self.ui.fill(self.games.buf, pal::FACE, 0, 0, W, H);
        match p {
            Play::Table(b) => self.draw_table(b),
            Play::Arcade(a) => self.draw_arcade(a),
            Play::Club(c) => self.draw_club(c),
        }
        let _ = self.ui.conn.copy_area(self.games.buf, self.games.win, self.ui.gc, 0, 0, 0, 0, W as u16, H as u16);
    }

    pub fn disc(&self, x: i32, y: i32, d: i32, c: u32) {
        let b = self.games.buf;
        let _ = self.ui.conn.change_gc(self.ui.gc, &ChangeGCAux::new().foreground(c));
        let _ = self.ui.conn.poly_fill_arc(b, self.ui.gc, &[x11rb::protocol::xproto::Arc { x: x as i16, y: y as i16, width: d as u16, height: d as u16, angle1: 0, angle2: 360 * 64 }]);
    }

    fn draw_table(&self, b: &Board) {
        let (ui, d) = (&self.ui, self.games.buf);
        let ch = ui.ch as i32;
        ui.bevel(d, BX - 5, BY - 5, CELL * 8 + 10, CELL * 8 + 10, true, 0x6a4022);
        let mine = b.you == Some(b.game.turn) && b.end.is_none() && b.seats.iter().all(|s| s.is_some());
        let moves = if mine { b.game.moves() } else { vec![] };
        for r in 0..8 {
            for c in 0..8 {
                let (sr, sc) = Self::seen(b, r, c);
                let (x, y) = (BX + sc * CELL, BY + sr * CELL);
                let Some(sq) = checkers::square(r, c) else {
                    ui.fill(d, 0xe8d8b4, x, y, CELL, CELL);
                    continue;
                };
                let was = b.game.last.is_some_and(|l| l.0 == sq || l.1 == sq);
                ui.fill(d, if was { 0x8a6a3a } else { 0x5e7a52 }, x, y, CELL, CELL);
                // where the piece in hand may go
                if moves.iter().any(|m| Some(m.from) == b.pick && m.to == sq) {
                    self.disc(x + CELL / 2 - 7, y + CELL / 2 - 7, 14, ui.theme.accent);
                }
                let p = b.game.cells[sq as usize];
                if p == 0 {
                    continue;
                }
                let ring = if b.pick == Some(sq) { Some(pal::HOT) } else if moves.iter().any(|m| m.from == sq) { Some(ui.theme.accent) } else { None };
                if let Some(c) = ring {
                    self.disc(x + 1, y + 1, CELL - 3, c);
                }
                let (face, edge) = if p % 2 == 1 { (0xc04038, 0x7c2024) } else { (0xf4eee0, 0xa8a08c) };
                self.disc(x + 4, y + 6, CELL - 9, 0x2a2018);
                self.disc(x + 4, y + 4, CELL - 9, edge);
                self.disc(x + 7, y + 6, CELL - 15, face);
                if p > 2 {
                    // a crown
                    let (kx, ky) = (x + CELL / 2 - 10, y + CELL / 2 - 8);
                    for (dx, dy, w, h) in [(0, 9, 19, 5), (0, 2, 3, 8), (8, 0, 3, 10), (16, 2, 3, 8), (3, 6, 13, 4)] {
                        ui.fill(d, if p == 3 { pal::ACCENT } else { 0xc89020 }, kx + dx, ky + dy, w, h);
                    }
                }
            }
        }
        for (i, label) in ["Red", "White"].iter().enumerate() {
            let y = 18 + i as i32 * 40;
            let on = b.game.turn == i as u8 && b.end.is_none();
            ui.bevel(d, SIDE, y, 240, 34, !on, if on { pal::PAPER } else { pal::FACE });
            self.disc(SIDE + 8, y + 8, 18, if i == 0 { 0xc04038 } else { 0x8a8270 });
            self.disc(SIDE + 10, y + 10, 14, if i == 0 { 0xc04038 } else { 0xf4eee0 });
            let who = b.seats[i].clone().unwrap_or_else(|| format!("{label}: free seat"));
            let you = if b.you == Some(i as u8) { " (you)" } else { "" };
            ui.text(d, SIDE + 34, y + (34 - ch) / 2, pal::BLACK, if on { pal::PAPER } else { pal::FACE }, &format!("{who}{you}").chars().take((200 / ui.cw as i32) as usize).collect::<String>());
        }
        for (y, t) in Self::table_buttons(b) {
            ui.button(d, SIDE, y, 230, 26, t, false);
        }
        let left = |s: u8| b.game.cells.iter().filter(|c| **c > 0 && (**c + 1) % 2 == s).count();
        let note = match (b.end, b.you) {
            (Some(End::Draw), _) => "A draw: 40 turns each with nothing taken.".to_string(),
            (Some(End::Won(s)), Some(me)) => if s == me { "You won!".into() } else { "You lost this one.".into() },
            (Some(End::Won(s)), None) => format!("{} won.", b.seats[s as usize].clone().unwrap_or_else(|| ["Red", "White"][s as usize].into())),
            (None, _) if b.seats.iter().any(|s| s.is_none()) => if b.you.is_some() { "Waiting for someone to take the other seat.".into() } else { "Take a seat to play, or stay and watch.".into() },
            (None, Some(me)) if me == b.game.turn => if b.game.chain.is_some() { "Keep going: there is more to take.".into() } else if moves.first().is_some_and(|m| m.takes.is_some()) { "Your turn. You must take a piece.".into() } else { "Your turn.".into() },
            (None, _) => format!("{} to move.", ["Red", "White"][b.game.turn as usize]),
        };
        for (i, l) in dtui::wrap(&note, (236 / ui.cw as i32) as usize).iter().enumerate() {
            ui.text(d, SIDE + 2, 214 + i as i32 * (ch + 2), ui.theme.title, pal::FACE, l);
        }
        ui.text(d, SIDE + 2, 262, pal::BLACK, pal::FACE, &format!("Pieces: red {}, white {}", left(0), left(1)));
        for (i, l) in dtui::wrap("Click a piece, then where it goes. Men move forward; kings go both ways. If you can take a piece you must.", (236 / ui.cw as i32) as usize).iter().enumerate() {
            ui.text(d, SIDE + 2, 296 + i as i32 * (ch + 2), pal::SHADE, pal::FACE, l);
        }
    }

    fn draw_arcade(&self, a: &Arcade) {
        let (ui, d) = (&self.ui, self.games.buf);
        let ch = ui.ch as i32;
        let (w, h) = (arcade::W * Z, arcade::H * Z);
        // keep to the screen: nothing may be drawn past its edges
        let put = |c: u32, x: i32, y: i32, ww: i32, hh: i32| {
            let (x0, y0) = ((AX + x).max(AX), (AY + y).max(AY));
            let (x1, y1) = ((AX + x + ww).min(AX + w), (AY + y + hh).min(AY + h));
            ui.fill(d, c, x0, y0, x1 - x0, y1 - y0);
        };
        ui.bevel(d, AX - 4, AY - 4, w + 8, h + 8, false, 0x0c0a1c);
        // lines on the wire, drifting down
        let t = a.run.as_ref().map_or(0, |r| r.tick) as i32;
        for i in 0..12 {
            put(0x1a1638, 0, (i * 34 + t) % (h + 34) - 17, w, 1);
        }
        for i in 0..9 {
            put(0x1a1638, 20 + i * 55, 0, 1, h);
        }
        let centre = |y: i32, c: u32, s: &str| ui.text(d, AX + (w - ui.text_w(s)) / 2, AY + y, c, 0x0c0a1c, s);
        if let Some(r) = &a.run {
            for th in &r.things {
                let (x, y) = (th.x * Z / arcade::SUB, th.y * Z / arcade::SUB);
                let hw = th.half() * Z;
                match th.kind {
                    Kind::Tone(c) => {
                        let col = TONES[c as usize];
                        // told apart by shape as well as colour
                        if c == 0 {
                            put(col, x - hw, y - 9, hw * 2, 18);
                            put(0x0c0a1c, x - hw + 5, y - 4, hw * 2 - 10, 8);
                        } else {
                            for k in 0..9 {
                                put(col, x - k * hw / 9, y - 12 + k, k * hw * 2 / 9 + 1, 1);
                                put(col, x - k * hw / 9, y + 12 - k, k * hw * 2 / 9 + 1, 1);
                            }
                            put(col, x - hw, y - 3, hw * 2, 7);
                        }
                    }
                    Kind::Gold => {
                        put(pal::ACCENT, x - 4, y - 12, 8, 24);
                        put(pal::ACCENT, x - 12, y - 4, 24, 8);
                        put(pal::WHITE, x - 3, y - 3, 6, 6);
                    }
                    Kind::Static => {
                        for k in 0..26 {
                            let n = (k * 7919 + r.tick as i32 / 2 * 104_729) & 0x7fff;
                            put([0x8a8a98, 0xc8c8d4, 0x5a5a6a][(n % 3) as usize], x - hw + n % (hw * 2 - 4), y - 12 + (n >> 6) % 21, 5, 3);
                        }
                    }
                }
            }
            let (x, y) = (r.x * Z / arcade::SUB, arcade::Y * Z);
            if r.safe % 8 < 4 {
                let col = TONES[r.tone as usize];
                let hw = arcade::HALF * Z;
                put(0xd8d8e4, x - hw, y + 8, hw * 2, 10);
                put(col, x - hw, y, hw * 2, 8);
                if r.tone == 0 {
                    put(col, x - 9, y - 8, 18, 8);
                } else {
                    for k in 0..9 {
                        put(col, x - 9 + k, y - k, 19 - k * 2, 1);
                    }
                }
            }
            for (sx, c, left) in &a.sparks {
                let s = (14 - *left as i32) * 3;
                for (dx, dy) in [(-1, -1), (1, -1), (-2, 0), (2, 0)] {
                    put(*c, sx * Z + dx * s, y + dy * s, 4, 4);
                }
            }
            let bar = format!("{}", r.score);
            ui.text(d, AX + 8, AY + 6, pal::WHITE, 0x0c0a1c, &bar);
            if r.times() > 1 {
                centre(6, pal::ACCENT, &format!("x{}", r.times()));
            }
            for i in 0..r.lives {
                put(TONES[r.tone as usize], w - 18 - i * 16, 9, 11, 7);
            }
            if !self.games.focus {
                centre(h / 2 - 8, pal::WHITE, "  Waiting for you - click here  ");
            }
        } else {
            centre(60, TONES[0], "C R O S S T A L K");
            if let Some(s) = a.over {
                centre(100, pal::WHITE, &format!("Game over: {s}"));
                if a.new.is_some() {
                    centre(122, pal::ACCENT, "Your best yet!");
                }
            } else {
                for (i, l) in ["Tones come down the line in two kinds.", "You can only hear one kind at a time.", "Catch those that match. Switch for the rest.", "Keep away from static. Gold is always good.", "Five in a row are worth double, ten triple..."].iter().enumerate() {
                    centre(96 + i as i32 * (ch + 4), 0xb8b4d0, l);
                }
            }
            centre(226, pal::ACCENT, if a.waiting { "Starting..." } else { "Press Space to play" });
            centre(256, 0x8884a8, "Left and Right to move, Space to switch");
        }
        ui.text(d, AX + w + 14, 18, pal::BLACK, pal::FACE, "This world's best");
        let sx = AX + w + 12;
        ui.bevel(d, sx, 38, W - sx - 10, H - 62, false, pal::PAPER);
        if self.games.scores.is_empty() {
            ui.text(d, sx + 8, 48, pal::SHADE, pal::PAPER, "Nobody yet.");
        }
        for (i, s) in self.games.scores.iter().enumerate() {
            let y = 46 + i as i32 * (ch * 2 + 3);
            let me = s.key == self.me;
            let nick = s.name.split('#').next().unwrap_or("").to_string();
            ui.text(d, sx + 8, y, if me { pal::HOT } else { pal::BLACK }, pal::PAPER, &format!("{}. {}", i + 1, nick).chars().take(18).collect::<String>());
            ui.text(d, sx + 26, y + ch, if me { pal::HOT } else { pal::SHADE }, pal::PAPER, &s.score.to_string());
        }
    }
}
