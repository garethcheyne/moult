//! The portable copy: no installer, and everything it saves is in a folder beside it.
//! It is the same program with a file named `MARK` next to it.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

const MARK: &str = "portable.txt";
const DATA: &str = "Moult data";

/// Where the portable copy keeps its settings, or `None` when this copy was installed.
pub fn folder() -> Option<&'static Path> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER
        .get_or_init(|| beside(std::env::current_exe().ok()?.parent()?))
        .as_deref()
}

/// Falls back to the usual place if nothing can be written here, such as on a locked USB stick.
fn beside(dir: &Path) -> Option<PathBuf> {
    let data = dir.join(DATA);
    let test = data.join(".write-test");
    (dir.join(MARK).is_file() && fs::create_dir_all(&data).is_ok() && fs::write(&test, "").is_ok()).then(|| {
        let _ = fs::remove_file(test);
        data
    })
}

#[tauri::command]
pub fn portable() -> bool {
    folder().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_with_its_mark() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(beside(t.path()), None);
        assert_eq!(
            fs::read_dir(t.path()).unwrap().count(),
            0,
            "an installed copy writes nothing here"
        );
        fs::write(t.path().join(MARK), "").unwrap();
        let data = beside(t.path()).unwrap();
        assert!(data.is_dir() && fs::read_dir(data).unwrap().count() == 0);
    }
}
