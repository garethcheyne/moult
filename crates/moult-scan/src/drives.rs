use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Drive {
    /// Such as `C:`.
    pub name: String,
    pub total: u64,
    pub free: u64,
}

/// Fixed drives only: no network shares, USB sticks or optical drives.
#[cfg(windows)]
pub fn drives() -> Vec<Drive> {
    use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
    const DRIVE_FIXED: u32 = 3;
    // SAFETY: no arguments.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .filter_map(|i| {
            let name = format!("{}:", (b'A' + i) as char);
            let root: Vec<u16> = format!("{name}\\\0").encode_utf16().collect();
            let (mut total, mut free) = (0u64, 0u64);
            // SAFETY: `root` ends in a null and the out pointers are valid.
            let ok = unsafe {
                GetDriveTypeW(root.as_ptr()) == DRIVE_FIXED
                    && GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) != 0
            };
            (ok && total > 0).then_some(Drive { name, total, free })
        })
        .collect()
}
#[cfg(not(windows))]
pub fn drives() -> Vec<Drive> {
    Vec::new()
}
