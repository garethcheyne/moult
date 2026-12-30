//! Places on a server that Moult knows, and what each costs to get back.

use std::path::Path;

use moult_scan::{Area, Clean, Item, Safety, Tree};

use crate::Link;

use Safety::{Data, Download, Keep, Rebuild};

/// `~` stands for every home folder.
const PLACES: &[(&str, &str, &str, Safety, &str)] = &[
    (
        "/var/cache/apt/archives",
        "System",
        "apt packages",
        Download,
        "installers that are already installed",
    ),
    (
        "/var/cache/dnf",
        "System",
        "dnf packages",
        Download,
        "package lists and installers",
    ),
    (
        "/var/cache/yum",
        "System",
        "yum packages",
        Download,
        "package lists and installers",
    ),
    (
        "/var/cache/zypp",
        "System",
        "zypper packages",
        Download,
        "package lists and installers",
    ),
    (
        "/var/cache/pacman/pkg",
        "System",
        "pacman packages",
        Download,
        "also used to go back to an older version",
    ),
    (
        "/var/cache/apk",
        "System",
        "apk packages",
        Download,
        "package lists and installers",
    ),
    (
        "/var/log",
        "System",
        "Logs",
        Data,
        "the server’s own history, useful after a problem",
    ),
    (
        "/var/lib/systemd/coredump",
        "System",
        "Crash dumps",
        Data,
        "only needed to look into a crash",
    ),
    (
        "/var/crash",
        "System",
        "Crash dumps",
        Data,
        "only needed to look into a crash",
    ),
    (
        "/tmp",
        "System",
        "Temporary files",
        Data,
        "running programs may be using some",
    ),
    (
        "/var/tmp",
        "System",
        "Long-lived temporary files",
        Data,
        "kept when the server restarts",
    ),
    ("/var/lib/snapd", "System", "Snap apps", Keep, "installed apps"),
    ("/var/lib/flatpak", "System", "Flatpak apps", Keep, "installed apps"),
    (
        "/var/lib/docker",
        "Containers",
        "Docker storage",
        Keep,
        "images, containers and volumes. Only Docker should change it",
    ),
    (
        "/var/lib/containerd",
        "Containers",
        "containerd storage",
        Keep,
        "images and containers",
    ),
    (
        "/var/lib/containers",
        "Containers",
        "Podman storage",
        Keep,
        "images, containers and volumes",
    ),
    (
        "/var/lib/rancher",
        "Containers",
        "Kubernetes storage",
        Keep,
        "images and cluster data",
    ),
    (
        "/var/lib/lxc",
        "Virtual machines",
        "LXC containers",
        Keep,
        "whole systems",
    ),
    (
        "/var/lib/lxd",
        "Virtual machines",
        "LXD containers",
        Keep,
        "whole systems",
    ),
    (
        "/var/lib/incus",
        "Virtual machines",
        "Incus containers",
        Keep,
        "whole systems",
    ),
    (
        "/var/lib/libvirt/images",
        "Virtual machines",
        "Virtual machine disks",
        Keep,
        "each one is a whole computer",
    ),
    (
        "/var/lib/vz/images",
        "Virtual machines",
        "Virtual machine disks",
        Keep,
        "each one is a whole computer",
    ),
    (
        "/var/lib/vz/dump",
        "Virtual machines",
        "Virtual machine backups",
        Data,
        "check that newer ones exist",
    ),
    (
        "/var/lib/vz/template",
        "Virtual machines",
        "Install images and templates",
        Download,
        "only needed to make new machines",
    ),
    ("/var/lib/postgresql", "Databases", "PostgreSQL", Keep, "live data"),
    ("/var/lib/mysql", "Databases", "MySQL or MariaDB", Keep, "live data"),
    ("/var/lib/mongodb", "Databases", "MongoDB", Keep, "live data"),
    ("/var/lib/redis", "Databases", "Redis", Keep, "live data"),
    (
        "~/.local/share/Trash",
        "Home folders",
        "Trash",
        Data,
        "deleted files that can still be restored",
    ),
    (
        "~/.Trash",
        "Home folders",
        "Trash",
        Data,
        "deleted files that can still be restored",
    ),
    ("~/.npm", "Developer caches", "npm cache", Download, "packages"),
    ("~/.cache/yarn", "Developer caches", "Yarn cache", Download, "packages"),
    (
        "~/.local/share/pnpm/store",
        "Developer caches",
        "pnpm store",
        Download,
        "packages, shared with projects",
    ),
    ("~/.cache/pip", "Developer caches", "pip cache", Download, "packages"),
    ("~/.cache/uv", "Developer caches", "uv cache", Download, "packages"),
    (
        "~/.cache/go-build",
        "Developer caches",
        "Go build cache",
        Rebuild,
        "made again by the next build",
    ),
    ("~/go/pkg/mod", "Developer caches", "Go modules", Download, "packages"),
    (
        "~/.cargo/registry",
        "Developer caches",
        "Cargo packages",
        Download,
        "packages",
    ),
    (
        "~/.gradle/caches",
        "Developer caches",
        "Gradle cache",
        Download,
        "packages and build output",
    ),
    (
        "~/.m2/repository",
        "Developer caches",
        "Maven packages",
        Data,
        "may hold packages you built yourself",
    ),
    (
        "~/.nuget/packages",
        "Developer caches",
        "NuGet packages",
        Download,
        "packages",
    ),
    (
        "~/.cache/huggingface",
        "Developer caches",
        "Hugging Face models",
        Download,
        "large downloads",
    ),
    (
        "~/.ollama/models",
        "Developer caches",
        "Ollama models",
        Download,
        "large downloads, except models you made",
    ),
    (
        "~/.composer/cache",
        "Developer caches",
        "Composer cache",
        Download,
        "packages",
    ),
    (
        "~/Library/Caches",
        "Home folders",
        "App caches",
        Rebuild,
        "apps make them again",
    ),
    (
        "~/Library/Developer/Xcode/DerivedData",
        "Developer caches",
        "Xcode build output",
        Rebuild,
        "made again by the next build",
    ),
];

/// The name and label of a known place, from its path alone.
pub fn which(path: &str) -> Option<(&'static str, Safety)> {
    let home = |h: &str| {
        let user = ["/home/", "/Users/", "/var/home/"]
            .iter()
            .find_map(|p| h.strip_prefix(p));
        h == "/root" || h == "/var/root" || user.is_some_and(|u| !u.is_empty() && !u.contains('/'))
    };
    let hit = PLACES.iter().find(|(place, ..)| match place.strip_prefix('~') {
        Some(rest) => path.strip_suffix(rest).is_some_and(home),
        None => path == *place,
    });
    hit.map(|(_, _, name, safety, _)| (*name, *safety))
}

/// Known places on a measured disk, largest first.
pub fn known(tree: &Tree) -> Vec<Item> {
    // On macOS everything of the user's sits below this.
    let bases = ["", "/System/Volumes/Data"];
    let mut homes = Vec::new();
    for base in bases {
        homes.extend(["/root", "/var/root"].map(|h| format!("{base}{h}")));
        for parent in ["/home", "/Users", "/var/home"] {
            let list = tree.list(Path::new(&format!("{base}{parent}")), usize::MAX);
            let folders = list.into_iter().flat_map(|e| e.children).filter(|c| c.folder);
            homes.extend(folders.map(|c| c.path.to_string_lossy().into_owned()));
        }
    }
    let mut out = Vec::new();
    for (place, group, name, safety, note) in PLACES {
        let (paths, home): (Vec<String>, _) = match place.strip_prefix('~') {
            Some(rest) => (homes.iter().map(|h| format!("{h}{rest}")).collect(), true),
            None => (bases.map(|b| format!("{b}{place}")).into(), false),
        };
        for path in paths {
            let bytes = tree.size(Path::new(&path));
            if bytes == 0 {
                continue;
            }
            let owner = path.strip_suffix(&place[1..]).and_then(|h| h.rsplit('/').next());
            let note = match owner.filter(|_| home) {
                Some(o) => format!("{note}, in {o}’s home folder"),
                None => note.to_string(),
            };
            out.push(item(Area::Cache, group, name, Some(&path), bytes, *safety, note));
        }
    }
    out.sort_by_key(|i| std::cmp::Reverse(i.bytes));
    out
}

fn item(area: Area, group: &str, name: &str, path: Option<&str>, bytes: u64, safety: Safety, note: String) -> Item {
    Item {
        id: path.map_or_else(|| format!("{group}/{name}"), Into::into),
        area,
        group: group.into(),
        name: name.into(),
        path: path.map(Into::into),
        bytes,
        safety,
        // Looking never offers to delete. `moult_clean::server::offer` does.
        clean: Clean::No,
        note,
        command: None,
        last_active: None,
        elsewhere: 0,
        shared: false,
        unreadable: 0,
    }
}

/// What Docker or Podman says could go. Empty without it, or if the account may not ask.
pub async fn docker(link: &Link) -> Vec<Item> {
    const ASK: &str = "system df --format '{{.Type}}|{{.Reclaimable}}' 2>/dev/null";
    let script = format!("docker {ASK} || podman {ASK}; exit 0");
    link.run(&script)
        .await
        .map_or_else(|_| Vec::new(), |o| read_docker(&o.out))
}

fn read_docker(out: &str) -> Vec<Item> {
    let line = |l: &str| {
        let (kind, free) = l.trim().split_once('|')?;
        let bytes = moult_scan::docker::bytes(free);
        let (name, safety, note) = match kind {
            "Images" => (
                "Unused images",
                Download,
                "no container uses them. Images made on this server must be built again",
            ),
            "Containers" => (
                "Stopped containers",
                Data,
                "changes made inside them are lost with them",
            ),
            "Local Volumes" => ("Unused volumes", Data, "may hold databases"),
            "Build Cache" => ("Build cache", Rebuild, "made again by the next build"),
            _ => return None,
        };
        (bytes > 0).then(|| item(Area::Docker, "Inside Docker", name, None, bytes, safety, note.into()))
    };
    out.lines().filter_map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use moult_scan::Builder;

    #[test]
    fn finds_known_places_in_every_home() {
        let mb = 1 << 20;
        let folders = [
            ("/", 90),
            ("/home", 30),
            ("/home/ann", 20),
            ("/home/ann/.npm", 20),
            ("/home/bo", 10),
            ("/home/bo/.npm", 10),
            ("/root", 5),
            ("/root/.cache", 5),
            ("/root/.cache/pip", 5),
            ("/var", 40),
            ("/var/log", 40),
        ];
        let folders = folders.map(|(p, n)| (p.to_string(), n * mb));
        let items = known(&Builder::totals("/", &folders, &[], 0));
        let got: Vec<_> = items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(got, ["/var/log", "/home/ann/.npm", "/home/bo/.npm", "/root/.cache/pip"]);
        assert!(items[1].note.ends_with("in ann’s home folder"), "{}", items[1].note);
        assert!(items.iter().all(|i| i.clean == Clean::No));
    }

    #[test]
    fn a_known_place_must_be_in_a_real_home() {
        assert_eq!(which("/root/.npm"), Some(("npm cache", Download)));
        assert_eq!(which("/home/ann/.npm"), Some(("npm cache", Download)));
        assert_eq!(which("/var/log"), Some(("Logs", Data)));
        for no in [
            "/home/.npm",
            "/home/a/b/.npm",
            "/srv/.npm",
            "/var/log/x",
            "/home/ann/.npm/",
        ] {
            assert_eq!(which(no), None, "{no}");
        }
    }

    #[test]
    fn unused_volumes_need_a_look() {
        let items = read_docker("Images|1.5GB (80%)\nContainers|0B (0%)\nLocal Volumes|2GB (10%)\nBuild Cache|3GB\n");
        let got: Vec<_> = items.iter().map(|i| (i.name.as_str(), i.safety)).collect();
        assert_eq!(
            got,
            [
                ("Unused images", Download),
                ("Unused volumes", Data),
                ("Build cache", Rebuild)
            ]
        );
    }
}
