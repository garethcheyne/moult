//! The problem log: what failed and why, for whoever has to fix it. Off until the user turns it
//! on, and then only failures are written, never what Moult did. It stays on this PC.
//!
//! People attach it to public reports, so names and addresses are replaced before anything is written.

use std::{
    collections::HashMap,
    fs,
    io::Write,
    net::{Ipv4Addr, Ipv6Addr},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// The file starts again at this size, and the full one before it is kept.
const FULL: u64 = 1 << 20;
/// The same problem isn't written again within this time.
const AGAIN: Duration = Duration::from_secs(3600);
/// The most characters of one problem.
const LONG: usize = 2000;

static LOG: Mutex<Option<Log>> = Mutex::new(None);
/// What to replace, and with what. Longest first.
static HIDE: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

struct Log {
    file: PathBuf,
    seen: HashMap<String, Instant>,
}

/// Starts writing to `file`.
pub fn start(file: PathBuf) {
    *lock(&LOG) = Some(Log {
        file,
        seen: HashMap::new(),
    });
}

pub fn stop() {
    *lock(&LOG) = None;
}

/// Lets the same problems be written again, after the file was cleared.
pub fn forget() {
    if let Some(l) = &mut *lock(&LOG) {
        l.seen.clear();
    }
}

/// The full file from before `file`.
pub fn older(file: &Path) -> PathBuf {
    file.with_extension("old.log")
}

/// Notes a problem. `text` is only made when the log is on.
pub fn note(text: impl FnOnce() -> String) {
    if lock(&LOG).is_none() {
        return;
    }
    let text = clean(&text());
    if let Some(l) = &mut *lock(&LOG) {
        l.add(&text);
    }
}

/// A crash can happen while one of these is held, and must still be written down.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Log {
    fn add(&mut self, text: &str) {
        if self.seen.get(text).is_some_and(|t| t.elapsed() < AGAIN) {
            return;
        }
        if self.seen.len() > 1000 {
            self.seen.clear();
        }
        self.seen.insert(text.to_string(), Instant::now());
        // The administrator's window writes here too, and must not be led to another file.
        let real = match fs::symlink_metadata(&self.file) {
            Ok(m) if !m.is_file() => return,
            Ok(m) => m.len(),
            Err(_) => 0,
        };
        if real > FULL {
            let _ = fs::rename(&self.file, older(&self.file));
        }
        let Some(dir) = self.file.parent() else { return };
        // A log that can't be written must never get in the way of the work.
        let _ = fs::create_dir_all(dir)
            .and_then(|_| fs::OpenOptions::new().create(true).append(true).open(&self.file))
            .and_then(|mut f| f.write_all(format!("{} {}\n", stamp(), text.replace('\n', "\n    ")).as_bytes()));
    }
}

/// How many problems are in this text.
pub fn count(text: &str) -> usize {
    text.lines()
        .filter(|l| l.starts_with(|c: char| c.is_ascii_digit()))
        .count()
}

/// Replaces `name` with `with` from now on.
pub fn hide(name: &str, with: &str) {
    let name = name.trim();
    // One letter would match far too much.
    if name.chars().count() < 2 {
        return;
    }
    let mut all = lock(&HIDE);
    if !all.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) {
        all.push((name.to_string(), with.to_string()));
        all.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
    }
}

/// One problem, cleaned and not too long.
fn clean(text: &str) -> String {
    let text = clean_all(text);
    match text.char_indices().nth(LONG) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text,
    }
}

/// The text without names, addresses and anything that looks like a password.
pub fn clean_all(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in text.replace(['\0', '\r'], "").trim().lines() {
        let mut line = secrets(line.trim_end());
        for (name, with) in lock(&HIDE).iter() {
            line = swap(&line, name, with);
        }
        out.push(addresses(&line));
    }
    out.join("\n")
}

/// Replaces whole words, whatever their case.
fn swap(line: &str, name: &str, with: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    let mut before = None;
    while let Some(c) = rest.chars().next() {
        let hit = !before.is_some_and(char::is_alphanumeric)
            && rest
                .get(..name.len())
                .is_some_and(|s| s.to_lowercase() == name.to_lowercase())
            && !rest[name.len()..].starts_with(char::is_alphanumeric);
        let step = if hit { name.len() } else { c.len_utf8() };
        out.push_str(if hit { with } else { &rest[..step] });
        before = rest[..step].chars().last();
        rest = &rest[step..];
    }
    out
}

/// Cuts a line at a password, and takes the sign-in out of web addresses.
fn secrets(line: &str) -> String {
    const WORDS: &[&str] = &[
        "password",
        "passwd",
        "passphrase",
        "secret",
        "token",
        "apikey",
        "api_key",
        "authorization",
        "bearer",
    ];
    // The same length as the line, so places in one are places in the other.
    let lower = line.to_ascii_lowercase();
    let cut = WORDS
        .iter()
        .flat_map(|w| lower.match_indices(w).map(move |(at, _)| at + w.len()))
        .filter(|end| {
            let next = lower[*end..].trim_start_matches(['"', '\'', ' ']);
            next.starts_with(['=', ':']) || lower[..*end].ends_with("bearer")
        })
        .min();
    let mut line = match cut {
        Some(end) => format!("{} <hidden>", &line[..end]),
        None => line.to_string(),
    };
    let mut from = 0;
    while let Some(at) = line[from..].find("://").map(|i| from + i + 3) {
        let end = line[at..]
            .find(|c: char| c == '/' || c.is_whitespace() || c == '"' || c == '\'')
            .map_or(line.len(), |i| at + i);
        if let Some(i) = line[at..end].rfind('@') {
            line.replace_range(at..at + i, "<hidden>");
        }
        from = at;
    }
    line
}

/// Replaces network addresses, apart from this PC's own.
fn addresses(line: &str) -> String {
    let part = |c: char| c.is_ascii_hexdigit() || c == '.' || c == ':';
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find(part) {
        let end = rest[at..].find(|c| !part(c)).map_or(rest.len(), |i| at + i);
        let word = &rest[at..end];
        let joined = rest[..at].ends_with(char::is_alphanumeric) || rest[end..].starts_with(char::is_alphanumeric);
        let bare = word.trim_end_matches([':', '.']);
        let v4 = bare.split(':').next().unwrap_or_default();
        out.push_str(&rest[..at]);
        if !joined
            && v4
                .parse::<Ipv4Addr>()
                .is_ok_and(|a| !a.is_loopback() && !a.is_unspecified())
        {
            out.push_str("<address>");
            out.push_str(&word[v4.len()..]);
        } else if !joined && bare.matches(':').count() > 2 && bare.parse::<Ipv6Addr>().is_ok() {
            out.push_str("<address>");
            out.push_str(&word[bare.len()..]);
        } else {
            out.push_str(word);
        }
        rest = &rest[end..];
    }
    out + rest
}

/// The time now, such as `2026-12-31 09:05:00Z`.
fn stamp() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    date(secs)
}
fn date(secs: u64) -> String {
    let (mut days, day) = (secs / 86400, secs % 86400);
    let leap = |y: u64| y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    let mut year = 1970;
    while days >= 365 + u64::from(leap(year)) {
        days -= 365 + u64::from(leap(year));
        year += 1;
    }
    let mut month = 1;
    for len in [31, 28 + u64::from(leap(year)), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if days < len {
            break;
        }
        days -= len;
        month += 1;
    }
    let (h, m, s) = (day / 3600, day / 60 % 60, day % 60);
    format!("{year}-{month:02}-{:02} {h:02}:{m:02}:{s:02}Z", days + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(date(0), "1970-01-01 00:00:00Z");
        assert_eq!(date(951_782_399), "2000-02-28 23:59:59Z");
        assert_eq!(date(951_782_400), "2000-02-29 00:00:00Z");
        assert_eq!(date(1_798_675_199), "2026-12-30 23:59:59Z");
    }

    #[test]
    fn names_addresses_and_passwords_are_left_out() {
        hide("ana.li", "<user>");
        hide("Büro-NAS", "server-1");
        hide("x", "<never>");
        for (from, to) in [
            (r"C:\Users\Ana.Li\src: denied", r"C:\Users\<user>\src: denied"),
            (r"C:\Users\ana.lima\x", r"C:\Users\ana.lima\x"),
            ("büro-nas went away", "server-1 went away"),
            ("no route to 10.1.2.3:22.", "no route to <address>:22."),
            ("at fe80::1:2:3:4, twice", "at <address>, twice"),
            (
                "127.0.0.1 and 2026.12.31.4 at 12:30:15",
                "127.0.0.1 and 2026.12.31.4 at 12:30:15",
            ),
            ("std::fs failed", "std::fs failed"),
            ("https://me:pw@git.example/a", "https://<hidden>@git.example/a"),
            ("npm _authToken=abc def", "npm _authToken <hidden>"),
            ("Password: hunter2", "Password <hidden>"),
            ("the password was refused", "the password was refused"),
        ] {
            assert_eq!(clean(from), to);
        }
        assert_eq!(clean(&"é".repeat(LONG + 5)).chars().count(), LONG + 1);
    }

    #[test]
    fn only_when_on_once_an_hour_and_never_too_large() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("new").join("problems.log");
        let mut log = Log {
            file: file.clone(),
            seen: HashMap::new(),
        };
        log.add("one\ntwo");
        log.add("one\ntwo");
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!((count(&text), text.lines().count()), (1, 2), "{text}");
        fs::write(&file, vec![b'x'; FULL as usize + 1]).unwrap();
        log.add("three");
        assert!(fs::metadata(&file).unwrap().len() < 100);
        assert!(fs::metadata(older(&file)).unwrap().len() > FULL);
    }
}
