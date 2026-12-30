//! Moult by the clock. When the user turns it on, Moult starts with Windows as `moult.exe --tray`
//! and stays as an icon with no window. It looks at free space every few minutes, and at Docker and
//! old build folders far less often. It only ever says what it found: nothing here deletes.

use std::{
    collections::{HashMap, VecDeque},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
    time::Duration,
};

use moult_scan::{docker, Drive, Event, Item, Safety};
use serde::{Deserialize, Serialize};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, State, Wry,
};

use crate::{load, portable, save, settings, tidy, App};

pub const FLAG: &str = "--tray";
const ICON: &str = "moult";
const EVERY: Duration = Duration::from_secs(5 * 60);
const HOUR: u64 = 3600 * 1000;
const DAY: u64 = 24 * HOUR;
const WEEK: u64 = 7 * DAY;
/// Reading every project is left until nobody is using the PC.
const AWAY: Duration = Duration::from_secs(5 * 60);

/// One thing to watch, and when it is worth saying.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Limit {
    on: bool,
    /// Gigabytes, or days for containers.
    at: u32,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Watch {
    pub on: bool,
    /// Less free space than this.
    low: Limit,
    /// This much gone within a day.
    fast: Limit,
    /// Containers stopped for this long.
    containers: Limit,
    /// This much for Docker's disk to give back.
    disk: Limit,
}
impl Default for Watch {
    fn default() -> Self {
        let at = |at| Limit { on: true, at };
        Watch {
            on: false,
            low: at(20),
            fast: at(20),
            containers: at(30),
            disk: at(20),
        }
    }
}

/// When things were last looked at or said, by name. Kept in the settings, so a restart
/// doesn't say it all again.
pub type Times = HashMap<String, u64>;

/// Something worth saying.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Note {
    Builds { folders: usize, bytes: u64, months: u32 },
    Low { drive: String, free: u64 },
    Fast { drive: String, bytes: u64, free: u64 },
    Containers { count: usize, bytes: u64, days: u32 },
    Disk { bytes: u64 },
}
impl Note {
    /// Its name in `Times`.
    fn key(&self) -> String {
        match self {
            Note::Builds { .. } => "builds".into(),
            Note::Low { drive, .. } => format!("low/{drive}"),
            Note::Fast { drive, .. } => format!("fast/{drive}"),
            Note::Containers { .. } => "containers".into(),
            Note::Disk { .. } => "disk".into(),
        }
    }
    /// How long before it may be said again.
    fn rest(&self) -> u64 {
        if matches!(self, Note::Fast { .. }) {
            DAY
        } else {
            WEEK
        }
    }
    fn due(&self, said: &Times, now: u64) -> bool {
        since(said, &self.key(), now) > self.rest()
    }
}

/// What the watcher remembers while it runs.
#[derive(Default)]
pub struct Live {
    /// Goes up each time watching starts or stops, so an older loop knows to end.
    run: AtomicU64,
    /// Nothing is looked at before this time.
    paused: AtomicU64,
    /// Docker wasn't running, so don't ask again before this time.
    docker: AtomicU64,
    /// Free space over the last day, by drive.
    seen: Mutex<HashMap<String, VecDeque<(u64, u64)>>>,
    /// Held during a look.
    looking: Mutex<()>,
    pause: Mutex<Option<CheckMenuItem<Wry>>>,
    /// The user chose Quit while Moult was busy, so the next close ends it.
    pub quit: AtomicBool,
}

fn since(times: &Times, name: &str, now: u64) -> u64 {
    now.saturating_sub(times.get(name).copied().unwrap_or(0))
}

const GB: u64 = 1 << 30;

/// What counts as low. A small drive is never expected to have more than a tenth free.
fn low_at(d: &Drive, gb: u32) -> u64 {
    (u64::from(gb) * GB).min(d.total / 10)
}

/// Adds the free space now, and says how much went within a day.
fn gone(seen: &mut VecDeque<(u64, u64)>, now: u64, free: u64) -> u64 {
    while seen.front().is_some_and(|(t, _)| now.saturating_sub(*t) > DAY) {
        seen.pop_front();
    }
    seen.push_back((now, free));
    seen.iter().map(|(_, f)| *f).max().unwrap_or(free).saturating_sub(free)
}

/// What the drives have to say. Forgets that a drive was low once it has recovered.
fn drive_notes(
    drives: &[Drive],
    w: &Watch,
    seen: &mut HashMap<String, VecDeque<(u64, u64)>>,
    said: &mut Times,
    now: u64,
) -> Vec<Note> {
    let mut out = Vec::new();
    for d in drives {
        let (drive, free) = (d.name.clone(), d.free);
        let bytes = gone(seen.entry(drive.clone()).or_default(), now, free);
        let low = low_at(d, w.low.at);
        if free > low + low / 10 {
            said.remove(&format!("low/{drive}"));
        }
        if w.low.on && free < low {
            // One line about each drive is enough.
            out.push(Note::Low { drive, free });
        } else if w.fast.on && bytes >= u64::from(w.fast.at) * GB {
            out.push(Note::Fast { drive, bytes, free });
        }
    }
    out
}

fn docker_notes(items: &[Item], w: &Watch, now: u64) -> Vec<Note> {
    let mut out = Vec::new();
    let limit = u64::from(w.containers.at) * DAY;
    let old = items
        .iter()
        .filter(|i| i.group == docker::STOPPED && i.last_active.is_some_and(|t| now.saturating_sub(t) > limit));
    let (count, bytes) = old.fold((0, 0), |(n, b), i| (n + 1, b + i.bytes));
    if w.containers.on && count > 0 {
        out.push(Note::Containers {
            count,
            bytes,
            days: w.containers.at,
        });
    }
    let bytes = items
        .iter()
        .filter(|i| i.safety == Safety::Compact)
        .map(|i| i.bytes)
        .sum();
    if w.disk.on && bytes >= u64::from(w.disk.at) * GB {
        out.push(Note::Disk { bytes });
    }
    out
}

/// Whether a question can show now without getting in the way.
fn welcome(app: &AppHandle) -> bool {
    let open = |w: tauri::WebviewWindow| !w.is_minimized().unwrap_or(false);
    app.get_webview_window(tidy::PROMPT).is_none()
        // The user is in Moult and can see it all there.
        && !app.get_webview_window("main").is_some_and(open)
        && app.state::<App>().clean.lock().unwrap().is_none()
        && !moult_scan::desk::full_screen()
}

/// One look at whatever is due, or at everything if the user asked. Shows what it found.
fn look(app: &AppHandle, asked: bool) {
    let state = app.state::<App>();
    let live = &state.watch;
    let Ok(_one) = live.looking.try_lock() else { return };
    // A damaged file holds the folders the user left out, so say nothing until it's fixed.
    let Ok(s) = load(app) else { return };
    let (w, now, before) = (s.watch, tidy::now(), s.said);
    let mut said = before.clone();
    let drives = moult_scan::fixed_drives();
    tip(app, &drives);
    let mut notes = drive_notes(&drives, &w, &mut live.seen.lock().unwrap(), &mut said, now);
    let ready = asked || welcome(app);

    let ask_docker = (w.containers.on || w.disk.on)
        && (asked || since(&said, "looked/docker", now) > DAY && now > live.docker.load(Ordering::Relaxed));
    if ready && ask_docker {
        let found = Mutex::new(Vec::new());
        let report = docker::scan(&|e| {
            if let Event::Item(i) = e {
                found.lock().unwrap().push(i);
            }
        });
        if report.state == docker::State::Ready {
            said.insert("looked/docker".into(), now);
            notes.extend(docker_notes(&found.into_inner().unwrap(), &w, now));
        } else {
            live.docker.store(now + HOUR, Ordering::Relaxed);
        }
    }
    let ask_builds = s.tidy.on
        && (asked
            || now.saturating_sub(s.tidy.asked) > WEEK
                && since(&said, "looked/builds", now) > WEEK
                && moult_scan::desk::idle() > AWAY);
    if ready && ask_builds {
        notes.extend(tidy::find(app, s.tidy.months));
        said.insert("looked/builds".into(), now);
    }

    notes.retain(|n| asked || n.due(&said, now));
    if asked || !notes.is_empty() {
        // Looking can take minutes, and the user may be in the middle of something by now.
        // Nothing is remembered then, so it's looked at again later.
        if !(asked || welcome(app)) {
            return;
        }
        for n in &notes {
            said.insert(n.key(), now);
        }
        let builds = notes.iter().any(|n| matches!(n, Note::Builds { .. }));
        if let Err(e) = tidy::prompt(app, notes) {
            moult_scan::issues::note(|| format!("The prompt didn’t open: {e}"));
            return;
        }
        if builds {
            let _ = save(app, |s| s.tidy.asked = now);
        }
    }
    if said != before {
        let _ = save(app, |s| s.said = said);
    }
}

/// What the icon says when the mouse is over it.
fn tip(app: &AppHandle, drives: &[Drive]) {
    let Some(icon) = app.tray_by_id(ICON) else { return };
    let free = |d: &Drive| format!("\n{} {} GB free", d.name, d.free / GB);
    // Windows shows 127 characters.
    let list: String = drives.iter().take(6).map(free).collect();
    let _ = icon.set_tooltip(Some(format!("Moult{list}")));
}

pub fn running(app: &AppHandle) -> bool {
    app.tray_by_id(ICON).is_some()
}

/// Shows the icon and starts looking. Does nothing if it already is.
pub fn start(app: &AppHandle) -> tauri::Result<()> {
    if running(app) {
        return Ok(());
    }
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let pause = CheckMenuItem::with_id(app, "pause", "Pause for a day", true, false, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &item("open", "Open Moult")?,
            &item("check", "Check now")?,
            &pause,
            &item("settings", "Settings")?,
            &PredefinedMenuItem::separator(app)?,
            &item("quit", "Quit")?,
        ],
    )?;
    let live = &app.state::<App>().watch;
    *live.pause.lock().unwrap() = Some(pause);
    live.paused.store(0, Ordering::Relaxed);
    TrayIconBuilder::with_id(ICON)
        .icon(tauri::include_image!("icons/tray.png"))
        .tooltip("Moult")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| {
            let id = e.id().as_ref().to_string();
            let app = app.clone();
            // A window made while Windows waits for this to return would never open.
            std::thread::spawn(move || chosen(&app, &id));
        })
        .on_tray_icon_event(|icon, e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                let app = icon.app_handle().clone();
                std::thread::spawn(move || tidy::show(&app, None));
            }
        })
        .build(app)?;

    let mine = live.run.fetch_add(1, Ordering::Relaxed) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        let live = &app.state::<App>().watch;
        if !std::env::args().any(|a| a == "--now") {
            std::thread::sleep(tidy::SETTLE);
        }
        while live.run.load(Ordering::Relaxed) == mine {
            if tidy::now() >= live.paused.load(Ordering::Relaxed) {
                if let Some(p) = &*live.pause.lock().unwrap() {
                    let _ = p.set_checked(false);
                }
                look(&app, false);
            }
            std::thread::sleep(EVERY);
        }
    });
    Ok(())
}

fn stop(app: &AppHandle) {
    let live = &app.state::<App>().watch;
    live.run.fetch_add(1, Ordering::Relaxed);
    app.remove_tray_by_id(ICON);
    *live.pause.lock().unwrap() = None;
}

fn chosen(app: &AppHandle, id: &str) {
    let state = app.state::<App>();
    match id {
        "open" => tidy::show(app, None),
        "settings" => tidy::show(app, Some("watch")),
        "check" => look(app, true),
        "pause" => {
            let now = tidy::now();
            let until = if state.watch.paused.load(Ordering::Relaxed) > now {
                0
            } else {
                now + DAY
            };
            state.watch.paused.store(until, Ordering::Relaxed);
            if let Some(p) = &*state.watch.pause.lock().unwrap() {
                let _ = p.set_checked(until > 0);
            }
        }
        "quit" => {
            let busy = state.clean.lock().unwrap().is_some();
            match app.get_webview_window("main").filter(|_| busy) {
                // Closing it asks first, or says why it can't.
                Some(w) => {
                    state.watch.quit.store(true, Ordering::Relaxed);
                    tidy::show(app, None);
                    let _ = w.close();
                }
                None => app.exit(0),
            }
        }
        _ => {}
    }
}

/// Lets go of what the last scan found once its window is gone. A whole drive is a lot to hold
/// for an icon.
pub fn rest(app: &AppHandle) {
    let state = app.state::<App>();
    for p in [&state.scan, &state.repos, &state.remote] {
        if let Some(p) = p.lock().unwrap().take() {
            p.cancel();
        }
    }
    if let Some(w) = state.walk.lock().unwrap().take() {
        w.progress.cancel();
    }
    state.trees.lock().unwrap().clear();
    state.found.lock().unwrap().clear();
    state.apps.lock().unwrap().clear();
    state.closing.store(false, Ordering::Relaxed);
}

#[tauri::command(async)]
pub fn watch(app: AppHandle) -> Watch {
    settings(&app).watch
}

/// Saves what to watch. `builds` is the choice on the Old projects page, which this includes.
#[tauri::command(async)]
pub fn set_watch(app: AppHandle, watch: Watch, builds: bool) -> Result<(), String> {
    if watch.on && portable::folder().is_some() {
        return Err("The portable Moult can’t start with Windows, because it may move. Install Moult for that.".into());
    }
    let limits = [watch.low, watch.fast, watch.containers, watch.disk];
    if limits.iter().any(|l| !(1..=1000).contains(&l.at)) {
        return Err("Choose between 1 and 1000.".into());
    }
    load(&app)?;
    tidy::start_with_windows(&app, watch.on, builds)?;
    let on = watch.on;
    save(&app, |s| (s.watch, s.tidy.on) = (watch, builds))?;
    if on {
        start(&app).map_err(|e| format!("Windows didn’t show the icon: {e}"))
    } else {
        stop(&app);
        Ok(())
    }
}

/// What the prompt says.
#[tauri::command]
pub fn prompt_notes(state: State<App>) -> Vec<Note> {
    state.notes.lock().unwrap().clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use moult_scan::DriveKind;

    fn drive(total: u64, free: u64) -> Drive {
        Drive {
            name: "C:".into(),
            label: String::new(),
            kind: DriveKind::Fixed,
            total: total * GB,
            free: free * GB,
        }
    }

    #[test]
    fn a_low_drive_is_mentioned_once_until_it_recovers() {
        let (w, mut seen, mut said) = (Watch::default(), HashMap::new(), Times::new());
        let now = 100 * WEEK;
        let mut look = |free, now, said: &mut Times| {
            let mut notes = drive_notes(&[drive(930, free)], &w, &mut seen, said, now);
            notes.retain(|n| n.due(said, now));
            for n in &notes {
                said.insert(n.key(), now);
            }
            notes.len()
        };
        assert_eq!(look(25, now, &mut said), 0);
        assert_eq!(look(19, now + 1, &mut said), 1);
        assert_eq!(look(18, now + HOUR, &mut said), 0);
        assert_eq!(look(21, now + 2 * HOUR, &mut said), 0, "barely better");
        assert_eq!(look(19, now + 3 * HOUR, &mut said), 0);
        assert_eq!(look(30, now + 4 * HOUR, &mut said), 0);
        assert_eq!(look(19, now + 5 * HOUR, &mut said), 1, "low again");
        assert_eq!(look(19, now + 5 * HOUR + WEEK + 1, &mut said), 1, "a week later");
    }

    #[test]
    fn a_small_drive_isnt_always_low() {
        assert_eq!(low_at(&drive(100, 15), 20), 10 * GB);
        assert_eq!(low_at(&drive(930, 15), 20), 20 * GB);
    }

    #[test]
    fn space_going_fast_is_measured_over_a_day() {
        let mut seen = VecDeque::new();
        assert_eq!(gone(&mut seen, 0, 100), 0);
        assert_eq!(gone(&mut seen, HOUR, 120), 0, "more free");
        assert_eq!(gone(&mut seen, 2 * HOUR, 90), 30);
        assert_eq!(gone(&mut seen, HOUR + DAY + 1, 85), 5, "the 120 is too long ago");
    }

    #[test]
    fn only_containers_stopped_long_enough_count() {
        let now = 1000 * DAY;
        let item = |group: &str, days: u64, safety| Item {
            id: String::new(),
            area: moult_scan::Area::Docker,
            group: group.into(),
            name: String::new(),
            path: None,
            bytes: 30 * GB,
            safety,
            clean: moult_scan::Clean::No,
            note: String::new(),
            command: None,
            last_active: Some(now - days * DAY),
            elsewhere: 0,
            shared: false,
            unreadable: 0,
        };
        let items = [
            item(docker::STOPPED, 31, Safety::Data),
            item(docker::STOPPED, 29, Safety::Data),
            item("Unused images", 400, Safety::Data),
            item("Virtual disk", 0, Safety::Compact),
        ];
        let mut w = Watch::default();
        let (count, bytes) = (1, 30 * GB);
        let all = [Note::Containers { count, bytes, days: 30 }, Note::Disk { bytes }];
        assert_eq!(docker_notes(&items, &w, now), all);
        w.containers.on = false;
        w.disk.at = 40;
        assert_eq!(docker_notes(&items, &w, now), []);
    }
}
