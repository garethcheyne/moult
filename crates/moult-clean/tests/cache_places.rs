//! Settings of other tools say where their caches are, so those paths need the guard too.
#![cfg(windows)]

use std::{fs, path::Path, sync::Mutex};

use moult_clean::{clean, Status};
use moult_scan::{Area, Clean, Item, Progress, Rules, Safety};

#[test]
fn a_cache_somewhere_protected_is_refused() {
    let t = tempfile::tempdir().unwrap();
    let run = |path: &Path| {
        fs::create_dir_all(path).unwrap();
        fs::write(path.join("a"), "12345").unwrap();
        // The only test in this program, so nothing else reads it meanwhile.
        std::env::set_var("SCCACHE_DIR", path);
        let item = Item {
            id: "x".into(),
            area: Area::Cache,
            group: String::new(),
            name: "sccache".into(),
            path: Some(path.into()),
            bytes: 5,
            safety: Safety::Rebuild,
            clean: Clean::Folder,
            note: String::new(),
            command: None,
            last_active: None,
            elsewhere: 0,
            shared: false,
            unreadable: 0,
        };
        let out = Mutex::new(Vec::new());
        clean(&[item], &Rules::default(), &Progress::default(), &|o| {
            out.lock().unwrap().push(o)
        });
        out.into_inner().unwrap().remove(0)
    };
    let history = t.path().join("repo").join(".git").join("cache");
    let o = run(&history);
    assert!(o.status == Status::Skipped && history.join("a").exists());
    assert!(o.reason.unwrap().contains("Git history"));
    let ordinary = t.path().join("cache");
    assert_eq!(run(&ordinary).status, Status::Cleaned);
    assert!(!ordinary.exists());
}
