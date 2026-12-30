//! The Moult window: what it remembers, its settings and the scan. The other
//! commands are in a module for each subject.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cleaning;
mod folders;
mod git;
mod network;
mod portable;
mod rules;
mod sync;
mod tidy;
mod update;
mod users;
mod windows;

use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};

use moult_scan::{apps, Drive, DriveScan, Event, Item, Progress, Tree};
use serde::{Deserialize, Serialize};
use tauri::{ipc::Channel, AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

#[derive(Default, Serialize, Deserialize)]
struct Settings {
    /// Folders to search for projects. `None` until the user changes them.
    roots: Option<Vec<PathBuf>>,
    /// Set to stop looking for updates when Moult starts.
    #[serde(default)]
    skip_updates: bool,
    /// Set to not connect to servers for the dashboard until asked.
    #[serde(default)]
    skip_servers: bool,
    #[serde(default)]
    rules: moult_scan::Rules,
    #[serde(default)]
    tidy: tidy::Tidy,
}

#[derive(Default)]
struct App {
    scan: Mutex<Option<Arc<Progress>>>,
    walk: Mutex<Option<Arc<DriveScan>>>,
    /// The folders on each drive read so far, by name such as `C:`. A server's
    /// disk has the name `network::place` gives it.
    trees: Mutex<HashMap<String, Arc<Tree>>>,
    /// What the last scan found, by ID.
    found: Mutex<HashMap<String, Item>>,
    /// Installed apps from the last look, by ID.
    apps: Mutex<HashMap<String, apps::App>>,
    /// Set while cleaning.
    clean: Mutex<Option<Arc<Progress>>>,
    repos: Mutex<Option<Arc<Progress>>>,
    /// The scan of a server's disk that is running.
    remote: Mutex<Option<Arc<Progress>>>,
    /// Set while Docker is stopped for compacting: closing would leave it stopped.
    hold: AtomicBool,
    /// The newer version the last look found.
    update: Mutex<Option<tauri_plugin_updater::Update>>,
    /// What the look at sign-in found, for its prompt.
    old: Mutex<tidy::Old>,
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
    if let Some(dir) = portable::folder() {
        return Ok(dir.join("settings.json"));
    }
    Ok(app
        .path()
        .app_config_dir()
        .map_err(|e| e.to_string())?
        .join("settings.json"))
}

fn settings(app: &AppHandle) -> Settings {
    settings_file(app)
        .ok()
        .and_then(|f| fs::read_to_string(f).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Changes one setting and keeps the others.
fn save(app: &AppHandle, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
    let file = settings_file(app)?;
    let mut settings = settings(app);
    change(&mut settings);
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    fs::create_dir_all(file.parent().expect("settings file has a folder"))
        .and_then(|_| fs::write(&file, text))
        .map_err(|e| format!("Couldn't save your settings: {e}"))
}

fn roots(app: &AppHandle) -> Vec<PathBuf> {
    settings(app).roots.unwrap_or_else(moult_scan::suggested_roots)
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
    save(&app, |s| s.roots = Some(roots))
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
fn scan(app: AppHandle, state: State<App>, channel: Channel<Message>) -> Result<bool, String> {
    if state.clean.lock().unwrap().is_some() {
        return Err("Wait for cleaning to finish, then scan again.".into());
    }
    let progress = Arc::new(Progress::default());
    if let Some(old) = state.scan.lock().unwrap().replace(progress.clone()) {
        old.cancel();
    }
    state.found.lock().unwrap().clear();
    let files = |n| {
        drop(channel.send(Message::Files {
            r#type: "files",
            data: n,
        }))
    };
    with_updates(&progress, Duration::from_millis(150), files, || {
        moult_scan::scan(&roots(&app), &settings(&app).rules, &progress, &|e| {
            if let Event::Item(i) = &e {
                // A cancelled scan may still be ending while a new one runs.
                if !progress.is_cancelled() {
                    state.found.lock().unwrap().insert(i.id.clone(), i.clone());
                }
            }
            let _ = channel.send(Message::Found(e));
        })
    });
    Ok(!progress.is_cancelled())
}

fn handle(window: &tauri::WebviewWindow) -> isize {
    window.hwnd().map_or(moult_clean::shell::NO_WINDOW, |h| h.0 as isize)
}

#[tauri::command]
fn cancel_scan(state: State<App>) {
    if let Some(p) = state.scan.lock().unwrap().as_ref() {
        p.cancel();
    }
    if let Some(w) = state.walk.lock().unwrap().as_ref() {
        w.progress.cancel();
    }
}

/// Runs `work`, passing on the number of files read every so often.
fn with_updates<T>(progress: &Progress, every: Duration, send: impl Fn(u64) + Send, work: impl FnOnce() -> T) -> T {
    let (done, wait) = mpsc::channel::<()>();
    std::thread::scope(|s| {
        s.spawn(move || {
            // Ends when `done` is dropped.
            while wait.recv_timeout(every) == Err(mpsc::RecvTimeoutError::Timeout) {
                send(progress.files.load(Ordering::Relaxed));
            }
        });
        let out = work();
        drop(done);
        out
    })
}

fn main() {
    let asked = |flag: &str| std::env::args().any(|a| a == flag);
    let mut builder = tauri::Builder::default();
    // The administrator's window sits beside the ordinary one.
    if !asked(users::FLAG) {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !args.iter().any(|a| a == tidy::FLAG) {
                let _ = tidy::open(app, None);
            }
        }));
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(App::default())
        .setup(move |app| {
            if asked(users::FLAG) {
                users::open(app.handle())?;
            } else if asked(tidy::FLAG) {
                tidy::look(app.handle().clone(), !asked("--now"));
            } else {
                tidy::open(app.handle(), None)?;
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                let state = w.state::<App>();
                let why = if !state.hold.load(Ordering::Relaxed) {
                    None
                } else if w.label() == users::WINDOW {
                    Some("A user is being removed, and stopping halfway would leave a mess. Close Moult when it’s finished.")
                } else {
                    Some("Docker is stopped while its disk is compacted. Close Moult when it’s finished, so it can start Docker again.")
                };
                if why.is_some() || state.clean.lock().unwrap().is_some() {
                    api.prevent_close();
                    let _ = w.emit_to(w.label(), "closing", why);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            info,
            set_roots,
            pick_folder,
            scan,
            cancel_scan,
            folders::scan_drive,
            folders::folder_map,
            folders::folder_list,
            folders::biggest_files,
            folders::sizes,
            cleaning::clean,
            cleaning::docker_remove,
            cleaning::compact_plan,
            cleaning::compact,
            cleaning::cancel_clean,
            cleaning::stop_and_close,
            cleaning::can_remove,
            cleaning::why_not,
            cleaning::remove,
            cleaning::empty_bin,
            windows::memory,
            windows::hibernate,
            windows::slim_page_file,
            windows::open_folder,
            windows::reveal,
            windows::app_folders,
            windows::uninstall,
            windows::open_apps_settings,
            windows::buy_coffee,
            git::scan_repos,
            git::fetch_repo,
            git::push_repo,
            git::open_remote,
            git::remove_repo,
            network::devices,
            network::host_key,
            network::pick_key,
            network::add_device,
            network::remove_device,
            network::check_device,
            network::open_device,
            network::scan_device,
            network::cancel_device,
            network::device_items,
            network::allow_cleaning,
            network::device_why_not,
            network::plan_device,
            network::clean_device,
            rules::rules,
            rules::set_rules,
            rules::auto_servers,
            rules::set_auto_servers,
            portable::portable,
            tidy::tidy,
            tidy::set_tidy,
            tidy::tidy_found,
            tidy::tidy_answer,
            update::auto_update,
            update::set_auto_update,
            update::check_update,
            update::install_update,
            update::open_download,
            users::pc_users,
            users::open_users,
            users::user_size,
            users::remove_users
        ])
        .run(tauri::generate_context!())
        .expect("could not start Moult");
}
