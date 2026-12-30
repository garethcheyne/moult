//! Build folders in projects nobody has touched for a while. When the user turns it on, Moult
//! starts with Windows as `moult.exe --tidy`: no window, one look at the project folders, and a
//! small prompt if there is enough to be worth it. It never deletes anything by itself.

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use moult_scan::{Event, Item, Progress, Safety};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

use crate::{load, portable, roots, save, settings, watch::Note, App};

pub const FLAG: &str = "--tidy";
/// The small window that says what was found.
pub const PROMPT: &str = "prompt";
/// Less than this isn't worth interrupting anyone for.
const WORTH: u64 = 1 << 30;
const WEEK: u64 = 7 * 24 * 3600 * 1000;
/// Signing in is busy enough without a scan.
pub const SETTLE: Duration = Duration::from_secs(120);

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Tidy {
    /// Look when the user signs in to Windows.
    pub on: bool,
    /// How long a project must sit untouched.
    pub months: u32,
    /// When the prompt last showed, so it comes once a week at most.
    pub asked: u64,
}
impl Default for Tidy {
    fn default() -> Self {
        Tidy {
            on: false,
            months: 3,
            asked: 0,
        }
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// The same choice as `unused` in the interface.
fn unused(i: &Item, months: u32, now: u64) -> bool {
    let limit = u64::from(months) * 2_627_000_000;
    matches!(i.safety, Safety::Rebuild | Safety::Download)
        && !i.shared
        && i.last_active.is_some_and(|t| now.saturating_sub(t) > limit)
}

#[tauri::command(async)]
pub fn tidy(app: AppHandle) -> Tidy {
    settings(&app).tidy
}

#[tauri::command(async)]
pub fn set_tidy(app: AppHandle, on: bool, months: u32) -> Result<(), String> {
    if !(1..=24).contains(&months) {
        return Err("Choose between 1 and 24 months.".into());
    }
    if portable::folder().is_none() {
        start_with_windows(&app, load(&app)?.watch.on, on)?;
    } else if on {
        return Err("The portable Moult can’t start with Windows, because it may move. Install Moult for that.".into());
    }
    save(&app, |s| (s.tidy.on, s.tidy.months) = (on, months))
}

/// Adds or removes Moult's line in the list of programs Windows starts for this user. The
/// uninstaller removes the same one. Watching looks at old projects too, so there is never both.
#[cfg(windows)]
pub fn start_with_windows(app: &AppHandle, watch: bool, tidy: bool) -> Result<(), String> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let oops = |e: std::io::Error| format!("Windows didn’t save that: {e}");
    let (run, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .map_err(oops)?;
    let name = app.config().product_name.as_deref().unwrap_or("Moult");
    if watch || tidy {
        let flag = if watch { crate::watch::FLAG } else { FLAG };
        let exe = std::env::current_exe().map_err(oops)?;
        run.set_value(name, &format!("\"{}\" {flag}", exe.display()))
            .map_err(oops)
    } else {
        match run.delete_value(name) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(oops(e)),
            _ => Ok(()),
        }
    }
}
#[cfg(not(windows))]
pub fn start_with_windows(_: &AppHandle, _: bool, _: bool) -> Result<(), String> {
    Err("Only on Windows.".into())
}

/// `open`, where nobody is waiting to hear that it failed.
pub fn show(app: &AppHandle, page: Option<&str>) {
    if let Err(e) = open(app, page) {
        moult_scan::issues::note(|| format!("Moult’s window didn’t open: {e}"));
    }
}

/// Opens Moult's window, or brings it forward, at `page` if that is given.
pub fn open(app: &AppHandle, page: Option<&str>) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window("main") {
        w.unminimize()?;
        if let Some(page) = page {
            w.emit_to("main", "go", page)?;
        }
        return w.set_focus();
    }
    let config = &app.config().app.windows[0];
    let folder = match portable::folder() {
        Some(dir) => dir.join("window"),
        None => app.path().app_local_data_dir()?,
    };
    let window = or_beside(&folder, |folder| {
        let mut window = WebviewWindowBuilder::from_config(app, config)?.data_directory(folder);
        if let Some(page) = page {
            window = window.initialization_script(format!("window.moultPage = '{page}'"));
        }
        window.build()
    })?;
    crate::text::fit(app, &window);
    Ok(())
}

/// Makes a window that keeps its browser files in `folder`, or in another beside them if that is
/// taken. After Moult is stopped by force, WebView2 can hold a folder for a minute and refuse a new
/// window, so Moult wouldn't start. Nothing of the user's is kept there.
pub fn or_beside<T>(folder: &Path, make: impl Fn(PathBuf) -> tauri::Result<T>) -> tauri::Result<T> {
    let mut made = make(folder.to_path_buf());
    for n in 2..=6 {
        if !matches!(made, Err(tauri::Error::Runtime(_))) {
            break;
        }
        made = make(folder.join(format!("window-{n}")));
    }
    made
}

/// The look at sign-in. Leaves no window and no process behind unless there is something to say.
pub fn look(app: AppHandle, wait: bool) {
    std::thread::spawn(move || {
        if wait {
            std::thread::sleep(SETTLE);
        }
        let asked = settings(&app).tidy;
        if asked.on && now().saturating_sub(asked.asked) > WEEK {
            let old = find(&app, asked.months);
            // The user may have opened Moult meanwhile, and can see it all there.
            if let Some(old) = old.filter(|_| app.webview_windows().is_empty()) {
                let _ = save(&app, |s| s.tidy.asked = now());
                match prompt(&app, vec![old]) {
                    Ok(()) => return,
                    Err(e) => moult_scan::issues::note(|| format!("The prompt didn’t open: {e}")),
                }
            }
        }
        if app.webview_windows().is_empty() && !crate::watch::running(&app) {
            app.exit(0);
        }
    });
}

/// Old build folders, if there is enough in them to be worth saying.
pub fn find(app: &AppHandle, months: u32) -> Option<Note> {
    let (found, now) = (Mutex::new(Vec::new()), now());
    // Without the user's own rules, it could ask about folders they left out.
    let settings = load(app).ok()?;
    moult_scan::scan_builds(&roots(app), &settings.rules, &Progress::default(), &|e| {
        if let Event::Item(i) = e {
            if unused(&i, months, now) {
                found.lock().unwrap().push(i.bytes);
            }
        }
    });
    let found = found.into_inner().unwrap();
    let bytes = found.iter().sum();
    (bytes >= WORTH).then_some(Note::Builds {
        folders: found.len(),
        bytes,
        months,
    })
}

/// A small window in the corner, which doesn't take the keyboard from what the user is doing.
/// Replaces one that is still there.
pub fn prompt(app: &AppHandle, notes: Vec<Note>) -> tauri::Result<()> {
    let lines = if notes.len() > 1 { notes.len() as f64 } else { 0.0 };
    *app.state::<App>().notes.lock().unwrap() = notes;
    let size = {
        let zoom = settings(app).text.zoom();
        LogicalSize::new(420.0 * zoom, (232.0 + 38.0 * lines) * zoom)
    };
    if let Some(w) = app.get_webview_window(PROMPT) {
        w.destroy()?;
        // Its name is free a moment later.
        for _ in 0..50 {
            if app.get_webview_window(PROMPT).is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let w = WebviewWindowBuilder::new(app, PROMPT, WebviewUrl::default())
        .initialization_script("window.moultPage = 'prompt'")
        .title("Moult")
        .inner_size(size.width, size.height)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .focused(false)
        .visible(false)
        .build()?;
    crate::text::fit(app, &w);
    if let Some(m) = w.primary_monitor()? {
        let (area, outer) = (m.work_area(), w.outer_size()?);
        let gap = (16.0 * m.scale_factor()) as i32;
        w.set_position(PhysicalPosition::new(
            area.position.x + area.size.width as i32 - outer.width as i32 - gap,
            area.position.y + area.size.height as i32 - outer.height as i32 - gap,
        ))?;
    }
    w.show()
}

/// Ends the prompt, opening Moult at `page` if one was chosen.
#[tauri::command]
pub async fn prompt_answer(app: AppHandle, page: Option<String>) -> Result<(), String> {
    if let Some(page) = page {
        let known = ["home", "tidy", "docker", "watch"].into_iter().find(|p| *p == page);
        open(&app, known).map_err(|e| e.to_string())?;
    }
    if let Some(w) = app.get_webview_window(PROMPT) {
        w.close().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use moult_scan::{Area, Clean};

    #[test]
    fn only_old_folders_that_come_back_count() {
        const DAY: u64 = 86_400_000;
        let now = 1000 * DAY;
        let item = |days: Option<u64>, safety| Item {
            id: String::new(),
            area: Area::Build,
            group: String::new(),
            name: String::new(),
            path: None,
            bytes: 1,
            safety,
            clean: Clean::Folder,
            note: String::new(),
            command: None,
            last_active: days.map(|d| now - d * DAY),
            elsewhere: 0,
            shared: false,
            unreadable: 0,
        };
        assert!(unused(&item(Some(95), Safety::Download), 3, now));
        assert!(!unused(&item(Some(85), Safety::Download), 3, now));
        assert!(unused(&item(Some(85), Safety::Rebuild), 2, now));
        assert!(!unused(&item(None, Safety::Rebuild), 1, now), "unknown age");
        assert!(!unused(&item(Some(900), Safety::Data), 1, now), "check first");
        let shared = Item {
            shared: true,
            ..item(Some(900), Safety::Download)
        };
        assert!(!unused(&shared, 1, now), "frees almost nothing");
    }
}
