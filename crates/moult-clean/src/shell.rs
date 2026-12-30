//! The Recycle Bin, through Windows itself.

use std::{
    env,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr,
};

use windows_sys::Win32::UI::{
    Shell::{
        SHEmptyRecycleBinW, SHFileOperationW, ShellExecuteW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_WANTNUKEWARNING,
        FO_DELETE, SHFILEOPSTRUCTW,
    },
    WindowsAndMessaging::SW_SHOWNORMAL,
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

/// Opens an app's own uninstaller, given the command Windows has on record.
/// Windows asks for permission if it needs it. `Ok(false)` if that was refused.
pub fn uninstall(command: &str, window: isize) -> Result<bool, String> {
    let (program, args) = split(command).ok_or("Its uninstaller is missing. Try Windows Settings instead.")?;
    let wide = |s: &std::ffi::OsStr| -> Vec<u16> { s.encode_wide().chain([0]).collect() };
    let folder = program.parent().map(|p| wide(p.as_os_str()));
    let (file, args) = (wide(program.as_os_str()), wide(args.as_ref()));
    // SAFETY: every string ends in a null and outlives the call.
    let code = unsafe {
        ShellExecuteW(
            window as _,
            ptr::null(),
            file.as_ptr(),
            args.as_ptr(),
            folder.as_ref().map_or(ptr::null(), |f| f.as_ptr()),
            SW_SHOWNORMAL,
        )
    } as isize;
    match code {
        33.. => Ok(true),
        5 => Ok(false), // permission refused
        n => Err(format!("Windows couldn’t open its uninstaller (code {n}).")),
    }
}

/// Splits a recorded command into a program that exists and its arguments.
fn split(command: &str) -> Option<(PathBuf, String)> {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        let (program, args) = rest.split_once('"')?;
        return found(program).map(|p| (p, args.trim().into()));
    }
    // Without quotes, a path with spaces has no clear end: take the first that is a file.
    let ends = command.match_indices(' ').map(|(i, _)| i).chain([command.len()]);
    ends.filter_map(|i| Some((found(&command[..i])?, command[i..].trim())))
        .next()
        .map(|(p, args)| {
            // Windows Installer records "/I", which offers to repair; "/X" removes.
            let msi = p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("msiexec.exe"));
            let args = if msi { args.replacen("/I", "/X", 1) } else { args.into() };
            (p, args)
        })
}

fn found(program: &str) -> Option<PathBuf> {
    let p = Path::new(program);
    if p.file_stem().is_some_and(|n| n.eq_ignore_ascii_case("msiexec")) {
        return Some(PathBuf::from(env::var_os("SystemRoot")?).join(r"System32\msiexec.exe"));
    }
    (p.is_absolute() && p.is_file()).then(|| p.into())
}

/// Used where no window is available.
pub const NO_WINDOW: isize = 0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_command_is_run_with_its_arguments() {
        let t = tempfile::tempdir().unwrap();
        let mark = t.path().join("ran");
        let cmd = PathBuf::from(env::var_os("SystemRoot").unwrap()).join(r"System32\cmd.exe");
        assert_eq!(
            uninstall(
                &format!("\"{}\" /c echo 1> \"{}\"", cmd.display(), mark.display()),
                NO_WINDOW
            ),
            Ok(true)
        );
        for _ in 0..100 {
            if mark.exists() {
                return std::thread::sleep(std::time::Duration::from_millis(200));
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("the command did not run");
    }

    #[test]
    fn uninstall_commands_are_split_safely() {
        let t = tempfile::tempdir().unwrap();
        let exe = t.path().join("my app un.exe");
        std::fs::write(&exe, "").unwrap();
        let path = exe.to_str().unwrap();
        assert_eq!(
            split(&format!("\"{path}\" /allusers")),
            Some((exe.clone(), "/allusers".into()))
        );
        assert_eq!(split(&format!("{path} /S /x=1")), Some((exe.clone(), "/S /x=1".into())));
        assert_eq!(split(path), Some((exe.clone(), String::new())));
        let (p, args) = split("MsiExec.exe /I{AC76BA86}").unwrap();
        assert!(p.is_absolute() && p.is_file());
        assert_eq!(args, "/X{AC76BA86}");
        assert_eq!(split("relative.exe /S"), None);
        assert_eq!(split(r#""C:\gone\un.exe" /S"#), None);
    }
}
