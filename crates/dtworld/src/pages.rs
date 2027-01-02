//! Home pages: a window like the first browsers had, for the pages of the
//! homes in a world. One's own is written in Notepad, as a file.

use super::*;
use proto::page::{self, Act, Block, View, STYLES};
use std::time::SystemTime;

const BAR: i32 = 36;
const FOOT: i32 = 40;
const PAD: i32 = 22;

pub struct Pages {
    pub win: Window,
    buf: Pixmap,
    w: i32,
    h: i32,
    pub open: bool,
    view: Option<View>,
    scroll: i32,
    /// how long the page is, and where its links are
    long: i32,
    links: Vec<(i32, i32, i32, i32, String)>,
    been: Vec<String>,
    /// the file with our own page, for which home, and when we last sent it
    file: Option<(PathBuf, String, Option<SystemTime>)>,
    looked: Instant,
    pub dirty: bool,
    /// pictures on it as they are drawn, and those we asked for
    photos: HashMap<String, Option<(i32, i32, Vec<u32>)>>,
    asked: std::collections::HashSet<String>,
}

impl Pages {
    pub fn new(ui: &Ui) -> Res<Pages> {
        let (w, h) = (560, 520);
        let mask = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY;
        let win = ui.window(0, 0, w as u16, h as u16, pal::FACE, mask, false)?;
        ui.setup_app(win, "Home page");
        ui.limits(win, (360, 300), None);
        ui.set_icon(win, "house");
        let buf = ui.conn.generate_id()?;
        ui.conn.create_pixmap(ui.depth, buf, win, w as u16, h as u16)?;
        Ok(Pages { win, buf, w, h, open: false, view: None, scroll: 0, long: 0, links: vec![], been: vec![], file: None, looked: Instant::now(), dirty: false, photos: HashMap::new(), asked: Default::default() })
    }
    fn buttons(&self) -> Vec<(&'static str, &'static str)> {
        let Some(v) = &self.view else { return vec![] };
        let mut b = vec![("back", "Back"), ("visit", "Go in"), ("book", "Guestbook")];
        if v.prev.is_some() {
            b.push(("prev", "< Ring"));
            b.push(("next", "Ring >"));
        }
        if v.mine {
            b.push(("write", "Write it"));
        }
        b
    }
}

impl App {
    pub fn look_at_page(&mut self, home: &str) {
        self.send(C2S::Page { home: home.into(), act: Act::Look });
    }
    pub fn page_msg(&mut self, mut v: View) {
        v.by = clean_text(&v.by, 40);
        v.text = v.text.lines().take(page::LINES_MAX).map(|l| clean_text(l, 400)).collect::<Vec<_>>().join("\n");
        let p = &mut self.pages;
        let anew = p.view.as_ref().is_none_or(|o| o.home != v.home || o.text == v.text);
        if p.view.as_ref().is_none_or(|o| o.home != v.home) {
            p.scroll = 0;
            if p.been.last() != Some(&v.home) {
                p.been.push(v.home.clone());
            }
            if p.been.len() > 50 {
                p.been.remove(0);
            }
        }
        let title = format!("{} - Home page", v.home);
        p.view = Some(v);
        p.dirty = true;
        // one that is saved again comes up behind what it is written in
        let writing = p.open && !anew;
        if !p.open {
            p.open = true;
            let _ = self.ui.conn.map_window(self.pages.win);
        }
        self.ui.set_title(self.pages.win, &title);
        if !writing {
            self.activate(self.pages.win);
        }
    }
    pub fn close_page(&mut self) {
        self.pages.open = false;
        let _ = self.ui.conn.unmap_window(self.pages.win);
        self.activate(self.win);
    }
    /// Out of the world: what is on show belonged to it.
    pub fn pages_moved_on(&mut self) {
        (self.pages.view, self.pages.file) = (None, None);
        self.pages.been.clear();
        self.pages.photos.clear();
        self.pages.asked.clear();
        if self.pages.open {
            self.close_page();
        }
    }
    pub fn resize_page(&mut self, w: i32, h: i32) -> Res<()> {
        let p = &mut self.pages;
        if (w, h) != (p.w, p.h) {
            (p.w, p.h) = (w, h);
            self.ui.fit_buffer(&mut p.buf, p.win, w, h)?;
        }
        p.dirty = true;
        Ok(())
    }

    /// Have the pictures of the page ready to draw, or ask for them.
    fn page_photos(&mut self, v: &View) {
        for (_, id) in v.photos.iter().take(page::PHOTOS_MAX) {
            if self.pages.photos.contains_key(id) || id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            let p = shelves::pictures().join(id);
            if !p.exists() {
                if self.pages.asked.insert(id.clone()) {
                    self.send(C2S::Page { home: v.home.clone(), act: Act::Get { id: id.clone() } });
                }
                continue;
            }
            let small = dtwall::open(&p).ok().map(|i| {
                let k = (460.0 / i.w as f32).min(360.0 / i.h as f32).min(1.0);
                let (w, h) = (((i.w as f32 * k) as usize).max(1), ((i.h as f32 * k) as usize).max(1));
                (w as i32, h as i32, dtwall::place(&i, w, h, dtwall::Fit::Stretch, 0))
            });
            if self.pages.photos.len() > 60 {
                self.pages.photos.clear();
            }
            self.pages.photos.insert(id.clone(), small);
        }
    }

    /// Open our own page in Notepad; what is saved there goes to the world.
    fn write_page(&mut self) {
        let Some(v) = self.pages.view.clone().filter(|v| v.mine) else { return };
        let Screen::World(s) = &self.screen else { return };
        let dir = dtnet::home().join("Dialtone").join("Pages");
        let file = dir.join(dtnet::safe_name(&format!("{} in {}.txt", v.home, s.name)));
        let text = if v.text.trim().is_empty() { page::first(&v.home, &v.by) } else { format!("{}\n", v.text) };
        // a page of the same text needs no writing; another is kept aside
        let had = std::fs::read_to_string(&file).unwrap_or_default();
        if !had.trim().is_empty() && had.trim_end() != text.trim_end() && !v.text.trim().is_empty() {
            let _ = std::fs::rename(&file, dtnet::fresh_path(&dir, &format!("{} before.txt", v.home)));
        }
        if had.trim().is_empty() || !v.text.trim().is_empty() {
            if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, &text)) {
                return self.say(pal::HOT, format!("Can't write {}: {e}", file.display()));
            }
        }
        let made = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        // one that is new is put up as it is, so there is something to see
        if v.text.trim().is_empty() {
            let text = std::fs::read_to_string(&file).unwrap_or(text);
            self.send(C2S::Page { home: v.home.clone(), act: Act::Set { text } });
        }
        dtui::spawn(&format!("dtnote {}", dtlaunch::quote(&file.display().to_string())));
        self.pages.file = Some((file, v.home, made));
        self.say(pal::TITLE, "Your page is open in Notepad. Save it there and it is up.".into());
    }
    pub fn mind_page(&mut self) {
        if self.pages.looked.elapsed() < Duration::from_millis(700) {
            return;
        }
        self.pages.looked = Instant::now();
        let Some((file, home, sent)) = self.pages.file.clone() else { return };
        let made = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        if made.is_none() || made == sent {
            return;
        }
        let Ok(text) = std::fs::read_to_string(&file) else { return };
        if let Some(f) = &mut self.pages.file {
            f.2 = made;
        }
        if text.len() > page::TEXT_MAX || text.lines().count() > page::LINES_MAX {
            self.say(pal::HOT, format!("Your page is long: only the first {} letters and {} lines are shown.", page::TEXT_MAX, page::LINES_MAX));
        }
        let text: String = text.chars().take(page::TEXT_MAX).collect();
        self.send(C2S::Page { home, act: Act::Set { text } });
    }

    fn page_do(&mut self, what: &str) {
        let Some(v) = self.pages.view.clone() else { return };
        match what {
            "back" => {
                self.pages.been.pop();
                match self.pages.been.pop() {
                    Some(h) => self.look_at_page(&h),
                    None => self.close_page(),
                }
            }
            "visit" => {
                self.activate(self.win);
                self.send(C2S::Visit { place: v.home });
            }
            "book" => {
                self.activate(self.win);
                self.look_at_home(&v.home);
            }
            "prev" => v.prev.iter().for_each(|h| self.look_at_page(h)),
            "next" => v.next.iter().for_each(|h| self.look_at_page(h)),
            "write" => self.write_page(),
            _ => {}
        }
    }
    fn page_button(&self, i: usize) -> (i32, i32) {
        let b = self.pages.buttons();
        let w = |i: usize| self.ui.text_w(b[i].1) + 16;
        (8 + (0..i).map(|j| w(j) + 5).sum::<i32>(), w(i))
    }
    pub fn page_press(&mut self, x: i32, y: i32, button: u8) {
        let p = &mut self.pages;
        p.dirty = true;
        let most = (p.long - (p.h - BAR - FOOT)).max(0);
        match button {
            4 => p.scroll = (p.scroll - 48).max(0),
            5 => p.scroll = (p.scroll + 48).min(most),
            1 if y >= p.h - FOOT => {
                let n = p.buttons().len();
                let hit = (0..n).find(|i| { let (bx, bw) = self.page_button(*i); x >= bx && x < bx + bw });
                if let Some(i) = hit {
                    let what = self.pages.buttons()[i].0;
                    self.page_do(what);
                }
            }
            1 if y > BAR => {
                if let Some(l) = p.links.iter().find(|l| x >= l.0 && x < l.0 + l.2 && y >= l.1 && y < l.1 + l.3).map(|l| l.4.clone()) {
                    self.look_at_page(&l);
                }
            }
            _ => {}
        }
    }
    pub fn page_key(&mut self, k: Key) {
        let p = &mut self.pages;
        p.dirty = true;
        let view = p.h - BAR - FOOT;
        let most = (p.long - view).max(0);
        match k {
            Key::Escape => self.close_page(),
            Key::Backspace => self.page_do("back"),
            Key::Left => self.page_do("prev"),
            Key::Right => self.page_do("next"),
            Key::Up => p.scroll = (p.scroll - 32).max(0),
            Key::Down => p.scroll = (p.scroll + 32).min(most),
            Key::PageUp => p.scroll = (p.scroll - view + 30).max(0),
            Key::PageDown | Key::Char(' ') => p.scroll = (p.scroll + view - 30).min(most),
            Key::Home => p.scroll = 0,
            Key::End => p.scroll = most,
            Key::Enter => self.page_do("visit"),
            _ => {}
        }
    }

    pub fn draw_page(&mut self) {
        if !self.pages.open || !std::mem::take(&mut self.pages.dirty) {
            return;
        }
        let Some(v) = self.pages.view.clone() else { return };
        self.page_photos(&v);
        let (ui, b) = (&self.ui, self.pages.buf);
        let (w, h, ch, cw) = (self.pages.w, self.pages.h, ui.ch as i32, ui.cw as i32);
        let (style, blocks) = page::read(&v.text);
        let (name, ground, ink, head, link) = STYLES[style];
        let (top, bottom) = (BAR, h - FOOT);
        ui.fill(b, ground, 0, top, w, bottom - top);
        // what the ground is made of goes along with the page
        let off = self.pages.scroll;
        let spots = |step: i32, f: &dyn Fn(i32, i32, u32)| {
            for r in off / step..=(off + bottom - top) / step {
                for c in 0..=w / step {
                    let hs = draw::hash(c, r);
                    f(c * step + (hs % step as u32) as i32, top + r * step - off + (hs / 97 % step as u32) as i32, hs / 7919);
                }
            }
        };
        match name {
            "stars" => spots(26, &|x, y, k| ui.fill(b, [0xffffff, 0x8890c0, 0xf2c230, 0x60f0c0][k as usize % 4], x, y, 1 + (k % 5 == 0) as i32, 1 + (k % 5 == 0) as i32)),
            "bricks" => {
                for r in off / 16..=(off + bottom - top) / 16 {
                    let y = top + r * 16 - off;
                    ui.fill(b, 0x6a3024, 0, y + 14, w, 2);
                    for c in 0..=w / 32 + 1 {
                        ui.fill(b, 0x6a3024, c * 32 - if r % 2 == 0 { 0 } else { 16 }, y, 2, 14);
                    }
                }
            }
            "clouds" => spots(110, &|x, y, _| [(0, 6, 44, 10), (8, 0, 16, 8), (20, -3, 14, 10)].iter().for_each(|(a, d, ww, hh)| ui.fill(b, 0xdcecfc, x + a - 20, y + d, *ww, *hh))),
            _ => {}
        }
        let cols = ((w - 2 * PAD - 14) / cw).max(10) as usize;
        let mut y = top + 16 - off;
        let mut links = vec![];
        let vis = |y: i32, hh: i32| y + hh > top && y < bottom;
        // words on the ground itself: a strip of its colour behind them
        let say = |x: i32, y: i32, c: u32, t: &str| if vis(y, ch) { ui.text(b, x, y, c, ground, t) };
        for bl in &blocks {
            match bl {
                Block::Head(t) => {
                    for l in dtui::wrap(t, cols / 2) {
                        let lw = l.chars().count() as i32 * cw * 2;
                        if vis(y, 2 * ch) {
                            self.big_words(b, (w - lw) / 2, y, 2, head, ground, &l);
                        }
                        y += 2 * ch + 4;
                    }
                    y += 6;
                }
                Block::Small(t) => {
                    y += 4;
                    for l in dtui::wrap(t, cols) {
                        say(PAD, y, head, &l);
                        if vis(y + ch, 2) {
                            ui.fill(b, head, PAD, y + ch, ui.text_w(&l), 1);
                        }
                        y += ch + 6;
                    }
                }
                Block::Text(t) => {
                    for l in dtui::wrap(t, cols) {
                        say(PAD, y, ink, &l);
                        y += if l.is_empty() { ch / 2 } else { ch + 2 };
                    }
                }
                Block::Item(t) => {
                    for (i, l) in dtui::wrap(t, cols - 3).iter().enumerate() {
                        if i == 0 && vis(y, ch) {
                            ui.fill(b, head, PAD + 8, y + ch / 2 - 3, 6, 6);
                        }
                        say(PAD + 24, y, ink, l);
                        y += ch + 3;
                    }
                }
                Block::Quote(t) => {
                    for l in dtui::wrap(t, cols - 4) {
                        let x = (w - ui.text_w(&l)) / 2;
                        say(x, y, dtui::mix(ink, ground, 0.25), &l);
                        y += ch + 2;
                    }
                }
                Block::Rule => {
                    if vis(y + 6, 6) {
                        for k in 0..(w - 2 * PAD) / 12 {
                            ui.fill(b, if k % 2 == 0 { head } else { link }, PAD + k * 12, y + 6, 8, 4);
                        }
                    }
                    y += 20;
                }
                Block::Link(to, t) => {
                    let t: String = t.chars().take(cols - 3).collect();
                    say(PAD + 20, y, link, &t);
                    if vis(y, ch + 2) {
                        ui.fill(b, link, PAD + 20, y + ch, ui.text_w(&t), 1);
                        ui.text(b, PAD, y, head, ground, ">");
                        links.push((PAD, y, ui.text_w(&t) + 24, ch + 4, to.clone()));
                    }
                    y += ch + 6;
                }
                Block::Photo(n) => {
                    let id = v.photos.iter().find(|p| p.0 == *n).map(|p| &p.1);
                    match id.and_then(|i| self.pages.photos.get(i)) {
                        Some(Some((pw, ph, px))) => {
                            let x = (w - pw) / 2;
                            if vis(y, ph + 12) {
                                ui.fill(b, head, x - 3, y + 1, pw + 6, ph + 6);
                                ui.picture(b, x, y + 4, *pw as usize, px);
                            }
                            y += ph + 18;
                        }
                        got => {
                            say(PAD, y, dtui::mix(ink, ground, 0.5), if id.is_none() || got.is_some() { "(a picture that is no longer here)" } else { "(a picture is on its way...)" });
                            y += ch + 6;
                        }
                    }
                }
                Block::Icons(names) => {
                    let all: Vec<[u32; 256]> = names.iter().filter_map(|n| dtui::icon(n, &ui.theme)).collect();
                    let each = 40.min((w - 2 * PAD) / all.len().max(1) as i32);
                    let x0 = (w - each * all.len() as i32) / 2;
                    if vis(y, 34) {
                        for (k, px) in all.iter().enumerate() {
                            let big: Vec<u32> = (0..32 * 32).map(|i| { let c = px[i / 64 * 16 + i % 32 / 2]; if c >> 24 > 0 { c & 0xffffff } else { ground } }).collect();
                            ui.picture(b, x0 + k as i32 * each + (each - 32) / 2, y, 32, &big);
                        }
                    }
                    y += 40;
                }
            }
        }
        if blocks.is_empty() {
            say(PAD, y, ink, if v.mine { "Your home has no page yet. \"Write it\" begins one." } else { "There is no page here yet." });
            y += ch * 2;
        }
        // the counter, as it should be
        y += 14;
        let t = format!("{:06}", v.visits.min(999_999));
        let (dw, label) = (16, "Visitors");
        let x0 = (w - ui.text_w(label) - 10 - dw * 6) / 2;
        if vis(y, 26) {
            ui.text(b, x0, y + 4, ink, ground, label);
            for (i, d) in t.chars().enumerate() {
                let x = x0 + ui.text_w(label) + 10 + i as i32 * dw;
                ui.fill(b, 0x101010, x, y, dw - 1, 24);
                ui.fill(b, 0x383838, x, y + 11, dw - 1, 1);
                ui.text(b, x + (dw - 1 - cw) / 2, y + 4, 0xf0f0f0, 0x101010, &d.to_string());
            }
        }
        y += 40;
        self.pages.long = y + off - top;
        self.pages.links = links;
        // the bars, over whatever ran under them
        ui.bevel(b, 0, 0, w, BAR, true, pal::FACE);
        ui.text(b, 8, 10, pal::BLACK, pal::FACE, "Page:");
        ui.bevel(b, 60, 5, w - 68, 26, false, pal::FIELD);
        let world = match &self.screen { Screen::World(s) => proto::homes::slug(&s.name), _ => String::new() };
        let addr = format!("dialtone://{world}/{}   by {}", v.home, v.by.split('#').next().unwrap_or(""));
        ui.text(b, 68, 10, pal::BLACK, pal::FIELD, &dtui::Ui::cut(&addr, ((w - 84) / cw).max(4) as usize));
        ui.bevel(b, 0, bottom, w, FOOT, true, pal::FACE);
        for (i, (_, l)) in self.pages.buttons().iter().enumerate() {
            let (x, bw) = self.page_button(i);
            ui.button(b, x, bottom + 7, bw, 26, l, false);
        }
        let (view, long) = (bottom - top, self.pages.long);
        if long > view {
            let knob = (view * view / long).max(16);
            ui.fill(b, pal::FACE, w - 12, top, 12, view);
            ui.bevel(b, w - 12, top + (view - knob) * off / (long - view).max(1), 12, knob, true, pal::FACE);
        }
        let _ = ui.conn.copy_area(b, self.pages.win, ui.gc, 0, 0, 0, 0, w.max(1) as u16, h.max(1) as u16);
    }
    /// The letters of the desktop, some times as large.
    fn big_words(&self, d: Pixmap, x: i32, y: i32, k: i32, fg: u32, bg: u32, t: &str) {
        let (w, h) = (self.ui.text_w(t).max(1), self.ui.ch as i32);
        let Ok(p) = self.ui.conn.generate_id() else { return };
        let _ = self.ui.conn.create_pixmap(self.ui.depth, p, self.win, w as u16, h as u16);
        self.ui.text(p, 0, 0, 0, 0xffffff, t);
        let r = self.ui.conn.get_image(ImageFormat::Z_PIXMAP, p, 0, 0, w as u16, h as u16, !0).ok().and_then(|c| c.reply().ok());
        let _ = self.ui.conn.free_pixmap(p);
        let Some(i) = r.filter(|r| r.data.len() == (w * h * 4) as usize) else { return self.ui.text(d, x, y, fg, bg, t) };
        let fg = dtui::readable(fg, bg);
        let mut rows: Vec<Rectangle> = vec![];
        for yy in 0..h {
            let mut a = 0;
            while a < w {
                let on = |x: i32| i.data[((yy * w + x) * 4 + 1) as usize] < 128;
                let mut e = a + 1;
                while e < w && on(e) == on(a) { e += 1 }
                if on(a) {
                    rows.push(Rectangle { x: (x + a * k) as i16, y: (y + yy * k) as i16, width: ((e - a) * k) as u16, height: k as u16 });
                }
                a = e;
            }
        }
        let _ = self.ui.conn.change_gc(self.ui.gc, &ChangeGCAux::new().foreground(fg));
        let _ = self.ui.conn.poly_fill_rectangle(d, self.ui.gc, &rows);
    }
}
