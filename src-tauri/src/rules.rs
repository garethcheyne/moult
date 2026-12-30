//! The settings for what counts as build output or a cache.

use std::path::{Path, PathBuf};

use moult_scan::{
    rules::{builtin, only_easy, Builtin, Folder},
    Rules,
};
use serde::Serialize;
use tauri::AppHandle;

use crate::{load, roots, save, settings};

#[derive(Serialize)]
pub struct All {
    builtin: Vec<Builtin>,
    #[serde(flatten)]
    rules: Rules,
}

#[tauri::command(async)]
pub fn rules(app: AppHandle) -> Result<All, String> {
    Ok(All {
        builtin: builtin(),
        rules: load(&app)?.rules,
    })
}

/// Saves the rules. What was added since is checked first, and all of it again
/// before anything is cleaned.
#[tauri::command(async)]
pub fn set_rules(app: AppHandle, rules: Rules) -> Result<All, String> {
    let old = load(&app)?.rules;
    let mut new = Rules {
        off: rules.off,
        ..Rules::default()
    };
    for n in rules.names {
        let n = if old.names.contains(&n) { n } else { n.checked()? };
        let twin = |o: &moult_scan::rules::Name| {
            o.dir.eq_ignore_ascii_case(&n.dir)
                && o.beside.as_deref().map(str::to_lowercase) == n.beside.as_deref().map(str::to_lowercase)
        };
        if new.names.iter().any(twin) {
            return Err(format!("{} is already in the list.", n.dir));
        }
        new.names.push(n);
    }
    let roots = roots(&app);
    for f in rules.folders {
        let f = if old.folders.contains(&f) {
            f
        } else {
            folder(&f, &roots)?
        };
        if new.folder(&f.path).is_some() {
            return Err("That folder is already in the list.".into());
        }
        new.folders.push(f);
    }
    save(&app, |s| s.rules = new)?;
    self::rules(app)
}

/// A folder the user wants treated as build output, or why it can't be.
fn folder(f: &Folder, roots: &[PathBuf]) -> Result<Folder, String> {
    let path = moult_clean::guard::check(&f.path)?;
    if !path.is_dir() {
        return Err("Choose a folder, not a file.".into());
    }
    if path.join(".git").exists() {
        return Err("That’s a Git repository, not build output. Choose a folder inside it.".into());
    }
    // Short names and links are written out, so both sides compare as they really are.
    let low = |p: &Path| {
        let p = std::fs::canonicalize(p).unwrap_or(p.into());
        PathBuf::from(p.to_string_lossy().to_lowercase())
    };
    if roots.iter().any(|r| low(r).starts_with(low(&path))) {
        return Err("Your projects are in there. Choose a folder inside it.".into());
    }
    Ok(Folder {
        path,
        safety: only_easy(f.safety)?,
    })
}

/// Whether the dashboard connects to servers by itself.
#[tauri::command(async)]
pub fn auto_servers(app: AppHandle) -> bool {
    !settings(&app).skip_servers
}

#[tauri::command(async)]
pub fn set_auto_servers(app: AppHandle, on: bool) -> Result<(), String> {
    save(&app, |s| s.skip_servers = !on)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use moult_scan::Safety;
    use std::fs;

    #[test]
    fn only_folders_that_could_be_build_output_can_be_added() {
        let t = tempfile::tempdir().unwrap();
        let at = |p: &str| {
            let path = t.path().join(p);
            fs::create_dir_all(&path).unwrap();
            Folder {
                path,
                safety: Safety::Rebuild,
            }
        };
        let roots = [at("work/projects").path];
        assert!(folder(&at("work/renders"), &roots).is_ok());
        assert!(folder(&at("work"), &roots).is_err(), "holds the projects");
        at("repo/.git/objects");
        assert!(folder(&at("repo"), &roots).is_err());
        assert!(folder(&at("repo/.git/objects"), &roots).is_err());
        fs::write(t.path().join("file"), "").unwrap();
        assert!(folder(
            &Folder {
                path: t.path().join("file"),
                safety: Safety::Rebuild
            },
            &roots
        )
        .is_err());
        let windows = std::env::var_os("SystemRoot").unwrap();
        assert!(folder(
            &Folder {
                path: windows.into(),
                safety: Safety::Rebuild
            },
            &roots
        )
        .is_err());
        assert!(folder(
            &Folder {
                safety: Safety::Data,
                ..at("work/x")
            },
            &roots
        )
        .is_err());
    }
}
