//! The user's side of the problem log: turning it on, and saving it as a zip to pass on.

use std::{fs, io::Write, path::PathBuf, time::Duration};

use moult_clean::{Outcome, Status};
use moult_scan::{
    issues, quiet,
    run::{run, Halt},
};
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

use crate::{network, save, settings, settings_file};

#[derive(Serialize)]
pub struct Problems {
    on: bool,
    count: usize,
}

fn file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(settings_file(app)?.with_file_name("problems.log"))
}

/// Everything written so far, oldest first.
fn text(app: &AppHandle) -> String {
    let read = |f: PathBuf| fs::read(f).map_or(String::new(), |b| String::from_utf8_lossy(&b).into_owned());
    file(app).map_or(String::new(), |f| read(issues::older(&f)) + &read(f))
}

/// Starts the log if the user turned it on.
pub fn start(app: &AppHandle) {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        issues::note(|| format!("Moult crashed: {p}"));
        usual(p);
    }));
    if settings(app).problems {
        begin(app);
    }
}

fn begin(app: &AppHandle) {
    names(app);
    if let Ok(f) = file(app) {
        issues::start(f);
    }
}

/// What must never be in the log.
fn names(app: &AppHandle) {
    for v in ["USERNAME", "USERDOMAIN", "COMPUTERNAME"] {
        let with = if v == "USERNAME" { "<user>" } else { "<computer>" };
        issues::hide(&std::env::var(v).unwrap_or_default(), with);
    }
    // The folder can have another name than the account.
    let home = app.path().home_dir().ok();
    if let Some(n) = home.as_ref().and_then(|h| h.file_name()) {
        issues::hide(&n.to_string_lossy(), "<user>");
    }
    network::hide_all(app);
}

/// Notes something that couldn't be removed.
pub fn outcome(o: &Outcome) {
    if o.status != Status::Cleaned {
        let why = o.reason.as_deref().unwrap_or("no reason given");
        issues::note(|| format!("{} was {:?}: {why}", o.id, o.status));
    }
}

#[tauri::command(async)]
pub fn problems(app: AppHandle) -> Problems {
    Problems {
        on: settings(&app).problems,
        count: issues::count(&text(&app)),
    }
}

#[tauri::command(async)]
pub fn set_problems(app: AppHandle, on: bool) -> Result<(), String> {
    save(&app, |s| s.problems = on)?;
    if on {
        begin(&app);
    } else {
        issues::stop();
    }
    Ok(())
}

/// A problem in a window. Returns whether the log is on, so a window can stop telling.
#[tauri::command(async)]
pub fn note_issue(app: AppHandle, text: String) -> bool {
    issues::note(|| text);
    settings(&app).problems
}

#[tauri::command(async)]
pub fn clear_problems(app: AppHandle) -> Result<(), String> {
    let f = file(&app)?;
    for f in [issues::older(&f), f] {
        match fs::remove_file(f) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("Couldn’t clear it: {e}")),
            _ => {}
        }
    }
    issues::forget();
    Ok(())
}

/// Asks where, and saves everything needed to look into a problem. `None` if the user cancelled.
#[tauri::command(async)]
pub fn save_problems(app: AppHandle) -> Result<Option<PathBuf>, String> {
    let Some(to) = app
        .dialog()
        .file()
        .set_title("Save the problem log")
        .set_file_name("moult-problems.zip")
        .add_filter("Zip", &["zip"])
        .blocking_save_file()
        .and_then(|f| f.into_path().ok())
    else {
        return Ok(None);
    };
    names(&app);
    let settings = serde_json::to_string_pretty(&settings(&app)).unwrap_or_default();
    let parts = [
        ("problems.log", text(&app)),
        ("about.txt", about(&app)),
        ("windows.txt", crashes()),
        ("settings.json", settings),
    ];
    pack(&parts)
        .and_then(|b| fs::write(&to, b))
        .map_err(|e| format!("Couldn’t save the zip: {e}"))?;
    Ok(Some(to))
}

/// Names are replaced once more, as a server may have been added after a line was written.
fn pack(parts: &[(&str, String)]) -> std::io::Result<Vec<u8>> {
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let plain = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, text) in parts {
        zip.start_file(*name, plain)?;
        zip.write_all(issues::clean_all(text).as_bytes())?;
    }
    Ok(zip.finish()?.into_inner())
}

fn about(app: &AppHandle) -> String {
    let mut out = format!(
        "Moult {}{}\nWindow: WebView2 {}\nWindows: {}\n",
        app.package_info().version,
        if crate::portable::folder().is_some() {
            ", portable"
        } else {
            ""
        },
        tauri::webview_version().unwrap_or_else(|e| e.to_string()),
        windows(),
    );
    for d in moult_scan::drives() {
        out += &format!(
            "{} {:?}: {} GB free of {} GB\n",
            d.name,
            d.kind,
            d.free >> 30,
            d.total >> 30
        );
    }
    out
}

#[cfg(windows)]
fn windows() -> String {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
    let key = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let Ok(key) = key else { return "unknown".into() };
    let get = |n: &str| key.get_value::<String, _>(n).unwrap_or_default();
    format!(
        "{} {}, build {}",
        get("EditionID"),
        get("DisplayVersion"),
        get("CurrentBuild")
    )
}
#[cfg(not(windows))]
fn windows() -> String {
    "no".into()
}

/// What Windows wrote down when Moult crashed or hung. Moult itself can't note those.
fn crashes() -> String {
    let exe = std::env::current_exe().ok();
    let exe = exe
        .as_ref()
        .and_then(|e| e.file_name())
        .map_or("moult.exe".into(), |n| n.to_string_lossy());
    let ask = format!(
        "/q:*[System[Provider[@Name='Application Error' or @Name='Application Hang']] and EventData[Data='{exe}']]"
    );
    let mut c = quiet("wevtutil");
    c.args(["qe", "Application", &ask, "/c:20", "/rd:true", "/f:text"]);
    match run(&mut c, None, Duration::from_secs(20), Halt::All) {
        Ok(d) if d.ok() && d.out.trim().is_empty() => "Windows has no crash or hang of Moult.".into(),
        // The `User` line is an account number that is the same everywhere.
        Ok(d) if d.ok() => {
            let lines = d.out.lines().filter(|l| !l.trim_start().starts_with("User:"));
            lines.collect::<Vec<_>>().join("\n")
        }
        _ => "Windows didn’t say whether Moult crashed.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn the_zip_opens_and_names_nobody() {
        issues::hide("zed.quill", "<user>");
        let long = "a line that is long enough\n".repeat(500);
        let b = pack(&[("a.log", r"C:\Users\Zed.Quill\x".into()), ("b.txt", long.clone())]).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(b)).unwrap();
        let mut read = |n| {
            let mut s = String::new();
            zip.by_name(n).unwrap().read_to_string(&mut s).unwrap();
            s
        };
        assert_eq!(read("a.log"), r"C:\Users\<user>\x");
        assert_eq!(read("b.txt"), long.trim(), "nothing is cut");
    }
}
