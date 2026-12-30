//! Sends commits to a remote, and updates Git's record of it. Never forces, never
//! commits, and never changes a file or a local branch.

use std::path::Path;

use moult_scan::repos::{run_git, Push};

pub fn fetch(path: &Path) -> Result<(), String> {
    // Fetching needs none of the repository's hooks, which are programs too.
    let args = [
        "-c",
        "core.hooksPath=/dev/null",
        "fetch",
        "--all",
        "--quiet",
        "--no-recurse-submodules",
    ];
    match run_git(path, &args, 300) {
        Some((true, _)) => Ok(()),
        Some((_, why)) => Err(explain(&why)),
        None => Err("The remote took too long to answer.".into()),
    }
}

/// Pushes one branch. The remote refuses if it has commits this PC doesn't.
pub fn push(path: &Path, p: &Push) -> Result<(), String> {
    let spec = format!("refs/heads/{}:refs/heads/{}", p.branch, p.to);
    let mut args = vec!["push", "--quiet", "--no-follow-tags", "--recurse-submodules=check"];
    if p.new {
        args.push("--set-upstream");
    }
    args.extend(["--", &p.remote, &spec]);
    match run_git(path, &args, 600) {
        Some((true, _)) => Ok(()),
        Some((_, why)) => Err(format!("{}: {}", p.branch, explain(&why))),
        None => Err(format!("{}: the push took too long.", p.branch)),
    }
}

/// Never passes on Git's own words: they can hold the address, with a password in it.
fn explain(why: &str) -> String {
    let why = why.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| why.contains(w));
    if has(&["non-fast-forward", "fetch first"]) {
        "the remote has newer commits. Pull them first, then push."
    } else if has(&[
        "protected",
        "pre-receive",
        "declined",
        "tf402455",
        "gh006",
        "gh013",
        "gh001",
    ]) {
        "the remote’s rules refused it. It may need a pull request."
    } else if has(&[
        "authentication",
        "permission denied",
        "could not read",
        "403",
        "401",
        "terminal prompts",
    ]) {
        "the remote needs you to sign in. Try once in a terminal."
    } else if has(&["not found", "does not exist"]) {
        "the remote wasn’t found, or this PC’s sign-in can’t see it."
    } else {
        "Git couldn’t finish. Try it in a terminal to see why."
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use moult_scan::{
        quiet,
        repos::{check, State},
    };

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

    #[test]
    fn pushes_without_ever_forcing() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        sh(t.path(), &["init", "-q", "--bare", "far.git"]);
        for d in [&a, &b] {
            sh(t.path(), &["clone", "-q", "far.git", d.to_str().unwrap()]);
        }
        let commit = |d: &Path, f: &str| {
            std::fs::write(d.join(f), f).unwrap();
            sh(d, &["add", "."]);
            sh(d, &["commit", "-qm", f]);
        };
        commit(&a, "one");
        sh(&a, &["push", "-qu", "origin", "HEAD"]);
        commit(&a, "two");
        let r = check(&a);
        assert_eq!(
            (r.state, r.push.len(), r.push[0].commits, r.push[0].new),
            (State::OnlyHere, 1, 1, false)
        );
        push(&a, &r.push[0]).unwrap();
        assert_eq!(check(&a).state, State::Synced);

        // The other copy has different history, so the remote must refuse it.
        sh(&b, &["fetch", "-q"]);
        sh(&b, &["checkout", "-q", "-B", "main", "origin/main"]);
        sh(&b, &["reset", "-q", "--hard", "HEAD~1"]);
        commit(&b, "clash");
        let r = check(&b);
        assert!(push(&b, &r.push[0]).unwrap_err().contains("newer commits"));
        assert_eq!(check(&a).state, State::Synced, "the remote is unchanged");
    }
}
