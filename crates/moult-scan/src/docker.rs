//! Docker storage, from Docker's own reports. Never starts Docker.

use std::{env, fs, path::PathBuf, process::Command, time::Duration};

use serde::{Deserialize, Serialize};

use crate::{
    quiet,
    run::{run, Halt, Stop},
    Area, Clean, Event, Item, Safety,
};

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
    #[serde(rename = "ID")]
    id: String,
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
            let stopped = stopped(&report.context);
            items(&u, images_total, &report.context, &pulled, &stopped)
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

/// A container that isn't running and that nothing will start again by itself.
#[derive(Debug, PartialEq)]
struct Stopped {
    id: String,
    name: String,
    image: String,
    /// The Compose project it belongs to, or nothing.
    project: String,
    /// When it stopped, or was made if it never ran. Unix milliseconds.
    since: Option<u64>,
}

/// The group stopped containers are listed under.
pub const STOPPED: &str = "Stopped containers";

/// Empty if Docker didn't say, so they stay under "In use".
fn stopped(context: &str) -> Vec<Stopped> {
    let mut c = quiet("docker");
    c.args(["--context", context, "ps", "--all", "--quiet", "--no-trunc"]);
    c.args(["exited", "created", "dead"].map(|s| format!("--filter=status={s}")));
    let Run::Ok(ids) = output(c, 60) else { return Vec::new() };
    if ids.trim().is_empty() {
        return Vec::new();
    }
    let mut c = quiet("docker");
    let format = "{{.Id}}\t{{.State.FinishedAt}}\t{{.Created}}\t{{.Name}}\t{{.Config.Image}}\t{{index .Config.Labels \"com.docker.compose.project\"}}";
    c.args(["--context", context, "container", "inspect", "--format", format])
        .args(ids.split_whitespace());
    match output(c, 60) {
        Run::Ok(out) => out.lines().filter_map(stopped_line).collect(),
        _ => Vec::new(),
    }
}

fn stopped_line(line: &str) -> Option<Stopped> {
    let mut parts = line.split('\t');
    let id = parts.next()?.get(..12)?;
    let (ended, made) = (parts.next()?, parts.next()?);
    let name = parts.next()?.trim_start_matches('/');
    let image = parts.next()?;
    id.chars().all(|c| c.is_ascii_hexdigit()).then(|| Stopped {
        id: id.into(),
        name: name.into(),
        image: image.into(),
        project: parts.next().unwrap_or_default().trim().into(),
        // Docker says year 1 when it never ran.
        since: when(ended).or_else(|| when(made)),
    })
}

/// Reads Docker's times, such as `2026-12-22T19:33:16.07994Z`, always in UTC.
fn when(s: &str) -> Option<u64> {
    let (date, time) = s.trim().strip_suffix('Z')?.split_once('T')?;
    let numbers = |s: &str, by: char| -> Option<Vec<i64>> { s.split(by).map(|n| n.parse().ok()).collect() };
    let (d, t) = (numbers(date, '-')?, numbers(time.split('.').next()?, ':')?);
    let ([y, m, d], [hour, min, sec]) = (<[i64; 3]>::try_from(d).ok()?, <[i64; 3]>::try_from(t).ok()?);
    if y < 1970 || !(1..=12).contains(&m) {
        return None;
    }
    // Days since 1970, counting years from March so that a leap day comes last.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + d - 1 - 719_468;
    u64::try_from(((days * 24 + hour) * 60 + min) * 60_000 + sec * 1000).ok()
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
        elsewhere: 0,
        shared: false,
        unreadable: 0,
    }
}

fn items(u: &Usage, images_total: u64, context: &str, pulled: &Option<Vec<String>>, stopped: &[Stopped]) -> Vec<Item> {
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
    let is = |c: &Container, s: &Stopped| c.id.starts_with(&s.id);
    let running = u.containers.iter().filter(|c| !stopped.iter().any(|s| is(c, s)));
    let containers = running.map(|c| bytes(&c.size)).sum();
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
    // Listed however small: what they hold on to, such as an image, can be far bigger.
    for s in stopped {
        let size = u.containers.iter().find(|c| is(c, s)).map_or(0, |c| bytes(&c.size));
        let part = if s.project.is_empty() {
            String::new()
        } else {
            format!("Part of {}. ", s.project)
        };
        // Without the long fingerprint some are pinned to.
        let image = s.image.split('@').next().unwrap_or_default();
        let note = format!("{part}Made from {image}");
        let mut it = item(STOPPED, &s.name, size, Safety::Data, &note);
        // By number: another container could take the name.
        it.command = run(format!("container rm {}", s.id));
        it.last_active = s.since;
        out.push(it);
    }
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
    match run(&mut c, None, Duration::from_secs(secs), Halt::All) {
        Err(Stop::Start(_)) => Run::Missing,
        Ok(d) if d.ok() => Run::Ok(d.out),
        _ => Run::Failed,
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
    fn times() {
        assert_eq!(when("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(when("2024-02-29T12:30:05.5Z"), Some(1_709_209_805_000));
        assert_eq!(when("2026-12-22T19:33:16.079940618Z"), Some(1_797_967_996_000));
        assert_eq!(when("0001-01-01T00:00:00Z"), None);
        assert_eq!(when("yesterday"), None);
    }

    #[test]
    fn stopped_containers_are_listed_apart_and_need_a_decision() {
        let id = "0123456789abcdef";
        let line =
            format!("{id}\t0001-01-01T00:00:00Z\t2024-02-29T12:30:05Z\t/shop-db-1\tpostgres:16@sha256:5a5a\tshop");
        let s = stopped_line(&line).unwrap();
        assert_eq!((s.name.as_str(), s.since), ("shop-db-1", Some(1_709_209_805_000)));
        assert_eq!(stopped_line("--force\tx\tx\tx\tx\t"), None);
        let u: Usage = serde_json::from_str(
            r#"{"Containers":[{"ID":"0123456789ab","Size":"5MB (virtual 1GB)"},{"ID":"ffff456789ab","Size":"7MB"}]}"#,
        )
        .unwrap();
        let v = items(&u, 0, "default", &None, &[s]);
        let old = v.iter().find(|i| i.group == STOPPED).unwrap();
        assert_eq!((old.bytes, old.safety, old.clean), (5_000_000, Safety::Data, Clean::No));
        assert_eq!(old.note, "Part of shop. Made from postgres:16");
        assert_eq!(
            old.command.as_deref(),
            Some("docker --context default container rm 0123456789ab")
        );
        assert_eq!(v.iter().find(|i| i.name == "Containers").unwrap().bytes, 7_000_000);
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
        let v = items(&u, 5_000_000_000, "desktop-linux", &Some(Vec::new()), &[]);
        for pulled in [Some(vec!["sha256:0123456789abcdef".to_string()]), None] {
            let v = items(&u, 5_000_000_000, "desktop-linux", &pulled, &[]);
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
