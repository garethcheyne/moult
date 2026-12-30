//! What a server is and which disks it has.

use std::collections::HashMap;

use serde::Serialize;

use crate::Link;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Disk {
    /// The folder where it starts, such as `/` or `/home`.
    pub path: String,
    pub total: u64,
    pub used: u64,
    pub free: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Look {
    pub name: String,
    /// Such as `Debian GNU/Linux 13`.
    pub system: String,
    /// Fullest first.
    pub disks: Vec<Disk>,
    /// Folders that live on another server, which Moult doesn't measure.
    pub network: Vec<String>,
    /// Whether the account can read everything.
    pub admin: bool,
    /// Whether `find` can list sizes. If not, `du` measures instead.
    #[serde(skip)]
    pub full: bool,
    /// Why Moult never deletes on this kind of system, if it doesn't.
    #[serde(rename = "viewOnly")]
    pub view_only: Option<String>,
}

const SCRIPT: &str = r#"echo ::system; uname -s; (. /etc/os-release && echo "$PRETTY_NAME") 2>/dev/null
echo ::name; hostname 2>/dev/null || uname -n
echo ::user; id -u
echo ::find; find / -maxdepth 0 -printf 'yes\n' 2>/dev/null
echo ::kind; if [ -e /etc/pve ] || command -v pveversion >/dev/null 2>&1; then echo proxmox
elif [ -e /etc/synoinfo.conf ] || [ -e /etc/config/qpkg.conf ] || [ -e /etc/unraid-version ] || command -v midclt >/dev/null 2>&1; then echo box; fi
echo ::mounts; cat /proc/mounts 2>/dev/null
echo ::df; df -kPl 2>/dev/null || df -kP 2>/dev/null; echo ::end"#;

pub async fn look(link: &Link) -> Result<Look, String> {
    let out = link.run(SCRIPT).await?.out;
    read(&out).ok_or_else(|| {
        "Moult can’t measure this kind of system. It needs Linux, macOS or another Unix with a normal shell.".into()
    })
}

fn read(out: &str) -> Option<Look> {
    let mut parts: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut now = "";
    for line in out.lines() {
        match line.strip_prefix("::") {
            Some(name) => now = name.trim(),
            None => parts.entry(now).or_default().push(line),
        }
    }
    let part = |name| parts.get(name).map_or(&[][..], |v| v.as_slice());
    let kernel = part("system").first()?.trim();
    if kernel.is_empty() || !out.contains("::end") {
        return None;
    }
    let (disks, network) = disks(part("mounts"), part("df"));
    if disks.is_empty() {
        return None;
    }
    let system = part("system").get(1).map(|s| s.trim()).filter(|s| !s.is_empty());
    Some(Look {
        name: part("name").first().map_or("", |s| s.trim()).into(),
        system: system
            .unwrap_or(if kernel == "Darwin" { "macOS" } else { kernel })
            .into(),
        disks,
        network,
        admin: part("user").first().is_some_and(|s| s.trim() == "0"),
        full: part("find").first() == Some(&"yes"),
        view_only: match part("kind").first().map(|s| s.trim()) {
            Some("proxmox") => Some("This is a Proxmox host, with whole computers on its disks".into()),
            Some("box") => Some("This is a storage box, which looks after its own files".into()),
            _ if kernel != "Linux" => Some("Moult can only delete on Linux servers".into()),
            _ if part("mounts").is_empty() => Some("Moult can’t see how this server’s disks are attached".into()),
            _ => None,
        },
    })
}

const NETWORK: [&str; 9] = [
    "nfs",
    "nfs4",
    "cifs",
    "smb3",
    "smbfs",
    "afpfs",
    "ceph",
    "9p",
    "fuse.sshfs",
];
/// Not storage, or a view of storage that is counted elsewhere.
const NOT_DISKS: [&str; 13] = [
    // Plain "fuse" is a program showing settings as files. Real disks say more, such as fuse.mergerfs.
    "fuse",
    "tmpfs",
    "devtmpfs",
    "ramfs",
    "overlay",
    "aufs",
    "squashfs",
    "iso9660",
    "efivarfs",
    "proc",
    "sysfs",
    "fuse.lxcfs",
    "autofs",
];
/// Storage at these belongs to containers and is part of a disk above it.
const INSIDE: [&str; 9] = [
    "/etc/hosts",
    "/etc/hostname",
    "/etc/resolv.conf",
    "/docker/",
    "/@docker/",
    "/containers/",
    "/containerd/",
    "/kubelet/",
    "/.snapshots",
];

fn disks(mounts: &[&str], df: &[&str]) -> (Vec<Disk>, Vec<String>) {
    let kinds: HashMap<String, &str> = mounts
        .iter()
        .filter_map(|l| {
            let mut w = l.split(' ');
            Some((unescape(w.nth(1)?), w.next()?))
        })
        .collect();
    let mut network: Vec<String> = kinds
        .iter()
        .filter(|(_, k)| NETWORK.contains(k))
        .map(|(p, _)| p.clone())
        .collect();
    network.sort();

    let mut found: Vec<(String, Disk)> = Vec::new();
    for (device, disk) in df.iter().filter_map(|l| df_line(l)) {
        let kind = kinds.get(&disk.path).copied();
        let real = match kind {
            _ if disk.path == "/" => true,
            Some(k) => !NETWORK.contains(&k) && !NOT_DISKS.contains(&k),
            None if !kinds.is_empty() => false,
            // No list of kinds, as on macOS and the BSDs.
            None => {
                let odd = [
                    "devfs",
                    "map ",
                    "tmpfs",
                    "procfs",
                    "fdescfs",
                    "linprocfs",
                    "linsysfs",
                    "//",
                ];
                let system = disk.path.starts_with("/System/Volumes/") && disk.path != "/System/Volumes/Data";
                !odd.iter().any(|o| device.starts_with(o)) && !system && !device.contains(":/")
            }
        };
        let inside = INSIDE.iter().any(|i| disk.path.contains(i));
        if !real || inside || disk.total == 0 || found.iter().any(|(_, d)| d.path == disk.path) {
            continue;
        }
        found.push((device, disk));
    }
    // The same disk can be mounted in several places. Btrfs is the exception:
    // each place there shows different folders.
    found.sort_by_key(|(_, d)| d.path.len());
    let mut kept: Vec<(String, Disk)> = Vec::new();
    for (device, disk) in found {
        let again = kinds.get(&disk.path) != Some(&"btrfs") && kept.iter().any(|(d, _)| *d == device);
        if !again {
            kept.push((device, disk));
        }
    }
    let mut disks: Vec<Disk> = kept.into_iter().map(|(_, d)| d).collect();
    disks.sort_by(|a, b| b.used.cmp(&a.used).then(a.path.cmp(&b.path)));
    (disks, network)
}

/// `device total used free 12% /path`. The device and the path may hold spaces.
fn df_line(line: &str) -> Option<(String, Disk)> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let at = (4..words.len()).find(|&i| {
        (words[i].ends_with('%') || words[i] == "-") && words[i - 3..i].iter().all(|w| w.parse::<i64>().is_ok())
    })?;
    let kb = |i: usize| words[i].parse::<i64>().map_or(0, |n| n.max(0) as u64 * 1024);
    let end = words[at].as_ptr() as usize - line.as_ptr() as usize + words[at].len();
    let path = line[end..].trim_start();
    path.starts_with('/').then(|| {
        (
            words[..at - 3].join(" "),
            Disk {
                path: path.into(),
                total: kb(at - 3),
                used: kb(at - 2),
                free: kb(at - 1),
            },
        )
    })
}

/// `/proc/mounts` writes a space as `\040`.
pub fn unescape(s: &str) -> String {
    [("\\040", " "), ("\\011", "\t"), ("\\012", "\n"), ("\\134", "\\")]
        .iter()
        .fold(s.into(), |s: String, (from, to)| s.replace(from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_real_disks() {
        let out = "::system\nLinux\nDebian GNU/Linux 13\n::name\nbox\n::user\n0\n::find\nyes\n::mounts
/dev/sda1 / ext4 rw 0 0
/dev/sda1 /srv/bind ext4 rw 0 0
tmpfs /run tmpfs rw 0 0
/dev/fuse /etc/pve fuse rw 0 0
/dev/sdb /media/my\\040disk xfs rw 0 0
/dev/sdc /pool btrfs rw 0 0
/dev/sdc /pool/photos btrfs rw 0 0
nas:/x /mnt/nas nfs4 rw 0 0
overlay /var/lib/docker/overlay2/a/merged overlay rw 0 0
::df
Filesystem 1024-blocks Used Available Capacity Mounted on
/dev/sda1 1000 500 400 56% /
/dev/sda1 1000 500 400 56% /etc/hosts
/dev/sda1 1000 500 400 56% /srv/bind
tmpfs 100 0 100 0% /run
/dev/fuse 100 1 99 1% /etc/pve
/dev/sdb 9000 8000 1000 89% /media/my disk
/dev/sdc 700 70 630 10% /pool
/dev/sdc 700 70 630 10% /pool/photos
nas:/x 700 70 630 10% /mnt/nas
overlay 1000 500 400 56% /var/lib/docker/overlay2/a/merged
::end";
        let l = read(out).unwrap();
        let paths: Vec<_> = l.disks.iter().map(|d| d.path.as_str()).collect();
        assert_eq!(paths, ["/media/my disk", "/", "/pool", "/pool/photos"]);
        assert_eq!(l.network, ["/mnt/nas"]);
        assert_eq!(
            (l.system.as_str(), l.admin, l.full),
            ("Debian GNU/Linux 13", true, true)
        );
        assert_eq!(l.disks[1].used, 500 * 1024);
        assert_eq!(l.view_only, None);
        let pve = read(&out.replace("::mounts", "::kind\nproxmox\n::mounts")).unwrap();
        assert!(pve.view_only.is_some());
    }

    #[test]
    fn reads_macos_and_refuses_what_is_not_unix() {
        let out = "::system\nDarwin\n::name\nmac\n::user\n501\n::find\n::mounts\n::df
Filesystem 1024-blocks Used Available Capacity Mounted on
/dev/disk3s1s1 900 10 400 3% /
devfs 200 200 0 100% /dev
/dev/disk3s6 900 1 400 1% /System/Volumes/VM
/dev/disk3s5 900 480 400 55% /System/Volumes/Data
map auto_home 0 0 0 100% /System/Volumes/Data/home
//me@nas/share 900 480 400 55% /Volumes/share
::end";
        let l = read(out).unwrap();
        let paths: Vec<_> = l.disks.iter().map(|d| d.path.as_str()).collect();
        assert_eq!(paths, ["/System/Volumes/Data", "/"]);
        assert_eq!((l.system.as_str(), l.admin, l.full), ("macOS", false, false));
        assert!(l.view_only.is_some());
        assert!(read("'sh' is not recognized").is_none());
        assert!(read("").is_none());
    }
}
