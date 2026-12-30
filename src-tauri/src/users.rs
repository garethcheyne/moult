//! Removing people who no longer use this PC. That needs an administrator, so it has a window of
//! its own, `moult.exe --users`, and the rest of Moult never runs as one.

use std::{fs, path::Path};

use moult_clean::Outcome;
use moult_scan::{
    size,
    users::{self, User},
    Progress,
};
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use tauri::{ipc::Channel, AppHandle, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::{handle, portable, App};

pub const FLAG: &str = "--users";
pub const WINDOW: &str = "users";
/// All the administrator window may ask for.
pub const COMMANDS: &[&str] = &["pc_users", "user_size", "remove_users", "stop_and_close", "note_issue"];

#[derive(Serialize)]
pub struct Report {
    computer: String,
    /// Whether this window may measure and remove.
    admin: bool,
    users: Vec<User>,
}

#[derive(Serialize)]
pub struct Held {
    bytes: u64,
    /// What is in each place that can hold someone's own files, `Other folders` last.
    personal: Vec<(String, u64)>,
    unreadable: u64,
}

#[derive(Deserialize)]
pub struct Pick {
    sid: String,
    account: bool,
    bytes: u64,
}

fn allowed(window: &WebviewWindow) -> bool {
    window.label() == WINDOW && users::elevated()
}

#[tauri::command(async)]
pub fn pc_users(window: WebviewWindow) -> Result<Report, String> {
    Ok(Report {
        computer: users::computer(),
        admin: allowed(&window),
        users: users::users()?,
    })
}

/// Windows asks for an administrator. Returns whether it was allowed.
#[tauri::command(async)]
pub fn open_users(window: WebviewWindow) -> Result<bool, String> {
    moult_clean::users::open_as_admin(FLAG, handle(&window))
}

/// Measures one user's folder.
#[tauri::command(async)]
pub fn user_size(window: WebviewWindow, sid: String) -> Result<Held, String> {
    if !allowed(&window) {
        return Err("Moult isn’t running as administrator.".into());
    }
    let user = users::users()?
        .into_iter()
        .find(|u| u.sid == sid)
        .ok_or("Windows no longer lists them.")?;
    held(&user.folder).map_err(|e| format!("Windows didn’t open their folder: {e}"))
}

fn held(folder: &Path) -> std::io::Result<Held> {
    const OWN: &[&str] = &["Desktop", "Documents", "Downloads", "Pictures", "Videos", "Music"];
    let mut out = Held {
        bytes: 0,
        personal: Vec::new(),
        unreadable: 0,
    };
    let mut other = 0;
    for e in fs::read_dir(folder)? {
        let Some((name, meta)) = e.ok().and_then(|e| Some((e.file_name(), e.metadata().ok()?))) else {
            out.unreadable += 1;
            continue;
        };
        if meta.is_symlink() {
            continue;
        }
        let s = if meta.is_dir() {
            size::dir(&folder.join(&name), &Progress::default())
        } else {
            size::file(&meta)
        };
        out.bytes += s.bytes;
        out.unreadable += s.unreadable;
        let name = name.to_string_lossy().into_owned();
        let lower = name.to_lowercase();
        // OneDrive at work is called `OneDrive - Company`, and often holds Desktop and Documents.
        if OWN.iter().any(|o| o.eq_ignore_ascii_case(&name)) || lower.starts_with("onedrive") {
            out.personal.push((name, s.bytes));
        } else if lower != "appdata" && !lower.starts_with("ntuser.") {
            other += s.bytes;
        }
    }
    out.personal.sort_by_key(|(_, b)| std::cmp::Reverse(*b));
    out.personal.push(("Other folders".into(), other));
    out.personal.retain(|(_, b)| *b > 0);
    Ok(out)
}

/// Removes them one after another. The user has typed this PC's name.
#[tauri::command(async)]
pub fn remove_users(
    window: WebviewWindow,
    state: State<App>,
    typed: String,
    list: Vec<Pick>,
    channel: Channel<Outcome>,
) -> Result<(), String> {
    if !allowed(&window) {
        return Err("Moult isn’t running as administrator.".into());
    }
    if !typed.trim().eq_ignore_ascii_case(&users::computer()) {
        return Err("That isn’t this PC’s name.".into());
    }
    // Closing halfway would leave a user half removed.
    if state.hold.swap(true, Ordering::Relaxed) {
        return Err("Moult is already removing someone.".into());
    }
    for p in list {
        let done = moult_clean::users::remove(&p.sid, p.account, p.bytes);
        crate::issues::outcome(&done);
        let _ = channel.send(done);
    }
    state.hold.store(false, Ordering::Relaxed);
    Ok(())
}

pub fn open(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    // A window with different rights can't share the main one's folder.
    let data = match portable::folder() {
        Some(dir) => dir.join("window-admin"),
        None => app.path().app_local_data_dir()?.join("admin"),
    };
    let window = crate::tidy::or_beside(&data, |data| {
        WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::default())
            .initialization_script("window.moultPage = 'users'")
            .title("Moult: user profiles, as administrator")
            .inner_size(980.0, 720.0)
            .min_inner_size(640.0, 480.0)
            .data_directory(data)
            .build()
    })?;
    crate::text::fit(app, &window);
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn files_outside_the_usual_folders_are_named() {
        let t = tempfile::tempdir().unwrap();
        for f in [
            "OneDrive - Corp/Documents/a",
            "Documents/b",
            "source/c",
            "AppData/d",
            "NTUSER.DAT",
        ] {
            let p = t.path().join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "12345").unwrap();
        }
        let h = held(t.path()).unwrap();
        let names: Vec<_> = h.personal.iter().map(|(n, b)| (n.as_str(), *b)).collect();
        assert_eq!((h.bytes, names.len()), (25, 3));
        for n in ["OneDrive - Corp", "Documents", "Other folders"] {
            assert!(names.contains(&(n, 5)), "{names:?}");
        }
    }
}
