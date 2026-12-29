//! Places Moult never deletes, whoever asks.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

/// These, everything in them, and everything above them.
const WHOLE: &[(&str, &str)] = &[
    ("SystemRoot", ""),
    ("ProgramFiles", ""),
    ("ProgramFiles(x86)", ""),
    ("ProgramData", ""),
    // Docker's virtual disk holds every image, volume and container.
    ("LOCALAPPDATA", "Docker"),
];
/// These and everything above them. What is inside them can go.
const ITSELF: &[(&str, &str)] = &[
    ("USERPROFILE", ""),
    ("USERPROFILE", "Desktop"),
    ("USERPROFILE", "Documents"),
    ("USERPROFILE", "Downloads"),
    ("USERPROFILE", "Pictures"),
    ("USERPROFILE", "Music"),
    ("USERPROFILE", "Videos"),
    ("USERPROFILE", ".ssh"),
    ("OneDrive", ""),
    ("LOCALAPPDATA", ""),
    ("LOCALAPPDATA", "Microsoft"),
    ("LOCALAPPDATA", "Packages"),
    ("LOCALAPPDATA", "Programs"),
    ("LOCALAPPDATA", "Temp"),
    ("USERPROFILE", r"AppData\LocalLow"),
    ("APPDATA", ""),
    ("APPDATA", "Microsoft"),
];
/// Names at the top of a drive that belong to Windows.
const TOP: &[&str] = &[
    "$recycle.bin",
    "system volume information",
    "recovery",
    "boot",
    "efi",
    "bootmgr",
    "bootnxt",
    "pagefile.sys",
    "swapfile.sys",
    "hiberfil.sys",
    "dumpstack.log",
    "dumpstack.log.tmp",
    "documents and settings",
    "perflogs",
];

/// The real path to delete, or why it must stay.
pub fn check(path: &Path) -> Result<PathBuf, String> {
    let gone = |e: io::Error| match e.kind() {
        io::ErrorKind::NotFound => "It’s no longer there.".to_string(),
        _ => format!("Windows wouldn’t open it: {e}"),
    };
    if !path.is_absolute() {
        return Err("That isn’t a full path.".into());
    }
    let link = fs::symlink_metadata(path).map_err(gone)?.is_symlink();
    if link {
        return Err("That’s a link to another place.".into());
    }
    // Resolves short names, `..` and links in the folders above.
    let real = fs::canonicalize(path).map_err(gone)?;
    let text = real.to_string_lossy();
    let Some(plain) = text
        .strip_prefix(r"\\?\")
        .filter(|p| p.as_bytes().get(1) == Some(&b':'))
    else {
        return Err("Moult only deletes from drives on this PC.".into());
    };
    let target = PathBuf::from(plain.to_lowercase());

    let top: Vec<_> = target.components().skip(2).collect();
    let Some(first) = top.first() else {
        return Err("That’s a whole drive.".into());
    };
    if TOP.contains(&first.as_os_str().to_string_lossy().as_ref()) {
        return Err("Windows needs that.".into());
    }
    let place = |&(var, sub): &(&str, &str)| {
        let base = env::var_os(var).filter(|v| !v.is_empty())?;
        let p = PathBuf::from(base).join(sub);
        let p = fs::canonicalize(&p).unwrap_or(p).to_string_lossy().to_lowercase();
        Some(PathBuf::from(p.strip_prefix(r"\\?\").unwrap_or(&p)))
    };
    for p in WHOLE.iter().filter_map(place) {
        if p.starts_with(&target) || target.starts_with(&p) {
            return Err("Windows or installed programs need that. Uninstall programs from Settings, and clean Docker with Docker.".into());
        }
    }
    if ITSELF.iter().filter_map(place).any(|p| p.starts_with(&target)) {
        return Err("Windows expects that folder. You can delete what’s inside it.".into());
    }
    if let Some(home) = place(&("USERPROFILE", "")) {
        if home.parent().is_some_and(|users| target.starts_with(users)) && !target.starts_with(&home) {
            return Err("That belongs to another user of this PC.".into());
        }
    }
    let exe = env::current_exe()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if Path::new(&exe).starts_with(&target) {
        return Err("Moult is running from there.".into());
    }
    Ok(PathBuf::from(plain))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn protected_places_are_refused() {
        let var = |v: &str| PathBuf::from(env::var_os(v).unwrap());
        let home = var("USERPROFILE");
        for p in [
            PathBuf::from(r"C:\"),
            var("SystemRoot"),
            var("SystemRoot").join("System32"),
            var("ProgramFiles"),
            var("ProgramData"),
            home.clone(),
            home.parent().unwrap().into(),
            home.join("AppData"),
            var("LOCALAPPDATA"),
            home.join(r"AppData\Local\..\..\AppData"),
            env::current_exe().unwrap(),
            env::current_exe().unwrap().parent().unwrap().into(),
            PathBuf::from("relative"),
            PathBuf::from(r"C:\no such folder"),
        ] {
            assert!(check(&p).is_err(), "{} must be refused", p.display());
        }
    }

    #[test]
    fn links_are_refused_and_ordinary_folders_allowed() {
        let t = tempfile::tempdir().unwrap();
        let (real, link) = (t.path().join("real"), t.path().join("link"));
        fs::create_dir(&real).unwrap();
        assert!(check(&real).is_ok());
        let made = moult_scan::quiet("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(&real)
            .output()
            .unwrap();
        assert!(made.status.success());
        assert!(check(&link).is_err());
        // A link above it must not hide where it really is.
        let win = t.path().join("win");
        let made = moult_scan::quiet("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&win)
            .arg(env::var_os("SystemRoot").unwrap())
            .output()
            .unwrap();
        assert!(made.status.success());
        assert!(check(&win.join("System32")).is_err());
        fs::remove_dir(win).unwrap();
    }
}
