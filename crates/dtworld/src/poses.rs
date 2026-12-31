//! What people do with their bodies - wave, dance, sit down - and taking
//! pictures in the world.

use super::*;
use proto::page;
use proto::shelf::{Act, Kind};

const WORDS: [(&str, &str); 8] = [("Wave", "to someone"), ("Dance", "until you walk"), ("Sit down", "anywhere, until you walk"), ("Cheer", "with both arms"), ("Laugh", "ha ha"), ("Love", "a heart over your head"), ("Wonder", "hm?"), ("Sleep", "until you walk")];
/// how long the short ones go on
const SHORT: Duration = Duration::from_millis(3000);

#[derive(Default)]
pub struct Poses {
    /// the short ones, by player
    now: HashMap<u32, (u8, Instant)>,
    /// we are taking pictures: whether names are to be in them
    pub photo: Option<bool>,
    /// the next drawing is for a picture, with nothing over it
    pub clean: bool,
    /// the last one that was taken
    last: Option<PathBuf>,
    flash: Option<Instant>,
}

/// What can be done with a picture.
#[derive(Clone)]
enum Use {
    Look,
    Hang(u32),
    Page(String),
    Wall,
    Files,
    Trash,
}

impl App {
    /// What someone is doing: 1 more than its place in EMOTES, or 0.
    pub fn pose_of(&self, p: &Player) -> u8 {
        self.poses.now.get(&p.id).filter(|e| e.1.elapsed() < SHORT).map_or(p.pose, |e| e.0)
    }
    pub fn emote_msg(&mut self, id: u32, what: u8) {
        if what as usize > EMOTES.len() {
            return;
        }
        let Screen::World(s) = &mut self.screen else { return };
        let Some(p) = s.players.get_mut(&id) else { return };
        if lasts(what) || what == 0 {
            p.pose = what;
            self.poses.now.remove(&id);
        } else {
            self.poses.now.insert(id, (what, Instant::now()));
        }
    }
    /// They went on: whatever they did is over.
    pub fn moved_on(&mut self, id: u32) {
        self.poses.now.remove(&id);
    }
    pub fn emote(&mut self, what: u8) {
        let Screen::World(s) = &self.screen else { return };
        if s.ver < 13 {
            return self.say(pal::HOT, "This world runs an older Dialtone, which doesn't know that.".into());
        }
        // the same again ends one that lasts
        let what = if s.players.get(&s.you).is_some_and(|p| p.pose == what && what > 0) { 0 } else { what };
        self.send(C2S::Emote { what });
    }
    pub fn emote_list(&self, sel: usize) -> List {
        let mine = if let Screen::World(s) = &self.screen { s.players.get(&s.you).map_or(0, |p| p.pose) } else { 0 };
        let rows = WORDS.iter().enumerate().map(|(i, (w, t))| Row { left: format!("{}  {w}{}", i + 1, if mine as usize == i + 1 { " (now)" } else { "" }), right: t.to_string(), icon: Icon::None }).collect();
        List { title: "What to do?".into(), rows, sel, empty: "", foot: vec!["1 to 8, or Enter   S sits down at any time   Esc: close", "In the chat: /wave, /dance, /sit and so on"] }
    }
    pub fn emote_choose(&mut self, sel: usize) {
        self.overlay = Overlay::None;
        self.emote(sel as u8 + 1);
    }

    /// Over someone's head: what they feel.
    pub fn draw_feeling(&self, p: &Player, x: i32, y: i32) {
        let what = self.pose_of(p);
        if !matches!(what, 5..=8) {
            return;
        }
        let (ui, b) = (&self.ui, self.buf);
        let up = (self.frame / 2 % 2) as i32;
        let (bx, by) = (x + 25, y - 8 - up);
        let f = |c: u32, dx: i32, dy: i32, w: i32, h: i32| ui.fill(b, c, bx + dx, by + dy, w, h);
        if what == 6 {
            for (dx, dy, w, h) in [(1, 0, 5, 9), (8, 0, 5, 9), (0, 1, 14, 6), (2, 8, 10, 3), (4, 10, 6, 3), (6, 12, 2, 2)] {
                f(pal::DARK, dx - 1, dy - 1, w + 2, h + 2);
            }
            for (dx, dy, w, h) in [(1, 0, 5, 9), (8, 0, 5, 9), (0, 1, 14, 6), (2, 8, 10, 3), (4, 10, 6, 3), (6, 12, 2, 2)] {
                f(0xe04060, dx, dy, w, h);
            }
            return f(0xffb0c0, 2, 2, 2, 2);
        }
        let t = match what { 5 => "ha ha", 7 => "?", _ => ["z", "zZ"][up as usize] };
        ui.text(b, bx, by, pal::BLACK, pal::WHITE, &format!(" {t} "));
    }

    // ---- pictures of the world ----
    pub fn photo_mode(&mut self) {
        let Screen::World(s) = &mut self.screen else { return };
        s.build = false;
        self.furnish.carry = None;
        self.poses.photo = Some(false);
    }
    /// True if the key was for the camera.
    pub fn photo_key(&mut self, k: Key) -> bool {
        let Some(names) = self.poses.photo else { return false };
        match k {
            Key::Char(' ') | Key::Enter => self.take_photo(),
            Key::Char('n' | 'N') => self.poses.photo = Some(!names),
            Key::Char('k' | 'K') | Key::Escape => self.poses.photo = None,
            Key::Char(c @ '1'..='8') => self.emote(c as u8 - b'0'),
            Key::Left | Key::Right | Key::Up | Key::Down => return false,
            _ => {}
        }
        true
    }
    pub fn draw_photo_bar(&self) {
        let Some(names) = self.poses.photo else { return };
        let (ui, b, w, mh) = (&self.ui, self.buf, self.w, self.map_h());
        if self.poses.clean {
            return;
        }
        // the corners of what is taken
        let c = if self.poses.flash.is_some_and(|t| t.elapsed() < Duration::from_millis(250)) { 0xffffff } else { pal::ACCENT };
        for (x, y, dx, dy) in [(6, 6, 1, 1), (w - 7, 6, -1, 1), (6, mh - 7, 1, -1), (w - 7, mh - 7, -1, -1)] {
            ui.fill(b, c, x.min(x + dx * 27), y - (dy < 0) as i32 * 2, 28, 3);
            ui.fill(b, c, x - (dx < 0) as i32 * 2, y.min(y + dy * 27), 3, 28);
        }
        ui.bevel(b, 0, mh, w, self.h - mh, true, pal::FACE);
        let t = dtui::hints(&["Space: take it", if names { "N: no names" } else { "N: with names" }, "arrows: walk", "1-8: wave, dance, sit...", "Esc: done"], ((w - 20) / ui.cw as i32).max(10) as usize);
        ui.text(b, 10, mh + 5, pal::BLACK, pal::FACE, &t);
    }
    fn take_photo(&mut self) {
        let Screen::World(s) = &self.screen else { return };
        let world = s.name.clone();
        self.poses.clean = true;
        self.draw();
        self.poses.clean = false;
        let (w, h) = (self.w.max(1) as u16, self.map_h().max(1) as u16);
        let r = self.ui.conn.get_image(ImageFormat::Z_PIXMAP, self.buf, 0, 0, w, h, !0).ok().and_then(|c| c.reply().ok());
        let Some(i) = r.filter(|r| self.ui.plain_pixels() && r.data.len() == w as usize * h as usize * 4) else {
            return self.say(pal::HOT, "This screen shows colours in a way that isn't understood, so no picture was taken.".into());
        };
        let rgb: Vec<u8> = i.data.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
        let dir = dtnet::home().join("Pictures").join("Dialtone");
        let r = std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|_| {
            let p = dtnet::fresh_path(&dir, &dtnet::safe_name(&format!("{world} {}.png", stamp())));
            let mut out = vec![];
            let mut e = png::Encoder::new(&mut out, w as u32, h as u32);
            e.set_color(png::ColorType::Rgb);
            e.write_header().and_then(|mut w| { w.write_image_data(&rgb)?; w.finish() }).map_err(|e| e.to_string())?;
            std::fs::write(&p, out).map_err(|e| e.to_string())?;
            Ok(p)
        });
        match r {
            Ok(p) => {
                self.sound_here(dtsound::Fx::Click, 0.8);
                self.poses.flash = Some(Instant::now());
                self.poses.last = Some(p);
                // to know which homes are ours
                self.send(C2S::Homes);
                self.overlay = Overlay::Photo(0);
            }
            Err(e) => self.say(pal::HOT, format!("The picture could not be kept: {e}")),
        }
    }
    fn photo_uses(&self) -> Vec<(String, Use)> {
        let Screen::World(s) = &self.screen else { return vec![] };
        let mut v = vec![("Look at it".to_string(), Use::Look)];
        if s.can_build {
            let frames: Vec<u32> = s.furniture.iter().filter(|f| f.kind == "frame").map(|f| f.id).collect();
            for (n, f) in frames.iter().enumerate().take(6) {
                let has = self.shelves.hung.iter().find(|h| h.piece == *f).map_or(" (empty)".into(), |h| format!(" (now {})", dtui::Ui::cut(&h.name, 20)));
                v.push((format!("Hang it in {}{has}", if frames.len() == 1 { "the frame here".into() } else { format!("frame {} here", n + 1) }), Use::Hang(*f)));
            }
        }
        if s.ver >= 13 {
            v.extend(self.homes.mine().into_iter().take(4).map(|h| (format!("Put it on the page of {h}"), Use::Page(h))));
        }
        v.extend([("Use it as your background".into(), Use::Wall), ("Show it in Files".into(), Use::Files), ("Throw it away".into(), Use::Trash)]);
        v
    }
    pub fn photo_list(&self, sel: usize) -> List {
        let rows = self.photo_uses().into_iter().map(|(t, _)| Row { left: t, right: String::new(), icon: Icon::None }).collect();
        List { title: "A picture was taken".into(), rows, sel, empty: "", foot: vec!["Enter: do it   Esc: take another", "It is in Pictures/Dialtone. A frame in a room of yours can hold it: press Space at one."] }
    }
    pub fn photo_choose(&mut self, sel: usize) {
        let (Some(p), Some((_, what))) = (self.poses.last.clone(), self.photo_uses().into_iter().nth(sel)) else { return };
        self.overlay = Overlay::None;
        let q = dtlaunch::quote(&p.display().to_string());
        match what {
            Use::Look => dtui::spawn(&format!("dtview {q}")),
            Use::Files => dtui::spawn(&format!("dtfiles {}", dtlaunch::quote(&p.parent().unwrap_or(&p).display().to_string()))),
            Use::Wall => {
                dtwall::Wall::Picture(p, dtwall::Fit::Fill).keep();
                self.ui.announce_settings();
                self.say(pal::TITLE, "It is your background now.".into());
            }
            Use::Trash => {
                let _ = std::fs::remove_file(&p);
                self.poses.last = None;
                self.say(pal::TITLE, "The picture is gone.".into());
            }
            Use::Hang(piece) => match shelves::packed(&p) {
                Ok(d) => {
                    let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    self.send(C2S::Shelf { piece, act: Act::Put { name, kind: Kind::Picture, data: hex(&d), tint: vec![] } });
                    self.poses.photo = None;
                }
                Err(e) => self.say(pal::HOT, format!("It can't be hung: {e}.")),
            },
            Use::Page(home) => match shelves::packed(&p) {
                Ok(d) => {
                    self.send(C2S::Page { home, act: page::Act::Photo { data: hex(&d) } });
                    self.poses.photo = None;
                }
                Err(e) => self.say(pal::HOT, format!("It can't go there: {e}.")),
            },
        }
    }
    pub fn poses_moved_on(&mut self) {
        self.poses.now.clear();
        self.poses.photo = None;
        if matches!(self.overlay, Overlay::Photo(_) | Overlay::Emotes(_)) {
            self.overlay = Overlay::None;
        }
    }
}

fn stamp() -> String {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut m: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut m);
        format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", m.tm_year + 1900, m.tm_mon + 1, m.tm_mday, m.tm_hour, m.tm_min, m.tm_sec)
    }
}
