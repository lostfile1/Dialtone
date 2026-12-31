//! dtlens - a magnifier that goes with the pointer.
//!
//! dtlens            show it, or take it away
//! dtlens --more     larger, showing it if it isn't there
//! dtlens --less     smaller, and in the end away

use dtui::{pal, Res, Ui};
use std::time::Duration;
use x11rb::connection::{Connection, RequestConnection as _};
use x11rb::protocol::xfixes::ConnectionExt as _;
use x11rb::protocol::xproto::*;
use x11rb::protocol::{shape, Event};
use x11rb::wrapper::ConnectionExt as _;

const DO: &str = "_DT_LENS_DO";
const EDGE: i32 = 3;

fn main() -> Res<()> {
    let what = std::env::args().nth(1).unwrap_or_default();
    if !matches!(what.as_str(), "" | "--more" | "--less") {
        eprintln!("usage: dtlens [--more | --less]");
        std::process::exit(2);
    }
    let mut ui = Ui::new()?;
    let (here, todo) = (ui.atom("_DIALTONE_LENS"), ui.atom(DO));
    let other = ui.conn.get_selection_owner(here)?.reply()?.owner;
    if other != 0 {
        let c = match what.as_str() { "--more" => b"+", "--less" => b"-", _ => b"x" };
        ui.conn.change_property8(PropMode::APPEND, other, todo, AtomEnum::STRING, c)?;
        ui.conn.get_input_focus()?.reply()?;
        return Ok(());
    }
    if what == "--less" {
        return Ok(());
    }
    if !ui.plain_pixels() {
        ui.notify("The magnifier can't be used here", "This screen shows colours in a way that isn't understood.", dtui::Go::Nowhere);
        ui.conn.get_input_focus()?.reply()?;
        return Ok(());
    }
    // all of this is in real points
    let k = ui.conn.size();
    let c = ui.conn.raw();
    let kept = |n: i32| dtui::set_setting("lens", &n.to_string());
    let mut zoom: i32 = dtui::setting("lens").and_then(|v| v.parse().ok()).unwrap_or(2).clamp(2, 8);
    let win = c.generate_id()?;
    let size = |sw: i32, sh: i32| ((sw * 2 / 5).clamp(240, 1000), (sh * 2 / 5).clamp(160, 600));
    let area = |ui: &Ui, x: i32, y: i32| { let a = ui.screen_at(x / k, y / k); (a.x * k, a.y * k, a.w * k, a.h * k) };
    let p = c.query_pointer(ui.root)?.reply()?;
    let a = area(&ui, p.root_x as i32, p.root_y as i32);
    let (mut w, mut h) = size(a.2, a.3);
    c.create_window(ui.depth, win, ui.root, -5000, -5000, w as u16, h as u16, 0, WindowClass::INPUT_OUTPUT, ui.visual, &CreateWindowAux::new().override_redirect(1).event_mask(EventMask::PROPERTY_CHANGE))?;
    // clicks go through to what is under it
    c.xfixes_query_version(5, 0)?.reply()?;
    let none = c.generate_id()?;
    c.xfixes_create_region(none, &[])?;
    c.xfixes_set_window_shape_region(win, shape::SK::INPUT, 0, 0, none)?;
    c.set_selection_owner(win, here, x11rb::CURRENT_TIME)?;
    c.map_window(win)?;
    let gc = c.generate_id()?;
    c.create_gc(gc, win, &CreateGCAux::new().graphics_exposures(0))?;
    let rootgc = c.generate_id()?;
    c.create_gc(rootgc, ui.root, &CreateGCAux::new().subwindow_mode(SubwindowMode::INCLUDE_INFERIORS).graphics_exposures(0))?;
    c.change_window_attributes(ui.root, &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY))?;
    let (frame, dot) = (ui.theme.show(pal::TITLE), ui.theme.show(pal::HOT));
    let mut old: Vec<u8> = vec![];
    let mut at = (i32::MIN, 0);
    loop {
        while let Some(ev) = ui.conn.raw().poll_for_event()? {
            match ev {
                Event::PropertyNotify(e) if e.window == win && e.atom == todo && e.state == Property::NEW_VALUE => {
                    for b in ui.conn.raw().get_property(true, win, todo, AtomEnum::ANY, 0, 64)?.reply()?.value {
                        match b {
                            b'+' => zoom = (zoom + 1).min(8),
                            b'-' if zoom > 2 => zoom -= 1,
                            _ => return Ok(()),
                        }
                        kept(zoom);
                        old.clear();
                    }
                }
                Event::ConfigureNotify(e) if e.window == ui.root => ui.look_at_screens(),
                Event::SelectionClear(_) => return Ok(()),
                _ => {}
            }
        }
        let c = ui.conn.raw();
        let p = c.query_pointer(ui.root)?.reply()?;
        let (px, py) = (p.root_x as i32, p.root_y as i32);
        let (ax, ay, aw, ah) = area(&ui, px, py);
        let (nw, nh) = size(aw, ah);
        // what is looked at stays on the screen, and the lens off it
        let (sw, sh) = (((nw - 2 * EDGE) / zoom).max(8).min(aw), ((nh - 2 * EDGE) / zoom).max(8).min(ah));
        let (sx, sy) = ((px - sw / 2).clamp(ax, ax + aw - sw), (py - sh / 2).clamp(ay, ay + ah - sh));
        let (gx, gy) = (12 * k, 12 * k);
        // beside the panel, not over it: each would try to be in front
        let f = ui.free(ui.screen_at(px / k, py / k));
        let (ax, ay, aw, ah) = (f.x * k, f.y * k, f.w * k, f.h * k);
        let to = if sy + sh + gy + nh <= ay + ah {
            ((px - nw / 2).clamp(ax, (ax + aw - nw).max(ax)), sy + sh + gy)
        } else if sy - gy - nh >= ay {
            ((px - nw / 2).clamp(ax, (ax + aw - nw).max(ax)), sy - gy - nh)
        } else if sx + sw + gx + nw <= ax + aw {
            (sx + sw + gx, (py - nh / 2).clamp(ay, (ay + ah - nh).max(ay)))
        } else {
            (sx - gx - nw, (py - nh / 2).clamp(ay, (ay + ah - nh).max(ay)))
        };
        if to != at || (nw, nh) != (w, h) {
            if (nw, nh) != (w, h) {
                old.clear();
            }
            (at, w, h) = (to, nw, nh);
            c.configure_window(win, &ConfigureWindowAux::new().x(at.0).y(at.1).width(w as u32).height(h as u32).stack_mode(StackMode::ABOVE))?;
        } else {
            c.configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE))?;
        }
        let got = c.get_image(ImageFormat::Z_PIXMAP, ui.root, sx as i16, sy as i16, sw as u16, sh as u16, !0)?.reply();
        let img = match got {
            Ok(i) => i.data,
            // the screen just became another size
            Err(_) => {
                ui.look_at_screens();
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
        };
        let mut now = img;
        now.extend([(px - sx) as u8, ((px - sx) >> 8) as u8, (py - sy) as u8, ((py - sy) >> 8) as u8]);
        if now != old {
            let (iw, ih) = (sw * zoom, sh * zoom);
            let mut out = vec![0u8; (iw * ih * 4) as usize];
            let row = (iw * 4) as usize;
            for y in 0..sh as usize {
                let first = y * zoom as usize * row;
                for x in 0..sw as usize {
                    let s = (y * sw as usize + x) * 4;
                    let c: [u8; 4] = [now[s], now[s + 1], now[s + 2], 0];
                    for z in 0..zoom as usize {
                        let d = first + (x * zoom as usize + z) * 4;
                        out[d..d + 4].copy_from_slice(&c);
                    }
                }
                for z in 1..zoom as usize {
                    out.copy_within(first..first + row, first + z * row);
                }
            }
            // in pieces that fit in a request
            let most = ((c.maximum_request_bytes().min(4_000_000) - 64) / row).max(1) as i32;
            let mut y = 0;
            while y < ih {
                let n = most.min(ih - y);
                c.put_image(ImageFormat::Z_PIXMAP, win, gc, iw as u16, n as u16, EDGE as i16, (EDGE + y) as i16, 0, ui.depth, &out[y as usize * row..(y + n) as usize * row])?;
                y += n;
            }
            let rect = |x: i32, y: i32, w: i32, h: i32| Rectangle { x: x as i16, y: y as i16, width: w.max(1) as u16, height: h.max(1) as u16 };
            c.change_gc(gc, &ChangeGCAux::new().foreground(frame))?;
            c.poly_fill_rectangle(win, gc, &[rect(0, 0, w, EDGE), rect(0, 0, EDGE, h), rect(EDGE + iw, 0, w - EDGE - iw, h), rect(0, EDGE + ih, w, h - EDGE - ih)])?;
            // where the pointer is, as a ring round the point
            let (cx, cy) = (EDGE + (px - sx) * zoom + zoom / 2, EDGE + (py - sy) * zoom + zoom / 2);
            c.change_gc(gc, &ChangeGCAux::new().foreground(dot))?;
            let r = 5 * k;
            c.poly_fill_rectangle(win, gc, &[rect(cx - 3 * r, cy - 1, 2 * r, 3), rect(cx + r, cy - 1, 2 * r, 3), rect(cx - 1, cy - 3 * r, 3, 2 * r), rect(cx - 1, cy + r, 3, 2 * r)])?;
            old = now;
        }
        c.flush()?;
        std::thread::sleep(Duration::from_millis(33));
    }
}
