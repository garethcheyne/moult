//! The folders of a drive or a server's disk, as the last scan found them.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use moult_scan::{DriveScan, Entry, Tree};
use serde::Serialize;
use tauri::{ipc::Channel, State};

use crate::{with_updates, App};

#[derive(Serialize)]
pub struct Walked {
    pub files: u64,
    pub bytes: u64,
}

/// Reads every folder on a drive. While it runs, what it has found so far can
/// be browsed, and each message says there is more to see. Starting another
/// cancels this one. Returns whether it finished.
#[tauri::command(async)]
pub fn scan_drive(state: State<App>, drive: String, channel: Channel<Walked>) -> Result<bool, String> {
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

/// `place` names a server's disk. Without it, the path says which drive.
pub fn tree_at(state: &State<App>, place: Option<String>, path: &Path) -> Option<Arc<Tree>> {
    match place {
        Some(p) => state.trees.lock().unwrap().get(&p).cloned(),
        None => tree_of(state, path),
    }
}

pub fn tree_of(state: &State<App>, path: &Path) -> Option<Arc<Tree>> {
    let drive = path.to_str()?.get(..2)?.to_uppercase();
    state.trees.lock().unwrap().get(&drive).cloned()
}

/// A folder and three levels inside it, without the small things.
#[tauri::command(async)]
pub fn folder_map(state: State<App>, place: Option<String>, path: PathBuf) -> Option<Entry> {
    tree_at(&state, place, &path)?.map(&path)
}

/// Everything directly inside a folder, largest first.
#[tauri::command(async)]
pub fn folder_list(state: State<App>, place: Option<String>, path: PathBuf) -> Option<Entry> {
    tree_at(&state, place, &path)?.list(&path, 200)
}

#[tauri::command(async)]
pub fn biggest_files(state: State<App>, drive: String) -> Vec<Entry> {
    tree_at(&state, Some(drive), Path::new("")).map_or_else(Vec::new, |t| t.biggest().to_vec())
}

#[tauri::command(async)]
pub fn sizes(state: State<App>, paths: Vec<PathBuf>) -> Vec<u64> {
    paths
        .iter()
        .map(|p| tree_of(&state, p).map_or(0, |t| t.size(p)))
        .collect()
}
