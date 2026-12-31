//! The swap shelf, frames with pictures, and wearing what one got.

use super::*;
use proto::shelf::{looks_right, Act, Hung, Kind, View};
use std::path::Path;

/// inside a frame, on the screen: where, and how big
const HOLE: (i32, i32, i32, i32) = (6, 8, 52, 38);

#[derive(Default)]
pub struct Shelves {
    /// we are at one; what comes after leaving it is not for us
    at: Option<u32>,
    view: Option<View>,
    /// what of ours could go there
    mine: Vec<(PathBuf, Kind)>,
    pub hung: Vec<Hung>,
    /// small ones, ready to draw; None for one that can't be shown
    small: HashMap<String, Option<Pixmap>>,
    /// one picture is asked for at a time
    asked: Option<Instant>,
    /// the picture that is looked at, as large as fits
    big: Option<(String, i32, i32, Vec<u32>)>,
    /// the last theme or cursor that came, for /wear
    got: Option<(PathBuf, Kind)>,
}

pub fn pictures() -> PathBuf {
    dtnet::home().join(".cache/dialtone/pictures")
}
fn folder(k: Kind) -> PathBuf {
    dtnet::home().join("Dialtone").join(match k { Kind::Theme => "Themes", Kind::Cursor => "Cursors", Kind::Icon => "Icons", Kind::Picture => "Pictures" })
}
fn sort_of(p: &Path) -> Option<Kind> {
    let e = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    match e.as_str() {
        "theme" => Some(Kind::Theme),
        "cur" | "ani" => Some(Kind::Cursor),
        _ => None,
    }
}
fn stem(n: &str) -> String {
    Path::new(n).file_stem().map_or(n.into(), |s| s.to_string_lossy().into_owned())
}

/// A picture made to fit in a message. It is drawn anew, so nothing a
/// camera wrote into the file goes along.
pub fn packed(p: &Path) -> Result<Vec<u8>, String> {
    let i = dtwall::open(p)?;
    for side in [800, 640, 520, 420, 330, 250, 180] {
        let k = (i.w.max(i.h) as f32 / side as f32).max(1.0);
        let (w, h) = (((i.w as f32 / k) as usize).max(1), ((i.h as f32 / k) as usize).max(1));
        let px = if k > 1.0 { dtwall::place(&i, w, h, dtwall::Fit::Stretch, 0) } else { i.px.clone() };
        let rgb: Vec<u8> = px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
        let mut out = vec![];
        let mut e = png::Encoder::new(&mut out, w as u32, h as u32);
        e.set_color(png::ColorType::Rgb);
        e.set_compression(png::Compression::Best);
        e.write_header().and_then(|mut w| { w.write_image_data(&rgb)?; w.finish() }).map_err(|e| e.to_string())?;
        if out.len() <= Kind::Picture.most() {
            return Ok(out);
        }
    }
    Err("it can't be made small enough".into())
}

impl App {
    pub fn shelf_at(&self, x: i32, y: i32) -> Option<u32> {
        let Screen::World(s) = &self.screen else { return None };
        s.furniture.iter().filter(|f| matches!(f.kind.as_str(), "swapshelf" | "frame")).find(|f| {
            x >= f.x && x < f.x + 2 && if f.kind == "frame" { y == f.y - 1 } else { y == f.y || y == f.y - 1 }
        }).map(|f| f.id)
    }
    /// One that Space opens: beside us, or a frame over us.
    pub fn shelf_near(&self) -> Option<u32> {
        let Screen::World(s) = &self.screen else { return None };
        let p = s.players.get(&s.you)?;
        [(0, -1), (0, 1), (-1, 0), (1, 0)].iter().find_map(|(a, b)| self.shelf_at(p.x + a, p.y + b))
    }
    pub fn open_shelf(&mut self, piece: u32) {
        self.shelves.view = None;
        self.shelves.at = Some(piece);
        self.send(C2S::Shelf { piece, act: Act::Look });
    }
    pub fn shelf_is_frame(&self) -> bool {
        self.shelves.view.as_ref().is_some_and(|v| v.frame)
    }
    pub fn close_shelf(&mut self) {
        if let Some(v) = self.shelves.view.take() {
            self.send(C2S::Shelf { piece: v.piece, act: Act::Leave });
        }
        self.shelves.big = None;
        self.shelves.at = None;
        self.overlay = Overlay::None;
    }
    pub fn shelves_moved_on(&mut self) {
        self.shelves.hung.clear();
        self.shelves.asked = None;
        self.shelves.at = None;
        (self.shelves.view, self.shelves.big) = (None, None);
        if matches!(self.overlay, Overlay::Shelf(_) | Overlay::ShelfPut(_) | Overlay::Picture) {
            self.overlay = Overlay::None;
        }
    }

    pub fn shelf_msg(&mut self, m: S2C) {
        match m {
            S2C::Shelf { mut view } => {
                if self.shelves.at != Some(view.piece) {
                    return;
                }
                for t in &mut view.things {
                    (t.name, t.by) = (clean_text(&t.name, 60), clean_text(&t.by, 40));
                }
                let first = self.shelves.view.as_ref().is_none_or(|v| v.piece != view.piece);
                let frame = view.frame;
                let id = view.things.first().map(|t| t.id.clone());
                let can = view.can;
                self.shelves.view = Some(view);
                if !frame {
                    if first {
                        self.overlay = Overlay::Shelf(0);
                    }
                    return;
                }
                match id {
                    Some(id) => self.show_big(&id),
                    None if first && can => self.choose_mine(),
                    None if first => {
                        self.say(pal::TITLE, "An empty frame. Those who build here can hang a picture in it.".into());
                        self.close_shelf();
                    }
                    None => {}
                }
            }
            S2C::ShelfThing { id, name, kind, data } => self.thing_came(id, clean_text(&name, 60), kind, &data),
            S2C::Hung { hung } => self.shelves.hung = hung.into_iter().take(200).collect(),
            _ => {}
        }
    }
    fn thing_came(&mut self, id: String, name: String, kind: Kind, data: &str) {
        // only what it says it is, and what we were promised
        let Some(b) = unhex(data).filter(|b| looks_right(kind, b) && sha256_hex(b) == id) else {
            return self.say(pal::HOT, format!("{name} did not arrive whole, so it was thrown away."));
        };
        if kind == Kind::Picture {
            let dir = pictures();
            let _ = std::fs::create_dir_all(&dir);
            // some 200 MB of other people's pictures are enough
            let mut all: Vec<_> = std::fs::read_dir(&dir).into_iter().flatten().flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
            if all.len() > 500 {
                all.sort();
                all.iter().take(100).for_each(|p| { let _ = std::fs::remove_file(&p.1); });
            }
            let _ = std::fs::write(dir.join(&id), b);
            self.shelves.asked = None;
            self.shelves.small.remove(&id);
            self.pages.dirty = true;
            if self.shelves.view.as_ref().is_some_and(|v| v.frame && v.things.first().is_some_and(|t| t.id == id)) {
                self.show_big(&id);
            }
            return;
        }
        let dir = folder(kind);
        let _ = std::fs::create_dir_all(&dir);
        let mut name = dtnet::safe_name(&name);
        if kind == Kind::Theme && !name.ends_with(".theme") {
            name.push_str(".theme");
        }
        // the same thing twice needs no second file
        if std::fs::read(dir.join(&name)).is_ok_and(|had| had == b) {
            self.shelves.got = Some((dir.join(&name), kind));
            return self.say(pal::TITLE, format!("You have {name} already. /wear puts it on."));
        }
        let path = dtnet::fresh_path(&dir, &name);
        if let Err(e) = std::fs::write(&path, &b) {
            return self.say(pal::HOT, format!("Could not keep {name}: {e}"));
        }
        self.sound_here(dtsound::Fx::Take, 0.6);
        self.got_look(&path, kind);
    }
    /// A theme, cursor or icon of ours now: see that it is one, and say how
    /// to use it.
    fn got_look(&mut self, path: &Path, kind: Kind) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let good = match kind {
            Kind::Theme => Ok(()),
            Kind::Cursor => dtwall::cursor::read(path).map(|_| ()),
            Kind::Icon => dtlaunch::keep_icon(path).map(|_| ()),
            Kind::Picture => Ok(()),
        };
        if let Err(e) = good {
            let _ = std::fs::remove_file(path);
            return self.say(pal::HOT, format!("{name} can't be used: {e}."));
        }
        self.shelves.got = Some((path.into(), kind));
        self.say(pal::TITLE, match kind {
            Kind::Icon => format!("{name} is in Dialtone/Icons. Right-click a shortcut on your desktop to give it this icon."),
            k => format!("{name} is yours. /wear puts this {} on.", k.word()),
        });
    }
    /// A file came from someone's hand or off the ground: is it a look?
    pub fn file_arrived(&mut self, path: &Path) {
        let Some(kind) = sort_of(path) else { return };
        let Some(b) = std::fs::read(path).ok().filter(|b| looks_right(kind, b)) else { return };
        let dir = folder(kind);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let _ = std::fs::create_dir_all(&dir);
        let to = dtnet::fresh_path(&dir, &name);
        if std::fs::write(&to, b).is_ok() {
            self.got_look(&to, kind);
        }
    }
    pub fn wear(&mut self) {
        let Some((p, kind)) = self.shelves.got.clone() else { return self.say(pal::TITLE, "/wear puts on the last theme or cursor that someone gave you.".into()) };
        let name = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match kind {
            Kind::Theme if dtui::own_themes().contains(&name) => dtui::set_setting("theme", &format!("own:{name}")),
            Kind::Cursor => dtwall::cursor::keep(&dtwall::cursor::Which::Own(p, None), dtwall::cursor::chosen().1),
            _ => return self.say(pal::TITLE, "That isn't something to put on. Look & Settings on your desktop has the rest.".into()),
        }
        self.ui.theme = dtui::Theme::load();
        self.ui.announce_settings();
        self.say(pal::TITLE, format!("You wear {name} now. Look & Settings has your others."));
    }

    // ---- lists ----
    pub fn shelf_list(&self, sel: usize) -> List {
        let empty = List { title: String::new(), rows: vec![], sel: 0, empty: "", foot: vec![] };
        let Some(v) = &self.shelves.view else { return empty };
        let short = |n: &str| n.split('#').next().unwrap_or("").to_string();
        let rows = v.things.iter().map(|t| Row { left: stem(&t.name), right: format!("{}, by {}{}", t.kind.word(), if t.mine && t.by.is_empty() { "you".into() } else { short(&t.by) }, match t.taken { 0 => String::new(), n => format!(", taken {n}x") }), icon: Icon::Tint(t.tint.clone()) }).collect();
        List { title: "Swap shelf".into(), rows, sel, empty: "Nothing here yet. P leaves one of your themes, cursors or icons for others.", foot: vec!["Enter: take a copy   P: leave one of yours   X: take yours off   Esc: close", "What you take goes in the Dialtone folder of your home folder; /wear puts it on."] }
    }
    pub fn put_list(&self, sel: usize) -> List {
        let frame = self.shelves.view.as_ref().is_some_and(|v| v.frame);
        let rows = self.shelves.mine.iter().map(|(p, k)| {
            let tint = if *k == Kind::Theme { std::fs::read_to_string(p).map(|t| tint(&t)).unwrap_or_default() } else { vec![] };
            Row { left: p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), right: k.word().into(), icon: Icon::Tint(tint) }
        }).collect();
        List { title: if frame { "Hang which picture?".into() } else { "Leave which of yours?".into() }, rows, sel, empty: if frame { "No pictures yet. Paint one: Dial > Paint saves them in your Pictures folder." } else { "You have no themes, cursors or icons of your own. Look & Settings makes them." }, foot: vec!["Enter: this one   Esc: back"] }
    }
    fn choose_mine(&mut self) {
        let frame = self.shelves.view.as_ref().is_some_and(|v| v.frame);
        let mut v: Vec<(std::time::SystemTime, PathBuf, Kind)> = vec![];
        let mut look = |dir: PathBuf, k: Kind, good: &dyn Fn(&Path) -> bool| {
            v.extend(std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file() && good(p) && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p, k))));
        };
        if frame {
            look(dtnet::home().join("Pictures"), Kind::Picture, &dtwall::is_picture);
            look(dtnet::home().join("Pictures/Dialtone"), Kind::Picture, &dtwall::is_picture);
            look(dtnet::home().join("Dialtone/Saved"), Kind::Picture, &dtwall::is_picture);
        } else {
            look(folder(Kind::Theme), Kind::Theme, &|p| p.extension().is_some_and(|e| e == "theme"));
            look(folder(Kind::Cursor), Kind::Cursor, &dtwall::cursor::is_cursor);
            look(folder(Kind::Icon), Kind::Icon, &dtlaunch::is_icon);
        }
        // the newest first
        v.sort_by(|a, b| b.0.cmp(&a.0));
        self.shelves.mine = v.into_iter().take(300).map(|x| (x.1, x.2)).collect();
        self.overlay = Overlay::ShelfPut(0);
    }
    pub fn shelf_char(&mut self, c: char, sel: usize) {
        let Some(v) = &self.shelves.view else { return };
        let (piece, id, can) = (v.piece, v.things.get(sel).filter(|t| t.mine).map(|t| t.id.clone()), v.can);
        match (c, &self.overlay) {
            ('p', Overlay::Shelf(_) | Overlay::Picture) if can => self.choose_mine(),
            ('x', Overlay::Shelf(_) | Overlay::Picture) => {
                if let Some(id) = id {
                    self.send(C2S::Shelf { piece, act: Act::Remove { id } });
                    if self.overlay == Overlay::Picture {
                        self.close_shelf();
                    } else {
                        self.overlay = Overlay::Shelf(sel.saturating_sub(1));
                    }
                }
            }
            ('s', Overlay::Picture) => {
                let Some(t) = v.things.first() else { return };
                let dir = dtnet::home().join("Pictures");
                let to = dtnet::fresh_path(&dir, &format!("{}.png", stem(&t.name)));
                let r = std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(pictures().join(&t.id), &to));
                self.say(pal::TITLE, match r { Ok(_) => format!("Saved {}", to.display()), Err(e) => format!("Could not save it: {e}") });
            }
            _ => {}
        }
    }
    pub fn shelf_choose(&mut self, sel: usize) {
        let Some(v) = &self.shelves.view else { return };
        if let Some(id) = v.things.get(sel).map(|t| t.id.clone()) {
            let piece = v.piece;
            self.send(C2S::Shelf { piece, act: Act::Take { id } });
        }
    }
    pub fn put_choose(&mut self, sel: usize) {
        let (Some(v), Some((p, kind))) = (&self.shelves.view, self.shelves.mine.get(sel).cloned()) else { return };
        let (piece, frame) = (v.piece, v.frame);
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let data = if kind == Kind::Picture { packed(&p) } else { std::fs::read(&p).map_err(|e| e.to_string()) };
        let data = data.and_then(|d| if looks_right(kind, &d) { Ok(d) } else { Err("it is too big for this, or damaged".into()) });
        match data {
            Ok(d) => {
                let tint = if kind == Kind::Theme { tint(&String::from_utf8_lossy(&d)) } else { vec![] };
                self.send(C2S::Shelf { piece, act: Act::Put { name, kind, data: hex(&d), tint } });
                self.overlay = if frame { Overlay::None } else { Overlay::Shelf(0) };
                if frame {
                    self.shelves.view = None;
                    self.shelves.at = None;
                    self.send(C2S::Shelf { piece, act: Act::Leave });
                }
            }
            Err(e) => {
                self.close_shelf();
                self.say(pal::HOT, format!("{name} can't go there: {e}."));
            }
        }
    }

    // ---- pictures ----
    fn show_big(&mut self, id: &str) {
        let p = pictures().join(id);
        if !p.exists() {
            let Some(piece) = self.shelves.view.as_ref().map(|v| v.piece) else { return };
            return self.send(C2S::Shelf { piece, act: Act::Take { id: id.into() } });
        }
        match dtwall::open(&p) {
            Ok(i) => {
                let (mw, mh) = ((self.w - 60).max(60), (self.h - 120).max(60));
                let k = (mw as f32 / i.w as f32).min(mh as f32 / i.h as f32).min(4.0);
                // small ones by whole steps, so that points stay square
                let k = if k >= 1.0 { k.floor() } else { k };
                let (w, h) = (((i.w as f32 * k) as i32).max(1), ((i.h as f32 * k) as i32).max(1));
                let px = dtwall::place(&i, w as usize, h as usize, dtwall::Fit::Stretch, 0);
                self.shelves.big = Some((id.into(), w, h, px));
                self.overlay = Overlay::Picture;
            }
            Err(e) => {
                let _ = std::fs::remove_file(p);
                self.close_shelf();
                self.say(pal::HOT, format!("That picture can't be shown: {e}."));
            }
        }
    }
    pub fn draw_big(&self) {
        let (Some((_, w, h, px)), Some(v)) = (&self.shelves.big, &self.shelves.view) else { return };
        let Some(t) = v.things.first() else { return };
        let (ui, b) = (&self.ui, self.buf);
        let title = format!("{}, by {}", stem(&t.name), t.by.split('#').next().unwrap_or(""));
        let bw = (w + 28).max(46 * ui.cw as i32 + 28);
        let bh = h + 2 * ui.ch as i32 + 56;
        let (x, y) = self.dialog(bw, bh, &dtui::Ui::cut(&title, ((bw - 20) / ui.cw as i32) as usize));
        ui.fill(b, 0x3a2412, x + (bw - w) / 2 - 5, y + 5, w + 10, h + 10);
        ui.fill(b, 0xc89438, x + (bw - w) / 2 - 3, y + 7, w + 6, h + 6);
        ui.picture(b, x + (bw - w) / 2, y + 10, *w as usize, px);
        let foot = if v.can { "S: save a copy   P: another   X: take it down" } else { "S: save a copy   Esc: close" };
        ui.text(b, x + 12, y + h + 24, pal::SHADE, pal::FACE, &dtui::Ui::cut(&foot, ((bw - 20) / ui.cw as i32) as usize));
    }
    /// Pictures in their frames, and asking for those we don't have.
    pub fn prepare_pictures(&mut self) {
        for h in self.shelves.hung.clone() {
            if self.shelves.small.contains_key(&h.id) {
                continue;
            }
            let good = h.id.len() == 64 && h.id.bytes().all(|b| b.is_ascii_hexdigit());
            let p = pictures().join(&h.id);
            if good && !p.exists() {
                if self.shelves.asked.is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
                    self.shelves.asked = Some(Instant::now());
                    self.send(C2S::Shelf { piece: h.piece, act: Act::Take { id: h.id } });
                }
                continue;
            }
            let pix = dtwall::open(&p).ok().filter(|_| good).and_then(|i| {
                let px = dtwall::place(&i, HOLE.2 as usize, HOLE.3 as usize, dtwall::Fit::Whole, 0xe8e0d0);
                let id = self.ui.conn.generate_id().ok()?;
                self.ui.conn.create_pixmap(self.ui.depth, id, self.win, HOLE.2 as u16, HOLE.3 as u16).ok()?;
                self.ui.picture(id, 0, 0, HOLE.2 as usize, &px);
                Some(id)
            });
            self.shelves.small.insert(h.id, pix);
        }
    }
    pub fn draw_hung(&self, s: &Session, cx: i32, cy: i32) {
        for h in &self.shelves.hung {
            let (Some(f), Some(Some(p))) = (s.furniture.iter().find(|f| f.id == h.piece && f.kind == "frame"), self.shelves.small.get(&h.id)) else { continue };
            let (x, y) = (f.x * TS - cx + HOLE.0, (f.y - 1) * TS - cy + HOLE.1);
            if self.in_view(x, y, HOLE.2, HOLE.3) {
                let _ = self.ui.conn.copy_area(*p, self.buf, self.ui.gc, 0, 0, x as i16, y as i16, HOLE.2 as u16, HOLE.3 as u16);
            }
        }
    }
}

/// A few of a theme's colours, to know it by.
fn tint(t: &str) -> Vec<u32> {
    let t = dtui::Theme::read(t);
    vec![t.desk, t.title, t.title2, t.accent, t.paper]
}
