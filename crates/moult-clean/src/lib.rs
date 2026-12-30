//! The only code in Moult that deletes anything.
//!
//! - It takes items from a scan, and labels each one again just before removing it.
//! - A folder is renamed first. Windows refuses that while anything inside is
//!   open, so a folder in use is left whole instead of half deleted. It doesn't refuse
//!   for a program running from there, so `running` looks for those.
//! - Links are removed, never followed.
//! - Anything else the user picks by hand goes through `guard`, which refuses
//!   places Windows, programs or Docker need.
//! - Other users of this PC only go through `users`, which has Windows remove them.
//! - Servers have a guard and commands of their own, in `server`.

#[cfg(windows)]
pub mod compact;
pub mod docker;
pub mod guard;
#[cfg(windows)]
pub mod holders;
#[cfg(windows)]
pub mod memory;
pub mod server;
#[cfg(windows)]
pub mod shell;
#[cfg(windows)]
pub mod users;

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, AtomicU64, Ordering},
    time::Duration,
};

use moult_scan::{
    quiet,
    run::{run, Halt, Stop},
    size, still_valid, Area, Clean, Item, Progress, Rules, REMOVING,
};
use rayon::prelude::*;
use serde::Serialize;
use windows_sys::Win32::{
    Foundation::{ERROR_SHARING_VIOLATION, ERROR_USER_MAPPED_FILE},
    Storage::FileSystem::{
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Cleaned,
    /// Some of it could not be removed.
    Partly,
    /// Nothing was removed.
    Skipped,
}

#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub id: String,
    pub status: Status,
    /// Bytes freed. Files that still have a name somewhere else don't count. For Docker
    /// this is space inside its virtual disk, not on the drive.
    pub freed: u64,
    /// Why it wasn't fully cleaned.
    pub reason: Option<String>,
}

/// Cleans the items, calling `emit` as each one ends. Cancelling lets items
/// already started finish and skips the rest.
pub fn clean(items: &[Item], rules: &Rules, progress: &Progress, emit: &(dyn Fn(Outcome) + Sync)) {
    let pool = rayon::ThreadPoolBuilder::new()
        .stack_size(16 * 1024 * 1024)
        .build()
        .expect("could not start clean threads");
    // Tools may lock their own files, so commands run one at a time.
    let (commands, folders): (Vec<_>, Vec<_>) = items
        .iter()
        .partition(|i| matches!(i.clean, Clean::Command | Clean::CommandOnly));
    let run = |i: &Item| {
        emit(if progress.is_cancelled() {
            skipped(i, "You stopped before this one")
        } else {
            one(i, rules)
        })
    };
    pool.install(|| {
        folders.par_iter().for_each(|i| run(i));
        commands.iter().for_each(|i| run(i));
    });
}

/// Deletes one file or folder the user picked and confirmed.
pub fn purge(path: &Path) -> Result<Outcome, String> {
    let real = guard::check(path)?;
    let total = Tally::default();
    remove(&real, PICKED, &total).map_err(why)?;
    let (status, freed, reason) = total.result();
    Ok(Outcome {
        id: path.to_string_lossy().into_owned(),
        status,
        freed,
        reason,
    })
}

fn outcome(i: &Item, status: Status, freed: u64, reason: Option<String>) -> Outcome {
    Outcome {
        id: i.id.clone(),
        status,
        freed,
        reason,
    }
}
fn skipped(i: &Item, why: &str) -> Outcome {
    outcome(i, Status::Skipped, 0, Some(why.into()))
}

fn one(i: &Item, rules: &Rules) -> Outcome {
    if i.area == Area::Docker && i.clean == Clean::CommandOnly {
        return docker::remove(i);
    }
    let Some(path) = i.path.as_deref().filter(|_| i.clean != Clean::No) else {
        return skipped(i, "Moult doesn’t clean this");
    };
    if !path.exists() {
        return outcome(i, Status::Cleaned, 0, None);
    }
    if !still_valid(i, rules) {
        return skipped(i, "It changed since the scan");
    }
    // The user can add folders of their own, and settings of other tools say where caches are.
    // Temp itself must stay, so what is in it is checked one by one.
    if i.clean != Clean::OldTemp {
        if let Err(why) = guard::check(path) {
            return skipped(i, &why);
        }
    }
    match i.clean {
        Clean::No => unreachable!("handled above"),
        Clean::Folder => folder(i, path),
        Clean::OldTemp => {
            let total = Tally::default();
            let entries = moult_scan::old_temp_entries(path, &Progress::default());
            entries.par_iter().for_each(|e| {
                if guard::check(e).is_err() || remove(e, REMOVING, &total).is_err() {
                    total.failed.fetch_add(1, Ordering::Relaxed);
                }
            });
            total.outcome(i)
        }
        Clean::Command | Clean::CommandOnly => {
            let mut words = i.command.as_deref().unwrap_or_default().split_whitespace();
            match words.next().and_then(on_path) {
                Some(tool) => command(i, path, &tool, words),
                None if i.clean == Clean::Command => folder(i, path),
                None => skipped(i, "Its tool isn’t installed"),
            }
        }
    }
}

fn folder(i: &Item, path: &Path) -> Outcome {
    let total = Tally::default();
    match remove(path, REMOVING, &total) {
        Ok(()) => total.outcome(i),
        Err(e) => skipped(i, why(e).trim_end_matches('.')),
    }
}

fn why(e: io::Error) -> String {
    match e.kind() {
        io::ErrorKind::ResourceBusy => e.to_string(),
        _ => "Something is using it, or Windows denied access.".into(),
    }
}

/// Far longer than a full cache needs, but a tool that hangs mustn't keep Moult busy for ever.
const TOOL: Duration = Duration::from_secs(30 * 60);

fn command<'a>(i: &Item, path: &Path, tool: &Path, args: impl Iterator<Item = &'a str>) -> Outcome {
    let measure = || {
        if path.exists() {
            size::dir(path, &Progress::default()).bytes
        } else {
            0
        }
    };
    let before = measure();
    // Away from any project, whose settings could point the tool elsewhere.
    let run = run(
        quiet(tool).args(args).current_dir(env::temp_dir()),
        None,
        TOOL,
        Halt::All,
    );
    let freed = before.saturating_sub(measure());
    let part = if freed > 0 { Status::Partly } else { Status::Skipped };
    match run {
        Ok(o) if o.ok() => outcome(i, Status::Cleaned, freed, None),
        Ok(o) => {
            let line = o
                .err
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or("no message");
            outcome(
                i,
                part,
                freed,
                Some(format!(
                    "Its tool reported: {}",
                    line.chars().take(200).collect::<String>()
                )),
            )
        }
        Err(Stop::Start(e)) => skipped(i, &format!("Its tool didn’t start: {e}")),
        Err(Stop::Late) => {
            let why = format!(
                "Its tool hadn’t finished after {} minutes, so Moult stopped it",
                TOOL.as_secs() / 60
            );
            outcome(i, part, freed, Some(why))
        }
    }
}

/// Finds a tool the way a terminal would, but never in the current folder.
fn on_path(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .filter(|d| d.is_absolute())
        .flat_map(|d| ["exe", "cmd", "bat"].map(|e| d.join(format!("{name}.{e}"))))
        .find(|p| p.is_file())
}

#[derive(Default)]
struct Tally {
    freed: AtomicU64,
    failed: AtomicU64,
    /// Files and folders that are gone, even if they were empty.
    gone: AtomicU64,
}
impl Tally {
    fn add(&self, o: &Tally) {
        for (to, from) in [
            (&self.freed, &o.freed),
            (&self.failed, &o.failed),
            (&self.gone, &o.gone),
        ] {
            to.fetch_add(from.load(Ordering::Relaxed), Ordering::Relaxed);
        }
    }
    fn result(&self) -> (Status, u64, Option<String>) {
        let (freed, failed) = (self.freed.load(Ordering::Relaxed), self.failed.load(Ordering::Relaxed));
        let status = match (failed, self.gone.load(Ordering::Relaxed)) {
            (0, _) => Status::Cleaned,
            (_, 0) => Status::Skipped,
            _ => Status::Partly,
        };
        let s = if failed == 1 { "" } else { "s" };
        (
            status,
            freed,
            (failed > 0).then(|| format!("{failed} item{s} couldn’t be removed")),
        )
    }
    fn outcome(&self, i: &Item) -> Outcome {
        let (status, freed, reason) = self.result();
        outcome(i, status, freed, reason)
    }
}

/// What something the user picked is called while it is deleted. The scanner doesn't know this
/// name, so what a crash leaves of it is never offered as an interrupted clean.
const PICKED: &str = ".moult-deleting-";

/// A program or part of one in here that is running. Windows still lets its folder be renamed.
fn running(path: &Path) -> Option<PathBuf> {
    const CODE: &[&str] = &["exe", "dll", "node", "pyd", "ocx", "cpl", "sys", "com", "scr"];
    let held = |p: &Path, m: &fs::Metadata| {
        let code = p
            .extension()
            .is_some_and(|x| CODE.iter().any(|c| x.eq_ignore_ascii_case(c)));
        // Asking to write, which changes nothing, is refused while Windows runs it.
        code && !online_only(m)
            && fs::OpenOptions::new().write(true).open(p).is_err_and(|e| {
                let n = e.raw_os_error().unwrap_or(0) as u32;
                n == ERROR_SHARING_VIOLATION || n == ERROR_USER_MAPPED_FILE
            })
    };
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_dir() {
        return (!meta.is_symlink() && held(path, &meta)).then(|| path.into());
    }
    let mut subs = Vec::new();
    for e in fs::read_dir(path).into_iter().flatten().flatten() {
        let Ok(m) = e.metadata() else { continue };
        if m.is_dir() {
            subs.push(e.path());
        } else if !m.is_symlink() && held(&e.path(), &m) {
            return Some(e.path());
        }
    }
    subs.par_iter().find_map_any(|d| running(d))
}

/// In OneDrive or similar, and not on this disk. Opening it could download it.
fn online_only(m: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes()
        & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
        != 0
}

/// Removes a file or a whole folder, which starts with `aside` while that takes. An error means
/// nothing was touched.
fn remove(path: &Path, aside: &str, all: &Tally) -> io::Result<()> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?.to_string_lossy();
    let name = name.trim_start_matches(REMOVING);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let picked = aside == PICKED;
    let aside = path.with_file_name(format!("{aside}{}-{n}-{name}", std::process::id()));
    if aside.exists() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    if let Some(busy) = running(path) {
        let busy = busy.file_name().unwrap_or_default().to_string_lossy().into_owned();
        return Err(io::Error::new(
            io::ErrorKind::ResourceBusy,
            format!("{busy} is running from there. Close it first."),
        ));
    }
    fs::rename(path, &aside)?;
    let total = &Tally::default();
    let meta = fs::symlink_metadata(&aside)?;
    if meta.is_dir() {
        tree(&aside, total);
    } else {
        file(&aside, &meta, total);
    }
    let untouched = total.failed.load(Ordering::Relaxed) > 0 && total.gone.load(Ordering::Relaxed) == 0;
    // Give back its name. What is left of a cache keeps the other one, so no tool trusts it.
    if (untouched || picked) && fs::symlink_metadata(&aside).is_ok() && !path.exists() {
        fs::rename(&aside, path)?;
        if untouched {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    all.add(total);
    Ok(())
}

/// Deletes everything it can. Whatever fails is counted and left.
fn tree(dir: &Path, total: &Tally) {
    let mut subs = Vec::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let (Ok(t), Ok(m)) = (e.file_type(), e.metadata()) else {
            total.failed.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        if t.is_dir() {
            subs.push(e.path());
        } else {
            file(&e.path(), &m, total);
        }
    }
    subs.par_iter().for_each(|d| tree(d, total));
    if fs::remove_dir(dir).is_ok() || (unlock(dir).is_ok() && fs::remove_dir(dir).is_ok()) {
        total.gone.fetch_add(1, Ordering::Relaxed);
    } else {
        // A folder that isn't empty holds a failure that is already counted.
        if fs::read_dir(dir).is_ok_and(|mut d| d.next().is_none()) {
            total.failed.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn file(path: &Path, meta: &fs::Metadata, total: &Tally) {
    // A link to a folder is removed as a folder; what it points to stays.
    let delete = || {
        fs::remove_file(path).or_else(|e| {
            if meta.is_symlink() {
                fs::remove_dir(path)
            } else {
                Err(e)
            }
        })
    };
    // Space comes back only with the last name of a file.
    let frees = !meta.is_symlink() && !online_only(meta) && size::names(path).is_none_or(|n| n == 1);
    // Never clear attributes through a link: that would change its target.
    if delete().is_ok() || (!meta.is_symlink() && unlock(path).is_ok() && delete().is_ok()) {
        total.gone.fetch_add(1, Ordering::Relaxed);
        if frees {
            total.freed.fetch_add(meta.len(), Ordering::Relaxed);
        }
    } else {
        total.failed.fetch_add(1, Ordering::Relaxed);
    }
}

/// Clears the read-only mark, which some tools put on their files.
#[allow(clippy::permissions_set_readonly_false)]
fn unlock(path: &Path) -> io::Result<()> {
    let mut p = fs::symlink_metadata(path)?.permissions();
    p.set_readonly(false);
    fs::set_permissions(path, p)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use moult_scan::{scan_projects, Event, Safety};
    use std::sync::Mutex;

    fn put(root: &Path, file: &str) -> PathBuf {
        let p = root.join(file);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, "12345").unwrap();
        p
    }
    fn found(root: &Path) -> Vec<Item> {
        let out = Mutex::new(Vec::new());
        scan_projects(&[root.to_path_buf()], &Rules::default(), &Progress::default(), &|e| {
            if let Event::Item(i) = e {
                out.lock().unwrap().push(i)
            }
        });
        let v = out.into_inner().unwrap();
        assert!(v.iter().all(|i| i.path.as_ref().unwrap().starts_with(root)));
        v
    }
    fn run(items: &[Item]) -> Vec<Outcome> {
        let out = Mutex::new(Vec::new());
        clean(items, &Rules::default(), &Progress::default(), &|o| {
            out.lock().unwrap().push(o)
        });
        out.into_inner().unwrap()
    }
    fn junction(link: &Path, target: &Path) {
        let ok = quiet("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .unwrap();
        assert!(ok.status.success());
    }

    #[test]
    fn shared_files_free_nothing_until_their_last_name_goes() {
        let t = tempfile::tempdir().unwrap();
        let p = |n: &str| t.path().join(n);
        fs::create_dir_all(p("a")).unwrap();
        fs::write(p("a/one"), vec![1; 100_000]).unwrap();
        fs::hard_link(p("a/one"), p("store")).unwrap();
        fs::write(p("a/own"), vec![1; 7_000]).unwrap();
        assert_eq!(purge(&p("a")).unwrap().freed, 7_000);
        assert_eq!(purge(&p("store")).unwrap().freed, 100_000);
    }

    #[test]
    fn removes_the_folder_and_nothing_a_link_points_to() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "web/package.json");
        let next = t.path().join("web").join(".next");
        let readonly = put(t.path(), "web/.next/cache/a");
        let mut p = fs::metadata(&readonly).unwrap().permissions();
        p.set_readonly(true);
        fs::set_permissions(&readonly, p).unwrap();
        let precious = put(t.path(), "precious/file");
        junction(&next.join("link"), &t.path().join("precious"));

        let o = run(&found(t.path()));
        assert_eq!((o.len(), o[0].status, o[0].freed), (1, Status::Cleaned, 5));
        assert!(precious.exists());
        let left: Vec<_> = fs::read_dir(t.path().join("web"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(left, ["package.json"]);
    }

    #[test]
    fn a_folder_in_use_is_left_whole() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "package.json");
        let a = put(t.path(), ".next/a");
        let b = put(t.path(), ".next/sub/b");
        let items = found(t.path());
        let open = fs::File::open(&b).unwrap();
        assert_eq!(run(&items)[0].status, Status::Skipped);
        assert!(a.exists() && b.exists());
        drop(open);
        assert_eq!(run(&items)[0].status, Status::Cleaned);
    }

    #[test]
    fn a_folder_with_a_running_program_is_left_whole() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "package.json");
        let a = put(t.path(), "node_modules/a");
        let exe = t.path().join("node_modules").join("tool.exe");
        let ping = PathBuf::from(env::var_os("SystemRoot").unwrap()).join(r"System32\PING.EXE");
        fs::copy(ping, &exe).unwrap();
        let mut child = quiet(&exe).args(["-n", "60", "127.0.0.1"]).spawn().unwrap();
        let items = found(t.path());
        let o = run(&items);
        let picked = purge(&t.path().join("node_modules"));
        let whole = a.exists() && exe.exists();
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(o[0].status, Status::Skipped);
        assert!(o[0].reason.as_ref().unwrap().contains("tool.exe"), "{o:?}");
        assert!(picked.is_err() && whole);
        // Windows can hold on for a moment.
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert_eq!(run(&items)[0].status, Status::Cleaned);
    }

    #[test]
    fn what_cannot_be_deleted_gets_its_name_back() {
        let t = tempfile::tempdir().unwrap();
        let pick = t.path().join("pick");
        let a = put(t.path(), "pick/a");
        let icacls = |path: &Path, args: &[&str]| {
            let o = quiet("icacls").arg(path).args(args).output().unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        };
        // Its folder can still be renamed, but the file can't be deleted.
        let me = env::var("USERNAME").unwrap();
        icacls(&a, &["/deny", &format!("{me}:(DE)")]);
        icacls(&pick, &["/deny", &format!("{me}:(DC)")]);
        let o = purge(&pick);
        let back = a.exists() && fs::read_dir(t.path()).unwrap().count() == 1;
        // Part of it goes this time, and the rest is still where it was.
        let b = put(t.path(), "pick/sub/b");
        let part = purge(&pick);
        let kept = a.exists() && !b.exists();
        icacls(&pick, &["/reset", "/t"]);
        assert!(o.is_err() && back, "{o:?}");
        assert!(kept, "{part:?}");
    }

    #[test]
    fn a_folder_that_changed_since_the_scan_is_left() {
        let t = tempfile::tempdir().unwrap();
        let project = put(t.path(), "package.json");
        let a = put(t.path(), ".next/a");
        let items = found(t.path());
        fs::remove_file(project).unwrap();
        assert_eq!(run(&items)[0].status, Status::Skipped);
        assert!(a.exists());

        // Swapped for a link to somewhere else.
        put(t.path(), "package.json");
        let precious = put(t.path(), "precious/a");
        fs::remove_dir_all(t.path().join(".next")).unwrap();
        junction(&t.path().join(".next"), &t.path().join("precious"));
        assert_eq!(run(&items)[0].status, Status::Skipped);
        assert!(precious.exists());
    }

    #[test]
    fn check_first_items_are_refused() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "package.json");
        let a = put(t.path(), "dist/a");
        let items = found(t.path());
        assert_eq!((items[0].safety, items[0].clean), (Safety::Data, Clean::No));
        assert_eq!(run(&items)[0].status, Status::Skipped);
        // Even if the caller claims otherwise, the label is worked out again.
        let forged = Item {
            safety: Safety::Rebuild,
            clean: Clean::Folder,
            ..items[0].clone()
        };
        assert_eq!(run(&[forged])[0].status, Status::Skipped);
        assert!(a.exists());
    }

    #[test]
    fn a_protected_folder_is_refused_even_if_the_user_added_it() {
        use moult_scan::rules::Folder;
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "web/package.json");
        let object = put(t.path(), "web/.git/objects/a");
        let path = object.parent().unwrap().to_path_buf();
        put(t.path(), "web/.next/a");
        let rules = Rules {
            folders: vec![Folder {
                path: path.clone(),
                safety: Safety::Rebuild,
            }],
            ..Rules::default()
        };
        let mut item = found(t.path()).remove(0);
        item.path = Some(path);
        let out = Mutex::new(Vec::new());
        clean(&[item], &rules, &Progress::default(), &|o| out.lock().unwrap().push(o));
        assert_eq!(out.into_inner().unwrap()[0].status, Status::Skipped);
        assert!(object.exists());
    }

    #[test]
    fn an_interrupted_clean_is_found_and_finished() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "package.json");
        put(t.path(), &format!("{REMOVING}1-0-.next/a"));
        let items = found(t.path());
        assert_eq!(items[0].group, "Interrupted cleans");
        assert_eq!(run(&items)[0].status, Status::Cleaned);
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1);
    }

    #[test]
    fn purging_a_picked_folder_or_file() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "pick/a");
        let f = put(t.path(), "file");
        let keep = put(t.path(), "keep");
        let open = fs::File::open(t.path().join("pick").join("a")).unwrap();
        assert!(purge(&t.path().join("pick")).is_err(), "in use");
        assert!(t.path().join("pick").join("a").exists());
        drop(open);
        assert_eq!(purge(&t.path().join("pick")).unwrap().freed, 5);
        assert_eq!(purge(&f).unwrap().status, Status::Cleaned);
        assert!(keep.exists() && fs::read_dir(t.path()).unwrap().count() == 1);
        assert!(purge(&PathBuf::from(env::var_os("SystemRoot").unwrap()).join("Temp")).is_err());
    }

    #[test]
    fn stopping_leaves_the_rest() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "package.json");
        let a = put(t.path(), ".next/a");
        let p = Progress::default();
        p.cancel();
        clean(&found(t.path()), &Rules::default(), &p, &|o| {
            assert_eq!(o.status, Status::Skipped)
        });
        assert!(a.exists());
    }
}
