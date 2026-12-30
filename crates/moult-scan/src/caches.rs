//! Package and tool caches in their usual places, or wherever the tool's
//! environment variable points.

use std::{
    env, fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use rayon::prelude::*;

use crate::{
    drive_kind, millis,
    rules::{Builtin, Rules},
    size::{self, Size},
    Area, Clean, DriveKind, Event, Item, Progress,
    Safety::{self, *},
    REMOVING,
};

struct Cache {
    name: &'static str,
    path: PathBuf,
    safety: Safety,
    note: &'static str,
    command: Option<&'static str>,
}

fn var(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

fn known(home: &Path, local: &Path) -> Vec<Cache> {
    let mut out = Vec::new();
    let mut add = |name, path: PathBuf, safety, note, command| {
        out.push(Cache {
            name,
            path,
            safety,
            note,
            command,
        })
    };
    let next = "Downloads on next install";
    let cargo = var("CARGO_HOME").unwrap_or_else(|| home.join(".cargo"));
    let gradle = var("GRADLE_USER_HOME").unwrap_or_else(|| home.join(".gradle"));
    let go = var("GOPATH").unwrap_or_else(|| home.join("go"));

    add(
        "pnpm store",
        local.join(r"pnpm\store"),
        Data,
        "Pruning frees only packages no project uses, so expect less than this",
        Some("pnpm store prune"),
    );
    add(
        "npm",
        var("npm_config_cache").unwrap_or_else(|| local.join("npm-cache")),
        Download,
        next,
        Some("npm cache clean --force"),
    );
    add(
        "Yarn",
        var("YARN_CACHE_FOLDER").unwrap_or_else(|| local.join(r"Yarn\Cache")),
        Download,
        next,
        Some("yarn cache clean"),
    );
    add(
        "Bun",
        home.join(r".bun\install\cache"),
        Download,
        next,
        Some("bun pm cache rm"),
    );
    // Not the whole folder: `location_data` holds the databases and saved data of Deno programs.
    let deno = var("DENO_DIR").unwrap_or_else(|| local.join("deno"));
    for (name, dir) in [
        ("Deno: npm packages", "npm"),
        ("Deno: modules", "remote"),
        ("Deno: older modules", "deps"),
        ("Deno: registries", "registries"),
        ("Deno: compiled code", "gen"),
    ] {
        add(name, deno.join(dir), Download, "Downloads on next run", None);
    }
    add(
        "Playwright browsers",
        var("PLAYWRIGHT_BROWSERS_PATH").unwrap_or_else(|| local.join("ms-playwright")),
        Download,
        "playwright install",
        None,
    );
    add("Electron", local.join(r"electron\Cache"), Download, next, None);
    add(
        "electron-builder",
        local.join(r"electron-builder\Cache"),
        Download,
        "Downloads on next build",
        None,
    );
    add(
        "node-gyp",
        local.join(r"node-gyp\Cache"),
        Download,
        "Downloads on next native build",
        None,
    );
    add(
        "Cargo registry",
        cargo.join("registry"),
        Download,
        "Downloads on next build",
        None,
    );
    add(
        "Cargo git",
        cargo.join("git"),
        Download,
        "Downloads on next build",
        None,
    );
    add(
        "Gradle caches",
        gradle.join("caches"),
        Download,
        "Downloads on next build",
        None,
    );
    add(
        "Gradle versions",
        gradle.join(r"wrapper\dists"),
        Download,
        "Downloads on next build",
        None,
    );
    add(
        "Maven",
        home.join(r".m2\repository"),
        Data,
        "May hold packages you installed locally",
        None,
    );
    add(
        "NuGet packages",
        var("NUGET_PACKAGES").unwrap_or_else(|| home.join(r".nuget\packages")),
        Download,
        "Downloads on next restore",
        Some("dotnet nuget locals global-packages --clear"),
    );
    add(
        "NuGet downloads",
        local.join(r"NuGet\v3-cache"),
        Download,
        "Downloads on next restore",
        Some("dotnet nuget locals http-cache --clear"),
    );
    add(
        "Go modules",
        var("GOMODCACHE").unwrap_or_else(|| go.join(r"pkg\mod")),
        Download,
        "Downloads on next build",
        Some("go clean -modcache"),
    );
    add(
        "Go build",
        var("GOCACHE").unwrap_or_else(|| local.join("go-build")),
        Rebuild,
        "Next build is slower",
        Some("go clean -cache"),
    );
    add(
        "pip",
        var("PIP_CACHE_DIR").unwrap_or_else(|| local.join(r"pip\Cache")),
        Download,
        next,
        Some("pip cache purge"),
    );
    add(
        "uv",
        var("UV_CACHE_DIR").unwrap_or_else(|| local.join(r"uv\cache")),
        Download,
        next,
        Some("uv cache clean"),
    );

    // Only parts that are plain downloads. Left out: conda, whose packages are shared with live
    // environments, and Conan and Ivy's local folders, which can hold your own builds.
    let roaming = var("APPDATA").unwrap_or_else(|| home.join(r"AppData\Roaming"));
    let poetry = var("POETRY_CACHE_DIR").unwrap_or_else(|| local.join(r"pypoetry\Cache"));
    let again = "Downloads on next build";
    // Its virtual environments are beside these, and are left alone.
    add("Poetry downloads", poetry.join("artifacts"), Download, next, None);
    add("Poetry index", poetry.join("cache"), Download, next, None);
    add(
        "Cypress",
        var("CYPRESS_CACHE_FOLDER").unwrap_or_else(|| local.join(r"Cypress\Cache")),
        Download,
        "cypress install",
        None,
    );
    add(
        "Composer",
        var("COMPOSER_CACHE_DIR").unwrap_or_else(|| local.join("Composer")),
        Download,
        next,
        Some("composer clear-cache"),
    );
    add(
        "Dart and Flutter packages",
        var("PUB_CACHE")
            .unwrap_or_else(|| local.join(r"Pub\Cache"))
            .join("hosted"),
        Download,
        "Comes back with pub get",
        None,
    );
    add(
        "Hex packages",
        var("HEX_HOME").unwrap_or_else(|| home.join(".hex")).join("packages"),
        Download,
        next,
        None,
    );
    add(
        "Coursier",
        var("COURSIER_CACHE").unwrap_or_else(|| local.join(r"Coursier\Cache")),
        Download,
        again,
        None,
    );
    add("Ivy", home.join(r".ivy2\cache"), Download, again, None);
    add(
        "Cabal packages",
        var("CABAL_DIR")
            .unwrap_or_else(|| roaming.join("cabal"))
            .join("packages"),
        Download,
        again,
        None,
    );
    add(
        "vcpkg",
        var("VCPKG_DEFAULT_BINARY_CACHE").unwrap_or_else(|| local.join(r"vcpkg\archives")),
        Rebuild,
        "Next build is slower",
        None,
    );
    add(
        "sccache",
        var("SCCACHE_DIR").unwrap_or_else(|| local.join(r"Mozilla\sccache")),
        Rebuild,
        "Next build is slower",
        None,
    );
    let ccache = var("CCACHE_DIR").unwrap_or_else(|| local.join("ccache"));
    let (safety, note) = if ccache.join("ccache.conf").exists() {
        (Data, "Also holds your ccache settings. Use ccache --clear")
    } else {
        (Rebuild, "Next build is slower")
    };
    add("ccache", ccache, safety, note, None);
    add(
        "Zig",
        var("ZIG_GLOBAL_CACHE_DIR").unwrap_or_else(|| local.join("zig")),
        Download,
        again,
        None,
    );
    add(
        "Unity packages",
        local.join(r"Unity\cache"),
        Download,
        "Downloads when Unity opens",
        None,
    );

    // Each tool in ~/.cache is listed by name, since what they keep there varies.
    for e in fs::read_dir(home.join(".cache")).into_iter().flatten().flatten() {
        if !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let dir = e.file_name().to_string_lossy().into_owned();
        // Your sign-in is kept beside the models.
        if dir == "huggingface" {
            out.push(Cache {
                name: ".cache/huggingface: models",
                path: e.path().join("hub"),
                safety: Download,
                note: "Models download again when needed",
                command: None,
            });
            continue;
        }
        let (safety, note) = match dir.as_str() {
            "puppeteer" => (Download, "Browsers download again when needed"),
            "prisma" | "node" | "typescript" | "pre-commit" => (Download, "Downloads again when needed"),
            _ => (Data, "Moult doesn't know this tool, so check it first"),
        };
        let name: &'static str = Box::leak(format!(".cache/{dir}").into_boxed_str());
        out.push(Cache {
            name,
            path: e.path(),
            safety,
            note,
            command: None,
        });
    }
    out
}

const OLD_TEMP: &str = "Temp, older than 7 days";

fn how(c: &Cache) -> Clean {
    match (c.command, c.safety) {
        _ if c.name == OLD_TEMP => Clean::OldTemp,
        (Some(_), Data) => Clean::CommandOnly,
        (Some(_), _) => Clean::Command,
        (None, Rebuild | Download) => Clean::Folder,
        (None, _) => Clean::No,
    }
}

/// Folders left beside a cache by a clean that was interrupted.
fn leftovers(known: &[Cache]) -> Vec<Cache> {
    let parents: std::collections::BTreeSet<_> = known.iter().filter_map(|c| c.path.parent()).collect();
    parents
        .into_iter()
        .flat_map(|p| fs::read_dir(p).into_iter().flatten().flatten())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| e.file_name().to_string_lossy().starts_with(REMOVING))
        .map(|e| Cache {
            name: "Interrupted clean",
            path: e.path(),
            safety: Rebuild,
            note: "Left over from a clean that was interrupted",
            command: None,
        })
        .collect()
}

fn all(home: &Path, local: &Path) -> Vec<Cache> {
    let mut v = known(home, local);
    // Its own .cache entry would otherwise be listed twice.
    v.retain(|c| {
        !c.path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with(REMOVING))
    });
    v.extend(leftovers(&v));
    for c in &mut v {
        // Others may use it too, and Moult only looks at network drives.
        if far(&c.path) {
            (c.safety, c.note, c.command) = (Data, "On a network drive, which Moult only looks at", None);
        }
    }
    v
}

/// On another computer.
fn far(path: &Path) -> bool {
    path.to_string_lossy().starts_with(r"\\") || drive_kind(path) == Some(DriveKind::Network)
}

/// Whether the user turned a cache off. `Deno` stands for everything named `Deno: …`.
fn is_off(rules: &Rules, name: &str) -> bool {
    let group = name.split_once(": ").map(|(g, _)| g);
    rules.is_off(&id(name)) || group.is_some_and(|g| rules.is_off(&id(g)))
}

fn id(name: &str) -> String {
    format!("cache/{name}")
}

pub fn builtin() -> impl Iterator<Item = Builtin> {
    let found = var("USERPROFILE").zip(var("LOCALAPPDATA"));
    let known = found.map_or_else(Vec::new, |(home, local)| known(&home, &local));
    let temp = Builtin {
        id: id(OLD_TEMP),
        cache: true,
        tool: "",
        name: OLD_TEMP.into(),
        place: env::temp_dir().to_string_lossy().trim_end_matches('\\').into(),
        safety: Rebuild,
    };
    known
        .into_iter()
        .filter(|c| !c.name.contains(REMOVING))
        .map(|c| Builtin {
            id: id(c.name),
            cache: true,
            tool: "",
            name: c.name.into(),
            place: c.path.to_string_lossy().into(),
            safety: c.safety,
        })
        .chain([temp])
}

/// The label an item would get if it were scanned now.
pub fn label_now(item: &Item, rules: &Rules) -> Option<Safety> {
    let path = item.path.as_deref()?;
    if is_off(rules, &item.name) {
        return None;
    }
    if item.name == OLD_TEMP {
        return (path == env::temp_dir()).then_some(Rebuild);
    }
    if !fs::symlink_metadata(path).ok()?.file_type().is_dir() {
        return None;
    }
    let (home, local) = (var("USERPROFILE")?, var("LOCALAPPDATA")?);
    all(&home, &local)
        .into_iter()
        .find(|c| c.path == path && c.name == item.name)
        .map(|c| c.safety)
}

pub fn scan(rules: &Rules, progress: &Progress, emit: &(dyn Fn(Event) + Sync)) {
    let (Some(home), Some(local)) = (var("USERPROFILE"), var("LOCALAPPDATA")) else {
        return;
    };
    let send = |c: Cache, mut s: Size| {
        if c.name == "pnpm store" {
            // Projects' files are linked from here, so this is where they count.
            s.bytes += std::mem::take(&mut s.elsewhere);
        }
        if !progress.is_cancelled() && !is_off(rules, c.name) && (s.bytes + s.elsewhere > 0 || s.unreadable > 0) {
            emit(Event::Item(Item {
                id: format!("{}|{}", c.path.display(), c.name),
                area: Area::Cache,
                group: "Package caches".into(),
                name: c.name.into(),
                bytes: s.bytes,
                safety: c.safety,
                clean: how(&c),
                note: c.note.into(),
                command: c.command.map(Into::into),
                last_active: (s.newest > 0).then_some(s.newest),
                elsewhere: s.elsewhere,
                shared: false,
                unreadable: s.unreadable,
                path: Some(c.path),
            }));
        }
    };
    rayon::join(
        || {
            all(&home, &local)
                .into_par_iter()
                .filter(|c| !is_off(rules, c.name) && c.path.is_dir())
                .for_each(|c| {
                    let s = size::dir(&c.path, progress);
                    send(c, s);
                })
        },
        || {
            let temp = env::temp_dir();
            let (old, recent) = split_temp(&temp, progress);
            let item = |name, safety, note| Cache {
                name,
                path: temp.clone(),
                safety,
                note,
                command: None,
            };
            send(item(OLD_TEMP, Rebuild, "Nothing in it changed for a week"), old);
            send(item("Temp, recent", Keep, "Programs may still be using it"), recent);
        },
    );
}

/// Top-level entries in Temp that nothing has touched for a week.
pub fn old_temp_entries(temp: &Path, progress: &Progress) -> Vec<PathBuf> {
    let cutoff = week_ago();
    let entries: Vec<_> = fs::read_dir(temp).into_iter().flatten().flatten().collect();
    entries
        .par_iter()
        .filter(|e| entry_size(e, progress).is_some_and(|s| is_old(&s, cutoff)))
        .map(|e| e.path())
        .collect()
}

fn week_ago() -> u64 {
    millis(SystemTime::now() - Duration::from_secs(7 * 24 * 3600))
}
fn is_old(s: &Size, cutoff: u64) -> bool {
    s.arrived < cutoff && s.unreadable == 0
}
fn entry_size(e: &fs::DirEntry, progress: &Progress) -> Option<Size> {
    let (t, m) = (e.file_type().ok()?, e.metadata().ok()?);
    if t.is_symlink() {
        return None;
    }
    let s = size::file(&m);
    Some(if t.is_dir() {
        Size {
            bytes: 0,
            files: 0,
            ..s
        }
        .plus(size::dir(&e.path(), progress))
    } else {
        s
    })
}

/// Splits Temp by top-level entry: untouched for a week, and everything else.
fn split_temp(temp: &Path, progress: &Progress) -> (Size, Size) {
    let cutoff = week_ago();
    let entries: Vec<_> = fs::read_dir(temp).into_iter().flatten().flatten().collect();
    entries
        .par_iter()
        .filter_map(|e| entry_size(e, progress))
        .map(|s| {
            if is_old(&s, cutoff) {
                (s, Size::default())
            } else {
                (Size::default(), s)
            }
        })
        .reduce(Default::default, |a, b| (a.0.plus(b.0), a.1.plus(b.1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_is_split_by_age() {
        let day = |n: u64| SystemTime::now() - Duration::from_secs(n * 24 * 3600);
        let t = tempfile::tempdir().unwrap();
        for (name, text, created) in [("new", "123", 0), ("old", "12345", 30), ("copied", "1234567", 0)] {
            fs::write(t.path().join(name), text).unwrap();
            if name != "new" {
                let f = fs::File::options().write(true).open(t.path().join(name)).unwrap();
                let times = fs::FileTimes::new().set_modified(day(30));
                #[cfg(windows)]
                let times = std::os::windows::fs::FileTimesExt::set_created(times, day(created));
                f.set_times(times).unwrap();
            }
        }
        let (old, recent) = split_temp(t.path(), &Progress::default());
        assert_eq!((old.bytes, recent.bytes), (5, 10), "a copy made today isn't old");
    }

    #[test]
    fn programs_data_and_sign_ins_are_not_caches() {
        let t = tempfile::tempdir().unwrap();
        for d in [".cache/huggingface/hub", "local/deno/npm", "local/deno/location_data/x"] {
            fs::create_dir_all(t.path().join(d)).unwrap();
        }
        fs::write(t.path().join(".cache/huggingface/token"), "secret").unwrap();
        let precious = [
            t.path().join("local").join("deno").join("location_data"),
            t.path().join(".cache").join("huggingface").join("token"),
        ];
        for c in all(t.path(), &t.path().join("local")) {
            assert!(
                c.safety == Data || !precious.iter().any(|p| p.starts_with(&c.path)),
                "{} holds something precious",
                c.name
            );
        }
        let off = Rules {
            off: vec![id("Deno")],
            ..Rules::default()
        };
        assert!(is_off(&off, "Deno: modules") && !is_off(&off, "npm"));
        assert!(far(Path::new(r"\\server\share\cache")) && !far(t.path()));
    }
}
