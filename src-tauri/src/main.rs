//! The Moult window. Cleaning takes the IDs of items from the last scan. `remove`
//! takes a path the user picked, and moult-clean's guard decides if it may go.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod network;
mod sync;

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};

use moult_clean::{
    docker::{Compacted, Plan, Step},
    Outcome, Status,
};
use moult_scan::{
    apps::{self, Owned},
    memory::Memory,
    repos::{self, Repo, State as Sync},
    Area, Drive, DriveScan, Entry, Event, Item, Progress, Tree,
};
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
        moult_scan::scan(&roots(&app), &progress, &|e| {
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

/// Deletes the named items, reporting each one as it ends.
#[tauri::command(async)]
fn clean(state: State<App>, ids: HashSet<String>, channel: Channel<Outcome>) -> Result<(), String> {
    let progress = Arc::new(Progress::default());
    {
        let mut running = state.clean.lock().unwrap();
        if running.is_some() {
            return Err("Moult is already cleaning.".into());
        }
        *running = Some(progress.clone());
    }
    let items: Vec<Item> = {
        let found = state.found.lock().unwrap();
        ids.iter().filter_map(|id| found.get(id).cloned()).collect()
    };
    moult_clean::clean(&items, &progress, &|o| {
        let _ = channel.send(o);
    });
    *state.clean.lock().unwrap() = None;
    Ok(())
}

/// Removes one Docker item the user confirmed, such as an unused volume.
#[tauri::command(async)]
fn docker_remove(state: State<App>, id: String) -> Result<Outcome, String> {
    let _only = Only::new(&state)?;
    let item = state.found.lock().unwrap().get(&id).cloned();
    let item = item
        .filter(|i| i.area == Area::Docker)
        .ok_or("Scan again, then try once more.")?;
    let done = moult_clean::docker::remove(&item);
    if done.status == Status::Cleaned {
        state.found.lock().unwrap().remove(&id);
    }
    Ok(done)
}

/// Marks Moult as cleaning until dropped, so nothing else starts.
struct Only<'a>(&'a App);
impl<'a> Only<'a> {
    fn new(app: &'a App) -> Result<Self, String> {
        let mut running = app.clean.lock().unwrap();
        if running.is_some() {
            return Err("Moult is already cleaning.".into());
        }
        *running = Some(Arc::default());
        Ok(Self(app))
    }
}
impl Drop for Only<'_> {
    fn drop(&mut self) {
        self.0.hold.store(false, Ordering::Relaxed);
        *self.0.clean.lock().unwrap() = None;
    }
}

/// What would stop while Docker's disk is compacted.
#[tauri::command(async)]
fn compact_plan() -> Result<Plan, String> {
    moult_clean::docker::plan()
}

/// Stops Docker, compacts its disk and starts it again. `agreed` holds the other
/// Linux systems the user was told would stop.
#[tauri::command(async)]
fn compact(state: State<App>, agreed: Vec<String>, channel: Channel<Step>) -> Result<Compacted, String> {
    let _only = Only::new(&state)?;
    state.hold.store(true, Ordering::Relaxed);
    moult_clean::docker::compact(&agreed, &|s| {
        let _ = channel.send(s);
    })
}

#[tauri::command(async)]
fn memory() -> Memory {
    moult_scan::memory::read()
}

/// Windows asks for an administrator. Returns whether it was allowed.
#[tauri::command(async)]
fn hibernate(window: tauri::WebviewWindow, on: bool) -> Result<bool, String> {
    moult_clean::memory::hibernate(on, handle(&window))
}

/// Windows asks for an administrator. Returns whether it was allowed.
#[tauri::command(async)]
fn slim_page_file(window: tauri::WebviewWindow, slim: bool) -> Result<bool, String> {
    moult_clean::memory::slim_page_file(slim, handle(&window))
}

fn handle(window: &tauri::WebviewWindow) -> isize {
    window.hwnd().map_or(moult_clean::shell::NO_WINDOW, |h| h.0 as isize)
}

#[tauri::command]
fn cancel_clean(state: State<App>) {
    if let Some(p) = state.clean.lock().unwrap().as_ref() {
        p.cancel();
    }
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

#[derive(Serialize)]
struct Walked {
    files: u64,
    bytes: u64,
}

/// Reads every folder on a drive. While it runs, what it has found so far can
/// be browsed, and each message says there is more to see. Starting another
/// cancels this one. Returns whether it finished.
#[tauri::command(async)]
fn scan_drive(state: State<App>, drive: String, channel: Channel<Walked>) -> Result<bool, String> {
    if !moult_scan::drives().iter().any(|d| d.name == drive && d.total > 0) {
        return Err(format!("{drive} isn’t a drive on this PC."));
    }
    let scan = Arc::new(DriveScan::new(&drive));
    if let Some(old) = state.walk.lock().unwrap().replace(scan.clone()) {
        old.progress.cancel();
    }
    let show = |tree: Tree| {
        let bytes = tree.bytes();
        // A cancelled scan of the same drive must not replace a newer one.
        if state
            .walk
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|w| Arc::ptr_eq(w, &scan))
        {
            state.trees.lock().unwrap().insert(drive.clone(), Arc::new(tree));
        }
        bytes
    };
    let update = |files| {
        let bytes = show(scan.snapshot());
        let _ = channel.send(Walked { files, bytes });
    };
    match with_updates(&scan.progress, Duration::from_millis(500), update, || scan.run()) {
        Some(tree) => {
            show(tree);
            Ok(true)
        }
        None if scan.progress.is_cancelled() => {
            show(scan.snapshot());
            Ok(false)
        }
        None => Err(format!("Couldn’t read {drive}.")),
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

/// `place` names a server's disk. Without it, the path says which drive.
fn tree_at(state: &State<App>, place: Option<String>, path: &Path) -> Option<Arc<Tree>> {
    match place {
        Some(p) => state.trees.lock().unwrap().get(&p).cloned(),
        None => tree_of(state, path),
    }
}

fn tree_of(state: &State<App>, path: &Path) -> Option<Arc<Tree>> {
    let drive = path.to_str()?.get(..2)?.to_uppercase();
    state.trees.lock().unwrap().get(&drive).cloned()
}

/// A folder and three levels inside it, without the small things.
#[tauri::command(async)]
fn folder_map(state: State<App>, place: Option<String>, path: PathBuf) -> Option<Entry> {
    tree_at(&state, place, &path)?.map(&path)
}

/// Everything directly inside a folder, largest first.
#[tauri::command(async)]
fn folder_list(state: State<App>, place: Option<String>, path: PathBuf) -> Option<Entry> {
    tree_at(&state, place, &path)?.list(&path, 200)
}

#[tauri::command(async)]
fn biggest_files(state: State<App>, drive: String) -> Vec<Entry> {
    tree_at(&state, Some(drive), Path::new("")).map_or_else(Vec::new, |t| t.biggest().to_vec())
}

/// An error says why this can't be deleted.
#[tauri::command(async)]
fn can_remove(path: PathBuf) -> Result<(), String> {
    moult_clean::guard::check(&path).map(drop)
}

/// For each path, why it can't be deleted, or nothing if it can.
#[tauri::command(async)]
fn why_not(paths: Vec<PathBuf>) -> Vec<Option<String>> {
    paths.iter().map(|p| moult_clean::guard::check(p).err()).collect()
}

/// Removes one file or folder the user picked and confirmed.
#[tauri::command(async)]
fn remove(window: tauri::WebviewWindow, state: State<App>, path: PathBuf, for_good: bool) -> Result<Outcome, String> {
    take(&window, &state, path, for_good)
}

/// Compares every repository in the project folders with its remote. Starting
/// again cancels this one. Returns whether it finished.
#[tauri::command(async)]
fn scan_repos(app: AppHandle, state: State<App>, channel: Channel<Repo>) -> bool {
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
fn fetch_repo(path: PathBuf) -> Result<Repo, String> {
    sync::fetch(&path)?;
    Ok(repos::check(&path))
}

/// Pushes the branches the user confirmed, then compares again.
#[tauri::command(async)]
fn push_repo(path: PathBuf, branches: Vec<String>) -> Result<Repo, String> {
    let now = repos::check(&path);
    for p in now.push.iter().filter(|p| branches.contains(&p.branch)) {
        sync::push(&path, p)?;
    }
    Ok(repos::check(&path))
}

#[tauri::command(async)]
fn open_remote(path: PathBuf) -> Result<(), String> {
    let page = repos::web_page(&path).ok_or("Its remote has no web page.")?;
    tauri_plugin_opener::open_url(page, None::<&str>).map_err(|e| e.to_string())
}

/// Removes a repository after asking its remote once more. `seen` is what the
/// user was told isn't on the remote: anything else stops it.
#[tauri::command(async)]
fn remove_repo(
    window: tauri::WebviewWindow,
    state: State<App>,
    path: PathBuf,
    for_good: bool,
    seen: Vec<String>,
) -> Result<Outcome, String> {
    let now = repos::check(&path);
    let safe = now.state == Sync::Synced || (now.state == Sync::Extras && now.reasons == seen);
    if !safe {
        return Err(format!("It changed since it was compared: {}", now.reasons.join(", ")));
    }
    take(&window, &state, path, for_good)
}

fn take(window: &tauri::WebviewWindow, state: &State<App>, path: PathBuf, for_good: bool) -> Result<Outcome, String> {
    if state.clean.lock().unwrap().is_some() {
        return Err("Wait for cleaning to finish.".into());
    }
    let size = fs::symlink_metadata(&path)
        .map(|m| if m.is_file() { m.len() } else { 0 })
        .unwrap_or(0);
    if !for_good && moult_scan::drive_kind(&path) == Some(moult_scan::DriveKind::Removable) {
        return Err("USB drives have no Recycle Bin. Use Delete for good instead.".into());
    }
    let done = if for_good {
        moult_clean::purge(&path)?
    } else {
        let real = moult_clean::guard::check(&path)?;
        let owner = handle(window);
        let moved = moult_clean::shell::recycle(&real, owner)?;
        Outcome {
            id: path.to_string_lossy().into_owned(),
            status: if moved { Status::Cleaned } else { Status::Skipped },
            freed: 0,
            reason: (!moved).then(|| "You chose to keep it.".into()),
        }
    };
    if done.status == Status::Cleaned {
        state
            .found
            .lock()
            .unwrap()
            .retain(|_, i| !i.path.as_ref().is_some_and(|p| p.starts_with(&path)));
        let mut trees = state.trees.lock().unwrap();
        let drive = path.to_string_lossy().get(..2).unwrap_or_default().to_uppercase();
        if let Some(t) = trees.get_mut(&drive) {
            Arc::make_mut(t).forget(&path, size);
        }
    }
    Ok(done)
}

/// Windows asks before it empties the bin. Returns whether it did.
#[tauri::command(async)]
fn empty_bin(window: tauri::WebviewWindow, drive: String) -> Result<bool, String> {
    if !moult_scan::drives().iter().any(|d| d.name == drive) {
        return Err(format!("{drive} isn’t a drive on this PC."));
    }
    moult_clean::shell::empty_bin(&drive, handle(&window))
}

/// Opens a folder in Explorer. Never a file, which could run it.
#[tauri::command(async)]
fn open_folder(path: PathBuf) -> Result<(), String> {
    if !path.is_absolute() || !path.is_dir() {
        return Err("That folder is no longer there.".into());
    }
    tauri_plugin_opener::open_path(path, None::<&str>).map_err(|e| e.to_string())
}

/// Which folders belong to which app.
#[tauri::command(async)]
fn app_folders(state: State<App>) -> Vec<Owned> {
    let list = apps::installed();
    let owned = apps::owned(&list);
    *state.apps.lock().unwrap() = list.into_iter().map(|a| (a.id.clone(), a)).collect();
    owned
}

#[tauri::command(async)]
fn sizes(state: State<App>, paths: Vec<PathBuf>) -> Vec<u64> {
    paths
        .iter()
        .map(|p| tree_of(&state, p).map_or(0, |t| t.size(p)))
        .collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum Opened {
    Uninstaller,
    Settings,
    Refused,
}

/// Opens an app's own uninstaller, or Windows Settings if it has none.
#[tauri::command(async)]
fn uninstall(window: tauri::WebviewWindow, state: State<App>, id: String) -> Result<Opened, String> {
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
fn open_apps_settings() -> Result<(), String> {
    tauri_plugin_opener::open_url("ms-settings:appsfeatures", None::<&str>).map_err(|e| e.to_string())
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
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                if w.state::<App>().hold.load(Ordering::Relaxed) {
                    api.prevent_close();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            info,
            set_roots,
            pick_folder,
            scan,
            cancel_scan,
            scan_drive,
            folder_map,
            folder_list,
            biggest_files,
            clean,
            docker_remove,
            compact_plan,
            compact,
            memory,
            hibernate,
            slim_page_file,
            cancel_clean,
            can_remove,
            why_not,
            remove,
            scan_repos,
            fetch_repo,
            push_repo,
            open_remote,
            remove_repo,
            network::devices,
            network::host_key,
            network::pick_key,
            network::add_device,
            network::remove_device,
            network::open_device,
            network::scan_device,
            network::cancel_device,
            network::device_items,
            empty_bin,
            open_folder,
            app_folders,
            sizes,
            uninstall,
            open_apps_settings,
            reveal
        ])
        .run(tauri::generate_context!())
        .expect("could not start Moult");
}
