//! Tar files of every kind, by the `tar` that every Linux has, and a look
//! into any archive before it is unpacked.

use super::*;
use std::process::{Command, Stdio};

const ENDS: [&str; 9] = [".tar", ".tar.gz", ".tgz", ".tar.bz2", ".tbz2", ".tar.xz", ".txz", ".tar.zst", ".tar.lz"];
/// So many things in one are listed and no more.
const MOST: usize = 200_000;

fn end_of(p: &Path) -> Option<&'static str> {
    let n = p.file_name()?.to_str()?.to_lowercase();
    ENDS.iter().find(|e| n.ends_with(*e) && n.len() > e.len()).copied()
}
pub fn is_tar(p: &Path) -> bool {
    end_of(p).is_some() && p.is_file()
}
/// A zip or a tar file.
pub fn is_archive(p: &Path) -> bool {
    zip::is_zip(p) || is_tar(p)
}
/// Its name without what says that it is packed.
pub fn stem(p: &Path) -> String {
    let n = name(p);
    let cut = end_of(p).map_or_else(|| p.extension().map_or(0, |e| e.len() + 1), |e| e.len());
    let s = &n[..n.len().saturating_sub(cut)];
    if s.is_empty() { "Unpacked".into() } else { s.into() }
}

/// One thing in an archive.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub dir: bool,
}

fn tar(file: &Path) -> Command {
    let mut c = Command::new("tar");
    c.env("LC_ALL", "C").stdin(Stdio::null()).arg("-f").arg(file);
    c
}
fn said(o: &std::process::Output) -> io::Error {
    let t = String::from_utf8_lossy(&o.stderr);
    let l = t.lines().find(|l| !l.trim().is_empty()).unwrap_or("it is damaged, or no tar file");
    io::Error::other(l.trim_start_matches("tar: ").chars().take(160).collect::<String>())
}
fn no_tar(e: io::Error) -> io::Error {
    if e.kind() == io::ErrorKind::NotFound { io::Error::other("the program tar isn't installed") } else { e }
}

/// A line of `tar -tv`: what kind, whose, how large, when, and its name.
fn line(l: &str) -> Option<Entry> {
    let kind = l.chars().next()?;
    let mut rest = l;
    let mut size = 0;
    for i in 0..5 {
        rest = rest.trim_start();
        let end = rest.find(' ')?;
        if i == 2 {
            size = rest[..end].parse().unwrap_or(0);
        }
        rest = &rest[end..];
    }
    let mut n = rest.strip_prefix(' ')?;
    if kind == 'l' {
        n = n.split(" -> ").next()?;
    } else if kind == 'h' {
        n = n.split(" link to ").next()?;
    }
    let dir = kind == 'd';
    let n = n.trim_end_matches('/');
    (!n.is_empty()).then(|| Entry { name: n.to_string(), size: if dir { 0 } else { size }, dir })
}

/// What is in an archive, by name.
pub fn list(file: &Path) -> io::Result<Vec<Entry>> {
    let mut v = if zip::is_zip(file) {
        zip::list(file)?
    } else {
        let o = tar(file).arg("-tv").output().map_err(no_tar)?;
        if !o.status.success() {
            return Err(said(&o));
        }
        String::from_utf8_lossy(&o.stdout).lines().filter_map(line).take(MOST + 1).collect()
    };
    if v.len() > MOST {
        return Err(io::Error::other("there is too much in it"));
    }
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v.dedup_by(|a, b| a.name == b.name);
    Ok(v)
}

/// Links that lead out of the folder go: nothing is to be reached through one.
fn no_way_out(top: &Path, d: &Path, lost: &mut Vec<PathBuf>) {
    for e in fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        let Ok(m) = p.symlink_metadata() else { continue };
        if m.is_symlink() {
            let inside = fs::read_link(&p).ok().filter(|t| t.is_relative()).and_then(|t| p.parent().map(|d| d.join(t))).and_then(|t| fs::canonicalize(t).ok());
            let top = fs::canonicalize(top).unwrap_or_else(|_| top.to_path_buf());
            if !inside.is_some_and(|t| t.starts_with(&top)) {
                let _ = fs::remove_file(&p);
                lost.push(p);
            }
        } else if m.is_dir() {
            // one that can't be opened is of no use to its owner either
            let _ = fs::set_permissions(&p, fs::Permissions::from_mode(m.mode() & 0o755 | 0o700));
            no_way_out(top, &p, lost);
        }
    }
}

/// Some of what is in an archive, or with no names all of it, into a
/// folder that is there. Names are those that `list` gave.
pub fn take(file: &Path, names: &[String], to: &Path, stop: &AtomicBool) -> io::Result<Vec<PathBuf>> {
    if zip::is_zip(file) {
        return zip::take(file, names, to, stop);
    }
    let mut c = tar(file);
    c.arg("-x").arg("-C").arg(to).args(["--no-same-owner", "--no-same-permissions"]).stdout(Stdio::null()).stderr(Stdio::piped());
    if !names.is_empty() {
        c.arg("--").args(names);
    }
    let mut child = c.spawn().map_err(no_tar)?;
    loop {
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("stopped"));
        }
        match child.try_wait()? {
            Some(_) => break,
            None => std::thread::sleep(Duration::from_millis(40)),
        }
    }
    let o = child.wait_with_output()?;
    let mut lost = vec![];
    no_way_out(to, to, &mut lost);
    if !o.status.success() {
        return Err(said(&o));
    }
    Ok(lost)
}

/// All that is in one, into a folder of its own in `to`. If there is one
/// thing in it, that comes by itself.
pub(crate) fn unpack(r: &mut Run, file: &Path, to: &Path) -> io::Result<bool> {
    r.now.name = name(file);
    r.say(true);
    let stem = PathBuf::from(stem(file));
    let tmp = part(&to.join(&stem));
    fs::create_dir(&tmp)?;
    let done = take(file, &[], &tmp, r.stop).and_then(|lost| {
        for p in &lost {
            r.bad(p, "it is a link that leads elsewhere");
        }
        let mut top: Vec<PathBuf> = fs::read_dir(&tmp)?.flatten().map(|e| e.path()).collect();
        if let (Some(one), true) = (top.pop(), top.is_empty()) {
            fs::rename(&one, free_name(&to.join(one.file_name().unwrap_or_default())))?;
        } else {
            fs::rename(&tmp, free_name(&to.join(&stem)))?;
        }
        Ok(lost.is_empty())
    });
    if there(&tmp) {
        let _ = fs::remove_dir_all(&tmp);
    }
    match done {
        Err(_) if r.stopped() => Ok(false),
        d => d,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_lines() {
        let p = |n: &str| stem(Path::new(n));
        assert_eq!([p("a/Trip.tar.gz"), p("Trip.tgz"), p("x.tar"), p("pic.zip"), p(".tar.gz"), p("v1.2.tar.xz")], ["Trip", "Trip", "x", "pic", ".tar", "v1.2"]);
        assert!(end_of(Path::new("a.TAR.GZ")).is_some() && end_of(Path::new("a.gz")).is_none() && end_of(Path::new("tar")).is_none());
        let e = |l: &str| line(l).map(|e| (e.name, e.size, e.dir));
        assert_eq!(e("-rw-r--r-- nina/users      1234 2026-12-30 10:00 Trip/a b.txt"), Some(("Trip/a b.txt".into(), 1234, false)));
        assert_eq!(e("drwxr-xr-x nina/users         0 2026-12-30 10:00 Trip/"), Some(("Trip".into(), 0, true)));
        assert_eq!(e("lrwxrwxrwx nina/users         0 2026-12-30 10:00 Trip/l -> a b.txt"), Some(("Trip/l".into(), 0, false)));
        assert_eq!(e("nonsense"), None);
    }

    #[test]
    fn in_and_out() {
        let d = std::env::temp_dir().join(format!("dtops-tar-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("Trip/sub")).unwrap();
        fs::write(d.join("Trip/a b.txt"), "hello").unwrap();
        fs::write(d.join("Trip/sub/c.txt"), "there").unwrap();
        std::os::unix::fs::symlink("/etc/passwd", d.join("Trip/out")).unwrap();
        std::os::unix::fs::symlink("a b.txt", d.join("Trip/in")).unwrap();
        let ok = Command::new("tar").arg("-czf").arg(d.join("Trip.tar.gz")).arg("-C").arg(&d).arg("Trip").status();
        if !ok.is_ok_and(|s| s.success()) {
            return; // no tar here
        }
        let all = list(&d.join("Trip.tar.gz")).unwrap();
        assert_eq!(all.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["Trip", "Trip/a b.txt", "Trip/in", "Trip/out", "Trip/sub", "Trip/sub/c.txt"]);
        assert_eq!(all[1], Entry { name: "Trip/a b.txt".into(), size: 5, dir: false });
        // one thing out of it
        fs::create_dir(d.join("one")).unwrap();
        let stop = AtomicBool::new(false);
        take(&d.join("Trip.tar.gz"), &["Trip/a b.txt".into()], &d.join("one"), &stop).unwrap();
        assert_eq!(fs::read_to_string(d.join("one/Trip/a b.txt")).unwrap(), "hello");
        assert!(!d.join("one/Trip/sub").exists());
        // all of it: the link that leads out is not among it, the other is
        fs::create_dir(d.join("all")).unwrap();
        let lost = take(&d.join("Trip.tar.gz"), &[], &d.join("all"), &stop).unwrap();
        // (some tars write such a link as a plain file themselves)
        assert!(lost.is_empty() || lost == [d.join("all/Trip/out")]);
        assert!(d.join("all/Trip/in").symlink_metadata().is_ok() && !d.join("all/Trip/out").symlink_metadata().is_ok_and(|m| m.is_symlink()));
        assert_eq!(fs::read_to_string(d.join("all/Trip/sub/c.txt")).unwrap(), "there");
        // as Files does it: a folder of its own beside it, and a second time another
        let (tell, ask) = (|_: &Progress| {}, |_: &Clash| (Answer::Both, true));
        for want in ["Trip", "Trip (2)"] {
            let mut r = Run::new(&stop, &tell, &ask);
            r.go(Work::Unpack(vec![d.join("Trip.tar.gz")], d.join("all")));
            assert_eq!(r.went + r.wrong.len(), 1, "{:?}", r.wrong);
            assert_eq!(fs::read_to_string(d.join("all").join(want).join("a b.txt")).unwrap(), "hello");
        }
        // no tar file at all
        fs::write(d.join("bad.tar"), "this is nothing").unwrap();
        assert!(list(&d.join("bad.tar")).is_err());
        let _ = fs::remove_dir_all(&d);
    }
}
