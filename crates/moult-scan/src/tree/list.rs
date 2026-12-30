//! Reads one folder, with the ID and size on disk of every file in it.

use std::{
    cell::RefCell,
    mem::{offset_of, size_of},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
    ptr,
};

use windows_sys::Win32::Storage::FileSystem::{
    FileIdBothDirectoryInfo, GetFileInformationByHandleEx, GetVolumeInformationW, FILE_ID_BOTH_DIR_INFO,
};

use super::File;

const FOLDER: u32 = 0x10;
const LINK: u32 = 0x400;
/// Opening it would fetch it from the cloud.
const RECALL_ON_OPEN: u32 = 0x4_0000;
/// The tag bit for links that stand for another place.
const SURROGATE: u32 = 0x2000_0000;

pub fn is_ntfs(root: &Path) -> bool {
    let root: Vec<u16> = root.to_string_lossy().encode_utf16().chain([0]).collect();
    let mut fs = [0u16; 16];
    // SAFETY: `root` ends in a null, `fs` is passed with its length, and the rest may be null.
    let ok = unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            ptr::null_mut(),
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            fs.as_mut_ptr(),
            fs.len() as u32,
        )
    };
    ok != 0 && String::from_utf16_lossy(&fs).starts_with("NTFS")
}

/// Calls `each` for everything in a folder except links. False if it couldn't be read.
pub fn list(path: &Path, mut each: impl FnMut(File)) -> bool {
    thread_local!(static BUFFER: RefCell<Vec<u64>> = RefCell::new(vec![0; 8192]));
    let Ok(dir) = std::fs::OpenOptions::new()
        .access_mode(1) // FILE_LIST_DIRECTORY
        .share_mode(7)
        .custom_flags(0x0200_0000 | 0x0020_0000) // BACKUP_SEMANTICS | OPEN_REPARSE_POINT
        .open(path)
    else {
        return false;
    };
    BUFFER.with_borrow_mut(|buffer| {
        let size = buffer.len() * size_of::<u64>();
        loop {
            // SAFETY: the handle is open and the buffer is `size` writable bytes, aligned to 8.
            let ok = unsafe {
                GetFileInformationByHandleEx(
                    dir.as_raw_handle() as _,
                    FileIdBothDirectoryInfo,
                    buffer.as_mut_ptr().cast(),
                    size as u32,
                )
            };
            if ok == 0 {
                const NO_MORE_FILES: i32 = 18;
                return std::io::Error::last_os_error().raw_os_error() == Some(NO_MORE_FILES);
            }
            let mut at = 0usize;
            loop {
                // SAFETY: Windows filled the buffer with entries linked by `NextEntryOffset`,
                // each followed by `FileNameLength` bytes of name.
                let (info, name) = unsafe {
                    let p = buffer.as_ptr().cast::<u8>().add(at);
                    let info = p.cast::<FILE_ID_BOTH_DIR_INFO>();
                    let len = (*info).FileNameLength as usize / 2;
                    let name = p.add(offset_of!(FILE_ID_BOTH_DIR_INFO, FileName)).cast::<u16>();
                    (&*info, std::slice::from_raw_parts(name, len))
                };
                let name = String::from_utf16_lossy(name);
                let a = info.FileAttributes;
                // For links, this field holds the kind of link.
                let link = a & LINK != 0 && info.EaSize & SURROGATE != 0;
                let folder = a & FOLDER != 0;
                if name != "." && name != ".." && !link && !(folder && a & RECALL_ON_OPEN != 0) {
                    each(File {
                        name: &name,
                        id: info.FileId as u64,
                        bytes: info.AllocationSize.max(0) as u64,
                        // From 100 ns ticks since 1601 to milliseconds since 1970.
                        modified: (info.LastWriteTime / 10_000 - 11_644_473_600_000).max(0) as u64,
                        folder,
                    });
                }
                match info.NextEntryOffset as usize {
                    0 => break,
                    n => at += n,
                }
            }
        }
    })
}
