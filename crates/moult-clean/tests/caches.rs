//! Cleans a whole pretend home folder. One test per file on purpose: it changes
//! this process's environment, so nothing here can reach the real caches.
#![cfg(windows)]

use std::{
    env, fs,
    os::windows::fs::FileTimesExt,
    path::Path,
    sync::Mutex,
    time::{Duration, SystemTime},
};

use moult_clean::{clean, Status};
use moult_scan::{scan, Area, Clean, Event, Item, Progress, Rules};

fn put(p: &Path) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, "12345").unwrap();
}

#[test]
fn a_home_folder() {
    let t = tempfile::tempdir().unwrap();
    // As Windows lays it out, since the guard knows other users by where their folders are.
    let home = t.path().join("home");
    let local = home.join("AppData").join("Local");
    let temp = local.join("Temp");
    for v in [
        "CARGO_HOME",
        "GRADLE_USER_HOME",
        "GOPATH",
        "GOCACHE",
        "GOMODCACHE",
        "NUGET_PACKAGES",
        "DENO_DIR",
        "PLAYWRIGHT_BROWSERS_PATH",
        "UV_CACHE_DIR",
        "PIP_CACHE_DIR",
        "YARN_CACHE_FOLDER",
        "PNPM_HOME",
    ] {
        env::remove_var(v);
    }
    env::set_var("USERPROFILE", &home);
    env::set_var("LOCALAPPDATA", &local);
    env::set_var("APPDATA", home.join("AppData").join("Roaming"));
    env::set_var("TEMP", &temp);
    env::set_var("TMP", &temp);
    let npm = local.join("npm-cache");
    env::set_var("npm_config_cache", &npm);

    put(&home.join(".cargo/registry/cache/a"));
    put(&home.join(".cargo/config.toml"));
    put(&home.join(".cache/mystery/a"));
    put(&npm.join("_cacache/content-v2/a"));
    put(&temp.join("new"));
    put(&temp.join("old"));
    let old = fs::File::options().write(true).open(temp.join("old")).unwrap();
    let then = SystemTime::now() - Duration::from_secs(30 * 24 * 3600);
    old.set_times(fs::FileTimes::new().set_modified(then).set_created(then))
        .unwrap();
    drop(old);

    let find = || {
        let found = Mutex::new(Vec::new());
        scan(&[], &Rules::default(), &Progress::default(), &|e| match e {
            Event::Item(i) if i.area == Area::Cache => found.lock().unwrap().push(i),
            _ => {}
        });
        found.into_inner().unwrap()
    };
    let items: Vec<Item> = find();
    assert!(
        items.iter().all(|i| i.path.as_ref().unwrap().starts_with(t.path())),
        "{items:#?}"
    );
    let how = |n: &str| {
        items
            .iter()
            .find(|i| i.name == n)
            .unwrap_or_else(|| panic!("{n} not found"))
            .clean
    };
    assert_eq!(how("npm"), Clean::Command);
    assert_eq!(how("Cargo registry"), Clean::Folder);
    assert_eq!(how(".cache/mystery"), Clean::No);
    assert_eq!(how("Temp, recent"), Clean::No);

    // Everything, including what Moult must refuse.
    let out = Mutex::new(Vec::new());
    clean(&items, &Rules::default(), &Progress::default(), &|o| {
        out.lock().unwrap().push(o)
    });
    for o in out.into_inner().unwrap() {
        let i = items.iter().find(|i| i.id == o.id).unwrap();
        let want = if i.clean == Clean::No {
            Status::Skipped
        } else {
            Status::Cleaned
        };
        assert_eq!(o.status, want, "{}: {:?}", i.name, o.reason);
    }
    assert!(!home.join(".cargo/registry").exists());
    assert!(home.join(".cargo/config.toml").exists());
    assert!(home.join(".cache/mystery/a").exists());
    assert!(!npm.join("_cacache/content-v2").exists());
    assert!(temp.join("new").exists() && !temp.join("old").exists());
    assert!(!find()
        .iter()
        .any(|i| i.group == "Interrupted cleans" || i.name == "Interrupted clean"));
}
