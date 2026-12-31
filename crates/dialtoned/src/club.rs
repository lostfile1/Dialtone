//! Chess, cards and sketching: who sits where, whose turn it is, and what
//! each of them may see.

use super::*;
use proto::cards::{self, chance, Round};
use proto::chess;
use proto::club::{close, gaps, same, Ask, Phase, Sketcher, View, GUESS_MAX, KINDS, SKETCHERS, SKETCH_SECS, WORDS};

const STROKES: usize = 1500;
/// a card player who does nothing for this long is played for
const DAWDLE: Duration = Duration::from_secs(45);

pub enum Club {
    Chess { game: Box<chess::Game>, seats: [Option<Seat>; 2], gave_up: Option<u8>, moved: Instant, told: bool },
    Cards { round: Option<Round>, seats: [Option<Seat>; cards::SEATS], wins: [u16; cards::SEATS], moved: Instant },
    Sketch(Sketch),
}

pub struct Sketch {
    people: Vec<(u32, Sketcher)>,
    phase: Phase,
    /// ids of those still to draw, the one drawing first
    order: VecDeque<u32>,
    word: &'static str,
    used: Vec<&'static str>,
    skipped: bool,
    strokes: Vec<Stroke>,
    until: Instant,
    /// the clock as last shown
    shown: u64,
}

impl Sketch {
    fn new() -> Sketch {
        Sketch { people: vec![], phase: Phase::Idle, order: VecDeque::new(), word: "", used: vec![], skipped: false, strokes: vec![], until: Instant::now(), shown: 0 }
    }
    fn secs(&self) -> u64 {
        self.until.saturating_duration_since(Instant::now()).as_secs()
    }
    fn pick(&mut self) {
        let left: Vec<&'static str> = WORDS.iter().copied().filter(|w| !self.used.contains(w)).collect();
        self.word = left[chance(left.len())];
        self.used.push(self.word);
        if self.used.len() > WORDS.len() / 2 {
            self.used.drain(..WORDS.len() / 4);
        }
    }
    fn begin_turn(&mut self) {
        // whoever left is not waited for
        while self.order.front().is_some_and(|o| !self.people.iter().any(|p| p.0 == *o)) {
            self.order.pop_front();
        }
        self.strokes.clear();
        for p in &mut self.people {
            p.1.got = false;
        }
        if self.order.is_empty() || self.people.len() < 2 {
            self.phase = Phase::Done;
            self.order.clear();
            return;
        }
        self.skipped = false;
        self.pick();
        self.phase = Phase::Drawing;
        self.until = Instant::now() + Duration::from_secs(SKETCH_SECS);
    }
    fn end_turn(&mut self) {
        self.phase = Phase::Between;
        self.until = Instant::now() + Duration::from_secs(6);
    }
    fn view(&self, id: u32) -> View {
        let place = |i: u32| self.people.iter().position(|p| p.0 == i).map(|p| p as u8);
        let drawer = if matches!(self.phase, Phase::Drawing | Phase::Between) { self.order.front().and_then(|o| place(*o)) } else { None };
        let you = place(id);
        let knows = self.phase == Phase::Between || (you.is_some() && (you == drawer || self.people[you.unwrap() as usize].1.got));
        let word = match self.phase {
            Phase::Idle | Phase::Done => String::new(),
            _ if knows => self.word.into(),
            _ => gaps(self.word, self.secs() < 30),
        };
        View::Sketch { people: self.people.iter().map(|p| p.1.clone()).collect(), drawer, you, phase: self.phase.clone(), word, secs: self.secs() as u16, turns_left: self.order.len() as u16, can_skip: !self.skipped && you == drawer }
    }
}

fn who(s: &Option<Seat>) -> Option<String> {
    s.as_ref().map(|s| match s {
        Seat::Person(_, n) => n.clone(),
        Seat::Computer => "The computer".into(),
    })
}
fn mine(seats: &[Option<Seat>], id: u32) -> Option<usize> {
    seats.iter().position(|s| matches!(s, Some(Seat::Person(i, _)) if *i == id))
}

impl Club {
    fn new(kind: &str) -> Club {
        match kind {
            "chess" => Club::Chess { game: Box::default(), seats: [None, None], gave_up: None, moved: Instant::now(), told: false },
            "cards" => Club::Cards { round: None, seats: [None, None, None, None], wins: [0; 4], moved: Instant::now() },
            _ => Club::Sketch(Sketch::new()),
        }
    }
    fn kind(&self) -> &'static str {
        match self {
            Club::Chess { .. } => "chess",
            Club::Cards { .. } => "cards",
            Club::Sketch(_) => "easel",
        }
    }
    fn view(&self, id: u32) -> View {
        match self {
            Club::Chess { game, seats, gave_up, .. } => View::Chess { game: (**game).clone(), seats: [who(&seats[0]), who(&seats[1])], you: mine(seats, id).map(|m| m as u8), end: game.end(), gave_up: *gave_up },
            Club::Cards { round, seats, wins, .. } => {
                let you = mine(seats, id);
                View::Cards { table: round.as_ref().map(|r| r.view(you)), seats: std::array::from_fn(|i| who(&seats[i])), bots: std::array::from_fn(|i| seats[i] == Some(Seat::Computer)), wins: *wins, you: you.map(|y| y as u8) }
            }
            Club::Sketch(s) => s.view(id),
        }
    }
    /// Someone got up or left the room.
    fn stand(&mut self, id: u32) {
        match self {
            Club::Chess { seats, .. } => {
                if let Some(m) = mine(seats, id) {
                    seats[m] = None;
                }
                if !seats.iter().any(|s| matches!(s, Some(Seat::Person(..)))) {
                    *seats = [None, None];
                }
            }
            Club::Cards { round, seats, wins, .. } => {
                if let Some(m) = mine(seats, id) {
                    seats[m] = None;
                    wins[m] = 0;
                    if let Some(r) = round {
                        r.drop_out(m);
                        if r.won.is_none() && r.hands.iter().flatten().count() < 2 {
                            *round = None;
                        }
                    }
                }
                if !seats.iter().any(|s| matches!(s, Some(Seat::Person(..)))) {
                    (*seats, *round, *wins) = ([None, None, None, None], None, [0; 4]);
                }
            }
            Club::Sketch(s) => {
                let drew = s.phase == Phase::Drawing && s.order.front() == Some(&id);
                s.people.retain(|p| p.0 != id);
                if s.phase == Phase::Drawing && (drew || s.people.len() < 2) {
                    s.end_turn();
                } else if s.phase == Phase::Between && s.order.front() == Some(&id) {
                    // its turn is over anyway; keep a place for it to pop
                }
                if s.people.is_empty() {
                    *s = Sketch::new();
                }
            }
        }
    }
}

type At = (String, u32);

impl State {
    fn watching(&self, at: &At) -> Vec<u32> {
        self.clients.values().filter(|c| c.room == at.0 && c.table == Some(at.1)).map(|c| c.player.id).collect()
    }
    fn club_show(&self, at: &At) {
        let Some(t) = self.club.get(at) else { return };
        for id in self.watching(at) {
            self.tell(id, &S2C::Club { piece: at.1, view: t.view(id) });
        }
    }
    fn club_tell(&self, at: &At, view: View) {
        for id in self.watching(at) {
            self.tell(id, &S2C::Club { piece: at.1, view: view.clone() });
        }
    }
    pub fn club_leave(&mut self, id: u32, at: &At) {
        if let Some(t) = self.club.get_mut(at) {
            t.stand(id);
            if self.watching(at).is_empty() {
                self.club.remove(at);
            } else {
                self.club_show(at);
            }
        }
    }

    pub fn club_ask(&mut self, id: u32, ask: Ask) {
        let room = self.clients[&id].room.clone();
        if let Ask::Look { piece } = ask {
            let Some(kind) = self.room(id).furniture.iter().find(|f| f.id == piece && KINDS.contains(&f.kind.as_str())).map(|f| f.kind.clone()) else { return };
            if self.clients[&id].table != Some(piece) {
                self.leave_table(id);
            }
            self.clients.get_mut(&id).unwrap().table = Some(piece);
            let t = self.club.entry((room, piece)).or_insert_with(|| Club::new(&kind));
            let (view, strokes) = (t.view(id), if let Club::Sketch(s) = t { Some(s.strokes.clone()) } else { None });
            self.tell(id, &S2C::Club { piece, view });
            if let Some(strokes) = strokes {
                self.tell(id, &S2C::Club { piece, view: View::Strokes { strokes } });
            }
            return;
        }
        if matches!(ask, Ask::Leave) {
            return self.leave_table(id);
        }
        let Some(piece) = self.clients[&id].table else { return };
        let at = (room, piece);
        let (px, py, name) = { let p = &self.clients[&id].player; (p.x, p.y, p.name.clone()) };
        let near = self.room(id).furniture.iter().find(|f| f.id == piece).is_some_and(|f| (f.x - px).abs() <= 2 && (f.y - py).abs() <= 2);
        if matches!(ask, Ask::Sit { .. }) && !near {
            return self.info(id, "Come closer to join in.");
        }
        let before = self.cards_won(&at);
        let Some(t) = self.club.get_mut(&at) else { return };
        let mut said: Vec<View> = vec![];
        match t {
            Club::Chess { game, seats, gave_up, moved, told } => {
                let me = mine(seats, id);
                match ask {
                    Ask::Sit { seat } if seat < 2 && !matches!(seats[seat as usize], Some(Seat::Person(..))) => {
                        if let Some(m) = me {
                            seats[m] = None;
                        }
                        seats[seat as usize] = Some(Seat::Person(id, name));
                    }
                    Ask::Stand => t.stand(id),
                    Ask::Computer { .. } => {
                        let Some(m) = me else { return };
                        match &mut seats[1 - m] {
                            s @ None => *s = Some(Seat::Computer),
                            s @ Some(Seat::Computer) => *s = None,
                            _ => return,
                        }
                        *moved = Instant::now();
                    }
                    Ask::Move { from, to, into } => {
                        if me == Some(game.turn as usize) && seats.iter().all(|s| s.is_some()) && gave_up.is_none() && game.play(from, to, into) {
                            *moved = Instant::now();
                        }
                    }
                    Ask::Again => {
                        let Some(m) = me else { return };
                        if game.last.is_some() && game.end().is_none() && gave_up.is_none() && seats[1 - m].is_some() {
                            *gave_up = Some(m as u8);
                        } else {
                            (**game, *gave_up, *told, *moved) = (chess::Game::default(), None, false, Instant::now());
                        }
                    }
                    _ => return,
                }
            }
            Club::Cards { round, seats, wins, moved } => {
                let me = mine(seats, id);
                let playing = round.as_ref().is_some_and(|r| r.won.is_none());
                match ask {
                    Ask::Sit { seat } if (seat as usize) < cards::SEATS && me.is_none() && !matches!(seats[seat as usize], Some(Seat::Person(..))) => {
                        // taking over from the computer means taking its cards;
                        // into an empty seat one comes for the next round
                        seats[seat as usize] = Some(Seat::Person(id, name));
                        wins[seat as usize] = 0;
                    }
                    Ask::Stand => t.stand(id),
                    Ask::Computer { seat } if me.is_some() && (seat as usize) < cards::SEATS => {
                        let i = seat as usize;
                        match &seats[i] {
                            None => seats[i] = Some(Seat::Computer),
                            Some(Seat::Computer) if !playing => (seats[i], wins[i]) = (None, 0),
                            _ => return,
                        }
                    }
                    Ask::Again if me.is_some() && !playing => {
                        if seats.iter().flatten().count() < 2 {
                            return self.info(id, "It takes two. Ask someone over, or let the computer play.");
                        }
                        *round = Some(Round::deal(std::array::from_fn(|i| seats[i].is_some())));
                        *moved = Instant::now();
                    }
                    Ask::Card { card, call } => {
                        let (Some(m), Some(r)) = (me, round.as_mut()) else { return };
                        if r.put(m, card, call) {
                            *moved = Instant::now();
                            if let Some(w) = r.won {
                                wins[w] = wins[w].saturating_add(1);
                            }
                        }
                    }
                    Ask::Draw => {
                        let (Some(m), Some(r)) = (me, round.as_mut()) else { return };
                        if r.draw(m) {
                            *moved = Instant::now();
                            if let Some(w) = r.won {
                                wins[w] = wins[w].saturating_add(1);
                            }
                        }
                    }
                    _ => return,
                }
            }
            Club::Sketch(s) => {
                let me = s.people.iter().position(|p| p.0 == id);
                let draws = s.phase == Phase::Drawing && s.order.front() == Some(&id);
                match ask {
                    Ask::Sit { .. } if me.is_none() => {
                        if s.people.len() >= SKETCHERS {
                            return self.info(id, "Everyone who fits round the easel is playing already.");
                        }
                        s.people.push((id, Sketcher { name, score: 0, got: false }));
                        // joining in the middle still gets one a turn
                        if matches!(s.phase, Phase::Drawing | Phase::Between) {
                            s.order.push_back(id);
                        }
                    }
                    Ask::Stand => t.stand(id),
                    Ask::Again if me.is_some() && matches!(s.phase, Phase::Idle | Phase::Done) => {
                        if s.people.len() < 2 {
                            return self.info(id, "It takes at least two: one draws, the others guess.");
                        }
                        for p in &mut s.people {
                            p.1.score = 0;
                        }
                        let ids: Vec<u32> = s.people.iter().map(|p| p.0).collect();
                        s.order = ids.iter().chain(&ids).copied().collect();
                        s.begin_turn();
                        said.push(View::Wiped);
                    }
                    Ask::Skip if draws && !s.skipped => {
                        s.skipped = true;
                        s.pick();
                        s.strokes.clear();
                        said.push(View::Wiped);
                    }
                    Ask::Stroke { stroke } => {
                        if draws && stroke.ok() && stroke.text.is_none() && s.strokes.len() < STROKES {
                            s.strokes.push(stroke.clone());
                            for w in self.watching(&at).into_iter().filter(|w| *w != id) {
                                self.tell(w, &S2C::Club { piece, view: View::Stroke { stroke: stroke.clone() } });
                            }
                        }
                        return;
                    }
                    Ask::Wipe if draws => {
                        s.strokes.clear();
                        return self.club_tell(&at, View::Wiped);
                    }
                    Ask::Guess { text } => {
                        let text = clean_text(text.trim(), GUESS_MAX);
                        let Some(m) = me else { return };
                        if text.is_empty() || draws {
                            return;
                        }
                        let guessing = s.phase == Phase::Drawing && !s.people[m].1.got;
                        if guessing && same(&text, s.word) {
                            let first = !s.people.iter().any(|p| p.1.got);
                            s.people[m].1.got = true;
                            s.people[m].1.score += 10 + s.secs() as u32 / 9 + if first { 5 } else { 0 };
                            let d = s.order[0];
                            if let Some(p) = s.people.iter_mut().find(|p| p.0 == d) {
                                p.1.score += 5;
                            }
                            said.push(View::Said { from: String::new(), text: format!("{} has it!", name.split('#').next().unwrap_or("")) });
                            if s.people.iter().all(|p| p.1.got || p.0 == d) {
                                s.end_turn();
                            }
                        } else if s.phase == Phase::Drawing && s.people[m].1.got {
                            // those who know could give it away
                            return self.tell(id, &S2C::Club { piece, view: View::Said { from: String::new(), text: "You know it already. Let the others guess.".into() } });
                        } else {
                            if guessing && close(&text, s.word) {
                                self.tell(id, &S2C::Club { piece, view: View::Said { from: String::new(), text: format!("\"{text}\" is very close!") } });
                                return;
                            }
                            return self.club_tell(&at, View::Said { from: name, text });
                        }
                    }
                    _ => return,
                }
            }
        }
        self.club_show(&at);
        for v in said {
            self.club_tell(&at, v);
        }
        self.club_news(&at);
        if let Some((id, n)) = self.cards_won(&at).filter(|_| before.is_none()) {
            self.won(id, n);
        }
    }

    /// Who has won the round of cards on a table, and what that is worth.
    fn cards_won(&self, at: &At) -> Option<(u32, u32)> {
        let Some(Club::Cards { round: Some(r), seats, .. }) = self.club.get(at) else { return None };
        let Some(Seat::Person(id, _)) = seats.get(r.won?)?.as_ref() else { return None };
        let others = seats.iter().flatten().any(|s| matches!(s, Seat::Person(o, _) if o != id));
        Some((*id, if others { proto::shop::WON } else { proto::shop::BEAT_IT }))
    }
    /// Tell the room how a game of chess between two ended.
    fn club_news(&mut self, at: &At) {
        let Some(Club::Chess { game, seats, gave_up, told, .. }) = self.club.get_mut(at) else { return };
        let won = match (gave_up.as_ref(), game.end()) {
            (Some(s), _) => Some(1 - *s),
            (_, Some(chess::End::Mate(s))) => Some(s),
            (_, Some(_)) => None,
            _ => return,
        };
        let paid = won.and_then(|s| prize(seats, s, gave_up.is_some()));
        let (Some(w), Some(b), false) = (who(&seats[0]), who(&seats[1]), std::mem::replace(told, true)) else { return };
        let text = match won {
            None => format!("{w} and {b} drew at chess."),
            Some(0) => format!("{w} beat {b} at chess."),
            Some(_) => format!("{b} beat {w} at chess."),
        };
        self.cast(&at.0, &S2C::Info { text });
        if let Some((id, n)) = paid {
            self.won(id, n);
        }
    }

    /// The computer's moves, the clocks, and tables that were taken away.
    pub fn mind_club(&mut self) {
        for at in self.club.keys().cloned().collect::<Vec<_>>() {
            let kind = self.club[&at].kind();
            if !self.world.rooms.get(&at.0).is_some_and(|r| r.furniture.iter().any(|f| f.id == at.1 && f.kind == kind)) {
                for id in self.watching(&at) {
                    self.clients.get_mut(&id).unwrap().table = None;
                    self.tell(id, &S2C::TableGone);
                }
                self.club.remove(&at);
                continue;
            }
            let mut wiped = false;
            let changed = match self.club.get_mut(&at).unwrap() {
                Club::Chess { game, seats, gave_up, moved, .. } => {
                    let due = seats[game.turn as usize] == Some(Seat::Computer) && gave_up.is_none() && moved.elapsed() > Duration::from_millis(900) && game.end().is_none();
                    if due {
                        if let Some(m) = game.think(moved.elapsed().subsec_nanos()) {
                            game.play(m.from, m.to, m.into);
                        }
                        *moved = Instant::now();
                    }
                    due
                }
                Club::Cards { round: Some(r), seats, wins, moved } if r.won.is_none() => {
                    let wait = if seats[r.turn] == Some(Seat::Computer) { Duration::from_millis(1100) } else { DAWDLE };
                    let due = moved.elapsed() > wait;
                    if due {
                        r.think();
                        if let Some(w) = r.won {
                            wins[w] = wins[w].saturating_add(1);
                        }
                        *moved = Instant::now();
                    }
                    due
                }
                Club::Cards { .. } => false,
                Club::Sketch(s) => match s.phase {
                    Phase::Drawing if s.secs() == 0 => {
                        s.end_turn();
                        true
                    }
                    Phase::Between if s.secs() == 0 => {
                        s.order.pop_front();
                        s.begin_turn();
                        wiped = true;
                        true
                    }
                    Phase::Drawing if s.secs() / 5 != s.shown => {
                        s.shown = s.secs() / 5;
                        true
                    }
                    _ => false,
                },
            };
            if changed {
                self.club_show(&at);
                self.club_news(&at);
            }
            if wiped {
                self.club_tell(&at, View::Wiped);
            }
        }
    }
}
