//! dtshot - pictures of the screen.
//!
//! dtshot             all of it              (Print Screen)
//! dtshot --window    the window in use      (Alt+Print Screen)
//! dtshot --part      a part, drawn with the mouse; Esc for none
//!                                           (Shift+Print Screen)
//!
//! They go to Pictures/Screenshots, and on the clipboard to be pasted.

use dtshot::{choose, inside, Part};
use dtui::{Go, Res, Ui};
use std::path::PathBuf;
use x11rb::connection::{Connection, RequestConnection as _};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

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
