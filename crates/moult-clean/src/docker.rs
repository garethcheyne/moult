//! Removes things from Docker with its own commands, and shrinks its disk.

use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

use moult_scan::{docker::desktop, quiet, Item};
use serde::Serialize;

use crate::{on_path, outcome, skipped, Outcome, Status};

/// Runs the item's own command. Docker refuses if a container uses it.
pub fn remove(i: &Item) -> Outcome {
    let words: Vec<&str> = i.command.as_deref().unwrap_or_default().split_whitespace().collect();
    if !allowed(&words) {
        return skipped(i, "Moult doesn’t clean this");
    }
    match run(docker().args(&words[1..])) {
        Ok(_) => outcome(i, Status::Cleaned, i.bytes, None),
        Err(e) => skipped(i, &format!("Docker reported: {e}")),
    }
}

/// Only the three commands Moult's scanner writes, without force.
fn allowed(words: &[&str]) -> bool {
    match words {
        ["docker", "--context", _, "image" | "volume", "rm", name] => !name.starts_with('-'),
        ["docker", "--context", _, "builder", "prune", "--all", "--force"] => true,
        _ => false,
    }
}

fn docker() -> Command {
    quiet(on_path("docker").unwrap_or_else(|| "docker".into()))
}
fn wsl() -> Command {
    let mut c = quiet(on_path("wsl").unwrap_or_else(|| "wsl".into()));
    c.env("WSL_UTF8", "1");
    c
}

/// The output, or the first line of what went wrong.
fn run(c: &mut Command) -> Result<String, String> {
    let o = c
        .current_dir(std::env::temp_dir())
        .output()
        .map_err(|e| format!("it didn’t start: {e}"))?;
    let text = String::from_utf8_lossy(&o.stdout).into_owned();
    if o.status.success() {
        return Ok(text);
    }
    let err = String::from_utf8_lossy(&o.stderr);
    let mut lines = err.lines().chain(text.lines()).map(str::trim).filter(|l| !l.is_empty());
    Err(lines.next().unwrap_or("no message").chars().take(200).collect())
}

/// What stops while the disk is compacted.
#[derive(Debug, Serialize)]
pub struct Plan {
    pub containers: Vec<String>,
    /// Other Linux systems in WSL. Windows holds every disk until all of them stop.
    pub systems: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(tag = "step", content = "part", rename_all = "camelCase")]
pub enum Step {
    Trimming,
    Stopping,
    /// 0 to 1.
    Compacting(f64),
    Starting,
}

#[derive(Debug, Serialize)]
pub struct Compacted {
    pub freed: u64,
    /// Something that needs the user's attention afterwards.
    pub warning: Option<String>,
}

const NOT_RUNNING: &str = "Start Docker Desktop first. Its unused space can only be marked while it runs.";

pub fn plan() -> Result<Plan, String> {
    let (context, _) = desktop().ok_or(NOT_RUNNING)?;
    let names = run(docker().args(["--context", &context, "ps", "--format", "{{.Names}}"]))?;
    let mut containers: Vec<String> = names.lines().map(Into::into).collect();
    containers.sort();
    Ok(Plan {
        containers,
        systems: systems()?,
    })
}

fn systems() -> Result<Vec<String>, String> {
    match wsl().args(["--list", "--running", "--quiet"]).output() {
        // It reports failure when nothing is running.
        Ok(o) => Ok(others(&String::from_utf8_lossy(&o.stdout), o.status.success())),
        Err(e) => Err(format!("Couldn’t ask WSL what is running: {e}")),
    }
}
fn others(list: &str, ok: bool) -> Vec<String> {
    let names = list.lines().map(str::trim).filter(|l| ok && !l.is_empty());
    names
        .filter(|l| !l.starts_with("docker-desktop"))
        .map(Into::into)
        .collect()
}

/// Trims, stops Docker, compacts, and starts Docker again whatever happened.
/// `agreed` holds the other Linux systems the user said may stop.
#[cfg(windows)]
pub fn compact(agreed: &[String], step: &dyn Fn(Step)) -> Result<Compacted, String> {
    let (context, disk) = desktop().ok_or(NOT_RUNNING)?;
    let same = || match systems()?.into_iter().find(|s| !agreed.contains(s)) {
        Some(s) => Err(format!("{s} started in WSL since you were asked. Try again.")),
        None => Ok(()),
    };
    same()?;
    let running = run(docker().args(["--context", &context, "ps", "--quiet"]))?;

    step(Step::Trimming);
    let trim = ["-d", "docker-desktop", "-e", "/sbin/fstrim", "/mnt/docker-desktop-disk"];
    run(wsl().args(trim)).map_err(|e| format!("Couldn’t mark the unused space, so nothing was stopped: {e}"))?;

    step(Step::Stopping);
    let work = || {
        run(docker().args(["desktop", "stop", "--timeout", "180"]))
            .map_err(|e| format!("Docker Desktop didn’t stop: {e}"))?;
        same()?;
        run(wsl().arg("--shutdown")).map_err(|e| format!("WSL didn’t stop: {e}"))?;
        released(&disk)?;
        step(Step::Compacting(0.0));
        crate::compact::compact(&disk, &|p| step(Step::Compacting(p)))
    };
    let done = work();

    step(Step::Starting);
    let started = start(&context, &running);
    match (done, started) {
        (Ok(freed), started) => Ok(Compacted {
            freed,
            warning: started.err(),
        }),
        (Err(e), Ok(())) => Err(format!("{e} Docker is running again.")),
        (Err(e), Err(s)) => Err(format!("{e} {s}")),
    }
}

#[cfg(windows)]
fn released(disk: &Path) -> Result<(), String> {
    let end = Instant::now() + Duration::from_secs(90);
    while crate::compact::in_use(disk) {
        if Instant::now() > end {
            return Err("Windows didn’t let go of Docker’s disk, so it wasn’t compacted.".into());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Ok(())
}

/// Starts Docker, and the containers that were running before.
fn start(context: &str, running: &str) -> Result<(), String> {
    run(docker().args(["desktop", "start", "--timeout", "300"]))
        .map_err(|e| format!("Docker Desktop didn’t start again, so open it yourself: {e}"))?;
    let ids: Vec<&str> = running.split_whitespace().collect();
    if ids.is_empty() {
        return Ok(());
    }
    // Containers already started by their own restart rule are left as they are.
    run(docker().args(["--context", context, "start"]).args(ids))
        .map(drop)
        .map_err(|e| format!("Docker is running, but some containers didn’t start: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_moults_own_commands_run() {
        let ok = |s: &str| allowed(&s.split_whitespace().collect::<Vec<_>>());
        assert!(ok("docker --context desktop-linux volume rm db"));
        assert!(ok("docker --context default image rm repo/app:1"));
        assert!(ok("docker --context default builder prune --all --force"));
        for s in [
            "",
            "docker --context x volume rm --force",
            "docker --context x volume rm a b",
            "docker --context x system prune --all --force",
            "docker volume prune",
            "cmd /c del",
        ] {
            assert!(!ok(s), "{s}");
        }
    }

    #[test]
    fn other_linux_systems_are_named() {
        assert_eq!(others("docker-desktop\r\nUbuntu\r\n", true), ["Ubuntu"]);
        assert!(others("There are no running distributions.", false).is_empty());
    }
}
