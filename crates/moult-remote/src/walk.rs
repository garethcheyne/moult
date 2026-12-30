//! Measures every folder on one disk of a server.

use std::time::{Duration, Instant};

use moult_scan::{Builder, Progress, Tree};

use crate::{
    link::{Part, TOO_MUCH},
    quote, Link,
};

/// Files from this size are sent with their name.
const NAMED: &str = "-size +1023k";
/// The most of a listing Moult reads. 16 GB is about 500 million files; `du`'s has to fit in memory.
const LISTING: u64 = 16 << 30;
const LISTING_DU: u64 = 512 << 20;
/// The longest one record or line can be. Names on Linux end at 255 bytes.
const RECORD: usize = 64 << 10;
/// The most folders inside each other, each of which takes memory.
const DEPTH: usize = 4096;

/// Lists a disk, giving `show` what has been found so far now and then.
/// `None` if it was cancelled. `full` is whether `find` can list sizes.
pub async fn walk(
    link: &Link,
    path: &str,
    full: bool,
    progress: &Progress,
    mut show: impl FnMut(Tree, u64),
) -> Result<Option<Tree>, String> {
    let root = quote(path);
    // Runs at the lowest priority, so the server's own work comes first.
    let gentle =
        "g='nice -n 19'; command -v ionice >/dev/null 2>&1 && ionice -c 3 true 2>/dev/null && g=\"$g ionice -c 3\"";
    let script = if full {
        // Names of small files aren't sent: on a big server they'd be most of the traffic.
        format!(
            r"{gentle}; $g find {root} -xdev \( -type d -printf 'd%d %Ts 0 0 %f\0' \) -o \( -type f -links +1 -printf 'l%d %Ts %b %i %f\0' \) -o \( -type f {NAMED} -printf 'f%d %Ts %b 0 %f\0' \) -o \( -type f -printf 's%d %Ts %b\0' \); [ $? -le 1 ]"
        )
    } else {
        format!(
            r"{gentle}; $g du -xk {root}; echo; echo ::files; $g find {root} -xdev -type f -size +2047 -exec du -k {{}} + 2>/dev/null; exit 0"
        )
    };

    let mut found = Reader::new(path, full);
    let mut closed = Closed::default();
    let mut last = Instant::now();
    let (mut read, mut too_much) = (0, false);
    let most = if full { LISTING } else { LISTING_DU };
    let code = link
        .stream(&script, |part| {
            match part {
                Part::Out(b) => {
                    read += b.len() as u64;
                    if read > most || !found.push(b) {
                        too_much = true;
                        return false;
                    }
                }
                Part::Err(b) => closed.push(b),
                Part::Quiet => {}
            }
            if last.elapsed() > Duration::from_millis(900) {
                last = Instant::now();
                if let Reader::Find { tree, .. } = &found {
                    show(tree.snapshot(), tree.files);
                }
            }
            !progress.is_cancelled()
        })
        .await?;
    match code {
        None if too_much => Err(TOO_MUCH.into()),
        None => Ok(None),
        Some(0) => found.finish(path, closed.count).map(Some),
        Some(_) => Err(format!("The server couldn’t list {path}.")),
    }
}

/// Counts the folders the account couldn't open.
#[derive(Default)]
struct Closed {
    line: Vec<u8>,
    count: u64,
}
impl Closed {
    fn push(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if b != b'\n' {
                if self.line.len() < RECORD {
                    self.line.push(b);
                }
                continue;
            }
            let denied = self
                .line
                .windows(16)
                .any(|w| w == b"ermission denied" || w == b"ation not permit");
            self.count += u64::from(denied);
            self.line.clear();
        }
    }
}

enum Reader {
    Find { tree: Builder, rest: Vec<u8> },
    Du { text: Vec<u8> },
}

impl Reader {
    fn new(path: &str, full: bool) -> Reader {
        if full {
            Reader::Find {
                tree: Builder::new(path),
                rest: Vec::new(),
            }
        } else {
            Reader::Du { text: Vec::new() }
        }
    }

    /// False if the server sends something no listing holds.
    fn push(&mut self, bytes: &[u8]) -> bool {
        match self {
            Reader::Du { text } => {
                text.extend_from_slice(bytes);
                true
            }
            Reader::Find { tree, rest } => {
                let mut from = 0;
                while let Some(n) = bytes[from..].iter().position(|b| *b == 0) {
                    let piece = &bytes[from..from + n];
                    if rest.is_empty() {
                        record(tree, piece);
                    } else {
                        rest.extend_from_slice(piece);
                        record(tree, rest);
                        rest.clear();
                    }
                    from += n + 1;
                }
                rest.extend_from_slice(&bytes[from..]);
                rest.len() <= RECORD
            }
        }
    }

    fn finish(self, path: &str, closed: u64) -> Result<Tree, String> {
        match self {
            Reader::Find { mut tree, .. } => {
                tree.unreadable(closed);
                Ok(tree.snapshot())
            }
            Reader::Du { text } => {
                let text = String::from_utf8_lossy(&text);
                let (folders, files) = text.split_once("\n::files\n").unwrap_or((&text, ""));
                let folders = totals(folders);
                if folders.is_empty() {
                    return Err(format!("The server couldn’t measure {path}."));
                }
                Ok(Builder::totals(path, &folders, &totals(files), closed))
            }
        }
    }
}

/// Lines of `du`: a size in KB, a tab and a path.
fn totals(text: &str) -> Vec<(String, u64)> {
    text.lines()
        .filter_map(|l| {
            let (kb, path) = l.split_once('\t')?;
            Some((path.to_string(), kb.trim().parse::<u64>().ok()? * 1024))
        })
        .collect()
}

/// `f3 1700000000 2048 0 name`: kind and depth, changed, 512-byte blocks, file number, name.
fn record(tree: &mut Builder, bytes: &[u8]) -> Option<()> {
    let text = String::from_utf8_lossy(bytes);
    let mut words = text.splitn(5, ' ');
    let head = words.next()?;
    let depth = head.get(1..)?.parse().ok().filter(|d| *d <= DEPTH)?;
    let changed = words.next()?.parse::<i64>().map_or(0, |s| s.max(0) as u64 * 1000);
    let size = words.next()?.parse::<u64>().ok()? * 512;
    match head.as_bytes()[0] {
        b'd' => tree.folder(depth, words.nth(1)?, changed),
        b's' => tree.file(depth, size, changed, None, None),
        b'l' => tree.file(depth, size, changed, words.next()?.parse().ok(), words.next()),
        b'f' => tree.file(depth, size, changed, None, words.nth(1)),
        _ => {}
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn reads_records_cut_anywhere() {
        let sent =
            b"d0 1 0 0 /\0d1 1 0 0 my dir\nx\0f2 7 4096 0 big file\0s2 7 8\0l2 7 8 55 a\0l2 7 8 55 b\0s1 -5 16\0";
        for size in [1, 2, 7, 1000] {
            let mut r = Reader::new("/", true);
            assert!(sent.chunks(size).all(|c| r.push(c)));
            let t = r.finish("/", 3).unwrap();
            assert_eq!(t.bytes(), (4096 + 8 + 8 + 16) * 512);
            assert_eq!(t.size(Path::new("/my dir\nx")), (4096 + 16) * 512);
            assert_eq!(t.biggest()[0].name, "big file");
            assert_eq!(t.map(Path::new("/")).unwrap().unreadable, 3);
        }
    }

    #[test]
    fn a_record_without_an_end_stops_the_reading() {
        let mut r = Reader::new("/", true);
        let sent = vec![b'x'; 10_000];
        assert!((0..6).all(|_| r.push(&sent)));
        assert!(!r.push(&sent));
        let mut c = Closed::default();
        (0..20).for_each(|_| c.push(&sent));
        assert_eq!(c.line.len(), RECORD);
    }

    #[test]
    fn counts_closed_folders() {
        let mut c = Closed::default();
        c.push(b"find: '/root': Permission den");
        c.push(b"ied\nfind: '/x': No such file or directory\nfind: '/y': Permission denied\n");
        assert_eq!(c.count, 2);
    }
}
