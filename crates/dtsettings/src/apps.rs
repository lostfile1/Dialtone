//! Which program opens what, and which ones start at login.

use crate::*;
use dtlaunch::apps::{self, Entry, Starter, SORTS};
use dtlaunch::{Picture, Shortcut};

/// What the list below shows.
#[derive(Clone, Copy, PartialEq, Default)]
enum Show {
    #[default]
    Login,
    /// programs for one of the groups
    For(usize),
    /// programs to start at login
    Add,
}

struct Row {
    id: String,
    name: String,
    icon: String,
    /// at the right end
    more: &'static str,
    on: bool,
}

#[derive(Default)]
pub struct Apps {
    all: Option<Vec<(String, Entry)>>,
    now: Vec<Option<(String, Entry)>>,
    starters: Vec<Starter>,
    show: Show,
    rows: Vec<Row>,
    pics: HashMap<String, Picture>,
}

const LIST: i32 = TOP + 192;
const LH: i32 = H - 50 - LIST;
const RH: i32 = 26;
const COL: i32 = (W - 2 * M) / 2;
const LABEL: i32 = 104;

impl App {
    fn look_apps(&mut self) {
        let a = &mut self.apps;
        let all = a.all.get_or_insert_with(apps::all);
        a.now = SORTS.iter().map(|s| apps::opens(s.kinds[0], all)).collect();
        a.starters = apps::starters();
        a.rows = match a.show {
            Show::Login => a.starters.iter().map(|s| Row { id: s.id.clone(), name: s.entry.name.clone(), icon: s.entry.icon.clone(), more: if s.entry.ours { "Remove" } else if s.system { "of the system" } else { "" }, on: s.on }).collect(),
            Show::For(i) => apps::can_open(&SORTS[i], all).into_iter().map(|(id, e)| Row { on: a.now[i].as_ref().is_some_and(|n| n.0 == id), id, name: e.name, icon: e.icon, more: "" }).collect(),
            Show::Add => {
                let mut v: Vec<Row> = all.iter().filter(|(_, e)| e.lists() && e.runs()).map(|(id, e)| Row { id: id.clone(), name: e.name.clone(), icon: e.icon.clone(), more: "", on: false }).collect();
                v.sort_by_key(|r| r.name.to_lowercase());
                v
            }
        };
        for i in a.rows.iter().map(|r| &r.icon).chain(a.now.iter().flatten().map(|n| &n.1.icon)) {
            if !a.pics.contains_key(i) {
                a.pics.insert(i.clone(), Picture::named(i));
            }
        }
    }
    pub fn leave_apps(&mut self) {
        // programs come and go while the window is open
        (self.apps.all, self.apps.show) = (None, Show::Login);
        self.apps.now.clear();
    }

    fn small(&self, x: i32, y: i32, bg: u32, name: &str, icon: &str) {
        if let Some(p) = self.apps.pics.get(icon) {
            p.draw_small(&self.ui, self.buf, x, y, bg, &Shortcut { name: name.into(), icon: icon.into(), ..Shortcut::default() });
        }
    }

    pub fn draw_apps(&mut self) {
        if self.apps.now.is_empty() {
            self.look_apps();
        }
        let fits = (LH - 6) / RH;
        self.top = self.top.min(self.apps.rows.len().saturating_sub(fits as usize));
        let (ui, b, a, ch) = (&self.ui, self.buf, &self.apps, self.ui.ch as i32);
        let cols = |px: i32| (px / ui.cw as i32).max(0) as usize;
        self.words(M, TOP, "Open with");
        for (i, s) in SORTS.iter().enumerate() {
            let (x, y) = (M + (i as i32 % 2) * COL, TOP + 22 + i as i32 / 2 * 32);
            self.words(x, y + 6, s.name);
            let on = a.show == Show::For(i);
            let face = if on { pal::PAPER } else { pal::FACE };
            let w = COL - LABEL - 10;
            ui.bevel(b, x + LABEL, y, w, 26, !on, face);
            match &a.now[i] {
                Some((_, e)) => {
                    self.small(x + LABEL + 8, y + 5, face, &e.name, &e.icon);
                    ui.text(b, x + LABEL + 32, y + (26 - ch) / 2, pal::BLACK, face, &Ui::cut(&e.name, cols(w - 40)));
                }
                None => ui.text(b, x + LABEL + 10, y + (26 - ch) / 2, pal::SHADE, face, "nothing yet"),
            }
        }
        let title = match a.show {
            Show::Login => "Start at login".into(),
            Show::For(i) => format!("{}: which program?", SORTS[i].name),
            Show::Add => "Start which one at login?".into(),
        };
        self.words(M, LIST - 22, &title);
        ui.button(b, W - M - 150, LIST - 30, 150, 26, if a.show == Show::Login { "Add a program..." } else { "Back" }, false);
        ui.bevel(b, M, LIST, W - 2 * M, LH, false, pal::PAPER);
        if a.rows.is_empty() {
            let t = match a.show {
                Show::Login => "Nothing starts at login yet.",
                _ => "No program here says that it can do this. Install one, and it is listed.",
            };
            ui.text(b, M + 12, LIST + 10, pal::SHADE, pal::PAPER, t);
        }
        for (k, r) in a.rows.iter().skip(self.top).take(fits as usize).enumerate() {
            let y = LIST + 3 + k as i32 * RH;
            let ty = y + (RH - ch) / 2;
            let mut x = M + 10;
            if a.show != Show::Add {
                ui.bevel(b, x, y + 5, 16, 16, false, pal::FIELD);
                if r.on {
                    for d in 0..4 {
                        ui.fill(b, pal::BLACK, x + 3 + d, y + 12 + d, 2, 2);
                    }
                    for d in 0..6 {
                        ui.fill(b, pal::BLACK, x + 6 + d, y + 15 - d, 2, 2);
                    }
                }
                x += 26;
            }
            self.small(x, y + 5, pal::PAPER, &r.name, &r.icon);
            let mw = ui.text_w(r.more);
            ui.text(b, x + 24, ty, pal::BLACK, pal::PAPER, &Ui::cut(&r.name, cols(W - M - 24 - mw - x - 24)));
            if r.more == "Remove" {
                ui.button(b, W - M - 84, y + 2, 76, RH - 4, r.more, false);
            } else {
                ui.text(b, W - M - 14 - mw, ty, pal::SHADE, pal::PAPER, r.more);
            }
        }
        // how much there is besides what is seen
        let n = a.rows.len() as i32;
        if n > fits {
            let tall = (LH - 6) * fits / n;
            ui.fill(b, pal::SHADE, W - M - 6, LIST + 3 + (LH - 6 - tall) * self.top as i32 / (n - fits), 3, tall);
        }
    }

    pub fn click_apps(&mut self, x: i32, y: i32) {
        let (c, r) = ((x - M).div_euclid(COL), (y - TOP - 22).div_euclid(32));
        let i = r * 2 + c;
        if (TOP + 22..TOP + 22 + 4 * 32).contains(&y) && (0..2).contains(&c) && (0..SORTS.len() as i32).contains(&i) {
            let to = Show::For(i as usize);
            self.apps.show = if self.apps.show == to { Show::Login } else { to };
            self.top = 0;
            return self.look_apps();
        }
        if (LIST - 30..LIST - 4).contains(&y) && x >= W - M - 150 {
            self.apps.show = if self.apps.show == Show::Login { Show::Add } else { Show::Login };
            self.top = 0;
            return self.look_apps();
        }
        let k = (y - LIST - 3).div_euclid(RH);
        if k < 0 || y >= LIST + LH - 3 {
            return;
        }
        let Some(r) = self.apps.rows.get(self.top + k as usize) else { return };
        let (id, on, name) = (r.id.clone(), r.on, r.name.clone());
        match self.apps.show {
            Show::Login if r.more == "Remove" && x >= W - M - 84 => {
                if let Some(s) = self.apps.starters.iter().find(|s| s.id == id) {
                    if let Err(e) = std::fs::remove_file(&s.file) {
                        self.said = format!("It could not be removed: {e}");
                    }
                }
            }
            Show::Login => apps::set_starter(&id, !on),
            Show::For(i) => {
                if let Err(e) = apps::choose(&SORTS[i], &id) {
                    self.said = format!("It could not be kept: {e}");
                }
                self.apps.show = Show::Login;
                self.top = 0;
            }
            Show::Add => {
                let e = self.apps.all.as_ref().and_then(|a| a.iter().find(|a| a.0 == id)).map(|a| a.1.clone());
                if let Some((e, command)) = e.and_then(|e| e.command(&[]).map(|c| (e, c))) {
                    self.said = match apps::add_starter(&Shortcut { name: e.name, icon: e.icon, command, ..Shortcut::default() }) {
                        Ok(()) => format!("{name} starts the next time you log in."),
                        Err(e) => format!("It could not be kept: {e}"),
                    };
                }
                self.apps.show = Show::Login;
                self.top = 0;
            }
        }
        self.look_apps();
    }
}
