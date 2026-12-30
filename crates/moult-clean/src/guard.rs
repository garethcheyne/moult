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
/// Keys and saved sign-ins, which nothing can bring back.
const SECRETS: &[(&str, &str)] = &[
    ("USERPROFILE", ".ssh"),
    ("USERPROFILE", ".gnupg"),
    ("APPDATA", "gnupg"),
    ("APPDATA", r"Microsoft\Protect"),
    ("APPDATA", r"Microsoft\Crypto"),
    ("APPDATA", r"Microsoft\Credentials"),
    ("APPDATA", r"Microsoft\Vault"),
    ("APPDATA", r"Microsoft\SystemCertificates"),
    ("LOCALAPPDATA", r"Microsoft\Credentials"),
    ("LOCALAPPDATA", r"Microsoft\Vault"),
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
    "$winreagent",
    "$windows.~bt",
    "config.msi",
];

const WINDOWS: &str = "Windows needs that.";

/// The real path to delete, or why it must stay.
pub fn check(path: &Path) -> Result<PathBuf, String> {
    let gone = |e: io::Error| match e.kind() {
        io::ErrorKind::NotFound => "It’s no longer there.".to_string(),
        _ => format!("Windows wouldn’t open it: {e}"),
    };
    if !path.is_absolute() {
        return Err("That isn’t a full path.".into());
    }
    // Checked before opening it: Windows keeps some of these locked.
    let mut parts = path.components().skip(2);
    if let (Some(name), None) = (parts.next(), parts.next()) {
        if TOP.contains(&name.as_os_str().to_string_lossy().to_lowercase().as_str()) {
            return Err(WINDOWS.into());
        }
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
        return Err(WINDOWS.into());
    }
    let name = target.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if name.starts_with("ntuser.") || name.starts_with("usrclass.dat") {
        return Err("Windows keeps your settings in that.".into());
    }
    // Git needs every file in there. The whole folder, or the project, can go.
    let mut above = target.ancestors().skip(1);
    if above.any(|a| a.file_name().is_some_and(|n| n == ".git")) {
        return Err("It’s part of a project’s Git history. Deleting it would break the repository.".into());
    }
    let place = |&(var, sub): &(&str, &str)| {
        let base = env::var_os(var).filter(|v| !v.is_empty())?;
        let p = PathBuf::from(base).join(sub);
        let p = fs::canonicalize(&p).unwrap_or(p).to_string_lossy().to_lowercase();
        Some(PathBuf::from(p.strip_prefix(r"\\?\").unwrap_or(&p)))
    };
    for p in WHOLE.iter().filter_map(place) {
        if p.starts_with(&target) || target.starts_with(&p) {
            return Err("Windows, Docker or an installed program needs that.".into());
        }
    }
    if SECRETS
        .iter()
        .filter_map(place)
        .any(|p| p.starts_with(&target) || target.starts_with(&p))
    {
        return Err("Your keys or saved sign-ins are in there, and nothing can bring them back.".into());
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
            var("APPDATA").join(r"Microsoft\Protect"),
            home.join("NTUSER.DAT"),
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
    fn locked_system_files_give_the_real_reason() {
        for f in ["pagefile.sys", "hiberfil.sys", "SwapFile.sys"] {
            assert_eq!(check(&PathBuf::from(r"C:\").join(f)), Err(WINDOWS.into()));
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
        let pack = t.path().join("repo").join(".git").join("objects").join("a.pack");
        fs::create_dir_all(pack.parent().unwrap()).unwrap();
        fs::write(&pack, "").unwrap();
        assert!(check(&pack).is_err());
        assert!(check(&t.path().join("repo")).is_ok());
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
