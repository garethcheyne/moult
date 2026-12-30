//! Changes how much disk Windows sets aside for memory. Both need an
//! administrator, so Windows asks. `Ok(false)` means that was refused.

use std::{
    env,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use moult_scan::memory::{read, windows_drive, Sizing, AUTOMATIC, KEY, SLIM_START};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, ERROR_CANCELLED, HANDLE},
    System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE},
    UI::{
        Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
        WindowsAndMessaging::SW_HIDE,
    },
};

/// Turning it off deletes `hiberfil.sys` straight away.
pub fn hibernate(on: bool, window: isize) -> Result<bool, String> {
    as_admin(
        "powercfg.exe",
        if on { "/hibernate on" } else { "/hibernate off" },
        window,
    )
}

/// Makes the page file start small and grow only when needed, up to the size it
/// has now, or hands the choice back to Windows. Takes effect after a restart.
pub fn slim_page_file(slim: bool, window: isize) -> Result<bool, String> {
    let now = read();
    let value = match (slim, now.sizing) {
        (_, Sizing::Custom) => return Err("You chose this page file’s size yourself, so Moult leaves it alone.".into()),
        (true, _) => slimmed(now.page_bytes).ok_or("The page file is already small.")?,
        (false, _) => AUTOMATIC.into(),
    };
    as_admin("reg.exe", &reg_args(&value), window)
}

fn slimmed(bytes: u64) -> Option<String> {
    let most = bytes.div_ceil(1 << 20);
    (most > SLIM_START).then(|| format!(r"{}\pagefile.sys {SLIM_START} {most}", windows_drive()))
}

fn reg_args(value: &str) -> String {
    format!(r#"add "HKLM\{KEY}" /v PagingFiles /t REG_MULTI_SZ /d "{value}" /f"#)
}

/// Runs a Windows tool as administrator, out of sight, and waits for it.
fn as_admin(tool: &str, args: &str, window: isize) -> Result<bool, String> {
    let root = env::var_os("SystemRoot").ok_or("Windows’ folder wasn’t found.")?;
    let Some(process) = launch(&PathBuf::from(root).join("System32").join(tool), args, SW_HIDE, window)? else {
        return Ok(false);
    };
    let mut code = 1;
    // SAFETY: `process` keeps the handle open until the end.
    unsafe {
        WaitForSingleObject(process.0, INFINITE);
        GetExitCodeProcess(process.0, &mut code);
    }
    match code {
        0 => Ok(true),
        n => Err(format!("Windows refused the change ({tool} code {n}).")),
    }
}

pub(crate) struct Process(HANDLE);
impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: the handle is ours, and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// Starts a program as administrator. `None` if the user or Windows said no.
pub(crate) fn launch(program: &Path, args: &str, show: i32, window: isize) -> Result<Option<Process>, String> {
    let wide = |s: &std::ffi::OsStr| -> Vec<u16> { s.encode_wide().chain([0]).collect() };
    let file = wide(program.as_os_str());
    let (verb, args) = (wide("runas".as_ref()), wide(args.as_ref()));
    // SAFETY: an all-zero value is valid for this plain C struct.
    let mut run: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    run.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    run.fMask = SEE_MASK_NOCLOSEPROCESS;
    run.hwnd = window as _;
    run.lpVerb = verb.as_ptr();
    run.lpFile = file.as_ptr();
    run.lpParameters = args.as_ptr();
    run.nShow = show;
    // SAFETY: every string ends in a null and outlives the call.
    if unsafe { ShellExecuteExW(&mut run) } == 0 {
        // SAFETY: reads this thread's last error.
        return match unsafe { GetLastError() } {
            ERROR_CANCELLED => Ok(None),
            n => Err(format!("Windows couldn’t start {} (code {n}).", program.display())),
        };
    }
    Ok(Some(Process(run.hProcess)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slim_page_file_can_still_grow_to_its_old_size() {
        let d = windows_drive();
        assert_eq!(slimmed(60_000 << 20), Some(format!(r"{d}\pagefile.sys 4096 60000")));
        assert_eq!(slimmed(1 << 30), None);
        assert!(reg_args(AUTOMATIC).ends_with(r#"/t REG_MULTI_SZ /d "?:\pagefile.sys" /f"#));
    }
}
