//! Docker storage, from Docker's own reports. Never starts Docker.

use std::{
    env, fs,
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::{quiet, Area, Clean, Event, Item, Safety};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    NotInstalled,
    NotRunning,
    Ready,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerReport {
    pub state: State,
    /// The engine that was asked, so that a command goes to the same one.
    pub context: String,
    /// Docker Desktop's virtual disk, if found.
    pub disk_path: Option<PathBuf>,
    /// What that disk takes up in Windows.
    pub disk_bytes: Option<u64>,
    /// What the files inside it add up to.
    pub used_bytes: Option<u64>,
    /// Docker runs, but didn't say what it holds.
    pub unknown: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Usage {
    #[serde(default)]
    images: Vec<Image>,
    #[serde(default)]
    containers: Vec<Container>,
    #[serde(default)]
    volumes: Vec<Volume>,
    #[serde(default)]
    build_cache: Vec<BuildCache>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Image {
    containers: String,
    #[serde(rename = "ID")]
    id: String,
    repository: String,
    tag: String,
    unique_size: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Container {
    size: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Volume {
    name: String,
    links: String,
    size: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct BuildCache {
    size: String,
    in_use: String,
    shared: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Summary {
    #[serde(rename = "Type")]
    kind: String,
    size: String,
}

pub fn scan(emit: &(dyn Fn(Event) + Sync)) -> DockerReport {
    let disk = virtual_disk();
    let mut report = DockerReport {
        state: State::NotInstalled,
        context: String::new(),
        disk_bytes: disk.as_ref().map(|d| d.1),
        disk_path: disk.map(|d| d.0),
        used_bytes: None,
        unknown: false,
    };
    // `info` succeeds only if the engine answers.
    let mut info = quiet("docker");
    info.args(["info", "--format", "{{.OperatingSystem}}"]);
    let desktop = match output(info, 20) {
        Run::Missing => return report,
        Run::Failed => {
            report.state = State::NotRunning;
            return report;
        }
        Run::Ok(os) => os.trim() == "Docker Desktop",
    };
    report.state = State::Ready;
    report.context = context();
    if !desktop {
        // Another engine, maybe on another computer: this PC's disk isn't its disk.
        report.disk_bytes = None;
        report.disk_path = None;
    }

    let df = |args: &[&str]| {
        let mut c = quiet("docker");
        c.args(["system", "df"]).args(args).args(["--format", "{{json .}}"]);
        match output(c, 120) {
            Run::Ok(s) => s,
            _ => String::new(),
        }
    };
    let (detail, summary, used) = std::thread::scope(|s| {
        let detail = s.spawn(|| df(&["-v"]));
        let used = s.spawn(|| {
            if desktop && report.disk_bytes.is_some() {
                used_inside()
            } else {
                None
            }
        });
        let summary = df(&[]);
        (detail.join().unwrap_or_default(), summary, used.join().ok().flatten())
    });
    report.used_bytes = used;
    let images_total = summary
        .lines()
        .filter_map(|l| serde_json::from_str::<Summary>(l).ok())
        .find(|s| s.kind == "Images")
        .map_or(0, |s| bytes(&s.size));
    match serde_json::from_str::<Usage>(&detail) {
        Ok(u) => {
            let pulled = pulled(&u, &report.context);
            items(&u, images_total, &report.context, &pulled)
                .into_iter()
                .for_each(|i| emit(Event::Item(i)));
        }
        Err(_) => report.unknown = true,
    }
    if let (Some(disk), Some(used), Some(path)) = (report.disk_bytes, used, &report.disk_path) {
        let gap = disk.saturating_sub(used);
        if gap > 0 {
            let mut i = item(
                "Virtual disk",
                "Trapped free space",
                gap,
                Safety::Compact,
                "Compacting returns it to Windows",
            );
            i.path = Some(path.clone());
            emit(Event::Item(i));
        }
    }
    report
}

/// Images with no name that came from a registry. A newer version took their name, or they
/// were pulled by their number. `None` if Docker didn't say.
fn pulled(u: &Usage, context: &str) -> Option<Vec<String>> {
    let nameless = u
        .images
        .iter()
        .filter(|i| i.repository == "<none>" && i.containers == "0");
    let ids: Vec<&str> = nameless.map(|i| i.id.as_str()).collect();
    if ids.is_empty() {
        return Some(Vec::new());
    }
    let mut c = quiet("docker");
    let format = "{{.Id}} {{len .RepoDigests}}";
    c.args(["--context", context, "image", "inspect", "--format", format])
        .args(ids);
    let Run::Ok(out) = output(c, 60) else { return None };
    let known = out.lines().filter_map(|l| l.split_once(' '));
    Some(known.filter(|(_, n)| *n != "0").map(|(id, _)| id.into()).collect())
}

fn item(group: &str, name: &str, bytes: u64, safety: Safety, note: &str) -> Item {
    Item {
        id: format!("docker|{group}|{name}"),
        area: Area::Docker,
        group: group.into(),
        name: name.into(),
        path: None,
        bytes,
        safety,
        clean: Clean::No,
        note: note.into(),
        command: None,
        last_active: None,
        shared: false,
        unreadable: 0,
    }
}

fn items(u: &Usage, images_total: u64, context: &str, pulled: &Option<Vec<String>>) -> Vec<Item> {
    let run = |args: String| Some(format!("docker --context {context} {args}"));
    let mut out = Vec::new();
    // Images share layers, so an unused image frees only its unique part.
    let mut unused = 0;
    for i in u.images.iter().filter(|i| i.containers == "0") {
        let size = bytes(&i.unique_size);
        unused += size;
        let short = i.id.trim_start_matches("sha256:").get(..12).unwrap_or(&i.id);
        let untagged = i.repository == "<none>";
        let name = if untagged {
            format!("Untagged {short}")
        } else {
            format!("{}:{}", i.repository, i.tag)
        };
        let built = pulled
            .as_ref()
            .is_some_and(|p| !p.iter().any(|id| id.ends_with(i.id.trim_start_matches("sha256:"))));
        let (safety, note) = if untagged && built {
            (Safety::Rebuild, "Left over from an earlier build")
        } else if untagged {
            (
                Safety::Data,
                "An older version you pulled, which may be hard to find again",
            )
        } else {
            (Safety::Data, "Pull it again, or rebuild it if you made it")
        };
        let mut it = item("Unused images", &name, size, safety, note);
        it.command = run(format!("image rm {}", if i.tag == "<none>" { short } else { &name }));
        if untagged && built {
            it.clean = Clean::CommandOnly;
        }
        out.push(it);
    }
    out.push(item(
        "In use",
        "Images",
        images_total.saturating_sub(unused),
        Safety::Keep,
        "Used by containers",
    ));
    let containers = u.containers.iter().map(|c| bytes(&c.size)).sum();
    out.push(item(
        "In use",
        "Containers",
        containers,
        Safety::Keep,
        "Files written by containers",
    ));
    let used = u
        .volumes
        .iter()
        .filter(|v| v.links != "0")
        .map(|v| bytes(&v.size))
        .sum();
    out.push(item("In use", "Volumes", used, Safety::Keep, "Used by containers"));
    for v in u.volumes.iter().filter(|v| v.links == "0") {
        let mut it = item(
            "Unused volumes",
            &v.name,
            bytes(&v.size),
            Safety::Data,
            "May hold a database",
        );
        it.command = run(format!("volume rm {}", v.name));
        out.push(it);
    }
    // Shared entries are also counted as image layers.
    let cache = u
        .build_cache
        .iter()
        .filter(|b| b.in_use == "false" && b.shared == "false")
        .map(|b| bytes(&b.size))
        .sum();
    let mut it = item(
        "Build cache",
        "Build cache",
        cache,
        Safety::Rebuild,
        "Next image build is slower",
    );
    it.command = run("builder prune --all --force".into());
    it.clean = Clean::CommandOnly;
    out.push(it);
    out.retain(|i| i.bytes > 0);
    out
}

/// Reads Docker's sizes, such as `2.09GB` or `237MB (virtual 1.2GB)`. Units are decimal.
pub fn bytes(s: &str) -> u64 {
    let s = s.split_whitespace().next().unwrap_or("");
    let split = s.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(s.len());
    let unit = match s[split..].to_ascii_lowercase().as_str() {
        "" | "b" => 1.0,
        "kb" => 1e3,
        "mb" => 1e6,
        "gb" => 1e9,
        "tb" => 1e12,
        _ => return 0,
    };
    (s[..split].parse::<f64>().unwrap_or(0.0) * unit).max(0.0) as u64
}

fn context() -> String {
    let mut c = quiet("docker");
    c.args(["context", "show"]);
    match output(c, 20) {
        Run::Ok(s) if !s.trim().is_empty() => s.trim().into(),
        _ => "default".into(),
    }
}

/// The engine's name and virtual disk, if Docker Desktop is running on this PC.
pub fn desktop() -> Option<(String, PathBuf)> {
    let mut info = quiet("docker");
    info.args(["info", "--format", "{{.OperatingSystem}}"]);
    match output(info, 20) {
        Run::Ok(os) if os.trim() == "Docker Desktop" => Some((context(), virtual_disk()?.0)),
        _ => None,
    }
}

/// Where Docker Desktop keeps its disk, if someone moved it.
pub fn moved_to() -> Option<PathBuf> {
    let settings = PathBuf::from(env::var_os("APPDATA")?).join(r"Docker\settings-store.json");
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(settings).ok()?).ok()?;
    let dir = PathBuf::from(v.get("CustomWslDistroDir")?.as_str()?);
    dir.is_absolute().then_some(dir)
}

fn virtual_disk() -> Option<(PathBuf, u64)> {
    let mut dirs: Vec<PathBuf> = moved_to().into_iter().collect();
    dirs.push(PathBuf::from(env::var_os("LOCALAPPDATA")?).join(r"Docker\wsl"));
    dirs.iter()
        .flat_map(|d| [r"disk\docker_data.vhdx", r"data\ext4.vhdx"].map(|f| d.join(f)))
        .find_map(|p| fs::metadata(&p).ok().map(|m| (on_disk(&p).unwrap_or(m.len()), p)))
        .map(|(size, p)| (p, size))
}

/// What a file takes up, which is less than its length if Windows left out empty parts.
#[cfg(windows)]
fn on_disk(path: &std::path::Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::{GetLastError, SetLastError},
        Storage::FileSystem::GetCompressedFileSizeW,
    };
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut high = 0;
    // SAFETY: the name ends in a null and `high` outlives the call.
    unsafe {
        SetLastError(0);
        let low = GetCompressedFileSizeW(name.as_ptr(), &mut high);
        (low != u32::MAX || GetLastError() == 0).then(|| u64::from(high) << 32 | u64::from(low))
    }
}
#[cfg(not(windows))]
fn on_disk(_: &std::path::Path) -> Option<u64> {
    None
}

/// Bytes in use inside the virtual disk. Only called while Docker is running.
fn used_inside() -> Option<u64> {
    let mut c = quiet("wsl.exe");
    c.args(["-d", "docker-desktop", "-e", "df", "-k", "/mnt/docker-desktop-disk"]);
    match output(c, 20) {
        Run::Ok(s) => df_used(&s),
        _ => None,
    }
}

fn df_used(s: &str) -> Option<u64> {
    let line = s.lines().find(|l| l.trim_end().ends_with("/mnt/docker-desktop-disk"))?;
    Some(line.split_whitespace().nth(2)?.parse::<u64>().ok()? * 1024)
}

enum Run {
    Missing,
    Failed,
    Ok(String),
}

/// Runs a command, giving up after `secs` so a hung engine can't hang the scan.
fn output(mut c: Command, secs: u64) -> Run {
    use std::{io::Read, process::Stdio};
    let mut child = match c.stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
        Ok(c) => c,
        Err(_) => return Run::Missing,
    };
    let mut pipe = child.stdout.take().expect("stdout is piped");
    let reader = std::thread::spawn(move || {
        let mut b = Vec::new();
        pipe.read_to_end(&mut b).map(|_| b).unwrap_or_default()
    });
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => {
                return Run::Ok(String::from_utf8_lossy(&reader.join().unwrap_or_default()).into_owned())
            }
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(25)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Run::Failed;
            }
            _ => return Run::Failed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(bytes("2.5GB"), 2_500_000_000);
        assert_eq!(bytes("914B"), 914);
        assert_eq!(bytes("0B"), 0);
        assert_eq!(bytes("237MB (virtual 1.2GB)"), 237_000_000);
        assert_eq!(bytes("1.5kB"), 1500);
        assert_eq!(bytes("N/A"), 0);
    }

    #[test]
    fn df_line() {
        let s = "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/sdd 1055762868 64266628 937792768 6% /mnt/docker-desktop-disk\n";
        assert_eq!(df_used(s), Some(64266628 * 1024));
    }

    #[test]
    fn unused_volumes_are_always_the_users_data() {
        let u: Usage = serde_json::from_str(
            r#"{"Images":[{"Containers":"0","ID":"sha256:0123456789abcdef","Repository":"<none>","Tag":"<none>","UniqueSize":"1GB"}],
                "Containers":[],"BuildCache":[{"Size":"2GB","InUse":"false","Shared":"true"}],
                "Volumes":[{"Name":"db","Links":"0","Size":"3GB"},{"Name":"live","Links":"1","Size":"4GB"}]}"#,
        )
        .unwrap();
        let v = items(&u, 5_000_000_000, "desktop-linux", &Some(Vec::new()));
        for pulled in [Some(vec!["sha256:0123456789abcdef".to_string()]), None] {
            let v = items(&u, 5_000_000_000, "desktop-linux", &pulled);
            let old = v.iter().find(|i| i.name.starts_with("Untagged")).unwrap();
            assert_eq!((old.safety, old.clean), (Safety::Data, Clean::No));
        }
        let get = |n: &str| v.iter().find(|i| i.name == n).unwrap();
        assert_eq!((get("db").safety, get("db").clean), (Safety::Data, Clean::No));
        assert_eq!(
            get("db").command.as_deref(),
            Some("docker --context desktop-linux volume rm db")
        );
        assert_eq!(
            (get("Volumes").safety, get("Volumes").bytes),
            (Safety::Keep, 4_000_000_000)
        );
        assert_eq!(get("Images").bytes, 4_000_000_000);
        assert_eq!(get("Untagged 0123456789ab").safety, Safety::Rebuild);
        assert!(!v.iter().any(|i| i.group == "Build cache"));
    }
}
