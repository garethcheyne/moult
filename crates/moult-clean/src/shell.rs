//! The Recycle Bin, through Windows itself.

use std::{os::windows::ffi::OsStrExt, path::Path};

use windows_sys::Win32::UI::Shell::{
    SHEmptyRecycleBinW, SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_WANTNUKEWARNING, FO_DELETE,
    SHFILEOPSTRUCTW,
};

/// Moves a file or folder to the Recycle Bin. Windows asks first if it is too
/// big for the bin and would be deleted for good. `Ok(false)` if that was refused.
pub fn recycle(path: &Path, window: isize) -> Result<bool, String> {
    let from: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    // SAFETY: an all-zero value is valid for this plain C struct.
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.hwnd = window as _;
    op.wFunc = FO_DELETE;
    op.pFrom = from.as_ptr();
    op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING) as _;
    // SAFETY: `from` ends in two nulls and outlives the call.
    let code = unsafe { SHFileOperationW(&mut op) };
    match code {
        _ if op.fAnyOperationsAborted != 0 => Ok(false),
        0 => Ok(true),
        1223 => Ok(false), // ERROR_CANCELLED
        n => Err(format!(
            "Windows couldn’t move it to the Recycle Bin (code {n}). Something may be using it."
        )),
    }
}

/// Empties one drive's Recycle Bin, after Windows asks. `Ok(false)` if that was refused.
pub fn empty_bin(drive: &str, window: isize) -> Result<bool, String> {
    let root: Vec<u16> = format!("{drive}\\").encode_utf16().chain([0]).collect();
    // SAFETY: `root` ends in a null.
    let code = unsafe { SHEmptyRecycleBinW(window as _, root.as_ptr(), 0) };
    match code as u32 {
        0 => Ok(true),
        0x8000_FFFF | 0x8007_04C7 => Ok(false), // already empty, or cancelled
        n => Err(format!("Windows couldn’t empty the Recycle Bin (code {n:#x}).")),
    }
}

/// Used where no window is available.
pub const NO_WINDOW: isize = 0;
