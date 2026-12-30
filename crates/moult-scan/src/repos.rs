//! Compares the Git repositories in the project folders with their remotes, and
//! finds project folders that aren't in Git.
//!
//! "In sync" is only said when the remote itself, asked just now, has every
//! commit. Git's own record of the remote may be old. Nothing is ever fetched
//! here, and Git never asks for a password.

use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use rayon::prelude::*;
use serde::Serialize;

use crate::{
    inside,
    projects::{outermost, output},
    quiet, Progress,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// The remote has everything.
    Synced,
    /// The remote has every commit, but not some files Git ignores, such as `.env`.
    Extras,
    /// The remote has commits this PC doesn't, so whether it still has ours isn't known.
    Moved,
    /// Something here exists nowhere else.
    OnlyHere,
    NoRemote,
    /// The remote didn't answer, or refused.
    Unreachable,
    /// A second working folder, or part of another repository.
    Linked,
    NotGit,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Repo {
    pub path: PathBuf,
    pub name: String,
    pub state: State,
    /// What is only here, or why it couldn't be compared.
    pub reasons: Vec<String>,
    /// Every file and folder that is only here because Git ignores it.
    pub local: Vec<String>,
    pub branch: Option<String>,
    /// The remote's web page. Never holds a user name or password.
    pub web: Option<String>,
    /// Such as `GitHub`.
    pub host: Option<String>,
    /// Unix milliseconds.
    pub last_commit: Option<u64>,
    /// Branches with commits the remote doesn't have.
    pub push: Vec<Push>,
    /// Set if this stands for the files directly in a folder, not the folder: their size.
    pub loose: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Push {
    pub branch: String,
    pub remote: String,
    /// Its name on the remote.
    pub to: String,
    pub commits: usize,
    /// The remote has no such branch yet.
    pub new: bool,
}

/// A folder holding one of these is a project, not a group of them.
const PROJECT: &[&str] = &[
    ".sln",
    ".slnx",
    ".csproj",
    "package.json",
    "cargo.toml",
    "pyproject.toml",
    "app.json",
    "docker-compose.yml",
    "docker-compose.yaml",
];

/// Never holds a project worth listing, and slow to walk.
const SKIP: &[&str] = &[
    ".git",
    "node_modules",
    ".next",
    ".venv",
    "venv",
    ".vs",
    "$recycle.bin",
    "system volume information",
];
/// Ignored by Git and made by tools, wherever they are. Everyday names such as `build` also need
/// a project beside them, as in `projects`. Any other ignored file may be the only copy.
const MADE: &[&str] = &[
    "node_modules",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".turbo",
    ".parcel-cache",
    ".angular",
    ".vite",
    ".cache",
    ".pnpm-store",
    ".eslintcache",
    ".stylelintcache",
    "next-env.d.ts",
    ".venv",
    "venv",
    "__pycache__",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
    ".gradle",
    ".terraform",
    ".vs",
    ".alpackages",
    ".expo",
    "expo-env.d.ts",
    ".fallow",
    ".altestrunner",
    ".playwright-mcp",
    "thumbs.db",
    "desktop.ini",
    ".ds_store",
];
const MADE_ENDS: &[&str] = &[".log", ".tsbuildinfo", ".pyc", ".suo", ".tmp", ".egg-info"];

struct Place {
    path: PathBuf,
    name: String,
    kind: Kind,
}
enum Kind {
    Repo,
    Plain,
    /// How many files, and their size.
    Loose(usize, u64),
}

/// Checks everything in the folders, calling `emit` as each answer comes in.
pub fn scan(roots: &[PathBuf], progress: &Progress, emit: &(dyn Fn(Repo) + Sync)) {
    let mut places = Vec::new();
    for root in outermost(roots) {
        let (_, found) = explore(&root, &root, 0);
        places.extend(found);
    }
    // Mostly waiting on the network, but each check also reads the disk.
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(12)
        .build()
        .expect("could not start Git threads");
    pool.install(|| {
        places.into_par_iter().for_each(|p| {
            if !progress.is_cancelled() {
                emit(answer(p));
            }
        })
    });
}

fn answer(p: Place) -> Repo {
    let plain = |reason: String| Repo {
        path: p.path.clone(),
        name: p.name.clone(),
        state: State::NotGit,
        reasons: vec![reason],
        local: Vec::new(),
        branch: None,
        web: None,
        host: None,
        last_commit: None,
        push: Vec::new(),
        loose: None,
    };
    match p.kind {
        Kind::Repo => Repo {
            name: p.name.clone(),
            ..check(&p.path)
        },
        Kind::Plain => plain("Not in Git, so this may be the only copy".into()),
        Kind::Loose(n, bytes) => Repo {
            loose: Some(bytes),
            ..plain(count(n, "loose file") + " beside the projects here")
        },
    }
}

/// Whether there is a repository in a folder, and what to list from it.
fn explore(dir: &Path, root: &Path, depth: usize) -> (bool, Vec<Place>) {
    let name = |p: &Path| match p.strip_prefix(root) {
        Ok(r) if !r.as_os_str().is_empty() => r.to_string_lossy().replace('\\', "/"),
        _ => root
            .file_name()
            .unwrap_or(root.as_os_str())
            .to_string_lossy()
            .into_owned(),
    };
    let place = |path: &Path, kind| Place {
        path: path.into(),
        name: name(path),
        kind,
    };
    let (mut dirs, mut files, mut bytes, mut repo, mut project) = (Vec::new(), 0, 0, false, false);
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let lower = e.file_name().to_string_lossy().to_lowercase();
        repo |= lower == ".git";
        project |= PROJECT.iter().any(|p| lower.ends_with(p));
        match e.file_type() {
            Ok(t) if t.is_dir() && !SKIP.contains(&lower.as_str()) => dirs.push(e.path()),
            Ok(t) if t.is_file() && lower != "desktop.ini" && lower != "thumbs.db" => {
                files += 1;
                bytes += e.metadata().map_or(0, |m| m.len());
            }
            _ => {}
        }
    }
    let inside: Vec<_> = dirs
        .into_par_iter()
        .map(|d| (explore(&d, root, depth + 1), d))
        .collect();
    let any = inside.iter().any(|((has, _), _)| *has);
    if repo || (project && any && depth > 0) {
        // Repositories inside this one, but not its ordinary folders.
        let nested = inside.into_iter().flat_map(|((_, v), _)| v);
        let nested = nested.filter(|p| matches!(p.kind, Kind::Repo));
        return (
            true,
            [place(dir, if repo { Kind::Repo } else { Kind::Plain })]
                .into_iter()
                .chain(nested)
                .collect(),
        );
    }
    if !any && depth > 0 {
        // Only folders in here: more likely a group of projects than one.
        if files == 0 && depth == 1 && inside.len() > 1 {
            return (false, inside.iter().map(|(_, d)| place(d, Kind::Plain)).collect());
        }
        // Settings folders and build output aren't projects.
        let lower = dir.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        if lower.starts_with('.') || MADE.contains(&lower.as_str()) {
            return (false, Vec::new());
        }
        return (false, vec![place(dir, Kind::Plain)]);
    }
    let mut out: Vec<Place> = inside.into_iter().flat_map(|((_, v), _)| v).collect();
    if files > 0 {
        out.push(place(dir, Kind::Loose(files, bytes)));
    }
    (any, out)
}

/// Compares one repository with its remotes, asking them now.
pub fn check(path: &Path) -> Repo {
    let mut r = Repo {
        path: path.into(),
        name: path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned(),
        state: State::OnlyHere,
        reasons: Vec::new(),
        local: Vec::new(),
        branch: None,
        web: None,
        host: None,
        last_commit: None,
        push: Vec::new(),
        loose: None,
    };
    let dot = path.join(".git");
    let Some(remotes) = ask(path, &["remote"]) else {
        r.state = State::Unreachable;
        r.reasons.push("Git couldn’t open it".into());
        return r;
    };
    // A remote that is this same folder keeps nothing safe.
    let remotes: Vec<&str> = remotes.lines().filter(|n| !is_itself(path, n)).collect();
    let main = remotes.iter().find(|n| **n == "origin").or(remotes.first());
    let url = main.and_then(|n| ask(path, &["remote", "get-url", n]));
    if let Some((web, host)) = url.as_deref().and_then(web) {
        (r.web, r.host) = (Some(web), Some(host));
    }
    r.branch = ask(path, &["symbolic-ref", "--short", "-q", "HEAD"]).filter(|b| !b.is_empty());
    r.last_commit = ask(path, &["log", "-1", "--all", "--format=%ct"])
        .and_then(|s| s.parse::<u64>().ok())
        .map(|s| s * 1000);
    if dot.is_file() {
        r.state = State::Linked;
        r.reasons
            .push("Part of another repository, or a second working folder of one".into());
        return r;
    }

    if own_programs(path) {
        r.state = State::Unreachable;
        r.reasons.push(OWN_PROGRAMS.into());
        return r;
    }
    r.reasons = only_here(path, &dot);
    // These are too big to look through each time. `remove_repo` does, just before it goes.
    r.reasons
        .extend(others(path, &["node_modules", ".next", "__pycache__"]));
    if remotes.is_empty() {
        r.state = State::NoRemote;
        r.reasons.insert(0, "No remote, so this is the only copy".into());
        return r;
    }
    let mut tips = HashSet::new();
    let mut trouble = None;
    for n in &remotes {
        match tips_of(path, n) {
            Ok(t) => tips.extend(t),
            Err(e) => trouble = trouble.or(Some(e)),
        }
    }
    let unpushed = if tips.is_empty() {
        None
    } else {
        let known = existing(path, &tips);
        missing(path, &known, false)
    };
    match (unpushed, trouble) {
        (Some(0), _) => {
            if r.reasons.is_empty() {
                match extras(path) {
                    Some(list) if list.is_empty() => r.state = State::Synced,
                    Some(list) => {
                        r.state = State::Extras;
                        r.reasons.push(named(&list));
                        r.local = list;
                    }
                    None => {
                        r.state = State::Unreachable;
                        r.reasons.push("Git couldn’t list ignored files".into());
                    }
                }
            }
        }
        (Some(_), None) => match missing(path, &[], true) {
            // Pushed before, but the remote has changed since the last fetch.
            Some(0) => {
                if r.reasons.is_empty() {
                    r.state = State::Moved;
                }
                r.reasons.push("The remote has changed since the last fetch".into());
            }
            Some(n) => {
                r.push = to_push(path, main.unwrap_or(&"origin"));
                r.reasons.insert(0, count(n, "commit") + " not on the remote");
            }
            None => r.reasons.push("Git couldn’t compare the commits".into()),
        },
        (_, Some(why)) => {
            if r.reasons.is_empty() {
                r.state = State::Unreachable;
            }
            r.reasons.push(why.into());
        }
        (None, None) => r.reasons.insert(0, "The remote is empty".into()),
    }
    r
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// Work that a clone would not bring back, apart from commits.
fn only_here(path: &Path, dot: &Path) -> Vec<String> {
    let mut out = Vec::new();
    match ask(
        path,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=normal",
            "--no-renames",
        ],
    ) {
        Some(s) => {
            let n = s.split('\0').filter(|l| !l.is_empty()).count();
            if n > 0 {
                out.push(count(n, "uncommitted change"));
            }
        }
        None => out.push("Git couldn’t check for changes".into()),
    }
    match hidden(path) {
        Some(0) => {}
        Some(n) => out.push(count(n, "file") + " Git was told not to check for changes"),
        None => out.push("Git couldn’t list its files".into()),
    }
    if ask(path, &["for-each-ref", "--count=1", "refs/notes"]).is_none_or(|s| !s.is_empty()) {
        out.push("Git notes, which may be only here".into());
    }
    let stashes = ask(path, &["stash", "list"]).map_or(0, |s| s.lines().count());
    if stashes > 0 {
        out.push(format!("{stashes} stash{}", if stashes == 1 { "" } else { "es" }));
    }
    if ask(path, &["worktree", "list", "--porcelain"]).is_none_or(|s| s.matches("worktree ").count() > 1) {
        out.push("Other working folders depend on it".into());
    }
    if fs::read_dir(dot.join("modules")).is_ok_and(|mut d| d.next().is_some()) {
        out.push("Has submodules, so check them yourself".into());
    }
    out
}

/// Files that `git status` leaves out because someone asked it to, so nobody would see a change.
fn hidden(path: &Path) -> Option<usize> {
    let list = ask(path, &["ls-files", "-v", "-z"])?;
    let marked = list.split('\0').filter_map(|l| l.split_once(' '));
    // `S` is skip-worktree, and small letters are assume-unchanged. A sparse checkout marks
    // files that aren't on the disk at all.
    let marked = marked.filter(|(mark, _)| *mark == "S" || mark.chars().all(|c| c.is_ascii_lowercase()));
    Some(
        marked
            .filter(|(_, file)| fs::symlink_metadata(path.join(file)).is_ok())
            .count(),
    )
}

/// Repositories inside this one with work of their own. Git says nothing about those it ignores.
fn others(path: &Path, skip: &[&str]) -> Vec<String> {
    let found = inside::look(path, skip).repos;
    let mut names: Vec<String> = found
        .par_iter()
        .filter(|r| *r != path && unsaved(r, false))
        .map(|r| r.strip_prefix(path).unwrap_or(r).to_string_lossy().replace('\\', "/"))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|n| format!("Another repository in {n}, with work that may be only here"))
        .collect()
}

/// Looks through everything in a repository, just before it is removed.
pub fn holds_others(path: &Path) -> Vec<String> {
    others(path, &[])
}

/// Whether a repository found inside another folder has work that a clone wouldn't bring back.
/// Only looks on this PC. If a tool `cloned` it, it is at a tag, which no branch has to include.
pub(crate) fn unsaved(path: &Path, cloned: bool) -> bool {
    let dot = path.join(".git");
    if own_programs(path) {
        return true;
    }
    if dot.is_file() {
        // Its commits are kept in the repository it belongs to.
        let changes = ask(path, &["status", "--porcelain=v1", "--untracked-files=normal"]);
        return changes.is_none_or(|s| !s.is_empty()) || hidden(path) != Some(0);
    }
    if !only_here(path, &dot).is_empty() {
        return true;
    }
    if cloned {
        let args = [
            "rev-list",
            "--count",
            "HEAD",
            "--branches",
            "--not",
            "--remotes",
            "--tags",
        ];
        return ask(path, &args).is_none_or(|n| n != "0");
    }
    missing(path, &[], true) != Some(0) || extras(path).is_none_or(|l| !l.is_empty())
}

fn is_itself(path: &Path, remote: &str) -> bool {
    let Some(url) = ask(path, &["remote", "get-url", remote]) else {
        return false;
    };
    let plain = url.strip_prefix("file:///").unwrap_or(&url);
    let real = |p: &Path| fs::canonicalize(p).ok();
    match (real(&path.join(plain)), real(path)) {
        (Some(far), Some(here)) => far.starts_with(here),
        _ => false,
    }
}

const OWN_PROGRAMS: &str = "Its own settings can run a program, so Moult left it alone. Check it yourself";

/// Whether a repository's own settings name a program that Git would run just by looking at it or
/// asking its remote. Those come along when someone sends you a whole folder. A clone has none.
pub fn own_programs(path: &Path) -> bool {
    let args = ["config", "--list", "--show-scope", "--includes", "-z"];
    let Some(list) = ask(path, &args) else { return true };
    let mut parts = list.split('\0');
    while let (Some(scope), Some(setting)) = (parts.next(), parts.next()) {
        let (key, value) = setting.split_once('\n').unwrap_or((setting, ""));
        if matches!(scope, "local" | "worktree") && runs_something(key, value) {
            return true;
        }
    }
    false
}

fn runs_something(key: &str, value: &str) -> bool {
    let key = key.to_lowercase();
    let first = key.split('.').next().unwrap_or("");
    let last = key.rsplit('.').next().unwrap_or("");
    // What `git lfs install --local` writes.
    let lfs = [
        "git-lfs clean -- %f",
        "git-lfs smudge -- %f",
        "git-lfs smudge --skip -- %f",
        "git-lfs filter-process",
        "git-lfs filter-process --skip",
    ];
    match (first, last) {
        ("filter", "clean" | "smudge" | "process") => !lfs.contains(&value),
        ("remote", "uploadpack" | "receivepack" | "vcs") => true,
        // A plain name is one of Git's own helpers. Anything else is a command.
        ("credential", "helper") => !value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
        ("core", "askpass" | "gitproxy" | "alternaterefscommand") => true,
        ("protocol", _) => true,
        _ => false,
    }
}

/// Files here that Git ignores and no tool would make again, the ones most likely to matter
/// first. `None`: Git failed.
fn extras(path: &Path) -> Option<Vec<String>> {
    let args = [
        "ls-files",
        "-z",
        "--others",
        "--ignored",
        "--exclude-standard",
        "--directory",
    ];
    let list = ask(path, &args)?;
    let all: Vec<&str> = list.split('\0').filter(|p| !p.is_empty()).collect();
    // Git also names a folder when it names each thing in it.
    let above: HashSet<&str> = all
        .iter()
        .flat_map(|p| {
            let whole = p.trim_end_matches('/');
            whole.match_indices('/').map(|(i, _)| &whole[..=i])
        })
        .collect();
    let each = all.iter().filter(|p| !above.contains(**p) && !made(path, p));
    let mut kept: Vec<String> = each.map(|p| p.to_string()).collect();
    let rank = |p: &str| {
        let p = p.to_lowercase();
        !["env", "secret", "key", "token", "credential", "password"]
            .iter()
            .any(|w| p.contains(w))
    };
    kept.sort_by_key(|p| rank(p));
    Some(kept)
}

fn named(list: &[String]) -> String {
    let shown = list.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    match list.len() {
        n @ 4.. => format!("{shown} and {} more aren’t in Git", n - 3),
        1 => format!("{shown} isn’t in Git"),
        _ => format!("{shown} aren’t in Git"),
    }
}

/// Whether a tool made this ignored file or folder, and would again.
fn made(root: &Path, ignored: &str) -> bool {
    let ignored = ignored.trim_end_matches('/');
    let lower = ignored.to_lowercase();
    if lower.split('/').any(|part| MADE.contains(&part)) || MADE_ENDS.iter().any(|e| lower.ends_with(e)) {
        return true;
    }
    let mut dir = root.to_path_buf();
    for part in ignored.split('/') {
        let here = dir.join(part);
        let packages = || {
            let inside = fs::read_dir(&here).into_iter().flatten().flatten();
            inside
                .filter_map(|e| fs::read_dir(e.path()).ok())
                .flat_map(|d| d.flatten())
                .any(|f| f.path().extension().is_some_and(|x| x == "nupkg"))
        };
        let tool = match part.to_lowercase().as_str() {
            "env" => here.join("pyvenv.cfg").is_file(),
            // NuGet's old place for them, but also where many projects keep their own code.
            "packages" => packages(),
            _ => output(&dir, part) && here.is_dir(),
        };
        if tool {
            return inside::loss(&here).is_none();
        }
        dir = here;
    }
    false
}

/// Commits here that `known`, or Git's record of the remotes, doesn't include.
fn missing(path: &Path, known: &[String], recorded: bool) -> Option<usize> {
    let mut c = git(path, &["rev-list", "--count", "--stdin"]);
    let mut input = String::from("--branches\n--tags\n");
    // A checked out commit may be on no branch. HEAD fails before the first commit.
    let head = ask(path, &["rev-parse", "-q", "--verify", "HEAD"])?;
    input += &format!("{head}\n");
    input += "--not\n";
    if recorded {
        input += "--remotes\n";
    }
    for k in known {
        input += &format!("{k}\n");
    }
    let (ok, out, _) = run(&mut c, Some(&input), 60)?;
    ok.then(|| out.trim().parse().ok()).flatten()
}

/// Local branches with commits no remote has, and where each would go.
fn to_push(path: &Path, main: &str) -> Vec<Push> {
    let format = "--format=%(refname:short)%09%(upstream:remotename)%09%(upstream:remoteref)";
    let list = ask(path, &["for-each-ref", format, "refs/heads"]).unwrap_or_default();
    let one = |line: &str| {
        let mut f = line.split('\t');
        let (branch, remote, to) = (f.next()?, f.next()?, f.next()?);
        let full = format!("refs/heads/{branch}");
        let commits = ask(path, &["rev-list", "--count", &full, "--not", "--remotes"])?
            .parse()
            .ok()?;
        // "." means it follows another branch on this PC.
        let new = remote.is_empty() || remote == ".";
        (commits > 0).then(|| Push {
            branch: branch.into(),
            remote: if new { main.into() } else { remote.into() },
            to: if new {
                branch.into()
            } else {
                to.trim_start_matches("refs/heads/").into()
            },
            commits,
            new,
        })
    };
    list.lines().filter_map(one).collect()
}

/// Which of these commits this PC has.
fn existing(path: &Path, ids: &HashSet<String>) -> Vec<String> {
    let input: String = ids.iter().map(|i| format!("{i}\n")).collect();
    let mut c = git(path, &["cat-file", "--batch-check=%(objectname) %(objecttype)"]);
    let out = run(&mut c, Some(&input), 60).map_or(String::new(), |o| o.1);
    let lines = out.lines().filter_map(|l| l.split_once(' '));
    let real = lines.filter(|(_, kind)| ["commit", "tag"].contains(kind));
    real.map(|(id, _)| id.to_string()).collect()
}

/// What the remote's branches and tags point to now.
fn tips_of(path: &Path, remote: &str) -> Result<Vec<String>, &'static str> {
    let mut c = git(path, &["ls-remote", "--heads", "--tags", "--", remote]);
    let (ok, out, err) = run(&mut c, None, 30).ok_or("The remote didn’t answer in time")?;
    if ok {
        let ids = out.lines().filter_map(|l| l.split_whitespace().next());
        return Ok(ids.map(Into::into).collect());
    }
    // Never pass on Git's own words: they can hold the address, with a password in it.
    let err = err.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| err.contains(w));
    Err(if has(&["not found", "does not exist", "404", "tf401019"]) {
        "The remote wasn’t found, or this PC’s sign-in can’t see it"
    } else if has(&[
        "authentication",
        "permission denied",
        "could not read",
        "403",
        "401",
        "terminal prompts",
    ]) {
        "The remote needs you to sign in"
    } else if has(&["resolve host", "connect", "timed out"]) {
        "The remote couldn’t be reached"
    } else {
        "The remote couldn’t be read"
    })
}

/// Runs Git in a repository without ever asking for a password. Success and what
/// went wrong, or nothing if it took too long.
pub fn run_git(path: &Path, args: &[&str], secs: u64) -> Option<(bool, String)> {
    run(&mut git(path, args), None, secs).map(|(ok, _, err)| (ok, err))
}

/// The remote's web page.
pub fn web_page(path: &Path) -> Option<String> {
    check_remote_url(path).and_then(|u| web(&u)).map(|w| w.0)
}
fn check_remote_url(path: &Path) -> Option<String> {
    let remotes = ask(path, &["remote"])?;
    let main = remotes.lines().find(|n| *n == "origin").or(remotes.lines().next())?;
    ask(path, &["remote", "get-url", main])
}

/// A web address and a name for it, from any form of remote address.
fn web(url: &str) -> Option<(String, String)> {
    let url = url.trim();
    let (scheme, rest) = match url.split_once("://") {
        Some((s @ ("https" | "http"), r)) => (s, r.to_string()),
        Some(("ssh" | "git" | "git+ssh", r)) => ("https", r.to_string()),
        Some(_) => return None,
        // git@host:owner/repo, but not C:\folder.
        None => {
            let (host, path) = url.split_once(':')?;
            if host.len() < 2 || host.contains(['/', '\\']) {
                return None;
            }
            ("https", format!("{host}/{path}"))
        }
    };
    let (host, path) = rest.split_once('/')?;
    let host = host.rsplit('@').next()?;
    // An ssh port means nothing to a browser.
    let ssh = !url.starts_with("http");
    let host = if ssh { host.split(':').next()? } else { host };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let safe = |s: &str| {
        !s.is_empty() && !s.contains(|c: char| c.is_whitespace() || c.is_control() || "\"'<>\\?#".contains(c))
    };
    if !safe(host) || !safe(path) {
        return None;
    }
    let host = host.to_lowercase();
    // Aliases such as github.com-work, for a second account.
    let host = if host.starts_with("github.com-") {
        "github.com".into()
    } else {
        host
    };
    if ssh && (host == "ssh.dev.azure.com" || host == "vs-ssh.visualstudio.com") {
        let mut p = path.strip_prefix("v3/")?.splitn(3, '/');
        let (org, project, repo) = (p.next()?, p.next()?, p.next()?);
        return Some((
            format!("https://dev.azure.com/{org}/{project}/_git/{repo}"),
            "Azure DevOps".into(),
        ));
    }
    let name = match host.as_str() {
        "github.com" => "GitHub".into(),
        "gitlab.com" => "GitLab".into(),
        "bitbucket.org" => "Bitbucket".into(),
        "codeberg.org" => "Codeberg".into(),
        h if h == "dev.azure.com" || h.ends_with(".visualstudio.com") => "Azure DevOps".into(),
        h => h.split(':').next().unwrap_or(h).to_string(),
    };
    Some((format!("{scheme}://{host}/{path}"), name))
}

fn git(path: &Path, args: &[&str]) -> Command {
    let mut c = quiet("git");
    // A repository's own config can name a program to run here; don't let it.
    c.args(["-c", "core.fsmonitor=false", "-c", "core.longpaths=true"])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        // Fail instead of asking for a password.
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_SSH_COMMAND", "ssh -oBatchMode=yes -oConnectTimeout=10")
        // Without its own `.git` in order, Git would answer for the repository around it.
        .env("GIT_CEILING_DIRECTORIES", path.parent().unwrap_or(path))
        .env_remove("GIT_ASKPASS")
        .env_remove("SSH_ASKPASS")
        .arg("-C")
        .arg(path)
        .args(args);
    c
}

/// The trimmed answer, or nothing if Git failed.
fn ask(path: &Path, args: &[&str]) -> Option<String> {
    let (ok, out, _) = run(&mut git(path, args), None, 120)?;
    ok.then(|| out.trim_end_matches(['\r', '\n']).to_string())
}

/// Success, output and errors. Nothing if it didn't start or took too long.
fn run(c: &mut Command, input: Option<&str>, secs: u64) -> Option<(bool, String, String)> {
    if input.is_some() {
        c.stdin(Stdio::piped());
    }
    let mut child = c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()?;
    let read = |mut p: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = p.read_to_end(&mut b);
            String::from_utf8_lossy(&b).into_owned()
        })
    };
    let out = read(Box::new(child.stdout.take()?));
    let err = read(Box::new(child.stderr.take()?));
    if let (Some(text), Some(mut pipe)) = (input, child.stdin.take()) {
        let _ = pipe.write_all(text.as_bytes());
    }
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        match child.try_wait().ok()? {
            Some(s) => return Some((s.success(), out.join().ok()?, err.join().ok()?)),
            None if Instant::now() < end => std::thread::sleep(Duration::from_millis(10)),
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn sh(dir: &Path, args: &[&str]) {
        let who = [
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "init.defaultBranch=main",
        ];
        let o = quiet("git").args(who).arg("-C").arg(dir).args(args).output().unwrap();
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
    }
    fn commit(dir: &Path, file: &str) {
        fs::write(dir.join(file), file).unwrap();
        sh(dir, &["add", "."]);
        sh(dir, &["commit", "-qm", file]);
    }
    /// A remote, and a repository in sync with it.
    fn pair(t: &Path) -> (PathBuf, PathBuf) {
        let (far, near) = (t.join("far.git"), t.join("near"));
        fs::create_dir(&near).unwrap();
        sh(t, &["init", "-q", "--bare", "far.git"]);
        sh(&near, &["init", "-q"]);
        fs::write(near.join(".gitignore"), ".env\nnode_modules/\n*.log\n").unwrap();
        commit(&near, "a");
        sh(&near, &["remote", "add", "origin", far.to_str().unwrap()]);
        sh(&near, &["push", "-q", "-u", "origin", "main"]);
        (far, near)
    }

    #[test]
    fn in_sync_only_if_the_remote_has_everything() {
        let t = tempfile::tempdir().unwrap();
        let (_, near) = pair(t.path());
        let state = || {
            let r = check(&near);
            (r.state, r.reasons.join("; "))
        };
        assert_eq!(state(), (State::Synced, String::new()));
        fs::create_dir(near.join("node_modules")).unwrap();
        fs::write(near.join("node_modules").join("x"), "").unwrap();
        fs::write(near.join("debug.log"), "").unwrap();
        assert_eq!(state().0, State::Synced, "what tools make again doesn't count");

        fs::write(near.join(".env"), "SECRET").unwrap();
        assert_eq!(state(), (State::Extras, ".env isn’t in Git".into()));
        fs::remove_file(near.join(".env")).unwrap();

        fs::write(near.join("new"), "").unwrap();
        assert_eq!(state(), (State::OnlyHere, "1 uncommitted change".into()));
        sh(&near, &["stash", "-uq"]);
        assert_eq!(state(), (State::OnlyHere, "1 stash".into()));
        sh(&near, &["stash", "drop", "-q"]);

        // On a branch that isn't checked out.
        sh(&near, &["checkout", "-qb", "idea"]);
        commit(&near, "b");
        sh(&near, &["checkout", "-q", "main"]);
        assert_eq!(state(), (State::OnlyHere, "1 commit not on the remote".into()));
        let idea = Push {
            branch: "idea".into(),
            remote: "origin".into(),
            to: "idea".into(),
            commits: 1,
            new: true,
        };
        assert_eq!(check(&near).push, [idea]);
        // On no branch at all.
        sh(&near, &["checkout", "-q", "--detach", "idea"]);
        sh(&near, &["branch", "-qD", "idea"]);
        assert_eq!(state().0, State::OnlyHere);
        sh(&near, &["checkout", "-q", "main"]);
        assert_eq!(state().0, State::Synced);
    }

    #[test]
    fn repositories_inside_count_too() {
        let t = tempfile::tempdir().unwrap();
        let (_, near) = pair(t.path());
        fs::write(near.join(".gitignore"), "/packages/\nnode_modules/\n").unwrap();
        sh(&near, &["commit", "-qam", "ignore"]);
        sh(&near, &["push", "-q"]);
        assert_eq!(check(&near).state, State::Synced);
        let lib = near.join("packages").join("lib");
        fs::create_dir_all(&lib).unwrap();
        sh(&lib, &["init", "-q"]);
        commit(&lib, "mine");
        let r = check(&near);
        assert_eq!(r.state, State::OnlyHere);
        assert!(r.reasons[0].contains("packages/lib"), "{:?}", r.reasons);
        // Git would answer for the outer one.
        fs::remove_file(lib.join(".git").join("HEAD")).unwrap();
        assert_eq!(check(&near).state, State::OnlyHere, "damaged");
        fs::remove_dir_all(near.join("packages")).unwrap();

        // Added as a pointer, with no record of where it came from.
        let sub = near.join("sub");
        fs::create_dir(&sub).unwrap();
        sh(&sub, &["init", "-q"]);
        commit(&sub, "mine");
        sh(&near, &["add", "sub"]);
        sh(&near, &["commit", "-qm", "pointer"]);
        sh(&near, &["push", "-q"]);
        assert_eq!(check(&near).state, State::OnlyHere);
        fs::remove_dir_all(sub.join(".git")).unwrap();

        let deep = near.join("node_modules").join("x");
        fs::create_dir_all(&deep).unwrap();
        sh(&deep, &["init", "-q"]);
        commit(&deep, "mine");
        assert_eq!(holds_others(&near).len(), 1);
    }

    #[test]
    fn hidden_changes_notes_and_mirrors_of_itself_are_not_in_sync() {
        let t = tempfile::tempdir().unwrap();
        let (_, near) = pair(t.path());
        for (set, unset) in [
            ("--skip-worktree", "--no-skip-worktree"),
            ("--assume-unchanged", "--no-assume-unchanged"),
        ] {
            sh(&near, &["update-index", set, "a"]);
            assert_eq!(check(&near).state, State::OnlyHere, "{set}");
            sh(&near, &["update-index", unset, "a"]);
        }
        assert_eq!(check(&near).state, State::Synced);
        sh(&near, &["notes", "add", "-m", "remember"]);
        assert_eq!(check(&near).state, State::OnlyHere);
        sh(&near, &["notes", "remove"]);
        sh(&near, &["update-ref", "-d", "refs/notes/commits"]);

        commit(&near, "b");
        sh(&near, &["remote", "add", "me", "."]);
        assert_eq!(check(&near).state, State::OnlyHere);
        sh(&near, &["remote", "remove", "origin"]);
        assert_eq!(check(&near).state, State::NoRemote);
    }

    #[test]
    fn everyday_names_are_only_build_output_beside_a_project() {
        let t = tempfile::tempdir().unwrap();
        let (_, near) = pair(t.path());
        let all = "env/\nbin/\nbuild/\n.env\n";
        fs::write(near.join(".gitignore"), all).unwrap();
        sh(&near, &["commit", "-qam", "ignore"]);
        sh(&near, &["push", "-q"]);
        for f in ["env/production", "bin/deploy.sh", "build/notes.md", "packages/app/.env"] {
            let p = near.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, "mine").unwrap();
        }
        let r = check(&near);
        assert_eq!((r.state, r.local.len()), (State::Extras, 4), "{:?}", r.local);
        assert!(r.reasons[0].ends_with("and 1 more aren’t in Git"));
        fs::remove_dir_all(near.join("packages")).unwrap();
        fs::write(near.join("env").join("pyvenv.cfg"), "").unwrap();
        for f in ["package.json", "App.csproj"] {
            fs::write(near.join(f), "").unwrap();
        }
        assert!(["env/", "bin/", "build/"].iter().all(|f| made(&near, f)));
    }

    #[test]
    fn a_repositorys_own_programs_never_run() {
        let t = tempfile::tempdir().unwrap();
        let (_, near) = pair(t.path());
        let trap = t.path().join("ran");
        let run = format!("echo x > '{}'; cat", trap.to_string_lossy().replace('\\', "/"));
        fs::write(near.join(".gitattributes"), "a filter=x\n").unwrap();
        for key in ["remote.origin.uploadpack", "filter.x.clean"] {
            sh(&near, &["config", key, &run]);
            fs::write(near.join("a"), "changed").unwrap();
            let r = check(&near);
            assert_eq!((r.state, r.reasons[0].as_str()), (State::Unreachable, OWN_PROGRAMS));
            assert!(unsaved(&near, true));
            assert!(!trap.exists(), "{key} ran");
            sh(&near, &["config", "--unset", key]);
        }
        assert!(!own_programs(&near));
        for (key, value) in [("filter.lfs.clean", lfs()), ("credential.helper", "manager")] {
            assert!(!runs_something(key, value), "{key}");
        }
        for (key, value) in [
            ("credential.https://x.y.helper", "!sh x"),
            ("filter.lfs.clean", "git-lfs clean -- %f; sh x"),
            ("core.askPass", "x"),
        ] {
            assert!(runs_something(key, value), "{key}");
        }
    }
    fn lfs() -> &'static str {
        "git-lfs clean -- %f"
    }

    #[test]
    fn an_old_record_of_the_remote_is_not_trusted() {
        let t = tempfile::tempdir().unwrap();
        let (far, near) = pair(t.path());
        // Someone replaces the remote's history: Git here still thinks it is in sync.
        let other = t.path().join("other");
        fs::create_dir(&other).unwrap();
        sh(&other, &["init", "-q"]);
        commit(&other, "different");
        sh(&other, &["push", "-qf", far.to_str().unwrap(), "main"]);
        assert_eq!(check(&near).state, State::Moved);
        sh(&near, &["fetch", "-q"]);
        assert_eq!(check(&near).state, State::OnlyHere);

        fs::remove_dir_all(&far).unwrap();
        assert_eq!(check(&near).state, State::Unreachable);
        sh(&near, &["remote", "remove", "origin"]);
        assert_eq!(check(&near).state, State::NoRemote);
    }

    #[test]
    fn folders_outside_git_are_listed_once() {
        let t = tempfile::tempdir().unwrap();
        for d in [
            "web/site/.git",
            "web/plain/src",
            "group/one",
            "group/two",
            "solo/src/deep",
            "web/site/nested/.git",
        ] {
            fs::create_dir_all(t.path().join(d)).unwrap();
        }
        for f in [
            "web/notes.txt",
            "web/plain/src/a",
            "group/one/a",
            "group/two/a",
            "solo/readme",
        ] {
            fs::write(t.path().join(f), "x").unwrap();
        }
        let (_, found) = explore(t.path(), t.path(), 0);
        let mut names: Vec<String> = found
            .iter()
            .map(|p| {
                let kind = match p.kind {
                    Kind::Repo => "repo",
                    Kind::Plain => "plain",
                    Kind::Loose(..) => "loose",
                };
                format!("{kind} {}", p.name)
            })
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "loose web",
                "plain group/one",
                "plain group/two",
                "plain solo",
                "plain web/plain",
                "repo web/site",
                "repo web/site/nested"
            ]
        );
    }

    #[test]
    fn web_addresses() {
        let w = |u: &str| web(u).map(|(u, n)| format!("{n} {u}"));
        let is = |u: &str, want: &str| assert_eq!(w(u).as_deref(), Some(want), "{u}");
        is("https://github.com/o/r.git", "GitHub https://github.com/o/r");
        is("https://me:t0ken@github.com/o/r.git", "GitHub https://github.com/o/r");
        is("git@github.com:o/r.git", "GitHub https://github.com/o/r");
        is("git@github.com-work:o/r.git", "GitHub https://github.com/o/r");
        is("ssh://git@git.home:2222/o/r.git", "git.home https://git.home/o/r");
        is("http://git.home:3000/o/r.git", "git.home http://git.home:3000/o/r");
        is(
            "https://org@dev.azure.com/org/My%20App/_git/r",
            "Azure DevOps https://dev.azure.com/org/My%20App/_git/r",
        );
        is(
            "git@ssh.dev.azure.com:v3/org/p/r",
            "Azure DevOps https://dev.azure.com/org/p/_git/r",
        );
        for bad in [r"C:\repos\far.git", "file:///c/x", "../far", "", "https://x"] {
            assert_eq!(w(bad), None, "{bad}");
        }
    }
}
