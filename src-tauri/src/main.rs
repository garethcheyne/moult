//! The Moult window: what it remembers, its settings and the scan. The other
//! commands are in a module for each subject.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cleaning;
mod folders;
mod git;
mod issues;
mod network;
mod portable;
mod rules;
mod sync;
mod text;
mod tidy;
mod update;
mod users;
mod watch;
mod windows;

use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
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
    text: text::TextSize,
    /// Whether problems are written down.
    #[serde(default)]
    problems: bool,
    #[serde(default)]
    rules: moult_scan::Rules,
    #[serde(default)]
    tidy: tidy::Tidy,
    #[serde(default)]
    watch: watch::Watch,
    /// When the watcher last looked at or said something.
    #[serde(default)]
    said: watch::Times,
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
    /// Set once the user chose to stop and close.
    closing: AtomicBool,
    repos: Mutex<Option<Arc<Progress>>>,
    /// The scan of a server's disk that is running.
    remote: Mutex<Option<Arc<Progress>>>,
    /// Set while Docker is stopped for compacting: closing would leave it stopped.
    hold: AtomicBool,
    /// The newer version the last look found.
    update: Mutex<Option<tauri_plugin_updater::Update>>,
    /// What the prompt has to say.
    notes: Mutex<Vec<watch::Note>>,
    watch: watch::Live,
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

/// Only for what does no harm when the file is damaged. Anything that cleans uses `load`:
/// the rules someone turned off are in there.
fn settings(app: &AppHandle) -> Settings {
    load(app).unwrap_or_default()
}

fn load(app: &AppHandle) -> Result<Settings, String> {
    read(&settings_file(app)?)
}
fn read(file: &Path) -> Result<Settings, String> {
    let damaged = |_| {
        format!(
            "Your settings file is damaged, so Moult left it alone and won’t clean anything. Fix or delete {}",
            file.display()
        )
    };
    match fs::read_to_string(file) {
        Ok(s) => serde_json::from_str(&s).map_err(damaged),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(format!("Couldn’t read your settings: {e}")),
    }
}

/// Changes one setting and keeps the others.
fn save(app: &AppHandle, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
    write(&settings_file(app)?, change)
}
/// One change at a time, and into a new file first, so a full disk or a power cut can't lose the rest.
fn write(file: &Path, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap();
    let mut settings = read(file)?;
    change(&mut settings);
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    let part = file.with_extension("json.new");
    fs::create_dir_all(file.parent().expect("settings file has a folder"))
        .and_then(|_| {
            let mut f = fs::File::create(&part)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()
        })
        .and_then(|_| fs::rename(&part, file))
        .map_err(|e| format!("Couldn’t save your settings: {e}"))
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
    let settings = load(&app)?;
    let roots = settings.roots.unwrap_or_else(moult_scan::suggested_roots);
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
        moult_scan::scan(&roots, &settings.rules, &progress, &|e| {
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
            if !args.iter().any(|a| a == tidy::FLAG || a == watch::FLAG) {
                tidy::show(app, None);
            }
        }));
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(App::default())
        .setup(move |app| {
            issues::start(app.handle());
            if asked(users::FLAG) {
                users::open(app.handle())?;
            } else if asked(tidy::FLAG) {
                tidy::look(app.handle().clone(), !asked("--now"));
            } else {
                let watching = settings(app.handle()).watch.on && portable::folder().is_none();
                if watching {
                    watch::start(app.handle())?;
                }
                if !asked(watch::FLAG) {
                    tidy::open(app.handle(), None)?;
                } else if !watching {
                    // Windows still starts it, though the settings are gone or damaged.
                    let app = app.handle().clone();
                    std::thread::spawn(move || app.exit(0));
                }
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            if matches!(e, tauri::WindowEvent::Destroyed) && w.label() == "main" {
                watch::rest(w.app_handle());
            }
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
        .invoke_handler(|call| {
            // Everything else in this window would run as administrator too.
            let window = call.message.webview_ref().label().to_string();
            if window == users::WINDOW && !users::COMMANDS.contains(&call.message.command()) {
                call.resolver.reject("Not in this window.");
                return true;
            }
            handle_call(call)
        })
        .build(tauri::generate_context!())
        .expect("could not start Moult")
        .run(|app, e| {
            // The last window closed. With the icon there, Moult stays. Quit gives a code.
            if let tauri::RunEvent::ExitRequested { code: None, api, .. } = e {
                if watch::running(app) && !app.state::<App>().watch.quit.load(Ordering::Relaxed) {
                    api.prevent_exit();
                }
            }
        });
}

fn handle_call(call: tauri::ipc::Invoke) -> bool {
    let known: fn(tauri::ipc::Invoke) -> bool = tauri::generate_handler![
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
        text::text_size,
        text::set_text_size,
        issues::problems,
        issues::set_problems,
        issues::note_issue,
        issues::clear_problems,
        issues::save_problems,
        tidy::tidy,
        tidy::set_tidy,
        tidy::prompt_answer,
        watch::watch,
        watch::set_watch,
        watch::prompt_notes,
        update::auto_update,
        update::set_auto_update,
        update::check_update,
        update::install_update,
        update::open_download,
        users::pc_users,
        users::open_users,
        users::user_size,
        users::remove_users
    ];
    known(call)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_settings_file_is_never_replaced() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("new").join("settings.json");
        write(&file, |s| s.rules.off = vec!["cache/npm".into()]).unwrap();
        std::thread::scope(|s| {
            for i in 0..8 {
                let file = &file;
                s.spawn(move || write(file, |s| s.rules.off.push(format!("cache/{i}"))).unwrap());
            }
        });
        assert_eq!(read(&file).unwrap().rules.off.len(), 9, "no change is lost");
        fs::write(&file, "{\"rules\": {\"off\"").unwrap();
        assert!(read(&file).is_err());
        assert!(write(&file, |s| s.skip_updates = true).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "{\"rules\": {\"off\"");
    }

    #[test]
    fn nothing_starts_while_something_is_removed_or_moult_closes() {
        let app = App::default();
        let first = cleaning::Only::new(&app).unwrap();
        assert!(cleaning::Only::new(&app).is_err());
        assert!(app.clean.lock().unwrap().is_some(), "so closing asks first");
        drop(first);
        assert!(app.clean.lock().unwrap().is_none());
        app.closing.store(true, Ordering::Relaxed);
        assert!(cleaning::Only::new(&app).is_err());
    }
}
