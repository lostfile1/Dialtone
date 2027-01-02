//! Packing things into a zip file, and what is in one out of it.

use super::*;
use ::zip::write::SimpleFileOptions;
use ::zip::{CompressionMethod, ZipArchive, ZipWriter};

/// So many things in one zip and no more.
const MOST: usize = 500_000;

pub fn is_zip(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) && p.is_file()
}
fn why(e: ::zip::result::ZipError) -> io::Error {
    match e {
        ::zip::result::ZipError::Io(e) => e,
        ::zip::result::ZipError::UnsupportedArchive(t) if t.contains("assword") => io::Error::other("it has a password, which can't be asked for here"),
        ::zip::result::ZipError::UnsupportedArchive(_) => io::Error::other("it is packed in a way that isn't known here"),
        _ => io::Error::other("it is damaged, or no zip file"),
    }
}
/// These are packed better already.
fn packed(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["zip", "jpg", "jpeg", "png", "webp", "gif", "mp3", "ogg", "opus", "m4a", "flac", "mp4", "mkv", "webm", "gz", "xz", "zst", "bz2", "7z"].contains(&e.to_lowercase().as_str()))
}

/// Pack them into a new file. True if all of it is in.
pub(crate) fn pack(r: &mut Run, v: &[PathBuf], to: &Path) -> io::Result<bool> {
    r.now.total = v.iter().map(|p| weigh(p, r.stop)).sum();
    r.say(true);
    let tmp = part(to);
    let done = (|| {
        let f = fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        let mut z = ZipWriter::new(io::BufWriter::with_capacity(1 << 18, f));
        let mut whole = true;
        for p in v {
            whole &= add(r, &mut z, p, &name(p))?;
        }
        if r.stopped() {
            return Ok(false);
        }
        z.finish().map_err(why)?.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        finish(&tmp, &free_name(to), false)?;
        Ok(whole)
    })();
    if there(&tmp) {
        let _ = fs::remove_file(&tmp);
    }
    done
}
fn add(r: &mut Run, z: &mut ZipWriter<io::BufWriter<File>>, p: &Path, as_: &str) -> io::Result<bool> {
    if r.stopped() {
        return Ok(false);
    }
    // what can't be read is told of, and the rest goes in
    let m = match p.symlink_metadata() {
        Ok(m) => m,
        Err(e) => {
            r.bad(p, &plain(&e));
            return Ok(false);
        }
    };
    r.now.name = name(p);
    r.say(false);
    let when = m.modified().ok().and_then(moment).unwrap_or_default();
    let o = SimpleFileOptions::default().unix_permissions(m.mode() & 0o777).last_modified_time(when).large_file(m.len() > 0xf000_0000);
    if m.is_symlink() {
        z.add_symlink(as_, fs::read_link(p)?.to_string_lossy(), o).map_err(why)?;
        return Ok(true);
    }
    if m.is_dir() {
        z.add_directory(as_, o).map_err(why)?;
        let mut inside: Vec<PathBuf> = match fs::read_dir(p) {
            Ok(d) => d.flatten().map(|e| e.path()).collect(),
            Err(e) => {
                r.bad(p, &plain(&e));
                return Ok(false);
            }
        };
        inside.sort();
        let mut whole = true;
        for p in inside {
            whole &= add(r, z, &p, &format!("{as_}/{}", name(&p)))?;
        }
        return Ok(whole);
    }
    if !m.is_file() {
        r.bad(p, "it is no file or folder");
        return Ok(false);
    }
    let mut f = match File::open(p) {
        Ok(f) => f,
        Err(e) => {
            r.bad(p, &plain(&e));
            return Ok(false);
        }
    };
    z.start_file(as_, o.compression_method(if packed(p) { CompressionMethod::Stored } else { CompressionMethod::Deflated })).map_err(why)?;
    pour(r, &mut f, z)
}
/// False if it was stopped.
fn pour(r: &mut Run, from: &mut impl Read, to: &mut impl Write) -> io::Result<bool> {
    let mut buf = vec![0; 1 << 18];
    loop {
        if r.stopped() {
            return Ok(false);
        }
        let n = match from.read(&mut buf) {
            Ok(0) => return Ok(true),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        to.write_all(&buf[..n])?;
        r.now.done += n as u64;
        r.say(false);
    }
}
/// A zip file has the time as it is on the clock at the wall.
fn moment(t: std::time::SystemTime) -> Option<::zip::DateTime> {
    let s = t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as libc::time_t;
    let m = unsafe {
        let mut m: libc::tm = std::mem::zeroed();
        libc::localtime_r(&s, &mut m);
        m
    };
    ::zip::DateTime::from_date_and_time((m.tm_year + 1900).try_into().ok()?, m.tm_mon as u8 + 1, m.tm_mday as u8, m.tm_hour as u8, m.tm_min as u8, m.tm_sec as u8).ok()
}
fn back(t: ::zip::DateTime) -> Option<std::time::SystemTime> {
    let s = unsafe {
        let mut m: libc::tm = std::mem::zeroed();
        (m.tm_year, m.tm_mon, m.tm_mday) = (t.year() as i32 - 1900, t.month() as i32 - 1, t.day() as i32);
        (m.tm_hour, m.tm_min, m.tm_sec, m.tm_isdst) = (t.hour() as i32, t.minute() as i32, t.second() as i32, -1);
        libc::mktime(&mut m)
    };
    std::time::UNIX_EPOCH.checked_add(Duration::from_secs(u64::try_from(s).ok()?))
}

/// All that is in one, into a folder of its own in `to`. If there is one
/// thing in it, that comes by itself.
pub(crate) fn unpack(r: &mut Run, file: &Path, to: &Path) -> io::Result<bool> {
    r.now.name = name(file);
    r.say(true);
    let mut z = ZipArchive::new(io::BufReader::with_capacity(1 << 18, File::open(file)?)).map_err(why)?;
    if z.len() > MOST {
        return Err(io::Error::other("there is too much in it"));
    }
    r.now.total = z.decompressed_size().map_or(0, |n| n.min(u64::MAX as u128) as u64);
    let stem = file.file_stem().map(PathBuf::from).filter(|s| !s.as_os_str().is_empty()).unwrap_or("Unpacked".into());
    let tmp = part(&to.join(&stem));
    fs::create_dir(&tmp)?;
    let done = take_out(r, &mut z, &tmp).and_then(|whole| {
        if r.stopped() {
            return Ok(false);
        }
        let mut top: Vec<PathBuf> = fs::read_dir(&tmp)?.flatten().map(|e| e.path()).collect();
        if let (Some(one), true) = (top.pop(), top.is_empty()) {
            fs::rename(&one, free_name(&to.join(one.file_name().unwrap_or_default())))?;
        } else {
            fs::rename(&tmp, free_name(&to.join(&stem)))?;
        }
        Ok(whole)
    });
    if there(&tmp) {
        let _ = fs::remove_dir_all(&tmp);
    }
    done
}
fn take_out(r: &mut Run, z: &mut ZipArchive<io::BufReader<File>>, tmp: &Path) -> io::Result<bool> {
    let (mut whole, mut links, mut dirs) = (true, vec![], vec![]);
    for i in 0..z.len() {
        if r.stopped() {
            return Ok(false);
        }
        let mut f = z.by_index(i).map_err(why)?;
        // a name can try to lead out of the folder
        let Some(at) = f.enclosed_name().filter(|p| !p.as_os_str().is_empty()) else {
            let n = f.name().to_string();
            drop(f);
            r.bad(Path::new(&n), "its name leads elsewhere");
            whole = false;
            continue;
        };
        let p = tmp.join(&at);
        r.now.name = name(&p);
        r.say(false);
        if f.is_dir() {
            fs::create_dir_all(&p)?;
            dirs.push((p, f.unix_mode()));
            continue;
        }
        if let Some(d) = p.parent() {
            fs::create_dir_all(d)?;
        }
        if f.is_symlink() {
            let mut t = String::new();
            (&mut f).take(4096).read_to_string(&mut t)?;
            links.push((p, t));
            continue;
        }
        // two of one name: the last counts, as elsewhere
        let mut o = File::create(&p)?;
        if !pour(r, &mut f, &mut o)? {
            return Ok(false);
        }
        if let Some(m) = f.unix_mode().filter(|m| m & 0o777 != 0) {
            let _ = o.set_permissions(fs::Permissions::from_mode(m & 0o755 | 0o600));
        }
        if let Some(t) = f.last_modified().and_then(back) {
            let _ = o.set_times(fs::FileTimes::new().set_modified(t));
        }
    }
    // links last, so that nothing is written through one
    for (p, t) in links {
        let depth = p.strip_prefix(tmp).map_or(0, |r| r.components().count()) as i32 - 1;
        let mut d = depth;
        let out = Path::new(&t).components().any(|c| match c {
            std::path::Component::Normal(_) => { d += 1; false }
            std::path::Component::ParentDir => { d -= 1; d < 0 }
            std::path::Component::CurDir => false,
            _ => true,
        });
        if out || t.is_empty() || there(&p) || std::os::unix::fs::symlink(&t, &p).is_err() {
            r.bad(&p, "it is a link that leads elsewhere");
            whole = false;
        }
    }
    for (p, m) in dirs.into_iter().rev() {
        if let Some(m) = m.filter(|m| m & 0o777 != 0) {
            let _ = fs::set_permissions(&p, fs::Permissions::from_mode(m & 0o755 | 0o700));
        }
    }
    Ok(whole)
}

/// What is in one, by name.
pub fn list(file: &Path) -> io::Result<Vec<tar::Entry>> {
    let mut z = ZipArchive::new(io::BufReader::with_capacity(1 << 16, File::open(file)?)).map_err(why)?;
    if z.len() > MOST {
        return Err(io::Error::other("there is too much in it"));
    }
    let mut v = Vec::with_capacity(z.len());
    for i in 0..z.len() {
        let f = z.by_index_raw(i).map_err(why)?;
        // as it will be called when it is out
        let Some(at) = f.enclosed_name().filter(|p| !p.as_os_str().is_empty()) else { continue };
        v.push(tar::Entry { name: at.to_string_lossy().trim_end_matches('/').to_string(), size: if f.is_dir() { 0 } else { f.size() }, dir: f.is_dir() });
    }
    Ok(v)
}

/// Some of what is in one, into a folder that is there: the files of these
/// names, and what is in the folders of these names. Links stay in.
pub fn take(file: &Path, names: &[String], to: &Path, stop: &AtomicBool) -> io::Result<Vec<PathBuf>> {
    let mut z = ZipArchive::new(io::BufReader::with_capacity(1 << 18, File::open(file)?)).map_err(why)?;
    if z.len() > MOST {
        return Err(io::Error::other("there is too much in it"));
    }
    let mut left = vec![];
    for i in 0..z.len() {
        if stop.load(Ordering::Relaxed) {
            return Err(io::Error::other("stopped"));
        }
        let mut f = z.by_index(i).map_err(why)?;
        let Some(at) = f.enclosed_name().filter(|p| !p.as_os_str().is_empty()) else { continue };
        if !names.is_empty() && !names.iter().any(|n| at.starts_with(n)) {
            continue;
        }
        let p = to.join(&at);
        if f.is_dir() {
            fs::create_dir_all(&p)?;
            continue;
        }
        if f.is_symlink() {
            left.push(p);
            continue;
        }
        if let Some(d) = p.parent() {
            fs::create_dir_all(d)?;
        }
        let mut o = File::create(&p)?;
        io::copy(&mut f, &mut o)?;
        if let Some(t) = f.last_modified().and_then(back) {
            let _ = o.set_times(fs::FileTimes::new().set_modified(t));
        }
    }
    Ok(left)
}
