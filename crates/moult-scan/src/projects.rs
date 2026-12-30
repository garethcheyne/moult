//! Finds build output and installed packages inside project folders.
//!
//! A folder's name alone is never enough: there must be a matching project file
//! beside it, and for everyday names such as `build` Git must ignore it too.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use rayon::prelude::*;

use crate::{
    millis, quiet,
    rules::{Builtin, Rules},
    size, Area, Clean, Event, Item, Progress, Safety, REMOVING,
};

struct Rule {
    dir: &'static str,
    /// One of these must sit beside the folder. `*.ext` matches any such file, `name/` a folder.
    beside: &'static [&'static str],
    /// The name is common, so Git must confirm that it is ignored.
    ambiguous: bool,
    safety: Safety,
    how: &'static str,
}

const fn rule(
    dir: &'static str,
    beside: &'static [&'static str],
    ambiguous: bool,
    safety: Safety,
    how: &'static str,
) -> Rule {
    Rule {
        dir,
        beside,
        ambiguous,
        safety,
        how,
    }
}

use Safety::{Data, Download, Rebuild};
const JS: &[&str] = &["package.json"];
const PY: &[&str] = &["requirements.txt", "pyproject.toml", "setup.py", "Pipfile"];
const NET: &[&str] = &["*.csproj", "*.fsproj", "*.vbproj"];
const GRADLE: &[&str] = &[
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
];
const CMAKE: &[&str] = &["CMakeLists.txt"];
const VISUAL: &[&str] = &["*.vcxproj", "*.sln", "*.slnx"];
const SBT: &[&str] = &["build.sbt"];
const FLUTTER: &[&str] = &["pubspec.yaml"];

/// Every rule, by language or tool. Within one, the first that matches wins. Left out on purpose,
/// because they can hold more than build output: `.vagrant`, `.wrangler`, `.vercel`, `.yarn`,
/// Unreal's `Saved` and `.ipynb_checkpoints`.
#[rustfmt::skip]
const RULES: &[(&str, &[Rule])] = &[
    ("JavaScript", &[
        rule("node_modules", JS, false, Download, "Reinstall packages"),
        rule("bower_components", &["bower.json"], true, Download, "Reinstall packages"),
        rule(".next", JS, false, Rebuild, "Comes back with next build"),
        rule(".nuxt", JS, false, Rebuild, "Comes back with nuxt build"),
        rule(".svelte-kit", JS, false, Rebuild, "Comes back with vite build"),
        rule(".astro", JS, true, Rebuild, "Comes back with astro build"),
        rule(".docusaurus", JS, false, Rebuild, "Comes back with docusaurus build"),
        rule(".turbo", JS, false, Rebuild, "Next turbo run"),
        rule(".nx", &["nx.json"], true, Rebuild, "Next nx run"),
        rule(".parcel-cache", JS, false, Rebuild, "Next Parcel run"),
        rule(".angular", &["angular.json"], false, Rebuild, "Comes back with ng build"),
        rule("build", JS, true, Rebuild, "Run the build script"),
        rule("dist", JS, true, Rebuild, "Run the build script"),
        rule("out", JS, true, Rebuild, "Run the build script"),
        rule(".output", JS, true, Rebuild, "Run the build script"),
        rule(".cache", JS, true, Rebuild, "Next build is slower"),
        rule("storybook-static", JS, true, Rebuild, "Comes back with storybook build"),
        rule("coverage", JS, true, Rebuild, "Next test run"),
    ]),
    ("Rust", &[rule("target", &["Cargo.toml"], false, Rebuild, "Comes back with cargo build")]),
    ("Java and Kotlin", &[
        rule("target", &["pom.xml"], true, Rebuild, "Comes back with mvn package"),
        rule(".gradle", GRADLE, false, Rebuild, "Next Gradle build"),
        rule(".kotlin", GRADLE, true, Rebuild, "Next Gradle build"),
        rule(".cxx", GRADLE, true, Rebuild, "Next Android build"),
        rule("build", GRADLE, true, Rebuild, "Next Gradle build"),
    ]),
    ("Python", &[
        rule(".venv", PY, false, Download, "Reinstall Python packages"),
        rule("venv", PY, false, Download, "Reinstall Python packages"),
        rule(".tox", &["tox.ini", "pyproject.toml", "setup.cfg"], false, Download, "Next tox run"),
        rule(".nox", &["noxfile.py"], false, Download, "Next nox run"),
        rule(".eggs", PY, true, Download, "Downloads on next build"),
        rule(".mypy_cache", &[], false, Rebuild, "Next mypy run"),
        rule(".pytest_cache", &[], false, Rebuild, "Next pytest run"),
        rule(".ruff_cache", &[], false, Rebuild, "Next ruff run"),
        rule("htmlcov", PY, true, Rebuild, "Next coverage run"),
        rule("build", PY, true, Rebuild, "Comes back with python -m build"),
        rule("dist", PY, true, Rebuild, "Comes back with python -m build"),
    ]),
    (".NET", &[
        rule("bin", NET, true, Rebuild, "Comes back with dotnet build"),
        rule("obj", NET, true, Rebuild, "Comes back with dotnet build"),
        rule("TestResults", &["*.csproj", "*.sln", "*.slnx"], true, Rebuild, "Next test run"),
    ]),
    ("C and C++", &[
        rule("cmake-build-debug", CMAKE, true, Rebuild, "Next CMake build"),
        rule("cmake-build-release", CMAKE, true, Rebuild, "Next CMake build"),
        rule("build", CMAKE, true, Rebuild, "Next CMake build"),
        rule("out", CMAKE, true, Rebuild, "Next CMake build"),
        rule("vcpkg_installed", &["vcpkg.json"], true, Download, "Comes back with vcpkg install"),
        rule("x64", VISUAL, true, Rebuild, "Next Visual Studio build"),
        rule("arm64", VISUAL, true, Rebuild, "Next Visual Studio build"),
        rule("Debug", VISUAL, true, Rebuild, "Next Visual Studio build"),
        rule("Release", VISUAL, true, Rebuild, "Next Visual Studio build"),
        rule("builddir", &["meson.build"], true, Rebuild, "Next Meson build"),
    ]),
    ("Go", &[rule("vendor", &["go.mod"], true, Download, "Comes back with go mod vendor")]),
    ("PHP", &[rule("vendor", &["composer.json"], true, Download, "Comes back with composer install")]),
    ("Dart and Flutter", &[
        rule(".dart_tool", FLUTTER, false, Download, "Comes back with pub get"),
        rule("build", FLUTTER, true, Rebuild, "Comes back with flutter build"),
    ]),
    ("Swift and iOS", &[
        rule(".build", &["Package.swift"], true, Download, "Comes back with swift build"),
        rule("Pods", &["Podfile"], true, Download, "Comes back with pod install"),
    ]),
    ("Scala", &[
        rule("target", &["build.sbt", "build.properties"], true, Rebuild, "Next sbt build"),
        rule(".bloop", SBT, true, Rebuild, "Next build"),
        rule(".metals", SBT, true, Rebuild, "The editor makes it again"),
    ]),
    ("Clojure", &[
        rule("target", &["project.clj", "deps.edn"], true, Rebuild, "Next build"),
        rule(".cpcache", &["deps.edn"], true, Rebuild, "Next clj run"),
    ]),
    ("Elixir and Erlang", &[
        rule("_build", &["mix.exs", "rebar.config"], true, Rebuild, "Next build"),
        rule("deps", &["mix.exs"], true, Download, "Comes back with mix deps.get"),
    ]),
    ("Haskell", &[
        rule(".stack-work", &["stack.yaml", "*.cabal", "package.yaml"], true, Rebuild, "Comes back with stack build"),
        rule("dist-newstyle", &["cabal.project", "*.cabal"], true, Rebuild, "Comes back with cabal build"),
    ]),
    ("OCaml", &[rule("_build", &["dune-project"], true, Rebuild, "Comes back with dune build")]),
    ("Elm", &[rule("elm-stuff", &["elm.json"], true, Download, "Comes back with elm make")]),
    ("PureScript", &[
        rule(".spago", &["spago.yaml", "spago.dhall"], true, Download, "Comes back with spago install"),
        rule("output", &["spago.yaml", "spago.dhall"], true, Rebuild, "Comes back with spago build"),
    ]),
    ("Zig", &[
        rule(".zig-cache", &["build.zig"], true, Rebuild, "Comes back with zig build"),
        rule("zig-cache", &["build.zig"], true, Rebuild, "Comes back with zig build"),
        rule("zig-out", &["build.zig"], true, Rebuild, "Comes back with zig build"),
    ]),
    ("D", &[rule(".dub", &["dub.json", "dub.sdl"], true, Rebuild, "Comes back with dub build")]),
    ("Crystal", &[rule("lib", &["shard.yml"], true, Download, "Comes back with shards install")]),
    ("Unity", &[
        rule("Library", &["ProjectSettings/"], true, Rebuild, "Unity imports everything again, which can take a while"),
        rule("Temp", &["ProjectSettings/"], true, Rebuild, "Next time Unity opens"),
        rule("obj", &["ProjectSettings/"], true, Rebuild, "Next Unity build"),
    ]),
    ("Unreal", &[
        rule("Intermediate", &["*.uproject"], true, Rebuild, "Next Unreal build"),
        rule("Binaries", &["*.uproject"], true, Rebuild, "Next Unreal build"),
        rule("DerivedDataCache", &["*.uproject"], true, Rebuild, "Unreal makes it again, which can take a while"),
    ]),
    ("Godot", &[rule(".godot", &["project.godot"], true, Rebuild, "Godot imports everything again")]),
    ("Websites and docs", &[
        rule("_site", &["_config.yml", "_config.yaml"], true, Rebuild, "Comes back with jekyll build"),
        rule(".jekyll-cache", &["_config.yml", "_config.yaml"], true, Rebuild, "Next Jekyll build"),
        rule("public", &["hugo.toml", "hugo.yaml"], true, Rebuild, "Comes back with hugo"),
        rule("_build", &["conf.py"], true, Rebuild, "Comes back with sphinx-build"),
        rule("site", &["mkdocs.yml"], true, Rebuild, "Comes back with mkdocs build"),
        rule("book", &["book.toml"], true, Rebuild, "Comes back with mdbook build"),
        rule(".sass-cache", &[], true, Rebuild, "Next Sass run"),
    ]),
    ("Cloud", &[
        rule(".terraform", &["*.tf"], false, Download, "Comes back with terraform init"),
        rule(".terragrunt-cache", &["terragrunt.hcl"], true, Download, "Next terragrunt run"),
        rule("cdk.out", &["cdk.json"], true, Rebuild, "Comes back with cdk synth"),
        rule(".serverless", &["serverless.yml", "serverless.ts"], true, Rebuild, "Next serverless package"),
        rule(".aws-sam", &["template.yaml", "template.yml", "samconfig.toml"], true, Rebuild, "Comes back with sam build"),
    ]),
];

fn every() -> impl Iterator<Item = &'static Rule> {
    RULES.iter().flat_map(|(_, rules)| rules.iter())
}

/// What a rule says about a folder it matched.
#[derive(Clone, Copy)]
struct Hit {
    ambiguous: bool,
    safety: Safety,
    how: &'static str,
}
const LEFTOVER: Hit = Hit {
    ambiguous: false,
    safety: Rebuild,
    how: "Left over from a clean that was interrupted",
};

enum Seen {
    Ordinary,
    /// Its rule is turned off, so it is left out with everything in it.
    Off,
    Known(Hit),
    /// A known name, but no project beside it.
    Orphan,
}

impl Rule {
    fn id(&self) -> String {
        format!("build/{}/{}", self.dir, self.beside.first().unwrap_or(&""))
    }
}
pub fn builtin() -> impl Iterator<Item = Builtin> {
    let all = RULES
        .iter()
        .flat_map(|(tool, rules)| rules.iter().map(move |r| (tool, r)));
    all.map(|(tool, r)| Builtin {
        id: r.id(),
        cache: false,
        tool,
        name: r.dir.into(),
        place: r.beside.join(", "),
        safety: r.safety,
    })
}

/// Names that are worth showing even with no project file beside them,
/// marked as something to check.
const ORPHANS: &[&str] = &["node_modules", ".venv", "venv"];

/// Folders that never hold projects.
pub(crate) const SKIP: &[&str] = &[".git", ".hg", ".svn", "$recycle.bin", "system volume information"];

struct Found {
    path: PathBuf,
    rule: Option<Hit>,
    in_git: bool,
}

pub fn suggested_roots() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = [
        r"C:\Apps\Projects",
        r"C:\Projects",
        r"C:\dev",
        r"C:\src",
        r"C:\repos",
        r"C:\code",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for d in [
            r"source\repos",
            "projects",
            "dev",
            "code",
            "repos",
            "src",
            r"Documents\GitHub",
        ] {
            out.push(home.join(d));
        }
    }
    out.retain(|p| p.is_dir());
    out
}

pub fn scan(roots: &[PathBuf], rules: &Rules, progress: &Progress, emit: &(dyn Fn(Event) + Sync)) {
    // Folders the user added count once, on their own, wherever they are.
    let added: Vec<PathBuf> = rules.folders.iter().map(|f| f.path.clone()).collect();
    outermost(&added).into_par_iter().for_each(|path| {
        let (Some(hit), Some(project)) = (added_hit(&path, rules), path.parent()) else {
            return;
        };
        // A link in its place leads somewhere the user didn't choose.
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_dir()) {
            return;
        }
        let found = Found {
            rule: Some(hit),
            in_git: in_repo(project),
            path: path.clone(),
        };
        if let Some(mut item) = measure(found, project, project, 0, progress) {
            item.name = std::mem::replace(&mut item.group, "Folders you added".into());
            emit(Event::Item(item));
        }
    });
    outermost(roots).par_iter().for_each(|root| {
        if fs::read_dir(root).is_err() {
            return emit(Event::BadRoot(root.clone()));
        }
        walk(root, root, in_repo(root), rules, progress, emit);
    });
}

/// Drops duplicates and folders inside another chosen folder, so nothing counts twice.
pub(crate) fn outermost(roots: &[PathBuf]) -> Vec<PathBuf> {
    let key = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let mut seen = HashSet::new();
    roots
        .iter()
        .filter(|r| seen.insert(key(r)))
        .filter(|r| !roots.iter().any(|o| key(o) != key(r) && key(r).starts_with(key(o))))
        .cloned()
        .collect()
}

fn in_repo(p: &Path) -> bool {
    p.ancestors().any(|a| a.join(".git").exists())
}

fn added_hit(path: &Path, rules: &Rules) -> Option<Hit> {
    rules.folder(path).map(|f| Hit {
        ambiguous: false,
        safety: f.safety,
        how: "You added this folder in Settings",
    })
}

fn walk(dir: &Path, root: &Path, in_git: bool, rules: &Rules, progress: &Progress, emit: &(dyn Fn(Event) + Sync)) {
    if progress.is_cancelled() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else { return };
    let (mut files, mut dirs, mut newest) = (Vec::new(), Vec::new(), 0);
    let mut in_git = in_git;
    for e in entries.flatten() {
        let (Ok(t), Ok(name)) = (e.file_type(), e.file_name().into_string()) else {
            continue;
        };
        let name = name.to_lowercase();
        in_git |= name == ".git";
        if t.is_dir() {
            if !SKIP.contains(&name.as_str()) {
                files.push(format!("{name}/"));
                dirs.push((e.path(), name));
            }
        } else if t.is_file() {
            newest = newest.max(e.metadata().and_then(|m| m.modified()).map_or(0, millis));
            files.push(name);
        }
    }
    dirs.into_par_iter().for_each(|(path, name)| {
        if rules.folder(&path).is_some() {
            return;
        }
        let rule = match classify(&name, &files, rules) {
            Seen::Ordinary => return walk(&path, root, in_git, rules, progress, emit),
            Seen::Off => return,
            Seen::Known(hit) => Some(hit),
            Seen::Orphan => None,
        };
        if let Some(item) = measure(Found { path, rule, in_git }, dir, root, newest, progress) {
            emit(Event::Item(item));
        }
    });
}

fn classify(name: &str, files: &[String], rules: &Rules) -> Seen {
    if name.starts_with(REMOVING) {
        return Seen::Known(LEFTOVER);
    }
    let beside = |pat: &str| match pat.strip_prefix('*') {
        Some(ext) => files.iter().any(|f| f.ends_with(&ext.to_lowercase())),
        None => files.iter().any(|f| f.eq_ignore_ascii_case(pat)),
    };
    let own = every()
        .find(|r| r.dir.eq_ignore_ascii_case(name) && (r.beside.is_empty() || r.beside.iter().any(|b| beside(b))));
    if let Some(r) = own {
        return if rules.is_off(&r.id()) {
            Seen::Off
        } else {
            Seen::Known(Hit {
                ambiguous: r.ambiguous,
                safety: r.safety,
                how: r.how,
            })
        };
    }
    // A name the user added gets the same care as `build`: Git must ignore it.
    let added = rules
        .names
        .iter()
        .find(|n| n.dir.to_lowercase() == name && n.beside.as_deref().is_none_or(beside));
    if let Some(n) = added {
        return Seen::Known(Hit {
            ambiguous: true,
            safety: n.safety,
            how: "You added this name in Settings",
        });
    }
    if !ORPHANS.contains(&name) {
        Seen::Ordinary
    } else if every().any(|r| r.dir == name && rules.is_off(&r.id())) {
        Seen::Off
    } else {
        Seen::Orphan
    }
}

/// The label a folder would get if it were scanned now.
pub fn label_now(path: &Path, rules: &Rules) -> Option<Safety> {
    let project = path.parent()?;
    let name = path.file_name()?.to_str()?;
    // A link in its place would lead somewhere that was never scanned.
    if !fs::symlink_metadata(path).ok()?.file_type().is_dir() {
        return None;
    }
    let files: Vec<String> = fs::read_dir(project)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let (kind, name) = (e.file_type().ok()?, e.file_name().to_str()?.to_lowercase());
            match (kind.is_dir(), kind.is_file()) {
                (true, _) => Some(format!("{name}/")),
                (_, true) => Some(name),
                _ => None,
            }
        })
        .collect();
    let rule = match added_hit(path, rules) {
        Some(hit) => Some(hit),
        None => match classify(&name.to_lowercase(), &files, rules) {
            Seen::Known(hit) => Some(hit),
            Seen::Orphan => None,
            Seen::Ordinary | Seen::Off => return None,
        },
    };
    let git = if in_repo(project) {
        ask_git(project, name)
    } else {
        Git::NoRepo
    };
    Some(label(rule, git).0)
}

fn measure(f: Found, project: &Path, root: &Path, project_newest: u64, progress: &Progress) -> Option<Item> {
    let dir_name = f.path.file_name()?.to_string_lossy().into_owned();
    let s = size::dir(&f.path, progress);
    if progress.is_cancelled() || (s.bytes == 0 && s.unreadable == 0) {
        return None;
    }
    let git = if f.in_git {
        ask_git(project, &dir_name)
    } else {
        Git::NoRepo
    };
    let (safety, note) = label(f.rule, git);
    let last_commit = fs::metadata(project.join(".git/logs/HEAD"))
        .and_then(|m| m.modified())
        .map_or(0, millis);
    let last = s.newest.max(project_newest).max(last_commit);
    let name = match project.strip_prefix(root) {
        Ok(p) if !p.as_os_str().is_empty() => p.to_string_lossy().replace('\\', "/"),
        _ => root
            .file_name()
            .unwrap_or(root.as_os_str())
            .to_string_lossy()
            .into_owned(),
    };
    Some(Item {
        id: f.path.to_string_lossy().into_owned(),
        area: Area::Build,
        shared: dir_name == "node_modules" && f.path.join(".pnpm").is_dir() && size::mostly_linked(&f.path),
        group: if dir_name.starts_with(REMOVING) {
            "Interrupted cleans".into()
        } else {
            dir_name
        },
        name,
        bytes: s.bytes,
        safety,
        clean: if safety == Data { Clean::No } else { Clean::Folder },
        note: note.into(),
        command: None,
        last_active: (last > 0).then_some(last),
        unreadable: s.unreadable,
        path: Some(f.path),
    })
}

fn label(rule: Option<Hit>, git: Git) -> (Safety, &'static str) {
    match (rule, git) {
        (_, Git::HasTracked) => (Data, "Holds files that are committed to Git"),
        (None, _) => (Data, "No project file beside it, so it may not come back"),
        (Some(r), Git::Ignored) => (r.safety, r.how),
        (Some(r), _) if !r.ambiguous => (r.safety, r.how),
        (Some(_), Git::NotIgnored) => (Data, "Not ignored by Git, so check it first"),
        (Some(_), Git::NoRepo) => (Data, "Not in a Git repository, so check it first"),
        (Some(_), _) => (Data, "Git couldn't check it, so check it first"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Git {
    Ignored,
    NotIgnored,
    HasTracked,
    NoRepo,
    Failed,
}

fn ask_git(project: &Path, name: &str) -> Git {
    let git = |args: &[&str]| {
        quiet("git")
            // A repository's own config can name a program to run here; don't let it.
            .args(["-c", "core.fsmonitor=false"])
            .env("GIT_OPTIONAL_LOCKS", "0")
            .arg("-C")
            .arg(project)
            .args(args)
            .output()
            .ok()
    };
    match git(&["ls-files", "--", name]) {
        Some(o) if o.status.success() && !o.stdout.is_empty() => return Git::HasTracked,
        Some(o) if o.status.success() => {}
        _ => return Git::Failed,
    }
    match git(&["check-ignore", "-q", "--", &format!("{name}/")]).and_then(|o| o.status.code()) {
        Some(0) => Git::Ignored,
        Some(1) => Git::NotIgnored,
        _ => Git::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{Folder, Name};
    use std::sync::Mutex;

    fn put(root: &Path, file: &str) {
        let p = root.join(file);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "12345").unwrap();
    }
    fn found(root: &Path) -> Vec<Item> {
        found_by(root, &Rules::default())
    }
    fn found_by(root: &Path, rules: &Rules) -> Vec<Item> {
        let out = Mutex::new(Vec::new());
        scan(&[root.to_path_buf()], rules, &Progress::default(), &|e| {
            if let Event::Item(i) = e {
                out.lock().unwrap().push(i)
            }
        });
        let mut v = out.into_inner().unwrap();
        v.sort_by(|a, b| a.id.cmp(&b.id));
        v
    }
    fn run_git(root: &Path, args: &[&str]) {
        assert!(quiet("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .unwrap()
            .status
            .success());
    }

    #[test]
    fn ordinary_folders_with_build_names_are_left_out() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "photos/build/a.jpg");
        put(t.path(), "photos/target/a.jpg");
        assert!(found(t.path()).is_empty());
    }

    #[test]
    fn known_folders_are_labelled_and_sized() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "web/package.json");
        put(t.path(), "web/.next/cache/a");
        put(t.path(), "web/node_modules/x/package.json");
        put(t.path(), "web/node_modules/x/node_modules/y/a");
        let v = found(t.path());
        assert_eq!(v.len(), 2, "nested node_modules must not be listed again");
        assert_eq!((v[0].group.as_str(), v[0].safety, v[0].bytes), (".next", Rebuild, 5));
        assert_eq!(
            (v[1].group.as_str(), v[1].safety, v[1].bytes),
            ("node_modules", Download, 10)
        );
        assert_eq!(v[0].name, "web");
    }

    #[test]
    fn common_names_need_git_to_ignore_them() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "package.json");
        put(t.path(), "dist/a.js");
        assert_eq!(found(t.path())[0].safety, Data, "no repository");
        run_git(t.path(), &["init", "-q"]);
        assert_eq!(found(t.path())[0].safety, Data, "not ignored");
        fs::write(t.path().join(".gitignore"), "dist/\n").unwrap();
        assert_eq!(found(t.path())[0].safety, Rebuild, "ignored");
        run_git(t.path(), &["add", "-f", "dist/a.js"]);
        assert_eq!(found(t.path())[0].safety, Data, "ignored but committed anyway");
    }

    #[test]
    fn packages_without_a_project_need_checking() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "old/node_modules/x/a");
        assert_eq!(found(t.path())[0].safety, Data);
    }

    #[test]
    fn other_languages_are_known_and_common_names_need_git() {
        let t = tempfile::tempdir().unwrap();
        for f in [
            "c/CMakeLists.txt",
            "c/build/a",
            "php/composer.json",
            "php/vendor/x/a",
            "game/ProjectSettings/a.asset",
            "game/Library/a",
            "ue/My.uproject",
            "ue/Intermediate/a",
            "dart/pubspec.yaml",
            "dart/.dart_tool/a",
            // The same names with nothing that makes them build output.
            "books/Library/a",
            "shop/vendor/a",
            "photos/Release/a",
        ] {
            put(t.path(), f);
        }
        let all = |safety| -> Vec<String> {
            found(t.path())
                .into_iter()
                .filter(|i| i.safety == safety)
                .map(|i| i.name)
                .collect()
        };
        assert_eq!(all(Data), ["c", "game", "php", "ue"]);
        assert_eq!(all(Download), ["dart"]);
        run_git(t.path(), &["init", "-q"]);
        fs::write(
            t.path().join(".gitignore"),
            "build/\nvendor/\n/game/[Ll]ibrary/\nIntermediate/\n",
        )
        .unwrap();
        assert_eq!(all(Rebuild), ["c", "game", "ue"]);
        assert_eq!(all(Download), ["dart", "php"]);
        assert_eq!(
            label_now(&t.path().join("game").join("Library"), &Rules::default()),
            Some(Rebuild)
        );
        assert_eq!(found(t.path()).len(), 5);
    }

    #[test]
    fn names_the_user_adds_still_need_git() {
        let t = tempfile::tempdir().unwrap();
        let name = |beside: Option<&str>| Rules {
            names: vec![Name {
                dir: "Site-Out".into(),
                beside: beside.map(Into::into),
                safety: Rebuild,
            }],
            ..Rules::default()
        };
        put(t.path(), "site-out/a");
        put(t.path(), "Makefile");
        assert!(found(t.path()).is_empty());
        assert_eq!(found_by(t.path(), &name(None))[0].safety, Data, "no repository");
        run_git(t.path(), &["init", "-q"]);
        fs::write(t.path().join(".gitignore"), "site-out/\n").unwrap();
        let v = found_by(t.path(), &name(Some("makefile")));
        assert_eq!((v[0].safety, v[0].clean), (Rebuild, Clean::Folder));
        assert_eq!(label_now(&t.path().join("site-out"), &name(None)), Some(Rebuild));
        assert_eq!(
            label_now(&t.path().join("site-out"), &Rules::default()),
            None,
            "taken out since"
        );
        assert!(found_by(t.path(), &name(Some("*.sln"))).is_empty());
        run_git(t.path(), &["add", "-f", "site-out/a"]);
        assert_eq!(found_by(t.path(), &name(None))[0].safety, Data, "committed");
    }

    #[test]
    fn a_folder_the_user_adds_counts_once_unless_git_has_it() {
        let (t, away) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        put(t.path(), "renders/node_modules/x/a");
        put(away.path(), "frames/a");
        let added = |p: PathBuf| Folder {
            path: p,
            safety: Rebuild,
        };
        let rules = Rules {
            folders: vec![added(t.path().join("RENDERS")), added(away.path().join("frames"))],
            ..Rules::default()
        };
        let v = found_by(t.path(), &rules);
        assert_eq!(v.len(), 2, "one each, and nothing inside them again");
        assert!(v
            .iter()
            .all(|i| i.safety == Rebuild && i.group == "Folders you added" && i.bytes == 5));
        run_git(t.path(), &["init", "-q"]);
        run_git(t.path(), &["add", "-f", "renders"]);
        assert_eq!(label_now(&t.path().join("renders"), &rules), Some(Data));
    }

    #[test]
    fn a_rule_that_is_off_hides_the_folder_and_what_is_in_it() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "package.json");
        put(t.path(), "node_modules/x/package.json");
        put(t.path(), "node_modules/x/node_modules/y/a");
        put(t.path(), ".next/a");
        let off = Rules {
            off: vec!["build/node_modules/package.json".into()],
            ..Rules::default()
        };
        let v = found_by(t.path(), &off);
        assert_eq!((v.len(), v[0].group.as_str()), (1, ".next"));
        assert_eq!(label_now(&t.path().join("node_modules"), &off), None);
    }

    #[test]
    fn nested_roots_count_once() {
        let r = [r"C:\a", r"C:\A", r"C:\a\b", r"C:\ab"].map(PathBuf::from);
        assert_eq!(outermost(&r), [r"C:\a", r"C:\ab"].map(PathBuf::from));
    }
}
