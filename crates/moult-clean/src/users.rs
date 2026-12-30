//! Removes people who no longer use this PC. Windows does it, through the call its own
//! User Profiles window uses, so its records go with the folder. Deleting the folder by
//! hand leaves those behind, and the next sign-in gets a temporary profile.

use std::{
    env, fs,
    path::Path,
    ptr::null,
    thread::sleep,
    time::{Duration, Instant},
};

use moult_scan::users::{elevated, listed, users, Account, User};
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION},
    NetworkManagement::NetManagement::NetUserDel,
    UI::{Shell::DeleteProfileW, WindowsAndMessaging::SW_SHOWNORMAL},
};

use crate::{holders::holders, memory::launch, running, Outcome, Status, Tally, PICKED};

const SETTLE: Duration = Duration::from_secs(15);

/// Starts another Moult as administrator, which only does this. `Ok(false)` if that was refused.
pub fn open_as_admin(flag: &str, window: isize) -> Result<bool, String> {
    let exe = env::current_exe().map_err(|e| format!("Moult couldn’t find itself: {e}"))?;
    Ok(launch(&exe, flag, SW_SHOWNORMAL, window)?.is_some())
}

/// Removes one user's files and settings, then their local account if asked. `bytes` is what
/// their folder held. Everything about them is looked up again first.
pub fn remove(sid: &str, account: bool, bytes: u64) -> Outcome {
    let (status, reason) = match try_remove(sid, account) {
        Ok(None) => (Status::Cleaned, None),
        Ok(Some(left)) => (Status::Partly, Some(left)),
        Err(why) => (Status::Skipped, Some(why)),
    };
    Outcome {
        id: sid.into(),
        status,
        freed: if status == Status::Skipped { 0 } else { bytes },
        reason,
    }
}

/// `Ok` says what was left behind, if anything. `Err` means nothing was removed.
fn try_remove(sid: &str, account: bool) -> Result<Option<String>, String> {
    if !elevated() {
        return Err("Moult isn’t running as administrator.".into());
    }
    let find = || -> Result<User, String> {
        users()?
            .into_iter()
            .find(|u| u.sid == sid)
            .ok_or_else(|| "Windows no longer lists them.".into())
    };
    let user = find()?;
    if let Some(why) = user.locked {
        return Err(why);
    }
    if account && user.account == Account::Local {
        if let Some(why) = user.keep_account {
            return Err(format!("{why}. Remove only their files instead."));
        }
    }
    unused(&user.folder)?;

    let wide: Vec<u16> = sid.encode_utf16().chain([0]).collect();
    // SAFETY: the ID ends in a null. Windows finds the folder itself, from its own record.
    let done = unsafe { DeleteProfileW(wide.as_ptr(), null(), null()) } != 0;
    // SAFETY: reads this thread's last error.
    let code = unsafe { GetLastError() };
    if listed(sid) {
        return Err(format!(
            "Windows wouldn’t remove them (code {}). Restart the PC and try again.",
            if done { 0 } else { code }
        ));
    }
    // Windows has let go of the user by now, so whatever it missed is an ordinary folder.
    if user.folder.exists() {
        let rest = Tally::default();
        let whole = crate::remove(&user.folder, PICKED, &rest).is_ok() && rest.result().0 == Status::Cleaned;
        if !whole {
            return Ok(Some(format!(
                "Windows removed the user, but some files are still in {}{}",
                user.folder.parent().unwrap_or(&user.folder).display(),
                if account && user.account == Account::Local {
                    ". Their account is still there"
                } else {
                    ""
                },
            )));
        }
    }
    if account && user.account == Account::Local {
        let name: Vec<u16> = user.name.encode_utf16().chain([0]).collect();
        // SAFETY: the name ends in a null.
        let code = unsafe { NetUserDel(null(), name.as_ptr()) };
        if code != 0 {
            return Ok(Some(format!(
                "Their files are gone, but Windows kept the account (code {code})."
            )));
        }
    }
    Ok(None)
}

/// Who to blame, and what to do about it.
fn in_use_by(folder: &Path) -> String {
    let Some(held) = holders(folder) else {
        return "Something has their folder open. Restart the PC and try again.".into();
    };
    let what = match held.path.strip_prefix(folder) {
        Ok(p) if !p.as_os_str().is_empty() => p.display().to_string(),
        _ => "their folder".into(),
    };
    if held.by.is_empty() {
        return format!("Something has {what} open. Restart the PC and try again.");
    }
    let has = if held.by.len() == 1 { "has" } else { "have" };
    format!(
        "{} {has} {what} open. Close it, or restart the PC, and try again.",
        held.by.join(" and ")
    )
}

/// Windows refuses to rename a folder while a file in it is open. Without this look, it would
/// delete half of it before finding out.
fn unused(folder: &Path) -> Result<(), String> {
    if !folder.exists() {
        return Ok(());
    }
    if let Some(busy) = running(folder) {
        let what = busy.strip_prefix(folder).unwrap_or(&busy).display();
        return Err(format!(
            "{what} in their folder is running. Close it, or restart the PC, and try again."
        ));
    }
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    let aside = folder.with_file_name(format!("{PICKED}{}-{name}", std::process::id()));
    // Windows can take a while to let go of someone who has just signed out.
    let end = Instant::now() + SETTLE;
    while let Err(e) = fs::rename(folder, &aside) {
        let in_use = [ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION].map(|n| Some(n as i32));
        if !in_use.contains(&e.raw_os_error()) {
            return Err(format!("Windows wouldn’t open their folder: {e}"));
        }
        if Instant::now() > end {
            return Err(in_use_by(folder));
        }
        sleep(Duration::from_secs(1));
    }
    // A virus scanner can hold it for a moment.
    for _ in 0..50 {
        if fs::rename(&aside, folder).is_ok() {
            return Ok(());
        }
        sleep(Duration::from_millis(100));
    }
    Err(format!(
        "Their folder is now called {}. Rename it back to {name}.",
        aside.display()
    ))
}
