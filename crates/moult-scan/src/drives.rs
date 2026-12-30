use std::path::Path;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DriveKind {
    /// Inside the PC, or an external disk that Windows treats like one.
    Fixed,
    /// A USB stick or memory card. These have no Recycle Bin.
    Removable,
    /// A folder on another computer.
    Network,
}

#[derive(Debug, Clone, Serialize)]
pub struct Drive {
    /// Such as `C:`.
    pub name: String,
    pub label: String,
    pub kind: DriveKind,
    /// 0 for a network drive that doesn't answer.
    pub total: u64,
    pub free: u64,
}

/// What kind of drive a path such as `C:\x` is on. `None` for optical drives and unknown ones.
#[cfg(windows)]
pub fn drive_kind(path: &Path) -> Option<DriveKind> {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let name = path.to_str()?.get(..2)?;
    let root: Vec<u16> = format!("{name}\\\0").encode_utf16().collect();
    // SAFETY: `root` ends in a null.
    match unsafe { GetDriveTypeW(root.as_ptr()) } {
        2 => Some(DriveKind::Removable),
        3 => Some(DriveKind::Fixed),
        4 => Some(DriveKind::Network),
        _ => None,
    }
}

/// Every drive with a letter, except optical ones and empty card readers.
pub fn drives() -> Vec<Drive> {
    ask(|_| true)
}
/// Only the PC's own drives, so a look every few minutes never wakes a server or a USB stick.
pub fn fixed_drives() -> Vec<Drive> {
    ask(|k| k == DriveKind::Fixed)
}

#[cfg(windows)]
fn ask(wanted: fn(DriveKind) -> bool) -> Vec<Drive> {
    use std::{
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };

    use windows_sys::Win32::Storage::FileSystem::GetLogicalDrives;
    // SAFETY: no arguments.
    let mask = unsafe { GetLogicalDrives() };
    // A network drive that is switched off can take half a minute to say so.
    // Each is asked on its own thread, which is left behind if it is too slow.
    let asked: Vec<_> = (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .filter_map(|i| {
            let name = format!("{}:", (b'A' + i) as char);
            let kind = drive_kind(Path::new(&name)).filter(|k| wanted(*k))?;
            let (send, answer) = mpsc::channel();
            let root = name.clone();
            thread::spawn(move || send.send(space(&root)));
            Some((name, kind, answer))
        })
        .collect();
    let until = Instant::now() + Duration::from_secs(3);
    asked
        .into_iter()
        .filter_map(|(name, kind, answer)| {
            let left = until.saturating_duration_since(Instant::now());
            let found = answer.recv_timeout(left).ok().flatten();
            let (label, total, free) = match found {
                Some(f) => f,
                None if kind == DriveKind::Network => Default::default(),
                None => return None,
            };
            Some(Drive {
                name,
                label,
                kind,
                total,
                free,
            })
        })
        .collect()
}

/// A drive's label, size and free space.
#[cfg(windows)]
fn space(name: &str) -> Option<(String, u64, u64)> {
    use std::ptr::null_mut;

    use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetVolumeInformationW};
    let root: Vec<u16> = format!("{name}\\\0").encode_utf16().collect();
    let (mut total, mut free) = (0u64, 0u64);
    let mut label = [0u16; 261];
    // SAFETY: `root` ends in a null, the out pointers are valid, `label` is
    // passed with its length, and the rest may be null.
    let ok = unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            label.as_mut_ptr(),
            label.len() as u32,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            0,
        );
        GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, null_mut()) != 0
    };
    let end = label.iter().position(|c| *c == 0).unwrap_or(0);
    (ok && total > 0).then(|| (String::from_utf16_lossy(&label[..end]), total, free))
}

#[cfg(not(windows))]
fn ask(_: fn(DriveKind) -> bool) -> Vec<Drive> {
    Vec::new()
}
#[cfg(not(windows))]
pub fn drive_kind(_: &Path) -> Option<DriveKind> {
    None
}
