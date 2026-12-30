//! Finds build output and installed packages inside project folders.
//!
//! A folder's name alone is never enough: there must be a matching project file
//! beside it, and for everyday names such as `build` Git must ignore it too.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use rayon::prelude::*;

use crate::{millis, quiet, size, Area, Clean, Event, Item, Progress, Safety, REMOVING};

struct Rule {
    dir: &'static str,
    /// One of these must sit beside the folder. `*.ext` matches any such file.
    beside: &'static [&'static str],
    /// The name is common, so Git must confirm that it is ignored.
    ambiguous: bool,
    safety: Safety,
    how: &'static str,
}

const fn rule(
    dir: &'static str,
    beside: &'static [&'static str],
    ambiguous: bool,
    safety: Safety,
    how: &'static str,
) -> Rule {
    Rule {
        dir,
        beside,
        ambiguous,
        safety,
        how,
    }
}

use Safety::{Data, Download, Rebuild};
const JS: &[&str] = &["package.json"];
const PY: &[&str] = &["requirements.txt", "pyproject.toml", "setup.py", "Pipfile"];
const NET: &[&str] = &["*.csproj", "*.fsproj", "*.vbproj"];
const GRADLE: &[&str] = &[
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
];

const RULES: &[Rule] = &[
    rule("node_modules", JS, false, Download, "Reinstall packages"),
    rule(".next", JS, false, Rebuild, "Comes back with next build"),
    rule(".nuxt", JS, false, Rebuild, "Comes back with nuxt build"),
    rule(".svelte-kit", JS, false, Rebuild, "Comes back with vite build"),
    rule(".turbo", JS, false, Rebuild, "Next turbo run"),
    rule(".parcel-cache", JS, false, Rebuild, "Next Parcel run"),
    rule(
        ".angular",
        &["angular.json"],
        false,
        Rebuild,
        "Comes back with ng build",
    ),
    rule("target", &["Cargo.toml"], false, Rebuild, "Comes back with cargo build"),
    rule("target", &["pom.xml"], true, Rebuild, "Comes back with mvn package"),
    rule(".venv", PY, false, Download, "Reinstall Python packages"),
    rule("venv", PY, false, Download, "Reinstall Python packages"),
    rule(".mypy_cache", &[], false, Rebuild, "Next mypy run"),
    rule(".pytest_cache", &[], false, Rebuild, "Next pytest run"),
    rule(".ruff_cache", &[], false, Rebuild, "Next ruff run"),
    rule(".gradle", GRADLE, false, Rebuild, "Next Gradle build"),
    rule("build", GRADLE, true, Rebuild, "Next Gradle build"),
    rule("bin", NET, true, Rebuild, "Comes back with dotnet build"),
    rule("obj", NET, true, Rebuild, "Comes back with dotnet build"),
    rule("build", JS, true, Rebuild, "Run the build script"),
    rule("dist", JS, true, Rebuild, "Run the build script"),
    rule("out", JS, true, Rebuild, "Run the build script"),
    rule(".output", JS, true, Rebuild, "Run the build script"),
    rule("coverage", JS, true, Rebuild, "Next test run"),
    rule(
        ".terraform",
        &["*.tf"],
        false,
        Download,
        "Comes back with terraform init",
    ),
];

static LEFTOVER: Rule = rule("", &[], false, Rebuild, "Left over from a clean that was interrupted");

/// Names that are worth showing even with no project file beside them,
/// marked as something to check.
const ORPHANS: &[&str] = &["node_modules", ".venv", "venv"];

/// Folders that never hold projects.
const SKIP: &[&str] = &[".git", ".hg", ".svn", "$recycle.bin", "system volume information"];

struct Found {
    path: PathBuf,
    rule: Option<&'static Rule>,
    in_git: bool,
}

pub fn suggested_roots() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = [
        r"C:\Apps\Projects",
        r"C:\Projects",
        r"C:\dev",
        r"C:\src",
        r"C:\repos",
        r"C:\code",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for d in [
            r"source\repos",
            "projects",
            "dev",
            "code",
            "repos",
            "src",
            r"Documents\GitHub",
        ] {
            out.push(home.join(d));
        }
    }
    out.retain(|p| p.is_dir());
    out
}

pub fn scan(roots: &[PathBuf], progress: &Progress, emit: &(dyn Fn(Event) + Sync)) {
    outermost(roots).par_iter().for_each(|root| {
        if fs::read_dir(root).is_err() {
            return emit(Event::BadRoot(root.clone()));
        }
        walk(root, root, in_repo(root), progress, emit);
    });
}

/// Drops duplicates and folders inside another chosen folder, so nothing counts twice.
pub(crate) fn outermost(roots: &[PathBuf]) -> Vec<PathBuf> {
    let key = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let mut seen = HashSet::new();
    roots
        .iter()
        .filter(|r| seen.insert(key(r)))
        .filter(|r| !roots.iter().any(|o| key(o) != key(r) && key(r).starts_with(key(o))))
        .cloned()
        .collect()
}

fn in_repo(p: &Path) -> bool {
    p.ancestors().any(|a| a.join(".git").exists())
}

fn walk(dir: &Path, root: &Path, in_git: bool, progress: &Progress, emit: &(dyn Fn(Event) + Sync)) {
    if progress.is_cancelled() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else { return };
    let (mut files, mut dirs, mut newest) = (Vec::new(), Vec::new(), 0);
    let mut in_git = in_git;
    for e in entries.flatten() {
        let (Ok(t), Ok(name)) = (e.file_type(), e.file_name().into_string()) else {
            continue;
        };
        let name = name.to_lowercase();
        in_git |= name == ".git";
        if t.is_dir() {
            if !SKIP.contains(&name.as_str()) {
                dirs.push((e.path(), name));
            }
        } else if t.is_file() {
            newest = newest.max(e.metadata().and_then(|m| m.modified()).map_or(0, millis));
            files.push(name);
        }
    }
    dirs.into_par_iter()
        .for_each(|(path, name)| match classify(&name, &files) {
            Some(rule) => {
                if let Some(item) = measure(Found { path, rule, in_git }, dir, root, newest, progress) {
                    emit(Event::Item(item));
                }
            }
            None => walk(&path, root, in_git, progress, emit),
        });
}

/// `None`: an ordinary folder. `Some(None)`: known name, but no project beside it.
fn classify(name: &str, files: &[String]) -> Option<Option<&'static Rule>> {
    if name.starts_with(REMOVING) {
        return Some(Some(&LEFTOVER));
    }
    let beside = |pat: &str| match pat.strip_prefix('*') {
        Some(ext) => files.iter().any(|f| f.ends_with(ext)),
        None => files.iter().any(|f| f.eq_ignore_ascii_case(pat)),
    };
    RULES
        .iter()
        .find(|r| r.dir == name && (r.beside.is_empty() || r.beside.iter().any(|b| beside(b))))
        .map(Some)
        .or_else(|| ORPHANS.contains(&name).then_some(None))
}

/// The label a folder would get if it were scanned now.
pub fn label_now(path: &Path) -> Option<Safety> {
    let project = path.parent()?;
    let name = path.file_name()?.to_str()?;
    // A link in its place would lead somewhere that was never scanned.
    if !fs::symlink_metadata(path).ok()?.file_type().is_dir() {
        return None;
    }
    let files: Vec<String> = fs::read_dir(project)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| Some(e.file_name().to_str()?.to_lowercase()))
        .collect();
    let rule = classify(&name.to_lowercase(), &files)?;
    let git = if in_repo(project) {
        ask_git(project, name)
    } else {
        Git::NoRepo
    };
    Some(label(rule, git).0)
}

fn measure(f: Found, project: &Path, root: &Path, project_newest: u64, progress: &Progress) -> Option<Item> {
    let dir_name = f.path.file_name()?.to_string_lossy().into_owned();
    let s = size::dir(&f.path, progress);
    if progress.is_cancelled() || (s.bytes == 0 && s.unreadable == 0) {
        return None;
    }
    let git = if f.in_git {
        ask_git(project, &dir_name)
    } else {
        Git::NoRepo
    };
    let (safety, note) = label(f.rule, git);
    let last_commit = fs::metadata(project.join(".git/logs/HEAD"))
        .and_then(|m| m.modified())
        .map_or(0, millis);
    let last = s.newest.max(project_newest).max(last_commit);
    let name = match project.strip_prefix(root) {
        Ok(p) if !p.as_os_str().is_empty() => p.to_string_lossy().replace('\\', "/"),
        _ => root
            .file_name()
            .unwrap_or(root.as_os_str())
            .to_string_lossy()
            .into_owned(),
    };
    Some(Item {
        id: f.path.to_string_lossy().into_owned(),
        area: Area::Build,
        shared: dir_name == "node_modules" && f.path.join(".pnpm").is_dir() && size::mostly_linked(&f.path),
        group: if dir_name.starts_with(REMOVING) {
            "Interrupted cleans".into()
        } else {
            dir_name
        },
        name,
        bytes: s.bytes,
        safety,
        clean: if safety == Data { Clean::No } else { Clean::Folder },
        note: note.into(),
        command: None,
        last_active: (last > 0).then_some(last),
        unreadable: s.unreadable,
        path: Some(f.path),
    })
}

fn label(rule: Option<&'static Rule>, git: Git) -> (Safety, &'static str) {
    match (rule, git) {
        (_, Git::HasTracked) => (Data, "Holds files that are committed to Git"),
        (None, _) => (Data, "No project file beside it, so it may not come back"),
        (Some(r), Git::Ignored) => (r.safety, r.how),
        (Some(r), _) if !r.ambiguous => (r.safety, r.how),
        (Some(_), Git::NotIgnored) => (Data, "Not ignored by Git, so check it first"),
        (Some(_), Git::NoRepo) => (Data, "Not in a Git repository, so check it first"),
        (Some(_), _) => (Data, "Git couldn't check it, so check it first"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Git {
    Ignored,
    NotIgnored,
    HasTracked,
    NoRepo,
    Failed,
}

fn ask_git(project: &Path, name: &str) -> Git {
    let git = |args: &[&str]| {
        quiet("git")
            // A repository's own config can name a program to run here; don't let it.
            .args(["-c", "core.fsmonitor=false"])
            .env("GIT_OPTIONAL_LOCKS", "0")
            .arg("-C")
            .arg(project)
            .args(args)
            .output()
            .ok()
    };
    match git(&["ls-files", "--", name]) {
        Some(o) if o.status.success() && !o.stdout.is_empty() => return Git::HasTracked,
        Some(o) if o.status.success() => {}
        _ => return Git::Failed,
    }
    match git(&["check-ignore", "-q", "--", &format!("{name}/")]).and_then(|o| o.status.code()) {
        Some(0) => Git::Ignored,
        Some(1) => Git::NotIgnored,
        _ => Git::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn put(root: &Path, file: &str) {
        let p = root.join(file);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "12345").unwrap();
    }
    fn found(root: &Path) -> Vec<Item> {
        let out = Mutex::new(Vec::new());
        scan(&[root.to_path_buf()], &Progress::default(), &|e| {
            if let Event::Item(i) = e {
                out.lock().unwrap().push(i)
            }
        });
        let mut v = out.into_inner().unwrap();
        v.sort_by(|a, b| a.id.cmp(&b.id));
        v
    }
    fn run_git(root: &Path, args: &[&str]) {
        assert!(quiet("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .unwrap()
            .status
            .success());
    }

    #[test]
    fn ordinary_folders_with_build_names_are_left_out() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "photos/build/a.jpg");
        put(t.path(), "photos/target/a.jpg");
        assert!(found(t.path()).is_empty());
    }

    #[test]
    fn known_folders_are_labelled_and_sized() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "web/package.json");
        put(t.path(), "web/.next/cache/a");
        put(t.path(), "web/node_modules/x/package.json");
        put(t.path(), "web/node_modules/x/node_modules/y/a");
        let v = found(t.path());
        assert_eq!(v.len(), 2, "nested node_modules must not be listed again");
        assert_eq!((v[0].group.as_str(), v[0].safety, v[0].bytes), (".next", Rebuild, 5));
        assert_eq!(
            (v[1].group.as_str(), v[1].safety, v[1].bytes),
            ("node_modules", Download, 10)
        );
        assert_eq!(v[0].name, "web");
    }

    #[test]
    fn common_names_need_git_to_ignore_them() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "package.json");
        put(t.path(), "dist/a.js");
        assert_eq!(found(t.path())[0].safety, Data, "no repository");
        run_git(t.path(), &["init", "-q"]);
        assert_eq!(found(t.path())[0].safety, Data, "not ignored");
        fs::write(t.path().join(".gitignore"), "dist/\n").unwrap();
        assert_eq!(found(t.path())[0].safety, Rebuild, "ignored");
        run_git(t.path(), &["add", "-f", "dist/a.js"]);
        assert_eq!(found(t.path())[0].safety, Data, "ignored but committed anyway");
    }

    #[test]
    fn packages_without_a_project_need_checking() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "old/node_modules/x/a");
        assert_eq!(found(t.path())[0].safety, Data);
    }

    #[test]
    fn nested_roots_count_once() {
        let r = [r"C:\a", r"C:\A", r"C:\a\b", r"C:\ab"].map(PathBuf::from);
        assert_eq!(outermost(&r), [r"C:\a", r"C:\ab"].map(PathBuf::from));
    }
}
