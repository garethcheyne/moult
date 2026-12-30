//! Folder sizes. Links are never followed, so nothing outside the folder counts.

use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::{atomic::Ordering, Mutex},
};

use rayon::prelude::*;

use crate::{millis, Progress};

#[derive(Debug, Default, Clone, Copy)]
pub struct Size {
    /// What removing it would free.
    pub bytes: u64,
    /// The rest: files that also have a name somewhere else, so they stay.
    pub elsewhere: u64,
    pub files: u64,
    /// Unix milliseconds of the newest file or folder.
    pub newest: u64,
    /// The same, or when it was put here if that is later: copying a file keeps its old date.
    pub arrived: u64,
    pub unreadable: u64,
    /// Something `inside::look` should look at.
    pub telling: bool,
}

impl Size {
    pub fn plus(self, o: Size) -> Size {
        Size {
            bytes: self.bytes + o.bytes,
            elsewhere: self.elsewhere + o.elsewhere,
            files: self.files + o.files,
            newest: self.newest.max(o.newest),
            arrived: self.arrived.max(o.arrived),
            unreadable: self.unreadable + o.unreadable,
            telling: self.telling || o.telling,
        }
    }
}

/// Cloud files that aren't on this disk (OneDrive and similar).
#[cfg(windows)]
fn is_online_only(m: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    // FILE_ATTRIBUTE_OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS
    m.file_attributes() & (0x1000 | 0x4_0000 | 0x40_0000) != 0
}
#[cfg(not(windows))]
fn is_online_only(_: &fs::Metadata) -> bool {
    false
}

pub fn file(m: &fs::Metadata) -> Size {
    Size {
        bytes: if is_online_only(m) { 0 } else { m.len() },
        elsewhere: 0,
        files: 1,
        newest: m.modified().map_or(0, millis),
        arrived: arrived(m),
        unreadable: 0,
        telling: false,
    }
}

fn arrived(m: &fs::Metadata) -> u64 {
    let at = |t: std::io::Result<std::time::SystemTime>| t.map_or(0, millis);
    at(m.modified()).max(at(m.created()))
}

/// Asking how many names a file has means opening it, which is slow. Files from this size hold
/// nearly all the bytes, and are few.
const ASK: u64 = 16 << 10;

/// Files with several names: how many were found here, how many there are, and the size.
type Names = Mutex<HashMap<(u32, u64), (u32, u32, u64)>>;

/// A file with several names counts once, and only if every one of them is in this folder.
pub fn dir(path: &Path, progress: &Progress) -> Size {
    let names = Names::default();
    let mut total = walk(path, progress, &names);
    for (found, all, bytes) in names.into_inner().unwrap().into_values() {
        if found < all {
            total.elsewhere += bytes;
        } else {
            total.bytes += bytes;
        }
    }
    total
}

fn walk(path: &Path, progress: &Progress, names: &Names) -> Size {
    if progress.is_cancelled() {
        return Size::default();
    }
    let Ok(entries) = fs::read_dir(path) else {
        return Size {
            unreadable: 1,
            ..Size::default()
        };
    };
    let mut total = Size::default();
    let mut subs = Vec::new();
    for e in entries {
        // On Windows both of these come from the listing, with no extra disk access.
        let Some((t, m)) = e
            .as_ref()
            .ok()
            .and_then(|e| Some((e.file_type().ok()?, e.metadata().ok()?)))
        else {
            total.unreadable += 1;
            continue;
        };
        if t.is_symlink() {
            continue;
        }
        total.telling |= e
            .as_ref()
            .is_ok_and(|e| crate::inside::telling(&e.file_name().to_string_lossy()));
        if t.is_dir() {
            total.newest = total.newest.max(m.modified().map_or(0, millis));
            total.arrived = total.arrived.max(arrived(&m));
            subs.push(e.unwrap().path());
        } else {
            let mut s = file(&m);
            if s.bytes >= ASK {
                if let Some((id, all)) = e.ok().and_then(|e| named(&e.path())).filter(|(_, n)| *n > 1) {
                    names.lock().unwrap().entry(id).or_insert((0, all, s.bytes)).0 += 1;
                    s.bytes = 0;
                }
            }
            total = total.plus(s);
        }
    }
    progress.files.fetch_add(total.files, Ordering::Relaxed);
    subs.par_iter()
        .map(|p| walk(p, progress, names))
        .reduce(Size::default, Size::plus)
        .plus(total)
}

/// Which file this is on its disk, and how many names it has.
#[cfg(windows)]
fn named(path: &Path) -> Option<((u32, u64), u32)> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    let f = fs::OpenOptions::new()
        // Only its properties, which works while a program has it open.
        .access_mode(0)
        .share_mode(7)
        .custom_flags(0x0020_0000) // OPEN_REPARSE_POINT
        .open(path)
        .ok()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open for the whole call and `info` is a valid out pointer.
    let ok = unsafe { GetFileInformationByHandle(f.as_raw_handle() as _, &mut info) };
    let index = u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow);
    (ok != 0).then_some(((info.dwVolumeSerialNumber, index), info.nNumberOfLinks))
}
#[cfg(not(windows))]
fn named(path: &Path) -> Option<((u32, u64), u32)> {
    use std::os::unix::fs::MetadataExt;
    let m = fs::metadata(path).ok()?;
    Some(((m.dev() as u32, m.ino()), m.nlink() as u32))
}

/// How many names a file has. More than one means it is hard-linked.
pub fn names(path: &Path) -> Option<u32> {
    named(path).map(|(_, n)| n)
}

/// Whether most of a sample of files under `path` are hard-linked elsewhere.
pub fn mostly_linked(path: &Path) -> bool {
    const SAMPLE: usize = 40;
    let (mut seen, mut linked, mut visited) = (0, 0, 0);
    let mut stack = vec![path.to_path_buf()];
    while let Some(d) = stack.pop() {
        visited += 1;
        if seen >= SAMPLE || visited > 400 {
            break;
        }
        let mut here = 0;
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                stack.push(e.path());
            } else if t.is_file() && here < 4 {
                if let Some(n) = names(&e.path()) {
                    here += 1;
                    seen += 1;
                    linked += usize::from(n > 1);
                }
            }
        }
    }
    linked * 2 > seen
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_file_with_several_names_counts_once_and_only_if_all_are_here() {
        let t = tempfile::tempdir().unwrap();
        let p = |n: &str| t.path().join(n);
        fs::create_dir_all(p("here/deep")).unwrap();
        fs::write(p("here/plain"), vec![1; 50_000]).unwrap();
        fs::write(p("here/twice"), vec![1; 100_000]).unwrap();
        fs::hard_link(p("here/twice"), p("here/deep/again")).unwrap();
        fs::write(p("store"), vec![1; 300_000]).unwrap();
        fs::hard_link(p("store"), p("here/deep/shared")).unwrap();
        let s = dir(&p("here"), &Progress::default());
        assert_eq!((s.bytes, s.elsewhere, s.files), (150_000, 300_000, 4));
        fs::remove_file(p("store")).unwrap();
        let s = dir(&p("here"), &Progress::default());
        assert_eq!((s.bytes, s.elsewhere), (450_000, 0));
    }
}
