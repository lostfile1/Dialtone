//! dtopen - opens a file or an address with the program chosen for it in
//! Look & Settings > Apps, and starts what is to start at login.
//!
//! dtopen FILE | ADDRESS
//! dtopen --at-login

use dtlaunch::apps;
use std::time::Duration;
use x11rb::protocol::xproto::ConnectionExt as _;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    dtui::add_own_dir_to_path();
    match args.first().map(String::as_str) {
        Some("--at-login") => at_login(),
        Some(what) if args.len() == 1 && !what.is_empty() => {
            let went = std::process::Command::new("sh").arg("-c").arg(apps::open_command(what)).status().is_ok_and(|s| s.success());
            if !went {
                std::process::exit(1);
            }
        }
        _ => {
            eprintln!("usage: dtopen FILE | ADDRESS\n       dtopen --at-login");
            std::process::exit(2);
        }
    }
}

fn at_login() {
    // a desktop in a window is for trying things: what the system starts is
    // running outside already, and so is one's own
    let window = std::env::var("DIALTONE_WINDOW").ok();
    if window.as_deref() == Some("mine") {
        return;
    }
    let all: Vec<apps::Starter> = apps::starters().into_iter().filter(|s| s.on && (window.is_none() || !s.system)).collect();
    if all.is_empty() {
        return;
    }
    // icons need the panel to be there first
    if let Ok(ui) = dtui::Ui::new() {
        let a = ui.atom(dtui::PANEL_SELECTION);
        for _ in 0..60 {
            if ui.conn.get_selection_owner(a).ok().and_then(|r| r.reply().ok()).is_some_and(|r| r.owner != 0) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    std::thread::sleep(Duration::from_millis(800));
    for s in all {
        if let Some(c) = s.entry.command(&[]) {
            dtui::spawn(&if s.entry.wait > 0 { format!("sleep {}; {c}", s.entry.wait.min(300)) } else { c });
        }
    }
}
