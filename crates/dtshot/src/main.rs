//! dtshot - pictures of the screen.
//!
//! dtshot             all of it              (Print Screen)
//! dtshot --window    the window in use      (Alt+Print Screen)
//! dtshot --part      a part, drawn with the mouse; Esc for none
//!                                           (Shift+Print Screen)
//!
//! They go to Pictures/Screenshots, and on the clipboard to be pasted.

use dtui::{Go, Key, Res, Ui};
use std::path::PathBuf;
use x11rb::connection::{Connection, RequestConnection as _};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

/// In real points, whatever size things are drawn at.
type Part = (i32, i32, i32, i32);

fn main() -> Res<()> {
    let what = std::env::args().nth(1).unwrap_or_default();
    if !matches!(what.as_str(), "" | "--window" | "--part") {
        eprintln!("usage: dtshot [--window | --part]");
        std::process::exit(2);
    }
    let ui = Ui::new()?;
    let g = ui.conn.raw().get_geometry(ui.root)?.reply()?;
    let all = (0, 0, g.width as i32, g.height as i32);
    if !ui.plain_pixels() {
        ui.notify("No picture was taken", "This screen shows colours in a way that isn't understood.", Go::Nowhere);
        return Ok(ui.conn.sync()?);
    }
    let got = match what.as_str() {
        "--part" => choose(&ui, all)?,
        "--window" => frame(&ui, all).map(|p| (p, ui.root)),
        _ => Some((all, ui.root)),
    };
    let Some(((x, y, w, h), from)) = got else { return Ok(()) };
    let rgb = read(ui.conn.raw(), from, (x, y, w, h))?;
    match keep(w as u32, h as u32, &rgb) {
        Ok((file, png)) => {
            let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
            ui.notify_folder("Picture taken", &format!("{name}, in Pictures/Screenshots. It can be pasted too."), file.parent().unwrap_or(&file));
            lend(ui.conn.raw(), ui.root, &png)
        }
        Err(e) => {
            ui.notify("The picture could not be kept", &e, Go::Nowhere);
            Ok(ui.conn.sync()?)
        }
    }
}

/// The window in use with its frame, or everything if there is none.
fn frame(ui: &Ui, all: Part) -> Option<Part> {
    let c = ui.conn.raw();
    let mut win = ui.active_window();
    if win == 0 {
        return Some(all);
    }
    loop {
        let t = c.query_tree(win).ok()?.reply().ok()?;
        if t.parent == t.root || t.parent == 0 {
            break;
        }
        win = t.parent;
    }
    let g = c.get_geometry(win).ok()?.reply().ok()?;
    inside((g.x as i32, g.y as i32, g.width as i32, g.height as i32), all)
}
fn inside((x, y, w, h): Part, all: Part) -> Option<Part> {
    let (x1, y1) = ((x + w).min(all.2), (y + h).min(all.3));
    let (x, y) = (x.max(0), y.max(0));
    (x1 > x && y1 > y).then_some((x, y, x1 - x, y1 - y))
}

/// Red, green and blue, in pieces that fit in an answer.
fn read(c: &RustConnection, d: Drawable, (x, y, w, h): Part) -> Res<Vec<u8>> {
    let mut out = Vec::with_capacity((w * h * 3) as usize);
    let rows = (8_000_000 / (w * 4)).max(1);
    let mut at = 0;
    while at < h {
        let n = rows.min(h - at);
        let img = c.get_image(ImageFormat::Z_PIXMAP, d, x as i16, (y + at) as i16, w as u16, n as u16, !0)?.reply()?;
        for p in img.data.chunks_exact(4) {
            out.extend([p[2], p[1], p[0]]);
        }
        at += n;
    }
    Ok(out)
}

fn keep(w: u32, h: u32, rgb: &[u8]) -> Result<(PathBuf, Vec<u8>), String> {
    let mut png = vec![];
    let mut e = png::Encoder::new(&mut png, w, h);
    e.set_color(png::ColorType::Rgb);
    e.set_compression(png::Compression::Fast);
    e.set_filter(png::FilterType::Sub);
    e.write_header().and_then(|mut e| e.write_image_data(rgb)).map_err(|e| e.to_string())?;
    let dir = dtui::home().join("Pictures").join("Screenshots");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let now = now();
    for i in 1..1000 {
        let file = dir.join(if i == 1 { format!("{now}.png") } else { format!("{now} {i}.png") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&file) {
            Ok(mut f) => return std::io::Write::write_all(&mut f, &png).map(|_| (file.clone(), png)).map_err(|e| {
                let _ = std::fs::remove_file(&file);
                e.to_string()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("there are too many of that name".into())
}
fn now() -> String {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut m: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut m);
        format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", m.tm_year + 1900, m.tm_mon + 1, m.tm_mday, m.tm_hour, m.tm_min, m.tm_sec)
    }
}

/// Hold everything still and have a part of it drawn round. The part, and
/// the picture of how it was.
fn choose(ui: &Ui, all: Part) -> Res<Option<(Part, Drawable)>> {
    let c = ui.conn.raw();
    let (w, h, k) = (all.2, all.3, ui.conn.size());
    // under the edges and words there is always the picture itself
    let gc = c.generate_id()?;
    c.create_gc(gc, ui.root, &CreateGCAux::new().subwindow_mode(SubwindowMode::INCLUDE_INFERIORS).graphics_exposures(0))?;
    let (was, dim) = (c.generate_id()?, c.generate_id()?);
    for p in [was, dim] {
        c.create_pixmap(ui.depth, p, ui.root, w as u16, h as u16)?;
        c.copy_area(ui.root, p, gc, 0, 0, 0, 0, w as u16, h as u16)?;
    }
    // darker, by black on every second point
    let bits = c.generate_id()?;
    c.create_pixmap(1, bits, ui.root, 2, 2)?;
    let one = c.generate_id()?;
    c.create_gc(one, bits, &CreateGCAux::new().foreground(0))?;
    c.poly_fill_rectangle(bits, one, &[Rectangle { x: 0, y: 0, width: 2, height: 2 }])?;
    c.change_gc(one, &ChangeGCAux::new().foreground(1))?;
    c.poly_point(CoordMode::ORIGIN, bits, one, &[Point { x: 0, y: 0 }, Point { x: 1, y: 1 }])?;
    let net = c.generate_id()?;
    c.create_gc(net, dim, &CreateGCAux::new().foreground(0).fill_style(FillStyle::STIPPLED).stipple(bits))?;
    c.poly_fill_rectangle(dim, net, &[Rectangle { x: 0, y: 0, width: w as u16, height: h as u16 }])?;
    let win = c.generate_id()?;
    let font = c.generate_id()?;
    c.open_font(font, b"cursor")?;
    let cross = c.generate_id()?;
    c.create_glyph_cursor(cross, font, font, 34, 35, 0, 0, 0, !0, !0, !0)?;
    let mask = EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION | EventMask::KEY_PRESS | EventMask::EXPOSURE;
    c.create_window(ui.depth, win, ui.root, 0, 0, w as u16, h as u16, 0, WindowClass::INPUT_OUTPUT, ui.visual, &CreateWindowAux::new().override_redirect(1).event_mask(mask).background_pixmap(dim).cursor(cross))?;
    c.map_window(win)?;
    let keys = ui.keymap()?;
    let mut held = false;
    for _ in 0..40 {
        let a = c.grab_pointer(true, win, EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION, GrabMode::ASYNC, GrabMode::ASYNC, x11rb::NONE, cross, x11rb::CURRENT_TIME)?.reply()?.status;
        let b = c.grab_keyboard(true, win, x11rb::CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC)?.reply()?.status;
        if (a, b) == (GrabStatus::SUCCESS, GrabStatus::SUCCESS) {
            held = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    if !held {
        c.destroy_window(win)?;
        ui.notify("No picture was taken", "Another program holds the mouse. Close its menu and try again.", Go::Nowhere);
        ui.conn.sync()?;
        return Ok(None);
    }
    let words = "Draw round what you want. Esc for nothing.";
    let hint = |on: bool| {
        // on the main screen, out of the way once drawing begins
        let (m, tw) = (ui.main(), ui.text_w(words) + 24);
        let (x, y, h) = (m.x + (m.w - tw) / 2, m.y + 40, ui.ch as i32 + 14);
        if on {
            ui.bevel(win, x, y, tw, h, true, dtui::pal::PAPER);
            ui.text(win, x + 12, y + 7, dtui::pal::BLACK, dtui::pal::PAPER, words);
        } else {
            let _ = c.clear_area(false, win, (x * k) as i16, (y * k) as i16, (tw * k) as u16, (h * k) as u16);
        }
    };
    let part = |a: (i32, i32), b: (i32, i32)| (a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs() + 1, (a.1 - b.1).abs() + 1);
    let (mut from, mut old): (Option<(i32, i32)>, Option<Part>) = (None, None);
    let got = loop {
        ui.flush();
        // only the latest place of the mouse matters
        let mut ev = c.wait_for_event()?;
        while matches!(ev, Event::MotionNotify(_)) {
            let Some(e) = c.poll_for_event()? else { break };
            ev = e;
        }
        match ev {
            Event::Expose(e) if e.count == 0 && from.is_none() => hint(true),
            Event::KeyPress(e) if keys.lookup(e.detail, e.state.into()) == Key::Escape => break None,
            Event::ButtonPress(e) if e.detail == 1 => {
                hint(false);
                from = Some((e.event_x as i32, e.event_y as i32));
            }
            Event::ButtonPress(_) => break None,
            Event::MotionNotify(e) => {
                let Some(f) = from else { continue };
                let p = part(f, (e.event_x as i32, e.event_y as i32));
                if let Some(o) = old {
                    c.clear_area(false, win, (o.0 - 2) as i16, (o.1 - 2) as i16, (o.2 + 4) as u16, (o.3 + 4) as u16)?;
                }
                c.change_gc(gc, &ChangeGCAux::new().foreground(0xffffff).line_width(1))?;
                c.poly_rectangle(win, gc, &[Rectangle { x: (p.0 - 1) as i16, y: (p.1 - 1) as i16, width: (p.2 + 1) as u16, height: (p.3 + 1) as u16 }])?;
                c.copy_area(was, win, gc, p.0 as i16, p.1 as i16, p.0 as i16, p.1 as i16, p.2 as u16, p.3 as u16)?;
                old = Some(p);
            }
            Event::ButtonRelease(e) if e.detail == 1 => {
                let Some(f) = from.take() else { continue };
                let p = part(f, (e.event_x as i32, e.event_y as i32));
                // a click is no part
                break inside(p, all).filter(|p| p.2 > 4 && p.3 > 4);
            }
            _ => {}
        }
    };
    c.destroy_window(win)?;
    c.ungrab_pointer(x11rb::CURRENT_TIME)?;
    c.ungrab_keyboard(x11rb::CURRENT_TIME)?;
    c.sync()?;
    Ok(got.map(|p| (p, was)))
}

/// Stay for as long as the picture is on the clipboard.
fn lend(c: &RustConnection, root: Window, png: &[u8]) -> Res<()> {
    let atom = |n: &str| -> Res<Atom> { Ok(c.intern_atom(false, n.as_bytes())?.reply()?.atom) };
    let (board, targets, kind) = (atom("CLIPBOARD")?, atom("TARGETS")?, atom("image/png")?);
    let win = c.generate_id()?;
    c.create_window(0, win, root, -10, -10, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new())?;
    c.set_selection_owner(win, board, x11rb::CURRENT_TIME)?;
    if png.len() + 64 > c.maximum_request_bytes() {
        return Ok(c.sync()?);
    }
    c.flush()?;
    loop {
        match c.wait_for_event()? {
            Event::SelectionClear(_) => return Ok(()),
            Event::SelectionRequest(e) => {
                let to = if e.property == x11rb::NONE { e.target } else { e.property };
                let ok = if e.target == targets {
                    c.change_property32(PropMode::REPLACE, e.requestor, to, AtomEnum::ATOM, &[targets, kind])?;
                    true
                } else if e.target == kind {
                    c.change_property8(PropMode::REPLACE, e.requestor, to, kind, png)?;
                    true
                } else {
                    false
                };
                let ev = SelectionNotifyEvent { response_type: SELECTION_NOTIFY_EVENT, sequence: 0, time: e.time, requestor: e.requestor, selection: e.selection, target: e.target, property: if ok { to } else { x11rb::NONE } };
                c.send_event(false, e.requestor, EventMask::NO_EVENT, ev)?;
                c.flush()?;
            }
            _ => {}
        }
    }
}
