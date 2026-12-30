//! Finds which program has something in a folder open, to say more than "in use".

use std::{
    collections::BTreeSet,
    fs,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    ptr::null,
    time::{Duration, Instant},
};

use windows_sys::Win32::{
    Foundation::{ERROR_MORE_DATA, ERROR_SHARING_VIOLATION},
    Storage::FileSystem::{
        DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    },
    System::RestartManager::{RmEndSession, RmGetList, RmRegisterResources, RmStartSession, RM_PROCESS_INFO},
};

/// Long enough for a big profile, short enough to wait for.
const PATIENCE: Duration = Duration::from_secs(30);
/// One program often has many files open. This many are enough to name it.
const ENOUGH: usize = 20;

#[derive(Debug)]
pub struct Held {
    /// The first thing found open.
    pub path: PathBuf,
    /// Programs with something open. Empty if Windows doesn't say, as for folders and its own files.
    pub by: Vec<String>,
}

/// Looks through a folder for anything open. Changes nothing, and never follows a link.
pub fn holders(folder: &Path) -> Option<Held> {
    let (end, mut open, mut left) = (Instant::now() + PATIENCE, Vec::new(), vec![folder.to_path_buf()]);
    while let Some(dir) = left.pop() {
        if is_open(&dir) {
            open.push(dir.clone());
        }
        for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                continue;
            }
            if m.is_dir() {
                left.push(e.path());
            } else if is_open(&e.path()) {
                open.push(e.path());
            }
        }
        if open.len() >= ENOUGH || Instant::now() > end {
            break;
        }
    }
    // Windows can only name who has a file open, so a file says more than a folder.
    let files: Vec<PathBuf> = open.iter().filter(|p| p.is_file()).cloned().collect();
    let path = files.first().or(open.first())?.clone();
    Some(Held {
        path,
        by: programs(&files),
    })
}

/// Asking for it alone fails if anyone else has it.
fn is_open(path: &Path) -> bool {
    fs::OpenOptions::new()
        .access_mode(DELETE)
        .share_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .is_err_and(|e| e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32))
}

/// The names of programs with any of these files open, as Windows shows them.
fn programs(files: &[PathBuf]) -> Vec<String> {
    if files.is_empty() {
        return Vec::new();
    }
    let wide: Vec<Vec<u16>> = files
        .iter()
        .map(|f| f.as_os_str().encode_wide().chain([0]).collect())
        .collect();
    let names: Vec<*const u16> = wide.iter().map(|w| w.as_ptr()).collect();
    let (mut session, mut key) = (0, [0u16; 33]);
    let mut found: Vec<RM_PROCESS_INFO> = Vec::new();
    // SAFETY: the names end in a null and outlive the calls, the key has the size Windows asks
    // for, and the list's size is given. The session is ended once.
    unsafe {
        if RmStartSession(&mut session, 0, key.as_mut_ptr()) != 0 {
            return Vec::new();
        }
        if RmRegisterResources(session, names.len() as u32, names.as_ptr(), 0, null(), 0, null()) == 0 {
            // More can start between the two asks, so leave room and try again.
            for _ in 0..3 {
                let (mut needed, mut count, mut why) = (0, found.len() as u32, 0);
                match RmGetList(session, &mut needed, &mut count, found.as_mut_ptr(), &mut why) {
                    ERROR_MORE_DATA => found.resize(needed as usize + 4, RM_PROCESS_INFO::default()),
                    0 => {
                        found.truncate(count as usize);
                        break;
                    }
                    _ => {
                        found.clear();
                        break;
                    }
                }
            }
        }
        RmEndSession(session);
    }
    let name = |p: &RM_PROCESS_INFO| {
        let end = p.strAppName.iter().position(|&c| c == 0).unwrap_or(p.strAppName.len());
        String::from_utf16_lossy(&p.strAppName[..end])
    };
    let names: BTreeSet<String> = found.iter().map(name).filter(|n| !n.is_empty()).collect();
    names.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_file_and_its_program_are_found() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("a").join("b.txt");
        fs::create_dir(file.parent().unwrap()).unwrap();
        fs::write(&file, "").unwrap();
        assert!(holders(t.path()).is_none());
        let open = fs::File::open(&file).unwrap();
        let held = holders(t.path()).unwrap();
        assert_eq!(held.path, file);
        assert_eq!(held.by.len(), 1, "{held:?}");
        drop(open);
        assert!(holders(t.path()).is_none(), "looking left something open");
    }
}
