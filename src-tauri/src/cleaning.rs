//! Everything that removes something. `clean` takes the IDs of items from the
//! last scan. `remove` takes a path the user picked, and moult-clean's guard
//! decides if it may go.

use std::{
    collections::HashSet,
    fs,
    path::PathBuf,
    sync::{atomic::Ordering, Arc},
};

use moult_clean::{
    docker::{Compacted, Plan, Step},
    Outcome, Status,
};
use moult_scan::{Area, Item, Progress};
use tauri::{ipc::Channel, AppHandle, State};

use crate::{handle, issues, load, App};

/// Deletes the named items, reporting each one as it ends.
#[tauri::command(async)]
pub fn clean(app: AppHandle, state: State<App>, ids: HashSet<String>, channel: Channel<Outcome>) -> Result<(), String> {
    let only = Only::new(&state)?;
    let rules = load(&app)?.rules;
    let items: Vec<Item> = {
        let found = state.found.lock().unwrap();
        ids.iter().filter_map(|id| found.get(id).cloned()).collect()
    };
    moult_clean::clean(&items, &rules, &only.progress, &|o| {
        if !only.cancelled() {
            issues::outcome(&o);
        }
        let _ = channel.send(o);
    });
    Ok(())
}

/// Removes one Docker item the user confirmed, such as an unused volume.
#[tauri::command(async)]
pub fn docker_remove(state: State<App>, id: String) -> Result<Outcome, String> {
    let _only = Only::new(&state)?;
    let item = state.found.lock().unwrap().get(&id).cloned();
    let item = item
        .filter(|i| i.area == Area::Docker)
        .ok_or("Scan again, then try once more.")?;
    let done = moult_clean::docker::remove(&item);
    issues::outcome(&done);
    if done.status == Status::Cleaned {
        state.found.lock().unwrap().remove(&id);
    }
    Ok(done)
}

/// Marks Moult as cleaning until dropped, so nothing else starts.
pub struct Only<'a> {
    app: &'a App,
    progress: Arc<Progress>,
}
impl<'a> Only<'a> {
    pub fn new(app: &'a App) -> Result<Self, String> {
        let mut running = app.clean.lock().unwrap();
        // A list is removed one by one, and closing must not let the next one start.
        if app.closing.load(Ordering::Relaxed) {
            return Err("Moult is closing.".into());
        }
        if running.is_some() {
            return Err("Moult is still working on something else. Try again when it’s finished.".into());
        }
        let progress = Arc::new(Progress::default());
        *running = Some(progress.clone());
        app.watch.quit.store(false, Ordering::Relaxed);
        Ok(Self { app, progress })
    }
    pub fn cancelled(&self) -> bool {
        self.progress.is_cancelled()
    }
}
impl Drop for Only<'_> {
    fn drop(&mut self) {
        self.app.hold.store(false, Ordering::Relaxed);
        *self.app.clean.lock().unwrap() = None;
    }
}

/// What would stop while Docker's disk is compacted.
#[tauri::command(async)]
pub fn compact_plan() -> Result<Plan, String> {
    moult_clean::docker::plan()
}

/// Stops Docker, compacts its disk and starts it again. `agreed` holds the other
/// Linux systems the user was told would stop, and `lost` the containers they were told would go.
#[tauri::command(async)]
pub fn compact(
    state: State<App>,
    agreed: Vec<String>,
    lost: Vec<String>,
    channel: Channel<Step>,
) -> Result<Compacted, String> {
    let _only = Only::new(&state)?;
    state.hold.store(true, Ordering::Relaxed);
    moult_clean::docker::compact(&agreed, &lost, &|s| {
        let _ = channel.send(s);
    })
}

#[tauri::command]
pub fn cancel_clean(state: State<App>) {
    if let Some(p) = state.clean.lock().unwrap().as_ref() {
        p.cancel();
    }
}

/// Finishes what has started, skips the rest, and closes the window.
#[tauri::command(async)]
pub fn stop_and_close(window: tauri::WebviewWindow, state: State<App>) -> Result<(), String> {
    state.closing.store(true, Ordering::Relaxed);
    cancel_clean(state.clone());
    while state.clean.lock().unwrap().is_some() {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    window.destroy().map_err(|e| {
        state.closing.store(false, Ordering::Relaxed);
        e.to_string()
    })
}

/// An error says why this can't be deleted.
#[tauri::command(async)]
pub fn can_remove(path: PathBuf) -> Result<(), String> {
    moult_clean::guard::check(&path).map(drop)
}

/// For each path, why it can't be deleted, or nothing if it can.
#[tauri::command(async)]
pub fn why_not(paths: Vec<PathBuf>) -> Vec<Option<String>> {
    paths.iter().map(|p| moult_clean::guard::check(p).err()).collect()
}

/// Removes one file or folder the user picked and confirmed.
#[tauri::command(async)]
pub fn remove(
    window: tauri::WebviewWindow,
    state: State<App>,
    path: PathBuf,
    for_good: bool,
) -> Result<Outcome, String> {
    take(&window, &state, path, for_good)
}

pub fn take(
    window: &tauri::WebviewWindow,
    state: &State<App>,
    path: PathBuf,
    for_good: bool,
) -> Result<Outcome, String> {
    // Until it's done, so closing the window asks first and no update installs meanwhile.
    let _only = Only::new(state)?;
    let size = fs::symlink_metadata(&path)
        .map(|m| if m.is_file() { m.len() } else { 0 })
        .unwrap_or(0);
    if !for_good && moult_scan::drive_kind(&path) == Some(moult_scan::DriveKind::Removable) {
        return Err("USB drives have no Recycle Bin. Use Delete for good instead.".into());
    }
    let done = if for_good {
        let done = moult_clean::purge(&path)?;
        issues::outcome(&done);
        done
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
            let tree = Arc::make_mut(t);
            if for_good {
                tree.forget(&path, size);
            } else {
                tree.recycle(&path, size);
            }
        }
    }
    Ok(done)
}

/// Windows asks before it empties the bin. Returns whether it did.
#[tauri::command(async)]
pub fn empty_bin(window: tauri::WebviewWindow, drive: String) -> Result<bool, String> {
    if !moult_scan::drives().iter().any(|d| d.name == drive) {
        return Err(format!("{drive} isn’t a drive on this PC."));
    }
    moult_clean::shell::empty_bin(&drive, handle(&window))
}
