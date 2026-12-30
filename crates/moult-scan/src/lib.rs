//! Finds storage that developer tools use and says what it costs to get back.
//!
//! This crate only reads. It has no code that deletes or changes anything, and
//! the commands it runs (git, docker, wsl df) only report.

pub mod apps;
mod caches;
pub mod desk;
pub mod docker;
mod drives;
mod inside;
pub mod issues;
pub mod memory;
mod projects;
pub mod repos;
pub mod rules;
pub mod run;
pub mod size;
mod tree;
pub mod users;

use std::{
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

pub use caches::old_temp_entries;
pub use docker::DockerReport;
pub use drives::{drive_kind, drives, fixed_drives, Drive, DriveKind};
pub use projects::{scan as scan_projects, suggested_roots};
pub use rules::Rules;
pub use tree::{Builder, DriveScan, Entry, Tree};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Safety {
    /// The next build or run makes it again, offline.
    Rebuild,
    /// Comes back, but has to be downloaded.
    Download,
    /// May hold something that can't be recreated.
    Data,
    /// In use, or not something to remove.
    Keep,
    /// Empty space inside a virtual disk: compacting returns it to Windows.
    Compact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Area {
    Build,
    Cache,
    Docker,
}

/// How moult-clean may remove an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Clean {
    /// Not by Moult: it needs a person to look, or isn't supported yet.
    No,
    /// Delete the folder.
    Folder,
    /// Run the item's own command, or delete the folder if that tool is gone.
    Command,
    /// Only ever the item's own command.
    CommandOnly,
    /// Delete what has sat in Temp for a week.
    OldTemp,
}

/// Folders are renamed to start with this just before they are deleted, so one
/// left behind by a crash can be recognised.
pub const REMOVING: &str = ".moult-removing-";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub area: Area,
    pub group: String,
    pub name: String,
    pub path: Option<PathBuf>,
    pub bytes: u64,
    pub safety: Safety,
    pub clean: Clean,
    /// Why it has this label, or how it comes back.
    pub note: String,
    /// The tool's own way of cleaning it, where there is one.
    pub command: Option<String>,
    /// Unix milliseconds.
    pub last_active: Option<u64>,
    /// Files that also have a name somewhere else, so removing this doesn't free them. Not in `bytes`.
    pub elsewhere: u64,
    /// Most of it is shared like that, as with the pnpm store. `bytes` is then all of it.
    pub shared: bool,
    /// Folders or files that could not be read, so `bytes` is too low.
    pub unreadable: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
pub enum Event {
    Item(Item),
    Docker(DockerReport),
    /// A chosen project folder that could not be read.
    BadRoot(PathBuf),
}

/// Shared by the threads of one scan.
#[derive(Default)]
pub struct Progress {
    pub cancelled: AtomicBool,
    pub files: AtomicU64,
}

impl Progress {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

/// Whether an item found earlier would still get the same label now.
pub fn still_valid(item: &Item, rules: &Rules) -> bool {
    let Some(path) = &item.path else { return false };
    match item.area {
        Area::Build => projects::label_now(path, rules) == Some(item.safety),
        Area::Cache => caches::label_now(item, rules) == Some(item.safety),
        Area::Docker => false,
    }
}

/// Folder walks recurse, so the threads get room for deep trees. 0 means one for each core.
fn threads(n: usize) -> rayon::ThreadPool {
    rayon::ThreadPoolBuilder::new()
        .num_threads(n)
        .stack_size(16 * 1024 * 1024)
        .build()
        .expect("could not start scan threads")
}

/// Only the build folders, on two threads, for a look in the background.
pub fn scan_builds(roots: &[PathBuf], rules: &Rules, progress: &Progress, emit: &(dyn Fn(Event) + Sync)) {
    threads(2).install(|| projects::scan(roots, rules, progress, emit));
}

/// Runs a whole scan, calling `emit` from several threads as things are found.
pub fn scan(roots: &[PathBuf], rules: &Rules, progress: &Progress, emit: &(dyn Fn(Event) + Sync)) {
    let pool = threads(0);
    std::thread::scope(|s| {
        // Docker mostly waits on other processes, so keep it off the pool.
        s.spawn(|| emit(Event::Docker(docker::scan(emit))));
        pool.scope(|p| {
            p.spawn(|_| caches::scan(rules, progress, emit));
            p.spawn(|_| projects::scan(roots, rules, progress, emit));
        });
    });
}

/// A command that never opens a console window.
pub fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new(program);
    c.stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

fn millis(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
