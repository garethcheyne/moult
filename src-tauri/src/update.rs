//! Finds a newer Moult and installs it. The plugin only accepts a file signed with
//! the key whose public half is in `tauri.conf.json`, for the version it was signed as.

use std::time::Duration;

use serde::Serialize;
use tauri::{ipc::Channel, AppHandle, State};
use tauri_plugin_updater::UpdaterExt;

use crate::{cleaning::Only, portable, save, settings, App};

#[derive(Serialize)]
pub struct News {
    version: String,
    notes: String,
}

/// Whether Moult looks for updates when it starts.
#[tauri::command(async)]
pub fn auto_update(app: AppHandle) -> bool {
    !settings(&app).skip_updates
}

#[tauri::command(async)]
pub fn set_auto_update(app: AppHandle, on: bool) -> Result<(), String> {
    save(&app, |s| s.skip_updates = !on)
}

/// Asks for the newest version. `None` when this is it.
#[tauri::command]
pub async fn check_update(app: AppHandle, state: State<'_, App>) -> Result<Option<News>, String> {
    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let found = updater
        .check()
        .await
        .map_err(|e| format!("Couldn’t look for updates: {e}"))?;
    let news = found.as_ref().map(|u| News {
        version: u.version.clone(),
        notes: u.body.clone().unwrap_or_default(),
    });
    *state.update.lock().unwrap() = found;
    Ok(news)
}

/// Downloads the update `check_update` found, then closes Moult and installs it.
/// Only returns if that failed. Sends how much is downloaded, from 0 to 1.
#[tauri::command]
pub async fn install_update(state: State<'_, App>, channel: Channel<f64>) -> Result<(), String> {
    if portable::folder().is_some() {
        return Err("Download the new portable copy instead.".into());
    }
    // Held to the end, so nothing is half deleted when Moult closes.
    let only = Only::new(&state).map_err(|_| "Wait for cleaning to finish, then update.")?;
    let mut update = state
        .update
        .lock()
        .unwrap()
        .clone()
        .ok_or("Look for updates again first.")?;
    update.timeout = Some(Duration::from_secs(15 * 60));
    let mut done = 0;
    let progress = |n: usize, total: Option<u64>| {
        done += n;
        if let Some(total) = total.filter(|t| *t > 0) {
            let _ = channel.send(done as f64 / total as f64);
        }
    };
    let mut download = std::pin::pin!(update.download(progress, || {}));
    // Looks up now and then, so stopping doesn't have to wait for a slow download.
    let stopped = || Err("You stopped the update.".to_string());
    let file = loop {
        let wait = tokio::time::timeout(Duration::from_millis(200), download.as_mut()).await;
        if only.cancelled() {
            return stopped();
        }
        if let Ok(done) = wait {
            break done.map_err(|e| format!("The download didn’t work: {e}"))?;
        }
    };
    update
        .install(file)
        .map_err(|e| format!("Couldn’t start the installer: {e}"))
}

/// Opens the newest release in the browser, for the portable copy. The interface can't choose the address.
#[tauri::command(async)]
pub fn open_download() -> Result<(), String> {
    tauri_plugin_opener::open_url("https://github.com/garethcheyne/moult/releases/latest", None::<&str>)
        .map_err(|e| format!("Couldn’t open your browser: {e}"))
}
