//! Deletes on a server, over SSH. There is no Recycle Bin there, so all of it is final.
//!
//! - The user must have turned cleaning on for that server, and see each command first.
//! - A path must pass `guard`, and then `Facts::check`, which knows what the server
//!   uses right now: other disks, containers' folders, swap and virtual disks.
//! - The script that deletes first goes to the folder the path is in, makes sure no link led
//!   there, and does everything from inside it, so nobody can swap a folder on the way.
//! - It then makes sure no program has anything in it open, going by the files themselves: a
//!   container knows them by other names. It stays on one disk and never follows links.

use moult_remote::{quote, unescape, which, Link};
use moult_scan::{docker, Area, Clean, Item, Safety};
use serde::{Deserialize, Serialize};

use crate::{Outcome, Status};

/// What the user picked.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Pick {
    /// A known cache: what is inside goes, the folder stays.
    Cache { path: String },
    /// `Unused images` or `Build cache`.
    Docker { name: String },
    /// A file, or a folder with everything in it.
    Path { path: String },
}

impl Pick {
    pub fn id(&self) -> &str {
        match self {
            Pick::Cache { path } | Pick::Path { path } => path,
            Pick::Docker { name } => name,
        }
    }
}

/// What would run for a pick, or why it can't.
#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub id: String,
    pub command: Option<String>,
    pub refused: Option<String>,
}

/// Names at the top of a server's disk that belong to the system.
const SYSTEM: &[&str] = &[
    "bin",
    "boot",
    "dev",
    "efi",
    "etc",
    "lib",
    "lib32",
    "lib64",
    "libx32",
    "lost+found",
    "nix",
    "ostree",
    "proc",
    "run",
    "sbin",
    "snap",
    "sys",
    "sysroot",
    "usr",
];
/// The only parts of `/var` that aren't the system's. What is inside them can go.
const VAR: &[&str] = &[
    "/var/backups/",
    "/var/cache/",
    "/var/crash/",
    "/var/home/",
    "/var/lib/systemd/coredump/",
    "/var/log/",
    "/var/tmp/",
    "/var/www/",
];
/// Folders with keys and saved sign-ins, wherever they are.
const SECRETS: &[&str] = &[".aws", ".docker", ".gnupg", ".kube", ".password-store", ".pki", ".ssh"];
/// Folders that belong to a container system or to snapshots, wherever they are.
const STORES: &[&str] = &["overlay2", "@docker", "containerd", "kubelet", ".snapshots", ".zfs"];

fn inside(path: &str, folder: &str) -> bool {
    let rest = path.strip_prefix(folder.trim_end_matches('/'));
    rest.is_some_and(|r| r.is_empty() || r.starts_with('/'))
}

/// Why a path can never go, whatever the server is doing.
pub fn guard(path: &str) -> Result<(), String> {
    let no = |why: &str| Err(why.to_string());
    let Some(plain) = path.strip_prefix('/') else {
        return no("That isn’t a full path.");
    };
    // Names that aren't plain text were changed on the way here, so they'd name something else.
    if path.chars().any(|c| c.is_control() || c == '\u{FFFD}') {
        return no("Its name has characters Moult can’t send safely.");
    }
    let parts: Vec<&str> = plain.split('/').collect();
    if parts.iter().any(|p| matches!(*p, "" | "." | "..")) {
        return no("That isn’t a full path.");
    }
    if SYSTEM.contains(&parts[0]) {
        return no("The server’s system needs that.");
    }
    if parts.len() == 1 {
        return no("Moult doesn’t delete anything at the top of a server’s disk.");
    }
    if parts[0] == "var" && !VAR.iter().any(|v| path.len() > v.len() && path.starts_with(v)) {
        return no("The server’s system or its programs need that.");
    }
    let home = matches!(parts[..], ["home" | "Users", _] | ["var", "home", _]);
    if home {
        return no("That’s someone’s whole home folder. You can delete what’s inside it.");
    }
    if parts[0] == "opt" && parts.len() == 2 {
        return no("Programs are installed there. You can delete what’s inside it.");
    }
    if parts.iter().any(|p| SECRETS.contains(p)) {
        return no("Keys or saved sign-ins are in there, and nothing can bring them back.");
    }
    if parts[..parts.len() - 1].contains(&".git") {
        return no("It’s part of a project’s Git history. Deleting it would break the repository.");
    }
    let docker = |w: &[&str]| w[0] == "docker" && matches!(w[1], "volumes" | "containers" | "image");
    if parts.iter().any(|p| STORES.contains(p)) || parts.windows(2).any(docker) {
        return no("It’s part of container storage or a snapshot, which only its own tool should change.");
    }
    Ok(())
}

/// What a server is using at this moment.
#[derive(Debug, Default)]
pub struct Facts {
    /// Every folder where a disk or something else is attached.
    mounts: Vec<String>,
    /// Folders that containers and services have been given.
    given: Vec<String>,
    /// Swap files, and files used as virtual disks.
    held: Vec<String>,
    /// `docker` or `podman`, and where it keeps everything.
    tool: Option<(String, String)>,
}

const FACTS: &str = r#"echo ::mounts; cat /proc/self/mountinfo
echo ::given; cat /proc/[0-9]*/mountinfo 2>/dev/null | awk '{print $3, $4}' | sort -u
echo ::held; tail -n +2 /proc/swaps 2>/dev/null | awk '{print $1}'; cat /sys/block/loop*/loop/backing_file 2>/dev/null
echo ::tool; docker info --format 'docker {{.DockerRootDir}}' 2>/dev/null || podman info --format 'podman {{.Store.GraphRoot}}' 2>/dev/null
echo ::end"#;

pub async fn facts(link: &Link) -> Result<Facts, String> {
    let out = link.run(FACTS).await?.out;
    read(&out).ok_or_else(|| "Moult couldn’t find out what this server is using, so it deleted nothing.".into())
}

fn read(out: &str) -> Option<Facts> {
    let mut f = Facts::default();
    // Device, folder on that device, and where it is attached.
    let mut own: Vec<(String, String, String)> = Vec::new();
    let mut given: Vec<(String, String)> = Vec::new();
    let (mut now, mut ended) = ("", false);
    for line in out.lines() {
        if let Some(name) = line.strip_prefix("::") {
            now = name.trim();
            ended |= now == "end";
            continue;
        }
        let words: Vec<&str> = line.split(' ').collect();
        match (now, &words[..]) {
            ("mounts", [_, _, device, root, at, ..]) => own.push(((*device).into(), unescape(root), unescape(at))),
            ("given", [device, root]) => given.push(((*device).into(), unescape(root))),
            ("held", _) if line.starts_with('/') => f.held.push(unescape(line)),
            ("tool", [name @ ("docker" | "podman"), root @ ..]) => f.tool = Some(((*name).into(), root.join(" "))),
            _ => {}
        }
    }
    if !ended || !own.iter().any(|(_, _, at)| at == "/") {
        return None;
    }
    for (device, root) in &given {
        for (_, base, at) in own
            .iter()
            .filter(|(d, base, _)| d == device && root != base && inside(root, base))
        {
            let rest = &root[base.trim_end_matches('/').len()..];
            f.given.push(format!("{}{rest}", at.trim_end_matches('/')));
        }
    }
    f.mounts = own.into_iter().map(|(_, _, at)| at).collect();
    Some(f)
}

impl Facts {
    fn check(&self, path: &str) -> Result<(), String> {
        guard(path)?;
        let within = |list: &[String]| list.iter().find(|p| inside(p, path)).cloned();
        if let Some(m) = within(&self.mounts) {
            return Err(format!("Another disk is attached at {m}."));
        }
        if let Some(h) = within(&self.held) {
            return Err(format!("The server is using {h} as memory or as a disk."));
        }
        if let Some(g) = within(&self.given) {
            return Err(format!("A container or service uses {g}."));
        }
        match &self.tool {
            Some((tool, root)) if inside(path, root) || inside(root, path) => {
                Err(format!("Only {tool} should change what’s in {root}."))
            }
            _ => Ok(()),
        }
    }

    /// The exact command for a pick, or why there is none.
    fn command(&self, pick: &Pick) -> Result<String, String> {
        let command = self.inner(pick)?;
        Ok(match pick {
            Pick::Path { path } | Pick::Cache { path } if command.contains("find ") => {
                format!("cd {} && {command}", quote(split(path).0))
            }
            _ => command,
        })
    }

    /// The command as it runs from the folder the pick is in.
    fn inner(&self, pick: &Pick) -> Result<String, String> {
        match pick {
            Pick::Path { path } => {
                self.check(path)?;
                Ok(format!("find {} -xdev -depth -delete", here(path)))
            }
            Pick::Cache { path } => {
                let how = cache(path).ok_or("Moult doesn’t clean that.")?;
                self.check(path)?;
                Ok(how)
            }
            Pick::Docker { name } => {
                let what = prune(name).ok_or("Moult doesn’t clean that.")?;
                match self.tool.as_ref().map(|(t, _)| t.as_str()) {
                    Some(tool) if tool == "docker" || name == "Unused images" => Ok(format!("{tool} {what}")),
                    Some(tool) => Err(format!("Moult can’t clean this with {tool}.")),
                    None => Err("Docker isn’t answering on this server.".into()),
                }
            }
        }
    }

    pub fn plan(&self, picks: &[Pick]) -> Vec<Step> {
        let step = |p: &Pick| {
            let (command, refused) = match self.command(p) {
                Ok(c) => (Some(c), None),
                Err(e) => (None, Some(e)),
            };
            Step {
                id: p.id().into(),
                command,
                refused,
            }
        };
        picks.iter().map(step).collect()
    }
}

/// The folder something is in, and its name.
fn split(path: &str) -> (&str, &str) {
    match path.rsplit_once('/') {
        Some(("", name)) => ("/", name),
        Some(parts) => parts,
        None => ("/", path),
    }
}
/// Its name from the folder it is in. The `./` keeps a leading dash from being an option.
fn here(path: &str) -> String {
    quote(&format!("./{}", split(path).1))
}

/// How to empty a known cache. Only those that come back by themselves: models,
/// for example, may be the user's own.
fn cache(path: &str) -> Option<String> {
    let (name, safety) = which(path)?;
    if !matches!(safety, Safety::Rebuild | Safety::Download) {
        return None;
    }
    let q = here(path);
    let empty = format!("find {q} -mindepth 1 -xdev -depth -delete");
    Some(match name {
        "apt packages" => "apt-get clean".into(),
        "dnf packages" => "dnf clean all".into(),
        "yum packages" => "yum clean all".into(),
        "zypper packages" => "zypper --non-interactive clean --all".into(),
        "pacman packages" | "apk packages" | "npm cache" | "Yarn cache" | "pip cache" | "uv cache"
        | "Go build cache" | "Cargo packages" | "Gradle cache" | "NuGet packages" | "Composer cache" => empty,
        // Go makes its folders read-only.
        "Go modules" => format!("chmod -R u+w {q} && {empty}"),
        _ => return None,
    })
}

fn prune(name: &str) -> Option<&'static str> {
    match name {
        "Unused images" => Some("image prune --all --force"),
        "Build cache" => Some("builder prune --all --force"),
        _ => None,
    }
}

/// Marks what Moult can clean on a server. Anything else found there stays view only.
pub fn offer(items: &mut [Item]) {
    for i in items {
        let can = match (&i.area, &i.path) {
            (Area::Docker, _) => prune(&i.name).is_some(),
            (_, Some(p)) => p.to_str().is_some_and(|p| cache(p).is_some() && guard(p).is_ok()),
            _ => false,
        };
        i.clean = if can { Clean::CommandOnly } else { Clean::No };
    }
}

/// How much of what a command prints is kept.
const ANSWER: usize = 1 << 20;

/// Deletes one pick. `seen` is the command the user agreed to: any other stops it.
pub async fn run(link: &Link, facts: &Facts, pick: &Pick, seen: &str) -> Outcome {
    let end = |status, freed, reason: Option<String>| Outcome {
        id: pick.id().into(),
        status,
        freed,
        reason,
    };
    let command = match facts.command(pick) {
        Ok(c) if c == seen => facts.inner(pick).unwrap_or(c),
        Ok(_) => {
            return end(
                Status::Skipped,
                0,
                Some("What would run changed since you agreed.".into()),
            )
        }
        Err(e) => return end(Status::Skipped, 0, Some(e)),
    };
    let script = match pick {
        Pick::Docker { .. } => format!("o=$({command} 2>&1); echo \"::code $?\"; printf '%s\\n' \"$o\" | tail -n 1"),
        Pick::Cache { path } => script(path, &command, true),
        Pick::Path { path } => script(path, &command, false),
    };
    let mut out = Vec::new();
    // No time limit: a large folder can take long, and stopping half-way helps nobody.
    let done = link.stream(&script, |p| {
        if let moult_remote::Part::Out(b) = p {
            // Only the start is used. Never stop here, as that could leave the work half done.
            let room = ANSWER.saturating_sub(out.len());
            out.extend_from_slice(&b[..b.len().min(room)]);
        }
        true
    });
    if let Err(e) = done.await {
        let why = format!("{e} Some of it may be gone. Scan again to see.");
        return end(Status::Partly, 0, Some(why));
    }
    let (status, freed, reason) = result(&String::from_utf8_lossy(&out), pick);
    end(status, freed, reason)
}

/// Checks a path once more, then runs the command and measures what it freed.
fn script(path: &str, command: &str, keep: bool) -> String {
    let parent = split(path).0;
    // Files that also have a name outside the folder free nothing, so they are counted apart. A program in a
    // container has the same file open under another path, so files are compared by their number.
    // Some programs' files can't be listed without being the administrator.
    format!(
        r#"f={p}; d={d}; p={h}
cd -P "$d" 2>/dev/null && [ "$(pwd -P)" = "$d" ] || {{ echo ::moved; exit 0; }}
[ -L "$p" ] && {{ echo ::link; exit 0; }}
[ -e "$p" ] || {{ echo ::gone; exit 0; }}
u=$(ls -l /proc/[0-9]*/fd /proc/[0-9]*/cwd /proc/[0-9]*/exe 2>/dev/null | sed -n 's/^[^>]*-> //p' | while IFS= read -r l; do
case $l in "$f"|"$f"/*) echo "$l"; break;; esac; done)
[ -n "$u" ] || u=$({{ find /proc/[0-9]*/fd /proc/[0-9]*/cwd /proc/[0-9]*/exe -type l -exec stat -L -c 'o %d:%i' {{}} + 2>/dev/null
find "$p" -xdev \( -type f -o -type d \) -exec stat -c 'f %d:%i %n' {{}} + 2>/dev/null; }} | awk '$1=="o" {{o[$2]=1; next}} $1=="f" && ($2 in o) {{sub(/^f [^ ]* /, ""); print; exit}}')
[ -z "$u" ] || {{ echo ::busy; printf '%s\n' "$u"; exit 0; }}
kb() {{ du -skx "$p" 2>/dev/null | awk '{{n=$1}} END {{print n+0}}'; }}
b=$(kb); s=$(find "$p" -xdev -type f -links +1 -exec stat -c '%i %h %b' {{}} + 2>/dev/null | awk '{{c[$1]++; h[$1]=$2; b[$1]=$3}} END {{for (i in c) if (c[i]<h[i]) n+=b[i]/2; printf "%d\n", n}}')
e=$({{ {command}; }} 2>&1 >/dev/null); c=$?
a=$(kb); l=0; {left}
echo "::done $c $l $b $s $a"; printf '%s\n' "$e" | head -n 1"#,
        p = quote(path),
        d = quote(parent),
        h = here(path),
        left = if keep {
            ":"
        } else {
            r#"if [ -e "$p" ] || [ -L "$p" ]; then l=1; fi"#
        },
    )
}

fn result(out: &str, pick: &Pick) -> (Status, u64, Option<String>) {
    let skip = |why: String| (Status::Skipped, 0, Some(why));
    let (head, rest) = out.split_once('\n').unwrap_or((out, ""));
    let said: String = rest.trim().trim_start_matches("./").chars().take(200).collect();
    let mut words = head.split(' ');
    let kind = words.next().unwrap_or("");
    let n: Vec<u64> = words.filter_map(|w| w.trim().parse().ok()).collect();
    let why = || {
        if said.is_empty() {
            "no reason given".to_string()
        } else {
            said.clone()
        }
    };
    match (kind.trim(), &n[..]) {
        ("::moved", _) => {
            skip("It was moved, is reached through a link, or this account can’t open its folder.".into())
        }
        ("::link", _) => skip("That’s a link to another place.".into()),
        ("::gone", _) => skip("It’s no longer there.".into()),
        ("::busy", _) => skip(format!("A program has it open: {said}")),
        ("::code", [0]) => {
            let freed = said.rsplit(':').next().map_or(0, docker::bytes);
            (Status::Cleaned, freed, None)
        }
        ("::code", _) => skip(format!("The server reported: {}", why())),
        ("::done", [0, 0, before, shared, after]) => (
            Status::Cleaned,
            before.saturating_sub(*after).saturating_sub(*shared) * 1024,
            None,
        ),
        ("::done", [_, _, before, shared, after]) => {
            let status = if after < before {
                Status::Partly
            } else {
                Status::Skipped
            };
            let freed = before.saturating_sub(*after).saturating_sub(*shared) * 1024;
            (status, freed, Some(format!("The server reported: {}", why())))
        }
        _ => {
            let why = format!(
                "The server’s answer about {} made no sense. Scan again to see what’s there.",
                pick.id()
            );
            (Status::Partly, 0, Some(why))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_places_are_refused() {
        for p in [
            "",
            "x",
            "/",
            "//",
            "/srv",
            "/data",
            "/etc/x",
            "/usr/local/bin/x",
            "/var",
            "/var/lib/x",
            "/var/log",
            "/var/log/",
            "/var/lib/mysql/ibdata1",
            "/home/ann",
            "/var/home/ann",
            "/root",
            "/root/.ssh/id",
            "/home/ann/.ssh",
            "/home/ann/x/.gnupg/a",
            "/srv/../etc/x",
            "/srv/./x",
            "/srv//x",
            "/srv/x/",
            "/srv/a\nb",
            "/srv/a\u{FFFD}b",
            "/opt/app",
            "/srv/repo/.git/objects",
            "/mnt/a/docker/volumes/db",
            "/mnt/a/overlay2/x",
            "/boot/vmlinuz",
            "/proc/1/x",
            "/srv/.snapshots/1",
            "relative/path",
        ] {
            assert!(guard(p).is_err(), "{p:?} must be refused");
        }
        for p in [
            "/srv/x",
            "/home/ann/old",
            "/root/old.iso",
            "/var/log/a.log",
            "/var/tmp/x",
            "/opt/app/old.log",
            "/srv/repo/.git",
            "/srv/it's; rm -rf ~",
            "/mnt/disk/film.mkv",
            "/tmp/x",
            "/home/ann/docker/app",
        ] {
            assert_eq!(guard(p), Ok(()), "{p:?}");
        }
    }

    const SAID: &str = "::mounts
22 1 8:1 / / rw - ext4 /dev/sda1 rw
30 22 8:2 /@data /srv/data rw - btrfs /dev/sdb rw
31 22 0:5 / /mnt/my\\040nas rw - nfs4 nas:/x rw
::given
8:1 /
8:1 /srv/app/config
8:2 /@data/db
0:77 /srv/other
::held
/srv/swap/file
/srv/images/a.img
::tool
docker /srv/dock
::end
";

    #[test]
    fn what_the_server_uses_is_refused() {
        let f = read(SAID).unwrap();
        for p in [
            "/srv/data",
            "/mnt/my nas",
            "/srv/app",
            "/srv/app/config",
            "/srv/data/db",
            "/srv/swap",
            "/srv/swap/file",
            "/srv/images",
            "/srv/images/a.img",
            "/srv/dock",
            "/srv/dock/x",
        ] {
            assert!(f.check(p).is_err(), "{p} must be refused");
        }
        for p in [
            "/srv/app/config/old.bak",
            "/srv/app2",
            "/srv/data/old",
            "/srv/images/b.img",
            "/srv/other",
            "/srv/docks",
        ] {
            assert_eq!(f.check(p), Ok(()), "{p}");
        }
        // Half an answer must never read as "nothing is in use".
        assert!(read(&SAID.replace("::end\n", "")).is_none());
        assert!(read("::mounts\n::end\n").is_none());
    }

    #[test]
    fn commands_are_only_the_known_ones() {
        let f = read(SAID).unwrap();
        let cache = |p: &str| f.command(&Pick::Cache { path: p.into() });
        assert_eq!(cache("/var/cache/apt/archives").unwrap(), "apt-get clean");
        assert_eq!(
            cache("/root/.npm").unwrap(),
            "cd '/root' && find './.npm' -mindepth 1 -xdev -depth -delete"
        );
        for no in [
            "/var/log",
            "/srv/x",
            "/root/.ollama/models",
            "/var/lib/mysql",
            "/root/.cache/huggingface",
        ] {
            assert!(cache(no).is_err(), "{no}");
        }
        let docker = |n: &str| f.command(&Pick::Docker { name: n.into() });
        assert_eq!(docker("Build cache").unwrap(), "docker builder prune --all --force");
        assert!(docker("Unused volumes").is_err());
        assert!(docker("x; reboot").is_err());
        let odd = Pick::Path {
            path: "/srv/a'b $(x)".into(),
        };
        assert_eq!(
            f.command(&odd).unwrap(),
            r"cd '/srv' && find './a'\''b $(x)' -xdev -depth -delete"
        );
    }

    #[test]
    fn reads_what_happened() {
        let p = Pick::Path { path: "/srv/x".into() };
        let of = |s: &str| result(s, &p);
        assert_eq!(of("::done 0 0 100 20 0\n\n"), (Status::Cleaned, 80 * 1024, None));
        assert_eq!(of("::done 1 1 100 0 40\nfind: denied\n").0, Status::Partly);
        assert_eq!(of("::done 1 1 100 0 100\nfind: denied\n").0, Status::Skipped);
        // The command said yes but the file is still there.
        assert_eq!(of("::done 0 1 100 0 100\n\n").0, Status::Skipped);
        assert_eq!(of("::busy\n/srv/x/a\n").0, Status::Skipped);
        assert_eq!(
            of("::code 0\nTotal reclaimed space: 1.5GB\n"),
            (Status::Cleaned, 1_500_000_000, None)
        );
        assert_eq!(of("::code 0\nTotal:\t2MB\n").1, 2_000_000);
        assert_eq!(of("").0, Status::Partly);
    }
}
