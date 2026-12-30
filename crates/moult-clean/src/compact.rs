//! Shrinks a virtual disk file, handing its unused blocks back to Windows.
//! Only blocks the system inside has trimmed count as unused.

use std::{fs, os::windows::ffi::OsStrExt, path::Path, ptr, time::Duration};

use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_IO_PENDING, ERROR_SHARING_VIOLATION, HANDLE},
    Storage::Vhd::{
        CompactVirtualDisk, GetVirtualDiskOperationProgress, OpenVirtualDisk, COMPACT_VIRTUAL_DISK_FLAG_NONE,
        OPEN_VIRTUAL_DISK_FLAG_NONE, VIRTUAL_DISK_ACCESS_METAOPS, VIRTUAL_DISK_PROGRESS, VIRTUAL_STORAGE_TYPE,
        VIRTUAL_STORAGE_TYPE_DEVICE_VHDX, VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
    },
    System::{Threading::CreateEventW, IO::OVERLAPPED},
};

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is open and owned by this value.
        unsafe { CloseHandle(self.0) };
    }
}

fn open(disk: &Path) -> Result<Handle, u32> {
    let path: Vec<u16> = disk.as_os_str().encode_wide().chain([0]).collect();
    let kind = VIRTUAL_STORAGE_TYPE {
        DeviceId: VIRTUAL_STORAGE_TYPE_DEVICE_VHDX,
        VendorId: VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
    };
    let mut handle = ptr::null_mut();
    // SAFETY: `path` ends in a null, and every pointer outlives the call.
    let code = unsafe {
        OpenVirtualDisk(
            &kind,
            path.as_ptr(),
            VIRTUAL_DISK_ACCESS_METAOPS,
            OPEN_VIRTUAL_DISK_FLAG_NONE,
            ptr::null(),
            &mut handle,
        )
    };
    if code == 0 {
        Ok(Handle(handle))
    } else {
        Err(code)
    }
}

/// Whether something, such as Docker, still has the disk open.
pub fn in_use(disk: &Path) -> bool {
    matches!(open(disk), Err(ERROR_SHARING_VIOLATION))
}

/// Compacts a disk nothing is using, calling `progress` with 0 to 1.
/// Returns the bytes given back to Windows.
pub fn compact(disk: &Path, progress: &dyn Fn(f64)) -> Result<u64, String> {
    let size = || {
        fs::metadata(disk)
            .map(|m| m.len())
            .map_err(|e| format!("Couldn’t read the disk’s size: {e}"))
    };
    let failed = |code| {
        format!(
            "Windows couldn’t compact the disk: {}",
            std::io::Error::from_raw_os_error(code as i32)
        )
    };
    let before = size()?;
    let handle = open(disk).map_err(|code| match code {
        ERROR_SHARING_VIOLATION => "Something is still using the disk.".into(),
        code => failed(code),
    })?;
    // SAFETY: no name or security attributes; the result is checked.
    let event = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
    if event.is_null() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let event = Handle(event);
    // SAFETY: an all-zero value is valid for these plain C structs.
    // Leaked, all 32 bytes, so Windows can still write to it if we return early.
    let io: &mut OVERLAPPED = Box::leak(Box::new(unsafe { std::mem::zeroed() }));
    io.hEvent = event.0;
    // SAFETY: as above.
    let mut at: VIRTUAL_DISK_PROGRESS = unsafe { std::mem::zeroed() };
    // SAFETY: `io` is never freed.
    let code = unsafe { CompactVirtualDisk(handle.0, COMPACT_VIRTUAL_DISK_FLAG_NONE, ptr::null(), io) };
    if code != 0 && code != ERROR_IO_PENDING {
        return Err(failed(code));
    }
    loop {
        // SAFETY: both structs outlive the call.
        let code = unsafe { GetVirtualDiskOperationProgress(handle.0, io, &mut at) };
        if code != 0 {
            return Err(failed(code));
        }
        match at.OperationStatus {
            0 => break,
            ERROR_IO_PENDING => progress(at.CurrentValue as f64 / at.CompletionValue.max(1) as f64),
            code => return Err(failed(code)),
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    drop(handle);
    Ok(before.saturating_sub(size()?))
}
