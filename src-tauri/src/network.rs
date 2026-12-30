//! Servers the user added. Their details and Moult's sealed keys are in
//! `devices.json`; passwords are never written down.

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use moult_remote::{Device, HostKey, Link, Login, Look, Server};
use moult_scan::{Item, Progress, Tree};
use serde::Serialize;
use tauri::{ipc::Channel, AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::{folders::Walked, settings_file, App};

/// One change to `devices.json` at a time.
static FILE: Mutex<()> = Mutex::new(());

/// A device without its keys, for the interface.
#[derive(Serialize)]
pub struct Shown {
    id: String,
    name: String,
    #[serde(flatten)]
    server: Server,
}
impl From<&Device> for Shown {
    fn from(d: &Device) -> Shown {
        Shown {
            id: d.id.clone(),
            name: d.name.clone(),
            server: d.server.clone(),
        }
    }
}

/// The name of a server's disk among the trees. No drive has a `|` in its name.
fn place(id: &str, disk: &str) -> String {
    format!("{id}|{disk}")
}

fn file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(settings_file(app)?.with_file_name("devices.json"))
}

fn load(app: &AppHandle) -> Result<Vec<Device>, String> {
    match fs::read_to_string(file(app)?) {
        Ok(s) => serde_json::from_str(&s).map_err(|_| "The list of devices is damaged, so Moult left it alone.".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("Couldn’t read your devices: {e}")),
    }
}

fn change(app: &AppHandle, edit: impl FnOnce(&mut Vec<Device>)) -> Result<(), String> {
    let _one = FILE.lock().unwrap();
    let mut list = load(app)?;
    edit(&mut list);
    let to = file(app)?;
    let text = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
    let part = to.with_extension("json.new");
    fs::create_dir_all(to.parent().expect("settings file has a folder"))
        .and_then(|_| fs::write(&part, text))
        .and_then(|_| fs::rename(&part, &to))
        .map_err(|e| format!("Couldn’t save your devices: {e}"))
}

fn find(app: &AppHandle, id: &str) -> Result<Device, String> {
    let found = load(app)?.into_iter().find(|d| d.id == id);
    found.ok_or_else(|| "That device is no longer in Moult.".into())
}

#[tauri::command(async)]
pub fn devices(app: AppHandle) -> Result<Vec<Shown>, String> {
    Ok(load(&app)?.iter().map(Shown::from).collect())
}

/// Asks a server for its key, for the user to confirm.
#[tauri::command]
pub async fn host_key(app: AppHandle, server: Server) -> Result<HostKey, String> {
    let server = server.checked()?;
    if load(&app)?.iter().any(|d| d.server == server) {
        return Err("That server is already in Moult with this account.".into());
    }
    moult_remote::host_key(&server.host, server.port).await
}

#[tauri::command(async)]
pub fn pick_key(app: AppHandle) -> Option<PathBuf> {
    let mut ask = app.dialog().file().set_title("Choose your private key");
    if let Some(ssh) = app
        .path()
        .home_dir()
        .ok()
        .map(|h| h.join(".ssh"))
        .filter(|p| p.is_dir())
    {
        ask = ask.set_directory(ssh);
    }
    ask.blocking_pick_file()?.into_path().ok()
}

/// Signs in once with `login`, gives Moult its own key there and saves the device.
#[tauri::command]
pub async fn add_device(
    app: AppHandle,
    name: String,
    server: Server,
    host_key: String,
    login: Login,
) -> Result<Shown, String> {
    let server = server.checked()?;
    // Fails now if the list can't be read, not after a key was added.
    load(&app)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let device = moult_remote::add(format!("{now:x}"), &name, &server, &host_key, &login).await?;
    if let Err(e) = change(&app, |l| l.push(device.clone())) {
        let _ = moult_remote::remove(&device).await;
        return Err(e);
    }
    Ok(Shown::from(&device))
}

/// Takes Moult's key off the server and forgets it. `here_only` skips the server.
#[tauri::command]
pub async fn remove_device(app: AppHandle, state: State<'_, App>, id: String, here_only: bool) -> Result<(), String> {
    let device = find(&app, &id)?;
    if !here_only {
        moult_remote::remove(&device).await?;
    }
    change(&app, |l| l.retain(|d| d.id != id))?;
    let mine = place(&id, "");
    state.trees.lock().unwrap().retain(|k, _| !k.starts_with(&mine));
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    #[serde(flatten)]
    look: Look,
    /// What Docker says could go.
    docker: Vec<Item>,
}

/// Signs in and reports the disks.
#[tauri::command]
pub async fn open_device(app: AppHandle, id: String) -> Result<Opened, String> {
    let link = Link::open(&find(&app, &id)?).await?;
    let (look, docker) = (moult_remote::look(&link).await, moult_remote::docker(&link).await);
    link.close().await;
    Ok(Opened { look: look?, docker })
}

/// Measures one disk of a server. What it has found so far can be browsed.
/// Starting another cancels this one. Returns whether it finished.
#[tauri::command]
pub async fn scan_device(
    app: AppHandle,
    state: State<'_, App>,
    id: String,
    disk: String,
    channel: Channel<Walked>,
) -> Result<bool, String> {
    let progress = Arc::new(Progress::default());
    if let Some(old) = state.remote.lock().unwrap().replace(progress.clone()) {
        old.cancel();
    }
    let key = place(&id, &disk);
    let show = |tree: Tree| {
        // A cancelled scan must not replace what a newer one found.
        let live = state
            .remote
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(p, &progress));
        if live {
            state.trees.lock().unwrap().insert(key.clone(), Arc::new(tree));
        }
    };
    let link = Link::open(&find(&app, &id)?).await?;
    let look = moult_remote::look(&link).await?;
    if !look.disks.iter().any(|d| d.path == disk) {
        return Err(format!("{disk} is no longer a disk on this server."));
    }
    let done = moult_remote::walk(&link, &disk, look.full, &progress, |tree, files| {
        let bytes = tree.bytes();
        show(tree);
        let _ = channel.send(Walked { files, bytes });
    })
    .await;
    link.close().await;
    Ok(done?.map(show).is_some())
}

#[tauri::command]
pub fn cancel_device(state: State<App>) {
    if let Some(p) = state.remote.lock().unwrap().as_ref() {
        p.cancel();
    }
}

/// Known places on a disk that was measured.
#[tauri::command(async)]
pub fn device_items(state: State<App>, id: String, disk: String) -> Vec<Item> {
    let tree = state.trees.lock().unwrap().get(&place(&id, &disk)).cloned();
    tree.map_or_else(Vec::new, |t| moult_remote::known(&t))
}
