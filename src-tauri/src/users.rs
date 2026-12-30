//! Removing people who no longer use this PC. That needs an administrator, so it has a window of
//! its own, `moult.exe --users`, and the rest of Moult never runs as one.

use std::path::PathBuf;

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
    /// What is in the folders people keep their own files in.
    personal: Vec<(&'static str, u64)>,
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
    let at = |p: PathBuf| {
        if p.is_dir() {
            size::dir(&p, &Progress::default())
        } else {
            size::Size::default()
        }
    };
    let all = at(user.folder.clone());
    Ok(Held {
        bytes: all.bytes,
        personal: ["Desktop", "Documents", "Downloads", "Pictures", "Videos", "Music"]
            .into_iter()
            .map(|n| (n, at(user.folder.join(n)).bytes))
            .filter(|(_, b)| *b > 0)
            .collect(),
        unreadable: all.unreadable,
    })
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
        let _ = channel.send(moult_clean::users::remove(&p.sid, p.account, p.bytes));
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
    WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::default())
        .initialization_script("window.moultPage = 'users'")
        .title("Moult: user profiles, as administrator")
        .inner_size(980.0, 720.0)
        .min_inner_size(640.0, 480.0)
        .data_directory(data)
        .build()?;
    Ok(())
}
