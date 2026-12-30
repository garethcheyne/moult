//! Repositories: comparing, pushing and removing them.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use moult_clean::Outcome;
use moult_scan::{
    repos::{self, Repo, State as Sync},
    Progress,
};
use tauri::{ipc::Channel, AppHandle, State};

use crate::{cleaning::take, roots, sync, App};

/// Compares every repository in the project folders with its remote. Starting
/// again cancels this one. Returns whether it finished.
#[tauri::command(async)]
pub fn scan_repos(app: AppHandle, state: State<App>, channel: Channel<Repo>) -> bool {
    let progress = Arc::new(Progress::default());
    if let Some(old) = state.repos.lock().unwrap().replace(progress.clone()) {
        old.cancel();
    }
    repos::scan(&roots(&app), &progress, &|r| {
        if !progress.is_cancelled() {
            let _ = channel.send(r);
        }
    });
    !progress.is_cancelled()
}

/// Updates Git's record of the remote, then compares again.
#[tauri::command(async)]
pub fn fetch_repo(path: PathBuf) -> Result<Repo, String> {
    trusted(&path)?;
    sync::fetch(&path)?;
    Ok(repos::check(&path))
}

/// Pushes the branches the user confirmed, then compares again.
#[tauri::command(async)]
pub fn push_repo(path: PathBuf, branches: Vec<String>) -> Result<Repo, String> {
    trusted(&path)?;
    let now = repos::check(&path);
    for p in now.push.iter().filter(|p| branches.contains(&p.branch)) {
        sync::push(&path, p)?;
    }
    Ok(repos::check(&path))
}

/// Git would run whatever the repository's own settings name.
fn trusted(path: &Path) -> Result<(), String> {
    if repos::own_programs(path) {
        return Err("Its own settings can run a program, so use a terminal if you trust it.".into());
    }
    Ok(())
}

#[tauri::command(async)]
pub fn open_remote(path: PathBuf) -> Result<(), String> {
    let page = repos::web_page(&path).ok_or("Its remote has no web page.")?;
    tauri_plugin_opener::open_url(page, None::<&str>).map_err(|e| e.to_string())
}

/// Removes a repository after asking its remote once more. `seen` holds every ignored
/// file the user was told is only here: any other stops it.
#[tauri::command(async)]
pub fn remove_repo(
    window: tauri::WebviewWindow,
    state: State<App>,
    path: PathBuf,
    for_good: bool,
    seen: Vec<String>,
) -> Result<Outcome, String> {
    let now = repos::check(&path);
    let safe = now.state == Sync::Synced || (now.state == Sync::Extras && now.local == seen);
    if !safe {
        return Err(format!("It changed since it was compared: {}", now.reasons.join(", ")));
    }
    if let Some(other) = repos::holds_others(&path).first() {
        return Err(format!("{other}."));
    }
    take(&window, &state, path, for_good)
}
