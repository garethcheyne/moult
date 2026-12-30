//! The files Windows keeps memory in: the page file and the hibernation file.

use std::{fs, path::Path};

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Sizing {
    /// Windows picks the size.
    Automatic,
    /// Starts small and may grow, as Moult sets it.
    Slim,
    /// Someone chose something else.
    Custom,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    /// The page file on the Windows drive. 0 if there is none.
    pub page_bytes: u64,
    pub page_used: u64,
    /// The most it has held since the PC started.
    pub page_peak: u64,
    pub sizing: Sizing,
    /// 0 if hibernation is off.
    pub hibernate_bytes: u64,
    pub battery: bool,
}

/// Where a slimmed page file starts, in megabytes.
pub const SLIM_START: u64 = 4096;
pub const AUTOMATIC: &str = r"?:\pagefile.sys";
pub const KEY: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";

/// The drive Windows is on, such as `C:`.
pub fn windows_drive() -> String {
    std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())
}

fn sizing(entries: &[String]) -> Sizing {
    let mut set = entries.iter().map(|e| e.trim()).filter(|e| !e.is_empty());
    match (set.next(), set.next()) {
        (Some(e), None) if e.eq_ignore_ascii_case(AUTOMATIC) => Sizing::Automatic,
        (Some(e), None) => {
            let own = format!(r"{}\pagefile.sys {SLIM_START} ", windows_drive());
            let ours = e.to_lowercase().starts_with(&own.to_lowercase());
            if ours {
                Sizing::Slim
            } else {
                Sizing::Custom
            }
        }
        _ => Sizing::Custom,
    }
}

#[cfg(windows)]
pub fn read() -> Memory {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let at = |name: &str| {
        let path = format!(r"{}\{name}", windows_drive());
        fs::metadata(Path::new(&path)).map_or(0, |m| m.len())
    };
    let entries: Vec<String> = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey(KEY)
        .and_then(|k| k.get_value("PagingFiles"))
        .unwrap_or_default();
    let (page_used, page_peak) = usage();
    // SAFETY: an all-zero value is valid, and the call fills it in.
    let mut power: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    // SAFETY: as above.
    let known = unsafe { GetSystemPowerStatus(&mut power) } != 0;
    Memory {
        page_bytes: at("pagefile.sys"),
        page_used,
        page_peak,
        sizing: sizing(&entries),
        hibernate_bytes: at("hiberfil.sys"),
        // 128: no battery. 255: Windows doesn't know.
        battery: known && power.BatteryFlag & 128 == 0,
    }
}

#[cfg(windows)]
fn usage() -> (u64, u64) {
    use std::ffi::c_void;
    use windows_sys::Win32::System::ProcessStatus::{K32EnumPageFilesW, ENUM_PAGE_FILE_INFORMATION};
    unsafe extern "system" fn add(sum: *mut c_void, info: *mut ENUM_PAGE_FILE_INFORMATION, _: *const u16) -> i32 {
        // SAFETY: Windows passes back the pointer given below and a valid struct.
        let (sum, info) = unsafe { (&mut *sum.cast::<(u64, u64)>(), &*info) };
        sum.0 += info.TotalInUse as u64 * 4096;
        sum.1 += info.PeakUsage as u64 * 4096;
        1
    }
    let mut sum = (0u64, 0u64);
    // SAFETY: `sum` outlives the call, which ends before this returns.
    unsafe { K32EnumPageFilesW(Some(add), (&raw mut sum).cast()) };
    sum
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn page_file_settings() {
        let s = |v: &[&str]| sizing(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(s(&[r"?:\pagefile.sys"]), Sizing::Automatic);
        assert_eq!(
            s(&[&format!(r"{}\pagefile.sys 4096 60000", windows_drive())]),
            Sizing::Slim
        );
        assert_eq!(s(&[r"D:\pagefile.sys 1024 2048"]), Sizing::Custom);
        assert_eq!(s(&[]), Sizing::Custom);
    }

    #[test]
    fn reads_this_pc() {
        let m = read();
        assert!(m.page_used <= m.page_peak, "{m:?}");
        println!("{m:?}");
    }
}
