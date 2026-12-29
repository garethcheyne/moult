//! Finds storage that developer tools use and says what it costs to get back.
//!
//! This crate only reads. It has no code that deletes or changes anything, and
//! the commands it runs (git, docker, wsl df) only report.

mod caches;
mod docker;
mod drives;
mod projects;
mod size;

use std::{
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::Serialize;

pub use docker::DockerReport;
pub use drives::{drives, Drive};
pub use projects::suggested_roots;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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
    /// Why it has this label, or how it comes back.
    pub note: String,
    /// The tool's own way of cleaning it, where there is one.
    pub command: Option<String>,
    /// Unix milliseconds.
    pub last_active: Option<u64>,
    /// Hard-linked to the pnpm store, so removing it frees far less than `bytes`.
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

/// Runs a whole scan, calling `emit` from several threads as things are found.
pub fn scan(roots: &[PathBuf], progress: &Progress, emit: &(dyn Fn(Event) + Sync)) {
    // Folder walks recurse, so give the threads room for deep trees.
    let pool = rayon::ThreadPoolBuilder::new()
        .stack_size(16 * 1024 * 1024)
        .build()
        .expect("could not start scan threads");
    std::thread::scope(|s| {
        // Docker mostly waits on other processes, so keep it off the pool.
        s.spawn(|| emit(Event::Docker(docker::scan(emit))));
        pool.scope(|p| {
            p.spawn(|_| caches::scan(progress, emit));
            p.spawn(|_| projects::scan(roots, progress, emit));
        });
    });
}

/// A command that never opens a console window.
fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Command {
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
