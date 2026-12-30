//! Windows' own files and settings, installed apps, and Explorer.

use std::path::PathBuf;

use moult_scan::{
    apps::{self, Owned},
    memory::Memory,
};
use serde::Serialize;
use tauri::State;

use crate::{handle, App};

#[tauri::command(async)]
pub fn memory() -> Memory {
    moult_scan::memory::read()
}

/// Windows asks for an administrator. Returns whether it was allowed.
#[tauri::command(async)]
pub fn hibernate(window: tauri::WebviewWindow, on: bool) -> Result<bool, String> {
    moult_clean::memory::hibernate(on, handle(&window))
}

/// Windows asks for an administrator. Returns whether it was allowed.
#[tauri::command(async)]
pub fn slim_page_file(window: tauri::WebviewWindow, slim: bool) -> Result<bool, String> {
    moult_clean::memory::slim_page_file(slim, handle(&window))
}

/// Opens a folder in Explorer. Never a file, which could run it.
#[tauri::command(async)]
pub fn open_folder(path: PathBuf) -> Result<(), String> {
    if !path.is_absolute() || !path.is_dir() {
        return Err("That folder is no longer there.".into());
    }
    tauri_plugin_opener::open_path(path, None::<&str>).map_err(|e| e.to_string())
}

/// Shows a file or folder in Explorer, without opening it.
#[tauri::command(async)]
pub fn reveal(path: PathBuf) -> Result<(), String> {
    if !path.is_absolute() || !path.exists() {
        return Err("That folder is no longer there.".into());
    }
    tauri_plugin_opener::reveal_item_in_dir(path).map_err(|e| e.to_string())
}

/// Which folders belong to which app.
#[tauri::command(async)]
pub fn app_folders(state: State<App>) -> Vec<Owned> {
    let list = apps::installed();
    let owned = apps::owned(&list);
    *state.apps.lock().unwrap() = list.into_iter().map(|a| (a.id.clone(), a)).collect();
    owned
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Opened {
    Uninstaller,
    Settings,
    Refused,
}

/// Opens an app's own uninstaller, or Windows Settings if it has none.
#[tauri::command(async)]
pub fn uninstall(window: tauri::WebviewWindow, state: State<App>, id: String) -> Result<Opened, String> {
    let app = state
        .apps
        .lock()
        .unwrap()
        .get(&id)
        .cloned()
        .ok_or("Scan again, then try once more.")?;
    match app.uninstall {
        Some(command) => {
            let owner = handle(&window);
            let opened = moult_clean::shell::uninstall(&command, owner)?;
            Ok(if opened { Opened::Uninstaller } else { Opened::Refused })
        }
        None => open_apps_settings().map(|()| Opened::Settings),
    }
}

/// Opens the list of installed apps in Windows Settings.
#[tauri::command(async)]
pub fn open_apps_settings() -> Result<(), String> {
    tauri_plugin_opener::open_url("ms-settings:appsfeatures", None::<&str>).map_err(|e| e.to_string())
}

/// Opens the author's Buy Me a Coffee page. The interface can't choose the address.
#[tauri::command(async)]
pub fn buy_coffee() -> Result<(), String> {
    tauri_plugin_opener::open_url("https://buymeacoffee.com/acejvszkeo", None::<&str>).map_err(|e| e.to_string())
}
