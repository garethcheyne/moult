//! What would be lost with a folder that otherwise looks like build output: a Git repository
//! with work that is nowhere else, or Terraform's only record of what it made.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

use rayon::prelude::*;

use crate::repos;

#[derive(Debug, Default)]
pub(crate) struct Inside {
    /// Folders with a `.git` of their own, which can be the folder itself.
    pub repos: Vec<PathBuf>,
    pub state: bool,
}

/// Whether a name is worth a closer look, so an ordinary folder is only walked once.
pub(crate) fn telling(name: &str) -> bool {
    name.eq_ignore_ascii_case(".git") || name.to_ascii_lowercase().ends_with(".tfstate")
}

/// Looks through a folder without following links. Folders named in `skip` are left out.
pub(crate) fn look(dir: &Path, skip: &[&str]) -> Inside {
    fn walk(dir: &Path, skip: &[&str], out: &Mutex<Inside>) {
        let mut subs = Vec::new();
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(kind) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().to_lowercase();
            if name == ".git" {
                out.lock().unwrap().repos.push(dir.into());
            } else if kind.is_dir() {
                if !skip.contains(&name.as_str()) {
                    subs.push(e.path());
                }
            } else if name.ends_with(".tfstate") && dir.file_name().is_none_or(|n| n != ".terraform") {
                // In `.terraform` it only says where the real one is kept.
                out.lock().unwrap().state = true;
            }
        }
        subs.par_iter().for_each(|d| walk(d, skip, out));
    }
    let out = Mutex::default();
    walk(dir, skip, &out);
    out.into_inner().unwrap()
}

/// Why a build folder can't simply go, if there is a reason.
pub(crate) fn loss(folder: &Path) -> Option<&'static str> {
    let name = folder.file_name()?.to_string_lossy().to_lowercase();
    // Terraform goes back to its `default` workspace without a word when this file is missing.
    let space = fs::read_to_string(folder.join("environment")).unwrap_or_default();
    if name == ".terraform" && !["", "default"].contains(&space.trim()) {
        return Some("Remembers which Terraform workspace you’re using");
    }
    let found = look(folder, &[]);
    if found.state {
        return Some("Holds Terraform state, which may be the only copy");
    }
    // These tools clone the repositories themselves, at a version rather than a branch.
    let cloned = |r: &Path| {
        [".terraform", ".build", "deps", "vendor"].contains(&name.as_str())
            || r.strip_prefix(folder)
                .is_ok_and(|p| p.components().any(|c| c.as_os_str() == "_deps"))
    };
    found
        .repos
        .iter()
        .any(|r| repos::unsaved(r, cloned(r)))
        .then_some("Holds a Git repository with work that may be only here")
}
