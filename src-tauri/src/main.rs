//! The Moult window. Read-only: no command here changes anything outside
//! Moult's own settings file.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    fs,
    path::PathBuf,
    sync::{atomic::Ordering, mpsc, Arc, Mutex},
    time::Duration,
};

use moult_scan::{Drive, Event, Progress};
use serde::{Deserialize, Serialize};
use tauri::{ipc::Channel, AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

#[derive(Default, Serialize, Deserialize)]
struct Settings {
    /// Folders to search for projects. `None` until the user changes them.
    roots: Option<Vec<PathBuf>>,
}

#[derive(Default)]
struct App {
    scan: Mutex<Option<Arc<Progress>>>,
}

#[derive(Serialize)]
struct Info {
    drives: Vec<Drive>,
    roots: Vec<PathBuf>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Message {
    Found(Event),
    Files { r#type: &'static str, data: u64 },
}

fn settings_file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_config_dir()
        .map_err(|e| e.to_string())?
        .join("settings.json"))
}

fn roots(app: &AppHandle) -> Vec<PathBuf> {
    settings_file(app)
        .ok()
        .and_then(|f| fs::read_to_string(f).ok())
        .and_then(|s| serde_json::from_str::<Settings>(&s).ok())
        .and_then(|s| s.roots)
        .unwrap_or_else(moult_scan::suggested_roots)
}

#[tauri::command(async)]
fn info(app: AppHandle) -> Info {
    Info {
        drives: moult_scan::drives(),
        roots: roots(&app),
    }
}

#[tauri::command(async)]
fn set_roots(app: AppHandle, roots: Vec<PathBuf>) -> Result<(), String> {
    let file = settings_file(&app)?;
    let text = serde_json::to_string_pretty(&Settings { roots: Some(roots) }).map_err(|e| e.to_string())?;
    fs::create_dir_all(file.parent().expect("settings file has a folder"))
        .and_then(|_| fs::write(&file, text))
        .map_err(|e| format!("Couldn't save your folders: {e}"))
}

#[tauri::command(async)]
fn pick_folder(app: AppHandle) -> Option<PathBuf> {
    app.dialog()
        .file()
        .set_title("Choose a folder with projects")
        .blocking_pick_folder()?
        .into_path()
        .ok()
}

/// Runs until the scan ends. Starting another scan cancels this one.
/// Returns whether it finished.
#[tauri::command(async)]
fn scan(app: AppHandle, state: State<App>, channel: Channel<Message>) -> bool {
    let progress = Arc::new(Progress::default());
    if let Some(old) = state.scan.lock().unwrap().replace(progress.clone()) {
        old.cancel();
    }
    let (done, wait) = mpsc::channel::<()>();
    let (files, updates) = (&progress.files, &channel);
    std::thread::scope(|s| {
        s.spawn(move || {
            // Ends when `done` is dropped.
            while wait.recv_timeout(Duration::from_millis(150)) == Err(mpsc::RecvTimeoutError::Timeout) {
                let _ = updates.send(Message::Files {
                    r#type: "files",
                    data: files.load(Ordering::Relaxed),
                });
            }
        });
        moult_scan::scan(&roots(&app), &progress, &|e| {
            let _ = channel.send(Message::Found(e));
        });
        drop(done);
    });
    !progress.is_cancelled()
}

#[tauri::command]
fn cancel_scan(state: State<App>) {
    if let Some(p) = state.scan.lock().unwrap().as_ref() {
        p.cancel();
    }
}

/// Shows a file or folder in Explorer, without opening it.
#[tauri::command(async)]
fn reveal(path: PathBuf) -> Result<(), String> {
    if !path.is_absolute() || !path.exists() {
        return Err("That folder is no longer there.".into());
    }
    tauri_plugin_opener::reveal_item_in_dir(path).map_err(|e| e.to_string())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(App::default())
        .invoke_handler(tauri::generate_handler![
            info,
            set_roots,
            pick_folder,
            scan,
            cancel_scan,
            reveal
        ])
        .run(tauri::generate_context!())
        .expect("could not start Moult");
}
