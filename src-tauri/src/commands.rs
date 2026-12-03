//! Commands the frontend calls through `invoke`.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::error::{Result, msg};
use crate::model::{
    ConnectionInput, CredentialInput, FolderInput, Protocol, RdpScreen, RdpSize, Resolved, Settings, Tree,
    VaultData, split_quick_address,
};
use crate::backup::{self, UiState};
use crate::placement;
use crate::ssh::{Sessions, SshAnswer, SshEvent};
use crate::{rdp, vault};

pub struct AppState {
    vault_path: PathBuf,
    vault: Mutex<Option<vault::Unlocked>>,
    ssh: Sessions,
    /// Last time you used the main window, for auto-lock. Wall-clock time, so
    /// time spent asleep or suspended counts as idle.
    last_activity: Mutex<SystemTime>,
    /// A backup that was opened to import, until you confirm or cancel.
    backup: Mutex<Option<backup::Opened>>,
    /// Where each saved connection's session window was left.
    windows: placement::Store,
}

impl AppState {
    pub fn new(vault_path: PathBuf) -> Self {
        Self {
            vault: Mutex::new(None),
            ssh: Sessions::default(),
            last_activity: Mutex::new(SystemTime::now()),
            backup: Mutex::new(None),
            windows: placement::Store::load(vault_path.with_file_name("windows.json")),
            vault_path,
        }
    }

    pub fn ssh(&self) -> &Sessions {
        &self.ssh
    }

    pub fn windows(&self) -> &placement::Store {
        &self.windows
    }

    /// Forget window positions of connections that are no longer there.
    fn forget_old_windows(&self, data: &VaultData) {
        self.windows.retain(|id| data.connections.iter().any(|c| c.id == *id));
    }

    fn lock(&self) -> MutexGuard<'_, Option<vault::Unlocked>> {
        self.vault.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn opened_backup(&self) -> MutexGuard<'_, Option<backup::Opened>> {
        self.backup.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether the data file may be replaced: Reach is unlocked, or has no data yet.
    fn may_replace(&self, vault: &Option<vault::Unlocked>) -> Result<()> {
        if vault.is_none() && vault::exists(&self.vault_path) {
            return Err(msg("The vault is locked."));
        }
        Ok(())
    }

    fn touch(&self) {
        *self.last_activity.lock().unwrap_or_else(|e| e.into_inner()) = SystemTime::now();
    }

    /// Lock the vault if it has been idle for longer than the auto-lock setting.
    /// Returns that setting (in minutes) when it locked. Open SSH and RDP
    /// sessions keep running; only opening new ones needs the password again.
    pub fn lock_if_idle(&self) -> Option<u32> {
        let mut guard = self.lock();
        let minutes = guard.as_ref()?.data.settings.auto_lock_minutes;
        if minutes == 0 {
            return None;
        }
        let last = *self.last_activity.lock().unwrap_or_else(|e| e.into_inner());
        // A clock set backwards reads as "just now", never as a reason to lock.
        let idle = SystemTime::now().duration_since(last).unwrap_or_default();
        if idle < Duration::from_secs(u64::from(minutes) * 60) {
            return None;
        }
        *guard = None;
        *self.opened_backup() = None;
        Some(minutes)
    }

    fn read<T>(&self, f: impl FnOnce(&VaultData) -> Result<T>) -> Result<T> {
        let guard = self.lock();
        let v = guard.as_ref().ok_or_else(|| msg("The vault is locked."))?;
        f(&v.data)
    }

    /// Apply a change, save the vault, and return the new tree. If saving fails
    /// the change is rolled back so memory and disk never disagree.
    fn modify(&self, f: impl FnOnce(&mut VaultData) -> Result<()>) -> Result<Tree> {
        self.change(f, true)
    }

    /// Like `modify`, but leaves `vault.json.bak` as it was. For Recent, which
    /// changes on every connect and shouldn't push out the previous version.
    fn modify_recent(&self, f: impl FnOnce(&mut VaultData) -> Result<()>) -> Result<Tree> {
        self.change(f, false)
    }

    fn change(&self, f: impl FnOnce(&mut VaultData) -> Result<()>, backup: bool) -> Result<Tree> {
        self.touch();
        let mut guard = self.lock();
        let v = guard.as_mut().ok_or_else(|| msg("The vault is locked."))?;
        let before = v.data.clone();
        let save = |v: &vault::Unlocked| {
            if backup { v.save(&self.vault_path) } else { v.save_keep_backup(&self.vault_path) }
        };
        if let Err(e) = f(&mut v.data).and_then(|_| save(v)) {
            v.data = before;
            return Err(e);
        }
        Ok(Tree::from(&v.data))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultStatus {
    exists: bool,
    unlocked: bool,
    path: String,
    min_password_length: usize,
}

#[tauri::command]
pub async fn vault_status(state: State<'_, AppState>) -> Result<VaultStatus> {
    Ok(VaultStatus {
        exists: vault::exists(&state.vault_path),
        unlocked: state.lock().is_some(),
        path: state.vault_path.display().to_string(),
        min_password_length: vault::MIN_PASSWORD_LEN,
    })
}

#[tauri::command]
pub async fn vault_create(state: State<'_, AppState>, password: String) -> Result<Tree> {
    let password = Zeroizing::new(password);
    let path = state.vault_path.clone();
    let opened = tauri::async_runtime::spawn_blocking(move || vault::create(&path, &password))
        .await
        .map_err(|e| msg(e.to_string()))??;
    let tree = Tree::from(&opened.data);
    *state.lock() = Some(opened);
    state.touch();
    Ok(tree)
}

#[tauri::command]
pub async fn vault_unlock(state: State<'_, AppState>, password: String) -> Result<Tree> {
    let password = Zeroizing::new(password);
    let path = state.vault_path.clone();
    // Key derivation takes a moment on purpose; keep it off the UI thread.
    let opened = tauri::async_runtime::spawn_blocking(move || vault::unlock(&path, &password))
        .await
        .map_err(|e| msg(e.to_string()))??;
    let tree = Tree::from(&opened.data);
    state.forget_old_windows(&opened.data);
    *state.lock() = Some(opened);
    state.touch();
    Ok(tree)
}

#[tauri::command]
pub async fn vault_lock(state: State<'_, AppState>) -> Result<()> {
    *state.lock() = None;
    *state.opened_backup() = None;
    Ok(())
}

/// The main window reports that you're using it (throttled), for auto-lock.
#[tauri::command]
pub async fn vault_touch(state: State<'_, AppState>) -> Result<()> {
    state.touch();
    Ok(())
}

#[tauri::command]
pub async fn vault_change_password(app: AppHandle, current: String, new: String) -> Result<()> {
    let current = Zeroizing::new(current);
    let new = Zeroizing::new(new);
    // Two key derivations, about a second: off the UI thread.
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        state.touch();
        let mut guard = state.lock();
        let v = guard.as_mut().ok_or_else(|| msg("The vault is locked."))?;
        v.change_password(&state.vault_path, &current, &new)
    })
    .await
    .map_err(|e| msg(e.to_string()))?
}

/// Save everything in Reach, plus the interface's remembered choices, to `path`.
#[tauri::command]
pub async fn backup_export(app: AppHandle, path: PathBuf, password: String, ui: UiState) -> Result<()> {
    let password = Zeroizing::new(password);
    let version = app.package_info().version.to_string();
    // A key derivation to check the password: off the UI thread.
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        state.touch();
        let guard = state.lock();
        let v = guard.as_ref().ok_or_else(|| msg("The vault is locked."))?;
        backup::export(v, &password, &ui, &version, &path)
    })
    .await
    .map_err(|e| msg(e.to_string()))?
}

/// Decrypt a backup and say what's in it. Nothing changes until `backup_restore`.
#[tauri::command]
pub async fn backup_open(app: AppHandle, path: PathBuf, password: String) -> Result<backup::Summary> {
    let password = Zeroizing::new(password);
    let version = app.package_info().version.to_string();
    let state = app.state::<AppState>();
    state.may_replace(&state.lock())?;
    state.touch();
    let opened = tauri::async_runtime::spawn_blocking(move || backup::open(&path, &password, &version))
        .await
        .map_err(|e| msg(e.to_string()))??;
    let summary = opened.summary.clone();
    *state.opened_backup() = Some(opened);
    Ok(summary)
}

/// Replace everything with the opened backup, master password included.
#[tauri::command]
pub async fn backup_restore(state: State<'_, AppState>) -> Result<Restored> {
    state.touch();
    let mut guard = state.lock();
    state.may_replace(&guard)?;
    let opened = state
        .opened_backup()
        .take()
        .ok_or_else(|| msg("Choose the backup again."))?;
    let (vault, ui) = opened.restore(&state.vault_path)?;
    let tree = Tree::from(&vault.data);
    state.forget_old_windows(&vault.data);
    *guard = Some(vault);
    Ok(Restored { tree, ui })
}

#[tauri::command]
pub async fn backup_cancel(state: State<'_, AppState>) -> Result<()> {
    *state.opened_backup() = None;
    Ok(())
}

/// The restored data, and the interface choices to put back.
#[derive(Serialize)]
pub struct Restored {
    tree: Tree,
    ui: UiState,
}

#[tauri::command]
pub async fn save_settings(state: State<'_, AppState>, settings: Settings) -> Result<Tree> {
    settings.validate()?;
    state.modify(|d| {
        d.settings = settings;
        Ok(())
    })
}

#[tauri::command]
pub async fn get_tree(state: State<'_, AppState>) -> Result<Tree> {
    state.read(|d| Ok(Tree::from(d)))
}

#[tauri::command]
pub async fn save_connection(state: State<'_, AppState>, input: ConnectionInput) -> Result<Saved> {
    let mut id = Uuid::nil();
    let tree = state.modify(|d| {
        id = d.save_connection(input)?;
        Ok(())
    })?;
    Ok(Saved { id, tree })
}

#[tauri::command]
pub async fn duplicate_connection(state: State<'_, AppState>, id: Uuid) -> Result<Saved> {
    let mut new_id = Uuid::nil();
    let tree = state.modify(|d| {
        new_id = d.duplicate_connection(id)?;
        Ok(())
    })?;
    Ok(Saved { id: new_id, tree })
}

#[tauri::command]
pub async fn delete_connection(state: State<'_, AppState>, id: Uuid) -> Result<Tree> {
    let tree = state.modify(|d| {
        d.delete_connection(id);
        Ok(())
    })?;
    state.windows.retain(|other| *other != id);
    Ok(tree)
}

#[tauri::command]
pub async fn save_folder(state: State<'_, AppState>, input: FolderInput) -> Result<Saved> {
    let mut id = Uuid::nil();
    let tree = state.modify(|d| {
        id = d.save_folder(input)?;
        Ok(())
    })?;
    Ok(Saved { id, tree })
}

#[tauri::command]
pub async fn delete_folder(state: State<'_, AppState>, id: Uuid) -> Result<Tree> {
    state.modify(|d| {
        d.delete_folder(id);
        Ok(())
    })
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    Connection,
    Folder,
}

/// Drag and drop / "Move to…": put a connection or folder into `folder_id`
/// (`None` = top level).
#[tauri::command]
pub async fn move_item(
    state: State<'_, AppState>,
    kind: ItemKind,
    id: Uuid,
    folder_id: Option<Uuid>,
) -> Result<Tree> {
    state.modify(|d| match kind {
        ItemKind::Connection => d.move_connection(id, folder_id),
        ItemKind::Folder => d.move_folder(id, folder_id),
    })
}

/// Take a connection or quick connect off Recent on Home.
#[tauri::command]
pub async fn remove_recent(state: State<'_, AppState>, id: Uuid) -> Result<Tree> {
    state.modify_recent(|d| d.remove_recent(id))
}

/// Empty Recent on Home.
#[tauri::command]
pub async fn clear_recent(state: State<'_, AppState>) -> Result<Tree> {
    state.modify_recent(|d| {
        d.clear_recent();
        Ok(())
    })
}

#[tauri::command]
pub async fn save_credential(state: State<'_, AppState>, input: CredentialInput) -> Result<Saved> {
    let mut id = Uuid::nil();
    let tree = state.modify(|d| {
        id = d.save_credential(input)?;
        Ok(())
    })?;
    Ok(Saved { id, tree })
}

#[tauri::command]
pub async fn delete_credential(state: State<'_, AppState>, id: Uuid) -> Result<Tree> {
    state.modify(|d| {
        d.delete_credential(id);
        Ok(())
    })
}

/// A saved item's id plus the updated tree.
#[derive(Serialize)]
pub struct Saved {
    id: Uuid,
    tree: Tree,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum ConnectOutcome {
    /// Comes with the tree, which now has the connection first under Recent.
    Launched { tree: Option<Tree> },
    /// Nothing saved to log in with; the UI should ask and call `connect` again.
    #[serde(rename_all = "camelCase")]
    NeedCredentials { username: String, domain: String },
}

/// A login typed into the "log in" prompt. Used for one launch, never saved.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginOverride {
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    domain: Option<String>,
    #[serde(default)]
    password: Option<String>,
}

impl LoginOverride {
    fn apply(self, target: &mut Resolved) {
        if let Some(u) = self.username.map(|u| u.trim().to_string()).filter(|u| !u.is_empty()) {
            target.username = u;
        }
        if let Some(d) = self.domain {
            target.domain = d.trim().to_string();
        }
        if self.password.is_some() {
            target.password = self.password;
        }
    }
}

/// Open a saved connection. `login` overrides the saved login for this launch
/// only (used after the "log in" prompt).
#[tauri::command]
pub async fn connect(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Uuid,
    login: Option<LoginOverride>,
) -> Result<ConnectOutcome> {
    let mut target = state.read(|d| d.resolve(id))?;
    if let Some(login) = login {
        login.apply(&mut target);
    }
    let mut outcome = launch(&app, &state, target, Some(id))?;
    if let ConnectOutcome::Launched { tree } = &mut outcome {
        // The session is open either way; a failed save only leaves Recent as it was.
        *tree = state.modify_recent(|d| d.set_last_connected(id, Some(now()))).ok();
    }
    Ok(outcome)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Connect to a host that isn't saved: `server`, `server:3390`, `10.0.0.5`,
/// `[fe80::1]:22`, or for SSH `user@server`. Only the address goes in the data
/// file, for Recent on Home; the login never does.
#[tauri::command]
pub async fn quick_connect(
    app: AppHandle,
    state: State<'_, AppState>,
    protocol: Protocol,
    address: String,
    login: Option<LoginOverride>,
) -> Result<ConnectOutcome> {
    let (user, host, port) = split_quick_address(protocol, &address)?;
    let name = if port == protocol.default_port() { host.clone() } else { format!("{host}:{port}") };
    let mut target = Resolved {
        name,
        protocol,
        host,
        port,
        username: user,
        domain: String::new(),
        password: None,
        ssh_key_path: String::new(),
        ssh_key_passphrase: None,
        rdp_screen: RdpScreen::Window,
        rdp_size: RdpSize::default(),
    };
    if let Some(login) = login {
        login.apply(&mut target);
    }
    let mut outcome = launch(&app, &state, target, None)?;
    if let ConnectOutcome::Launched { tree } = &mut outcome {
        *tree = state
            .modify_recent(|d| {
                d.note_quick_connect(protocol, &address, now());
                Ok(())
            })
            .ok();
    }
    Ok(outcome)
}

/// Open a session. `id` is the saved connection's, which places its window
/// where that connection's window was left; quick connects have none.
fn launch(app: &AppHandle, state: &AppState, target: Resolved, id: Option<Uuid>) -> Result<ConnectOutcome> {
    match target.protocol {
        Protocol::Rdp => {
            if rdp::needs_credentials(&target) {
                return Ok(ConnectOutcome::NeedCredentials {
                    username: target.username,
                    domain: target.domain,
                });
            }
            rdp::launch(app, &target, id)?;
        }
        Protocol::Ssh => {
            let title = format!("{} — SSH", target.name);
            let session = state.ssh.prepare(target);
            let url = format!("index.html?view=ssh&session={session}");
            // Built hidden, then placed before it appears. 960×600 is only used if
            // there's no saved place and the screen can't be read.
            let builder = WebviewWindowBuilder::new(app, format!("ssh-{session}"), WebviewUrl::App(url.into()))
                .title(title)
                .inner_size(960.0, 600.0)
                .min_inner_size(420.0, 260.0)
                .visible(false);
            // Paste reads the webview's own clipboard on Linux: the clipboard plugin
            // can't reach it from the Flatpak sandbox on Wayland (see src/lib/clipboard.ts).
            #[cfg(target_os = "linux")]
            let builder = builder.enable_clipboard_access();
            let built = builder.build();
            match built {
                Ok(window) => state.windows.show_ssh(&window, id),
                Err(e) => {
                    state.ssh.close(&session);
                    return Err(e.into());
                }
            }
        }
    }
    Ok(ConnectOutcome::Launched { tree: None })
}

#[tauri::command]
pub async fn ssh_start(
    state: State<'_, AppState>,
    session: String,
    cols: u32,
    rows: u32,
    output: Channel<InvokeResponseBody>,
    events: Channel<SshEvent>,
) -> Result<()> {
    state.ssh.start(&session, cols, rows, output, events)
}

#[tauri::command]
pub async fn ssh_write(state: State<'_, AppState>, session: String, data: String) -> Result<()> {
    state.ssh.write(&session, data.into_bytes()).await
}

#[tauri::command]
pub async fn ssh_resize(
    state: State<'_, AppState>,
    session: String,
    cols: u32,
    rows: u32,
) -> Result<()> {
    state.ssh.resize(&session, cols, rows).await
}

#[tauri::command]
pub async fn ssh_answer(
    state: State<'_, AppState>,
    session: String,
    answer: SshAnswer,
) -> Result<()> {
    state.ssh.answer(&session, answer);
    Ok(())
}

/// Web pages the About section links to. The interface names one of these
/// rather than passing a URL, so it can't open anything else.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Link {
    Source,
    Sponsors,
    Kofi,
    Releases,
}

impl Link {
    fn url(&self) -> &'static str {
        match self {
            Link::Source => "https://github.com/ThePoolboy/corestart-reach",
            Link::Sponsors => "https://github.com/sponsors/ThePoolboy",
            Link::Kofi => "https://ko-fi.com/thepoolboy",
            Link::Releases => "https://github.com/ThePoolboy/corestart-reach/releases/latest",
        }
    }
}

/// Open a link in the default web browser (through the desktop portal in a Flatpak).
#[tauri::command]
pub fn open_link(link: Link) -> Result<()> {
    open::that_detached(link.url()).map_err(|e| msg(format!("Couldn't open the web browser: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unlocked_state(minutes: u32) -> AppState {
        let dir = std::env::temp_dir().join(format!("reach-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vault.json");
        let mut v = vault::create(&path, "password1").unwrap();
        v.data.settings.auto_lock_minutes = minutes;
        let state = AppState::new(path);
        *state.lock() = Some(v);
        state
    }

    fn idle_for(state: &AppState, minutes: u64) {
        *state.last_activity.lock().unwrap() = SystemTime::now() - Duration::from_secs(minutes * 60);
    }

    #[test]
    fn auto_lock_after_idle() {
        let state = unlocked_state(15);
        state.touch();
        assert_eq!(state.lock_if_idle(), None);
        idle_for(&state, 14);
        assert_eq!(state.lock_if_idle(), None, "not idle long enough yet");
        idle_for(&state, 16);
        assert_eq!(state.lock_if_idle(), Some(15));
        assert!(state.lock().is_none(), "vault must be locked");
        assert_eq!(state.lock_if_idle(), None, "already locked");
    }

    #[test]
    fn auto_lock_never() {
        let state = unlocked_state(0);
        idle_for(&state, 60 * 24 * 30);
        assert_eq!(state.lock_if_idle(), None);
        assert!(state.lock().is_some());
    }
}
