//! What is known when a program of ours fails, kept in a file that can be
//! sent to whoever makes it.

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

thread_local!(static CALM: Cell<u32> = const { Cell::new(0) });

/// Do something that may fail on what others made, such as a damaged
/// picture. That is no fault of the program, and None is all that comes of it.
pub fn calmly<T>(f: impl FnOnce() -> T) -> Option<T> {
    CALM.with(|c| c.set(c.get() + 1));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok();
    CALM.with(|c| c.set(c.get() - 1));
    r
}

pub fn dir() -> PathBuf {
    super::config_dir().join("problems")
}
/// Those that were kept, the newest first.
pub fn all() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "txt")).collect();
    v.sort_by_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok()));
    v
}
const KEPT: usize = 20;

/// From now on a fault is written down. `then` is told where, but for at
/// most one in a minute, whichever program it is.
pub fn watch(version: &'static str, then: fn(&std::path::Path)) {
    static ON: AtomicBool = AtomicBool::new(false);
    if ON.swap(true, Ordering::Relaxed) {
        return;
    }
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        if CALM.with(|c| c.get()) > 0 {
            return;
        }
        usual(i);
        // one fault often brings others with it as the program ends
        static ONCE: AtomicBool = AtomicBool::new(false);
        if ONCE.swap(true, Ordering::Relaxed) {
            return;
        }
        let me = std::env::current_exe().ok().and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned())).unwrap_or("?".into());
        let said = i.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| i.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        let at = i.location().map_or("?".into(), |l| format!("{} line {}", l.file(), l.line()));
        let trace: String = std::backtrace::Backtrace::force_capture().to_string().chars().take(12_000).collect();
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let old = all();
        let lately = old.first().and_then(|p| p.metadata().ok()?.modified().ok()?.elapsed().ok()).is_some_and(|d| d.as_secs() < 60);
        let text = format!("Dialtone {version}, {me}\nWhen: {secs} (seconds since 1970)\nWhat: {said}\nWhere: {at}\nThread: {}\n\n{trace}", std::thread::current().name().unwrap_or("one of its own"));
        let p = dir().join(format!("{me}-{secs}.txt"));
        if super::write_private(&p, &text).is_ok() {
            old.iter().skip(KEPT - 1).for_each(|p| { let _ = std::fs::remove_file(p); });
            if !lately {
                then(&p);
            }
        }
    }));
}

#[cfg(test)]
mod tests {
    #[test]
    fn calm_gives_nothing_back() {
        assert_eq!(super::calmly(|| 3), Some(3));
        assert_eq!(super::calmly(|| -> i32 { panic!("a damaged file") }), None);
    }
}
