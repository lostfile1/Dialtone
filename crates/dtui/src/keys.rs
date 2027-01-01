//! The layout of the keyboard: which one the desktop asks the X server for,
//! a second one to switch to, and the newest table of keys for programs
//! that were open when it changed.

use std::sync::Mutex;

/// What switches between two layouts, as xkb calls it and as we do.
pub const SWITCHES: [(&str, &str); 3] = [("grp:alt_shift_toggle", "Alt+Shift"), ("grp:win_space_toggle", "Windows+Space"), ("grp:caps_toggle", "Caps Lock")];

/// The table of keys that came after a program read its own: lowest
/// keycode, symbols for each key, and the symbols.
pub(crate) static NEWER: Mutex<Option<(u8, usize, Vec<u32>)>> = Mutex::new(None);

/// The layouts there are in a rules list (`base.lst`): code and name, by name.
pub fn layouts_in(list: &str) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = list.lines().skip_while(|l| l.trim() != "! layout").skip(1).take_while(|l| !l.starts_with('!')).filter_map(|l| {
        let l = l.trim();
        let (code, name) = l.split_once(char::is_whitespace)?;
        ok(code).then(|| (code.to_string(), name.trim().chars().take(40).collect()))
    }).collect();
    v.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
    v
}
pub fn layouts() -> Vec<(String, String)> {
    ["/usr/share/X11/xkb/rules/base.lst", "/usr/share/X11/xkb/rules/evdev.lst"].iter().find_map(|p| std::fs::read_to_string(p).ok()).map(|t| layouts_in(&t)).unwrap_or_default()
}
/// A layout's code is letters, digits and little else.
fn ok(code: &str) -> bool {
    !code.is_empty() && code.len() <= 16 && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}
/// What setxkbmap is given for these settings; nothing if none was chosen.
pub fn command(first: &str, second: &str, switch: usize) -> Option<Vec<String>> {
    if !ok(first) {
        return None;
    }
    let two = ok(second) && second != first;
    let mut a = vec!["-layout".to_string(), if two { format!("{first},{second}") } else { first.to_string() }, "-option".into(), String::new()];
    if two {
        a.extend(["-option".to_string(), SWITCHES[switch.min(SWITCHES.len() - 1)].0.to_string()]);
    }
    Some(a)
}
/// Ask for the layout of the settings. False if there is none to ask for, or it didn't work.
pub fn apply() -> bool {
    let get = |k: &str| crate::setting(k).unwrap_or_default();
    let Some(args) = command(&get("keys"), &get("keys2"), get("keyswitch").parse().unwrap_or(0)) else { return false };
    std::process::Command::new("setxkbmap").args(args).stdin(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layouts_and_what_is_asked() {
        let l = layouts_in("! model\n  pc105 Generic\n\n! layout\n  us              English (US)\n  de              German\n  bad;code        Nope\n  at              Austrian\n\n! variant\n  nodeadkeys      de: German (no dead keys)\n");
        assert_eq!(l, [("at".to_string(), "Austrian".to_string()), ("us".into(), "English (US)".into()), ("de".into(), "German".into())]);
        assert_eq!(command("", "de", 0), None);
        assert_eq!(command("us; rm", "", 0), None);
        assert_eq!(command("de", "", 1).unwrap(), ["-layout", "de", "-option", ""]);
        assert_eq!(command("us", "us", 0).unwrap().len(), 4);
        assert_eq!(command("us", "de", 9).unwrap(), ["-layout", "us,de", "-option", "", "-option", "grp:caps_toggle"]);
    }
}
