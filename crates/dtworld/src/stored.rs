//! Files let go in the world: on a person, a shelf, a safe or the ground.
//! What is given or shelved goes through storage, which Files sees to.

use super::*;
use dtnet::store::shelf_dir;
use dtui::drag::errand;

/// What would take files that are let go somewhere.
#[derive(Clone, PartialEq)]
pub enum Over {
    /// their key and name, and who they are here
    Person(String, String, Option<u32>),
    Shelf(u32),
    Safe,
    Ground,
}

fn how_many(n: usize) -> String {
    if n == 1 { "a file".into() } else { format!("{n} files") }
}
fn first(name: &str) -> String {
    clean_text(name.split('#').next().unwrap_or(""), 16)
}

impl App {
    /// People stand taller than their tile, so the head counts.
    pub fn person_at<'a>(&self, s: &'a Session, x: i32, y: i32) -> Option<&'a Player> {
        let (cx, cy) = self.camera(s);
        s.players.values().filter(|p| p.id != s.you && !p.away).find(|p| {
            let (px, py) = (p.x * TS - cx, p.y * TS - cy);
            x >= px + 4 && x < px + 28 && y >= py - 6 && y < py + 31
        })
    }
    pub fn files_at(&self, x: i32, y: i32) -> Option<u32> {
        let Screen::World(s) = &self.screen else { return None };
        s.furniture.iter().find(|f| f.kind == "fileshelf" && (f.x..f.x + 2).contains(&x) && (f.y - 1..=f.y).contains(&y)).map(|f| f.id)
    }
    pub fn files_near(&self) -> Option<u32> {
        let Screen::World(s) = &self.screen else { return None };
        let p = s.players.get(&s.you)?;
        [(0, -1), (0, 1), (-1, 0), (1, 0)].iter().find_map(|(a, b)| self.files_at(p.x + a, p.y + b))
    }
    pub fn open_files(&mut self, piece: u32) {
        self.tried(tour::PLAY);
        self.send(C2S::Files { piece });
    }
    /// The world lets us at a shelf: to look, or to put something there.
    pub fn shelf_opened(&mut self, shelf: String, place: String) {
        if !proto::store::shelf_ok(&shelf) {
            return;
        }
        match self.for_shelf.take().filter(|f| f.2.elapsed() < Duration::from_secs(10)) {
            Some((_, files, _)) => errand(&["--put", &self.addr, &shelf_dir(&shelf)], &files),
            None => errand(&["--storage", &self.addr, "--shelf", &shelf, &clean_text(&place, 60)], &[]),
        }
    }
    pub fn was_given(&mut self, by: &str, name: &str, id: &str, meta: &str) {
        if let Some((title, text)) = dtnet::talk::given(&self.ident, by, name, id, meta) {
            self.ui.notify_shared(&title, &format!("{text} Click to see it."), &self.addr);
            self.say_chat(pal::TITLE, format!("{text} It is in Storage, under Shared with me."));
        }
    }

    /// Give files to someone here. Without storage it has to be from hand
    /// to hand, one at a time.
    pub fn give_to(&mut self, id: u32, files: Vec<PathBuf>) {
        let Screen::World(s) = &self.screen else { return };
        let Some((key, name)) = s.players.get(&id).filter(|p| p.bot == 0).map(|p| (p.key.clone(), p.name.clone())) else { return self.say(pal::HOT, "Files can only be given to people.".into()) };
        self.give(key, name, Some(id), files);
    }
    fn give(&mut self, key: String, name: String, id: Option<u32>, files: Vec<PathBuf>) {
        let Screen::World(s) = &self.screen else { return };
        if s.storage {
            errand(&["--give", &self.addr, &key, &name], &files);
            return self.say(pal::TITLE, format!("Giving {} to {}...", how_many(files.len()), first(&name)));
        }
        match (id, &files[..]) {
            (_, v) if v.iter().any(|f| dtui::drag::is_stored(f)) => self.say(pal::HOT, "This world's owner hasn't given you storage.".into()),
            (Some(id), [one]) => self.offer_file(id, &one.clone()),
            (Some(_), _) => self.say(pal::HOT, "Without storage in this world, files go one at a time.".into()),
            _ => self.say(pal::HOT, format!("Without storage in this world, {} has to be here to get files.", first(&name))),
        }
    }

    /// What takes files at a place in the window?
    pub fn takes(&self, x: i32, y: i32) -> Option<Over> {
        let Screen::World(s) = &self.screen else { return None };
        let person = |p: &Player| (p.bot == 0).then(|| Over::Person(p.key.clone(), p.name.clone(), Some(p.id)));
        match &self.overlay {
            Overlay::None => {}
            Overlay::Friends(_) => {
                let f = self.friends.get(self.list_row_at(x, y)?)?;
                let here = s.players.values().find(|p| p.key == f.key && !p.away).map(|p| p.id);
                return Some(Over::Person(f.key.clone(), f.name.clone(), here));
            }
            Overlay::Person(id, _) => return person(s.players.get(id)?),
            _ => return None,
        }
        if y < 0 || y >= self.map_h() || x < 0 || x >= self.w {
            return None;
        }
        if let Some(p) = self.person_at(s, x, y) {
            return person(p);
        }
        let (cx, cy) = self.camera(s);
        let (tx, ty) = ((x + cx).div_euclid(TS), (y + cy).div_euclid(TS));
        Some(match self.files_at(tx, ty) {
            Some(p) => Over::Shelf(p),
            None if self.safe_at(tx, ty) => Over::Safe,
            None => Over::Ground,
        })
    }
    pub fn let_go(&mut self, x: i32, y: i32, files: Vec<PathBuf>) {
        let Some(over) = self.takes(x, y).filter(|_| !files.is_empty()) else { return };
        match over {
            Over::Person(key, name, id) => {
                self.overlay = Overlay::None;
                self.give(key, name, id, files);
            }
            Over::Shelf(piece) => {
                self.for_shelf = Some((piece, files, Instant::now()));
                self.open_files(piece);
            }
            Over::Safe => errand(&["--put", &self.addr, ""], &files),
            Over::Ground => match &files[..] {
                [one] if !dtui::drag::is_stored(one) => {
                    let one = one.clone();
                    self.drop_file(&one);
                }
                [_] => self.say(pal::HOT, "To put it on the ground, download it first.".into()),
                _ => self.say(pal::HOT, "Files go on the ground one at a time.".into()),
            },
        }
    }
    /// Say what would happen, while files are held over us.
    pub fn draw_landing(&self) {
        let Some((x, y)) = self.taker.over() else { return };
        let Some(t) = self.takes(x, y) else { return };
        let t = match t {
            Over::Person(_, n, _) => format!("Give to {}", first(&n)),
            Over::Shelf(_) => "Put on the shelf".into(),
            Over::Safe => "Keep in your storage".into(),
            Over::Ground => "Put on the ground".into(),
        };
        let (ui, ch) = (&self.ui, self.ui.ch as i32);
        let w = ui.text_w(&t) + 20;
        let (bx, by) = ((x - w / 2).clamp(4, (self.w - w - 4).max(4)), if y > 60 { y - ch - 34 } else { y + 30 });
        ui.bevel(self.buf, bx, by, w, ch + 10, true, pal::PAPER);
        ui.text(self.buf, bx + 10, by + 5, pal::BLACK, pal::PAPER, &t);
    }
}
