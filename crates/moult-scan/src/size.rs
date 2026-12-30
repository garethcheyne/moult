//! Folder sizes. Links are never followed, so nothing outside the folder counts.

use std::{fs, path::Path, sync::atomic::Ordering};

use rayon::prelude::*;

use crate::{millis, Progress};

#[derive(Debug, Default, Clone, Copy)]
pub struct Size {
    pub bytes: u64,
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

pub fn dir(path: &Path, progress: &Progress) -> Size {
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
            total = total.plus(file(&m));
        }
    }
    progress.files.fetch_add(total.files, Ordering::Relaxed);
    subs.par_iter()
        .map(|p| dir(p, progress))
        .reduce(Size::default, Size::plus)
        .plus(total)
}

/// How many names a file has. More than one means it is hard-linked.
#[cfg(windows)]
fn links(path: &Path) -> Option<u32> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    let f = fs::File::open(path).ok()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open for the whole call and `info` is a valid out pointer.
    let ok = unsafe { GetFileInformationByHandle(f.as_raw_handle() as _, &mut info) };
    (ok != 0).then_some(info.nNumberOfLinks)
}
#[cfg(not(windows))]
fn links(path: &Path) -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path).ok().map(|m| m.nlink() as u32)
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
                if let Some(n) = links(&e.path()) {
                    here += 1;
                    seen += 1;
                    linked += usize::from(n > 1);
                }
            }
        }
    }
    linked * 2 > seen
}
