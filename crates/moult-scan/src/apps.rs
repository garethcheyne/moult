//! Which app a folder belongs to, from Windows' own lists of installed apps.
//!
//! A folder is matched by the app's recorded install folder, by a short list
//! of well-known data folders, or by having exactly the app's name in a place
//! where apps keep their data. Close matches are left out: a wrong name next to
//! an Uninstall button is worse than none.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    env, fs,
    path::{Path, PathBuf},
};

use serde::Serialize;

#[derive(Debug, Clone, Default)]
pub struct App {
    pub id: String,
    pub name: String,
    pub publisher: String,
    /// The command Windows would run to uninstall it.
    pub uninstall: Option<String>,
    /// From the Microsoft Store, or packaged like it.
    pub store: bool,
    location: Option<PathBuf>,
    /// Where its icon is, when it didn't record a location.
    hint: Option<PathBuf>,
}

/// A folder that belongs to an app.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Owned {
    pub path: PathBuf,
    /// The app's name, without its version.
    pub app: String,
    /// Set if Windows lists the app as installed.
    pub id: Option<String>,
    /// The program itself, rather than its data.
    pub program: bool,
    /// A desktop app that Windows doesn't list, so this may be left over.
    pub missing: bool,
}

/// Data folders whose name differs from the app's: folder, app, and whether the
/// app always appears in Windows' list when it is installed.
const KNOWN: &[(&str, &str, bool)] = &[
    (".vscode", "Visual Studio Code", true),
    (".vscode-shared", "Visual Studio Code", true),
    ("Code", "Visual Studio Code", true),
    (".vscode-insiders", "Visual Studio Code Insiders", true),
    (".cursor", "Cursor", true),
    (".windsurf", "Windsurf", true),
    (".docker", "Docker Desktop", true),
    ("Docker", "Docker Desktop", true),
    ("DockerDesktop", "Docker Desktop", true),
    ("docker-secrets-engine", "Docker Desktop", true),
    (".lmstudio", "LM Studio", true),
    (".ollama", "Ollama", true),
    (".android", "Android Studio", false),
    ("vlc", "VLC media player", true),
    ("Zoom", "Zoom Workplace", true),
    ("AnyDesk", "AnyDesk", false),
    ("Steam", "Steam", true),
    ("Epic", "Epic Games Launcher", true),
    ("StorageExplorer", "Microsoft Azure Storage Explorer", true),
    ("PowerToys", "PowerToys", true),
    (".azure", "Microsoft Azure CLI", false),
    (".azd", "Azure Developer CLI", false),
    (".powerapps-cli", "Microsoft PowerApps CLI", false),
    (".cargo", "Rustup", false),
    (".rustup", "Rustup", false),
    (".gradle", "Gradle", false),
    (".nuget", "NuGet", false),
    (".dotnet", ".NET", false),
    (".bun", "Bun", false),
    (".expo", "Expo", false),
    (".aws", "AWS CLI", false),
    (".kube", "Kubernetes tools", false),
    (".claude", "Claude Code", false),
    ("Claude Code", "Claude Code", false),
    ("Claude-Data", "Claude", false),
    (".copilot", "GitHub Copilot CLI", false),
    ("npm", "Node.js", false),
    ("npm-cache", "Node.js", false),
    ("pnpm", "pnpm", false),
    ("ms-playwright", "Playwright", false),
];
/// Names too general to match an app by.
const VAGUE: &[&str] = &[
    "git",
    "cache",
    "config",
    "local",
    "temp",
    "tmp",
    "data",
    "programs",
    "packages",
    "microsoft",
    "adobe",
    "common",
    "google",
    "backup",
    "photos",
    "node",
    "windows",
    "github",
    "desktop",
    "documents",
    "downloads",
    "pictures",
    "music",
    "videos",
    "studio",
    "software",
    "service",
    "tools",
    "player",
    "office",
    "update",
    "installer",
    "runtime",
    "client",
    "server",
    "copilot",
    "netframework",
];

/// Lower case letters and digits, for comparing names.
fn key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// "LM Studio 0.4.13+1" is "LM Studio"; "Thunderbird (x64 en-US)" is "Thunderbird".
fn plain_name(s: &str) -> String {
    let mut words = Vec::new();
    for w in s.split_whitespace() {
        let version = w.trim_start_matches(['v', 'V']);
        let numeric = version.contains('.') && version.starts_with(|c: char| c.is_ascii_digit());
        if w.starts_with('(') || numeric || (!words.is_empty() && matches!(w, "version" | "release" | "x64" | "-")) {
            break;
        }
        words.push(w.trim_end_matches(':'));
        if w.ends_with(':') {
            break;
        }
    }
    if words.is_empty() {
        s.into()
    } else {
        words.join(" ")
    }
}

impl App {
    /// The names its data folder may have.
    fn keys(&self) -> Vec<String> {
        let full = plain_name(&self.name);
        let mut v = vec![key(&full)];
        // "Mozilla Thunderbird" by Mozilla also uses "Thunderbird".
        if let (Some(maker), Some((first, rest))) = (self.publisher.split_whitespace().next(), full.split_once(' ')) {
            if key(maker) == key(first) {
                v.push(key(rest));
            }
        }
        v.retain(|k| k.len() > 2 && !VAGUE.contains(&k.as_str()));
        v
    }
    /// A website installed from a browser. The browser holds its data.
    fn is_web_shortcut(&self) -> bool {
        self.uninstall
            .as_deref()
            .is_some_and(|u| u.contains("--uninstall-app-id"))
    }
}

struct Places {
    home: Option<PathBuf>,
    /// Where each app has its own folder.
    data: Vec<PathBuf>,
    programs: Vec<PathBuf>,
    packages: Option<PathBuf>,
}

fn places() -> Places {
    let var = |v: &str| env::var_os(v).filter(|v| !v.is_empty()).map(PathBuf::from);
    let (home, local) = (var("USERPROFILE"), var("LOCALAPPDATA"));
    let low = home.as_ref().map(|h| h.join(r"AppData\LocalLow"));
    let own = local.as_ref().map(|l| l.join("Programs"));
    Places {
        home: home.clone(),
        packages: local.as_ref().map(|l| l.join("Packages")),
        data: [home, local, var("APPDATA"), low, var("ProgramData")]
            .into_iter()
            .flatten()
            .collect(),
        programs: [var("ProgramFiles"), var("ProgramFiles(x86)"), own]
            .into_iter()
            .flatten()
            .collect(),
    }
}

/// Every folder on this PC that Moult can tie to an app.
pub fn owned(apps: &[App]) -> Vec<Owned> {
    match_folders(apps, &places())
}

fn match_folders(apps: &[App], at: &Places) -> Vec<Owned> {
    let mut out: BTreeMap<String, Owned> = BTreeMap::new();
    let mut put = |path: PathBuf, app: &App, program: bool| {
        let o = Owned {
            app: plain_name(&app.name),
            id: Some(app.id.clone()),
            program,
            missing: false,
            path,
        };
        out.entry(lower(&o.path)).or_insert(o);
    };

    for (dir, app) in program_folders(apps, &at.programs) {
        put(dir, app, true);
    }
    let mut by_key: HashMap<String, &App> = HashMap::new();
    for a in apps.iter().filter(|a| !a.is_web_shortcut()) {
        for k in a.keys() {
            // Prefer apps that have an uninstaller of their own.
            let better = by_key
                .get(&k)
                .is_none_or(|b| b.uninstall.is_none() && a.uninstall.is_some());
            if better {
                by_key.insert(k, a);
            }
        }
    }
    let families: HashMap<String, &App> = apps
        .iter()
        .filter(|a| a.store)
        .map(|a| (a.id.to_lowercase(), a))
        .collect();
    if let Some(dir) = &at.packages {
        for (path, name) in folders(dir) {
            if let Some(a) = families.get(&name.to_lowercase()) {
                put(path, a, false);
            }
        }
    }
    let mut unlisted = Vec::new();
    for base in &at.data {
        for (path, name) in folders(base) {
            // The rest of a home folder is the user's own: "Desktop" is not Docker Desktop.
            if at.home.as_ref() == Some(base) && !name.starts_with('.') {
                continue;
            }
            let known = KNOWN.iter().find(|(f, ..)| f.eq_ignore_ascii_case(&name));
            if let Some(&(_, app, listed)) = known {
                match by_key.get(&key(app)) {
                    Some(a) => put(path, a, false),
                    None => unlisted.push(Owned {
                        path,
                        app: app.into(),
                        id: None,
                        program: false,
                        missing: listed,
                    }),
                }
                continue;
            }
            let k = key(name.strip_suffix("-updater").unwrap_or(&name));
            if let Some(a) = by_key.get(&k) {
                put(path, a, false);
                continue;
            }
            // A maker's folder, with one folder for each of its apps inside.
            let makes: Vec<&App> = apps
                .iter()
                .filter(|a| !a.is_web_shortcut() && a.publisher.split_whitespace().next().is_some_and(|m| key(m) == k))
                .collect();
            if !k.is_empty() && !makes.is_empty() {
                for (path, name) in folders(&path) {
                    if let Some(a) = makes.iter().find(|a| a.keys().contains(&key(&name))) {
                        put(path, a, false);
                    }
                }
            }
        }
    }
    for o in unlisted {
        out.entry(lower(&o.path)).or_insert(o);
    }
    out.into_values().collect()
}

fn lower(p: &Path) -> String {
    p.to_string_lossy().trim_end_matches('\\').to_lowercase()
}

fn folders(dir: &Path) -> Vec<(PathBuf, String)> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.path(), e.file_name().to_string_lossy().into_owned()))
        .collect()
}

/// Install folders, leaving out any that aren't one app's own.
fn program_folders<'a>(apps: &'a [App], programs: &[PathBuf]) -> Vec<(PathBuf, &'a App)> {
    let inside = |p: &Path| {
        programs
            .iter()
            .any(|b| lower(p) != lower(b) && Path::new(&lower(p)).starts_with(lower(b)))
    };
    let mut claims: BTreeMap<String, (PathBuf, BTreeSet<&str>, &App)> = BTreeMap::new();
    for a in apps.iter().filter(|a| !a.store && !a.is_web_shortcut()) {
        let Some(dir) = a.location.as_ref().or(a.hint.as_ref()) else {
            continue;
        };
        let shared = ["common files", "package cache", "installshield"]
            .iter()
            .any(|s| lower(dir).contains(s));
        if inside(dir) && !shared && dir.is_dir() {
            let c = claims
                .entry(lower(dir))
                .or_insert_with(|| (dir.clone(), BTreeSet::new(), a));
            c.1.insert(&a.name);
        }
    }
    let all: Vec<String> = claims.keys().cloned().collect();
    claims
        .into_iter()
        // Shared by several apps, or holding another app's folder, as Adobe's does.
        .filter(|(k, c)| c.1.len() == 1 && !all.iter().any(|o| o != k && Path::new(o).starts_with(k)))
        .map(|(_, (dir, _, a))| (dir, a))
        .collect()
}

/// What Windows lists as installed, for everyone and for this user.
#[cfg(windows)]
pub fn installed() -> Vec<App> {
    use winreg::{enums::*, RegKey};
    let mut out: Vec<App> = Vec::new();
    let uninstall = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    for (hive, tag, view) in [
        (HKEY_LOCAL_MACHINE, "machine", KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, "machine32", KEY_WOW64_32KEY),
        (HKEY_CURRENT_USER, "user", KEY_WOW64_64KEY),
    ] {
        let Ok(list) = RegKey::predef(hive).open_subkey_with_flags(uninstall, KEY_READ | view) else {
            continue;
        };
        for id in list.enum_keys().flatten() {
            let Ok(k) = list.open_subkey_with_flags(&id, KEY_READ | view) else {
                continue;
            };
            let text = |n: &str| {
                k.get_value::<String, _>(n)
                    .ok()
                    .map(|s| s.trim().trim_matches('"').to_string())
                    .filter(|s| !s.is_empty())
            };
            let flag = |n: &str| k.get_value::<u32, _>(n).is_ok_and(|v| v == 1);
            let Some(name) = text("DisplayName") else { continue };
            if flag("SystemComponent") || text("ParentKeyName").is_some() {
                continue;
            }
            let icon = text("DisplayIcon").map(|i| match i.rsplit_once(',') {
                Some((p, n)) if n.trim().parse::<i32>().is_ok() => p.trim_matches('"').to_string(),
                _ => i,
            });
            let folder = |s: String| PathBuf::from(s.replace('/', "\\").trim_end_matches('\\'));
            out.push(App {
                id: format!("{tag}|{id}"),
                name,
                publisher: text("Publisher").unwrap_or_default(),
                // Quotes matter here, so take it as it is.
                uninstall: k
                    .get_value::<String, _>("UninstallString")
                    .ok()
                    .filter(|u| !u.trim().is_empty() && !flag("NoRemove")),
                store: false,
                location: text("InstallLocation")
                    .map(folder)
                    .filter(|p| p.is_absolute())
                    .map(|p| p.components().collect()),
                hint: icon.map(folder).and_then(|p| p.parent().map(Into::into)),
            });
        }
    }
    let packages =
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
    if let Ok(list) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(packages) {
        for full in list.enum_keys().flatten() {
            // Name_Version_Architecture_Resource_Publisher
            let parts: Vec<&str> = full.split('_').collect();
            let (Some(name), Some(publisher)) = (parts.first(), parts.last()) else {
                continue;
            };
            let shown = list
                .open_subkey(&full)
                .ok()
                .and_then(|k| k.get_value::<String, _>("DisplayName").ok());
            let short = name.rsplit('.').next().unwrap_or(name).to_string();
            out.push(App {
                id: format!("{name}_{publisher}"),
                name: shown
                    .filter(|s| !s.is_empty() && !s.starts_with('@') && !s.starts_with("ms-resource"))
                    .unwrap_or(short),
                store: true,
                ..App::default()
            });
        }
    }
    out
}
#[cfg(not(windows))]
pub fn installed() -> Vec<App> {
    Vec::new()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn names_lose_their_versions() {
        for (from, to) in [
            ("LM Studio 0.4.13+1", "LM Studio"),
            ("Mozilla Thunderbird (x64 en-US)", "Mozilla Thunderbird"),
            ("Postman x64 12.38.3", "Postman"),
            ("PuTTY release 0.83 (64-bit)", "PuTTY"),
            ("Rustup: the Rust toolchain installer", "Rustup"),
            ("7-Zip", "7-Zip"),
        ] {
            assert_eq!(plain_name(from), to);
        }
    }

    #[test]
    fn folders_find_their_app() {
        let t = tempfile::tempdir().unwrap();
        let (home, local, files) = (t.path().join("home"), t.path().join("local"), t.path().join("files"));
        for d in [
            home.join(".lmstudio"),
            home.join(".ollama"),
            home.join(".gradle"),
            home.join("Projects"),
            home.join("Desktop"),
            home.join("Mozilla Thunderbird"),
            local.join("Desktop"),
            local.join("lm-studio-updater"),
            local.join("Claude"),
            local.join("Git"),
            local.join(r"Mozilla\Thunderbird"),
            local.join(r"Packages\Claude_abc"),
            files.join("LM Studio"),
            files.join(r"Adobe\Photoshop"),
            files.join("Shared"),
        ] {
            fs::create_dir_all(d).unwrap();
        }
        let app = |name: &str, publisher: &str, location: Option<PathBuf>, uninstall: &str| App {
            id: name.into(),
            name: name.into(),
            publisher: publisher.into(),
            uninstall: Some(uninstall.into()),
            location,
            ..App::default()
        };
        let apps = [
            app("LM Studio 0.4.13+1", "LM Studio", Some(files.join("LM Studio")), "u"),
            app("Docker Desktop", "Docker Inc.", None, "u"),
            app("Claude", "Claude", None, "msedge.exe --uninstall-app-id=x"),
            app("Git", "The Git Development Community", None, "u"),
            app("Mozilla Thunderbird (x64 en-US)", "Mozilla", None, "u"),
            app("Lightroom", "Adobe Inc.", Some(files.join("Adobe")), "u"),
            app(
                "Photoshop 2026",
                "Adobe Inc.",
                Some(files.join(r"Adobe\Photoshop")),
                "u",
            ),
            app("One", "", Some(files.join("Shared")), "u"),
            app("Two", "", Some(files.join("Shared")), "u"),
            App {
                id: "Claude_abc".into(),
                name: "Claude".into(),
                store: true,
                ..App::default()
            },
        ];
        let at = Places {
            home: Some(home.clone()),
            data: vec![home.clone(), local.clone()],
            programs: vec![files.clone()],
            packages: Some(local.join("Packages")),
        };
        let v = match_folders(&apps, &at);
        let get = |p: PathBuf| v.iter().find(|o| o.path == p);
        let id = |p: PathBuf| get(p).and_then(|o| o.id.as_deref());

        assert_eq!(id(home.join(".lmstudio")), Some("LM Studio 0.4.13+1"));
        assert_eq!(id(local.join("lm-studio-updater")), Some("LM Studio 0.4.13+1"));
        assert!(get(files.join("LM Studio")).unwrap().program);
        assert_eq!(
            id(local.join(r"Mozilla\Thunderbird")),
            Some("Mozilla Thunderbird (x64 en-US)")
        );
        assert_eq!(id(local.join("Claude")), Some("Claude_abc"), "not the web shortcut");
        assert_eq!(id(local.join(r"Packages\Claude_abc")), Some("Claude_abc"));
        // Not installed: an app Windows would list, and a tool it wouldn't.
        assert_eq!(
            get(home.join(".ollama")).map(|o| (o.id.is_none(), o.missing)),
            Some((true, true))
        );
        assert_eq!(
            get(home.join(".gradle")).map(|o| (o.id.is_none(), o.missing)),
            Some((true, false))
        );
        for p in [
            home.join("Desktop"),
            home.join("Mozilla Thunderbird"),
            local.join("Desktop"),
            home.join("Projects"),
            local.join("Git"),
            files.join("Adobe"),
            files.join("Shared"),
        ] {
            assert!(get(p.clone()).is_none(), "{} has no single owner", p.display());
        }
        assert_eq!(id(files.join(r"Adobe\Photoshop")), Some("Photoshop 2026"));
    }
}
