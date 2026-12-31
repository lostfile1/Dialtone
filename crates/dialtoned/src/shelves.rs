//! Shelves for themes, pointers and icons, and frames for pictures
//! (proto::shelf). What is on them are files of their own.

use super::*;
use proto::shelf::{looks_right, Act, Hung, Kind, Thing, View, EACH, NAME_MAX};

/// files on all shelves and in all frames together
const FILES_MAX: usize = 3000;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Kept {
    /// what its file is called; no two share one
    file: String,
    pub id: String,
    name: String,
    kind: Kind,
    by: String,
    key: String,
    size: u32,
    #[serde(default)]
    taken: u32,
    #[serde(default)]
    tint: Vec<u32>,
}

impl State {
    fn looks_dir(&self) -> PathBuf {
        self.path.with_extension("looks")
    }
    pub fn forget_looks(&self, v: &[Kept]) {
        for k in v.iter().filter(|k| k.file.len() == 32 && k.file.bytes().all(|b| b.is_ascii_hexdigit())) {
            let _ = std::fs::remove_file(self.looks_dir().join(&k.file));
        }
    }
    /// Is this piece a shelf or a frame? True for a frame.
    fn shelf_kind(&self, room: &str, piece: u32) -> Option<bool> {
        match self.world.rooms.get(room)?.furniture.iter().find(|f| f.id == piece)?.kind.as_str() {
            "swapshelf" => Some(false),
            "frame" => Some(true),
            _ => None,
        }
    }
    fn shelf_view(&self, id: u32, room: &str, piece: u32) -> Option<View> {
        let frame = self.shelf_kind(room, piece)?;
        let key = &self.clients[&id].player.key;
        let runs = self.builds_here(id) || self.rank(key) > 0;
        let things = self.world.rooms[room].shelves.get(&piece).into_iter().flatten().map(|k| Thing { id: k.id.clone(), name: k.name.clone(), kind: k.kind, by: k.by.clone(), size: k.size, taken: k.taken, tint: k.tint.clone(), mine: runs || k.key == *key }).collect();
        Some(View { piece, frame, can: runs || !frame, things })
    }
    fn show_shelf(&self, room: &str, piece: u32) {
        for c in self.clients.values().filter(|c| c.room == room && c.shelf == Some(piece)) {
            if let Some(view) = self.shelf_view(c.player.id, room, piece) {
                self.tell(c.player.id, &S2C::Shelf { view });
            }
        }
    }
    /// What hangs here, for someone who came in or for all.
    pub fn show_hung(&self, room: &str, only: Option<u32>) {
        let Some(r) = self.world.rooms.get(room) else { return };
        if only.is_some() && !r.furniture.iter().any(|f| f.kind == "frame") {
            return;
        }
        let hung: Vec<Hung> = r.furniture.iter().filter(|f| f.kind == "frame").filter_map(|f| r.shelves.get(&f.id)?.first().map(|k| Hung { piece: f.id, id: k.id.clone(), name: k.name.clone(), by: k.by.clone() })).collect();
        for c in self.clients.values().filter(|c| c.room == room && c.ver >= 6 && only.is_none_or(|o| o == c.player.id)) {
            self.tell(c.player.id, &S2C::Hung { hung: hung.clone() });
        }
    }

    pub fn shelf_act(&mut self, id: u32, piece: u32, act: Act) {
        let (room, me) = { let c = &self.clients[&id]; (c.room.clone(), c.player.clone()) };
        let Some(v) = self.shelf_view(id, &room, piece) else { return };
        match act {
            Act::Look => {
                self.clients.get_mut(&id).unwrap().shelf = Some(piece);
                self.tell(id, &S2C::Shelf { view: v });
            }
            Act::Leave => self.clients.get_mut(&id).unwrap().shelf = None,
            Act::Take { id: want } => {
                let Some(k) = self.world.rooms[&room].shelves.get(&piece).and_then(|s| s.iter().find(|k| k.id == want)).cloned() else { return self.info(id, "That isn't there any more.") };
                if self.clients[&id].tx.waiting.load(Ordering::Relaxed) > 4 << 20 {
                    return self.info(id, "Wait for the last one to arrive first.");
                }
                let Ok(data) = std::fs::read(self.looks_dir().join(&k.file)) else { return self.info(id, "Its file is missing from this world's disk.") };
                self.tell(id, &S2C::ShelfThing { id: k.id.clone(), name: k.name, kind: k.kind, data: hex(&data) });
                if !v.frame && k.key != me.key {
                    if let Some(k) = self.world.rooms.get_mut(&room).and_then(|r| r.shelves.get_mut(&piece)).and_then(|s| s.iter_mut().find(|k| k.id == want)) {
                        k.taken += 1;
                    }
                    self.dirty = true;
                    self.show_shelf(&room, piece);
                }
            }
            Act::Remove { id: want } => {
                if !v.things.iter().any(|t| t.id == want && t.mine) {
                    return self.info(id, "Only who left it, or those who build here, can take it away.");
                }
                let Some(s) = self.world.rooms.get_mut(&room).and_then(|r| r.shelves.get_mut(&piece)) else { return };
                let gone: Vec<Kept> = s.iter().filter(|k| k.id == want).cloned().collect();
                s.retain(|k| k.id != want);
                self.forget_looks(&gone);
                self.dirty = true;
                self.show_shelf(&room, piece);
                if v.frame {
                    self.show_hung(&room, None);
                }
            }
            Act::Put { name, kind, data, tint } => {
                if self.muted(&me.key).is_some() {
                    return self.info(id, "You can't leave things while you are muted.");
                }
                let name = clean_text(name.rsplit('/').next().unwrap_or(""), NAME_MAX);
                let bytes = unhex(&data).filter(|b| looks_right(kind, b));
                let no = if !v.can {
                    Some("Only those who build here can hang a picture.")
                } else if v.frame != (kind == Kind::Picture) {
                    Some(if v.frame { "A frame holds a picture." } else { "Pictures go in a frame. The shelf is for themes, cursors and icons." })
                } else if bytes.is_none() || name.trim_start_matches('.').is_empty() {
                    Some("That can't be left here: it is too big, or not what it says it is.")
                } else if !v.frame && v.things.len() >= EACH {
                    Some("The shelf is full.")
                } else if std::fs::read_dir(self.looks_dir()).map_or(0, |d| d.count()) >= FILES_MAX {
                    Some("This world has no room for more of these.")
                } else {
                    None
                };
                if let Some(no) = no {
                    return self.info(id, no);
                }
                let bytes = bytes.unwrap();
                let hash = sha256_hex(&bytes);
                if v.things.iter().any(|t| t.id == hash) {
                    return self.info(id, "That is there already.");
                }
                let file = nonce()[..32].to_string();
                let dir = self.looks_dir();
                if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(&file), &bytes)) {
                    eprintln!("could not keep {name}: {e}");
                    return self.info(id, "It could not be kept: this world's disk may be full.");
                }
                let k = Kept { file, id: hash, name, kind, by: me.name, key: me.key, size: bytes.len() as u32, taken: 0, tint: tint.into_iter().take(6).map(|c| c & 0xffffff).collect() };
                let s = self.world.rooms.get_mut(&room).unwrap().shelves.entry(piece).or_default();
                // a new picture takes the place of the old
                let old = if v.frame { std::mem::take(s) } else { vec![] };
                s.push(k);
                self.forget_looks(&old);
                self.dirty = true;
                self.show_shelf(&room, piece);
                if v.frame {
                    self.show_hung(&room, None);
                }
            }
        }
    }

    /// Keep a picture for a page. None if it can't be.
    pub fn keep_photo(&self, me: &Player, data: &str) -> Option<Kept> {
        let bytes = unhex(data).filter(|b| looks_right(Kind::Picture, b))?;
        if std::fs::read_dir(self.looks_dir()).map_or(0, |d| d.count()) >= FILES_MAX {
            return None;
        }
        let file = nonce()[..32].to_string();
        let dir = self.looks_dir();
        std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(&file), &bytes)).ok()?;
        Some(Kept { file, id: sha256_hex(&bytes), name: "photo.png".into(), kind: Kind::Picture, by: me.name.clone(), key: me.key.clone(), size: bytes.len() as u32, taken: 0, tint: vec![] })
    }
    pub fn send_photo(&self, id: u32, k: &Kept) {
        if self.clients[&id].tx.waiting.load(Ordering::Relaxed) > 4 << 20 {
            return;
        }
        if let Ok(data) = std::fs::read(self.looks_dir().join(&k.file)) {
            self.tell(id, &S2C::ShelfThing { id: k.id.clone(), name: k.name.clone(), kind: k.kind, data: hex(&data) });
        }
    }

    /// Something of the world's own, on a shelf or in a frame of a new one.
    pub fn stock(&mut self, room: &str, on: &str, kind: Kind, name: &str, bytes: &[u8], tint: &[u32]) {
        let dir = self.looks_dir();
        let Some(r) = self.world.rooms.get_mut(room) else { return };
        let Some(piece) = r.furniture.iter().find(|f| f.kind == on).map(|f| f.id) else { return };
        let file = nonce()[..32].to_string();
        if std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(&file), bytes)).is_err() {
            return;
        }
        r.shelves.entry(piece).or_default().push(Kept { file, id: sha256_hex(bytes), name: name.into(), kind, by: "Dialtone".into(), key: sha256_hex(b"dialtone-sample"), size: bytes.len() as u32, taken: 0, tint: tint.to_vec() });
        self.dirty = true;
    }

    /// A shelf that is moved keeps what is on it.
    pub fn shelf_lifted(&mut self, id: u32, room: &str, piece: u32) {
        let Some(frame) = self.shelf_kind(room, piece) else { return };
        if let Some(s) = self.world.rooms.get_mut(room).and_then(|r| r.shelves.remove(&piece)).filter(|s| !s.is_empty()) {
            if let Some((_, old)) = self.clients.get_mut(&id).unwrap().held_shelf.replace((frame, s)) {
                self.forget_looks(&old);
            }
        }
    }
    pub fn shelf_placed(&mut self, id: u32, room: &str, piece: u32) {
        let Some(frame) = self.shelf_kind(room, piece) else { return };
        if let Some((_, s)) = self.clients.get_mut(&id).unwrap().held_shelf.take_if(|h| h.0 == frame) {
            self.world.rooms.get_mut(room).unwrap().shelves.insert(piece, s);
        }
    }
    /// Pieces that went some other way take what was on them along.
    pub fn tidy_shelves(&mut self, room: &str) {
        let Some(r) = self.world.rooms.get_mut(room) else { return };
        let Room { shelves, furniture, .. } = r;
        let gone: Vec<u32> = shelves.keys().filter(|p| !furniture.iter().any(|f| f.id == **p)).copied().collect();
        let old: Vec<Kept> = gone.iter().filter_map(|p| shelves.remove(p)).flatten().collect();
        self.forget_looks(&old);
    }
}
