//! Commands the frontend calls through `invoke`.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::error::{Result, msg};
use crate::model::{
    ConnectionInput, CredentialInput, FolderInput, Protocol, RdpScreen, RdpSize, Resolved, Settings, Tree,
    VaultData, split_quick_address,
};
use crate::backup::{self, UiState};
use crate::placement::{self, Key};
use crate::ssh::{Sessions, SshAnswer, SshEvent};
use crate::tabs::{self, Kind, Tab, WindowInfo};
use crate::rdp_tab::{self, RdpEvent, RdpInput};
use crate::{rdp, vault};

pub struct AppState {
    vault_path: PathBuf,
    vault: Mutex<Option<vault::Unlocked>>,
    ssh: Sessions,
    /// RDP sessions in tabs.
    rdp: rdp_tab::Sessions,
    /// Last time you used the main window, for auto-lock. Wall-clock time, so
    /// time spent asleep or suspended counts as idle.
    last_activity: Mutex<SystemTime>,
    /// A backup that was opened to import, until you confirm or cancel.
    backup: Mutex<Option<backup::Opened>>,
    /// Where each saved connection's session window was left.
    windows: placement::Store,
    /// Open session windows and their tabs.
    tabs: tabs::Registry,
}

impl AppState {
    pub fn new(vault_path: PathBuf) -> Self {
        Self {
            vault: Mutex::new(None),
            ssh: Sessions::default(),
            rdp: rdp_tab::Sessions::new(vault_path.with_file_name("rdp_known_hosts.json")),
            last_activity: Mutex::new(SystemTime::now()),
            backup: Mutex::new(None),
            windows: placement::Store::load(vault_path.with_file_name("windows.json")),
            tabs: tabs::Registry::default(),
            vault_path,
        }
    }

    /// End a tab's session, whichever kind it is.
    pub fn end_session(&self, session: &str) {
        self.ssh.close(session);
        self.rdp.close(session);
    }

    pub fn windows(&self) -> &placement::Store {
        &self.windows
    }

    pub fn tabs(&self) -> &tabs::Registry {
        &self.tabs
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
    open_in: Option<OpenIn>,
) -> Result<ConnectOutcome> {
    let mut target = state.read(|d| d.resolve(id))?;
    if let Some(login) = login {
        login.apply(&mut target);
    }
    let mut outcome = launch(&app, &state, target, Some(id), open_in.unwrap_or_default())?;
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
    open_in: Option<OpenIn>,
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
    let mut outcome = launch(&app, &state, target, None, open_in.unwrap_or_default())?;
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

/// Where to open a session.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum OpenIn {
    /// As Settings says: a tab in the session window used last, or a window of
    /// its own.
    #[default]
    Default,
    /// A window of its own.
    NewWindow,
    /// A tab in the session window used last, whatever Settings says.
    Tab,
    /// A tab in this session window.
    Window { label: String },
    /// RDP in Remote Desktop Connection (mstsc) instead of a tab. Windows only;
    /// on Linux it opens a tab.
    External,
}

/// Open a session. `id` is the saved connection's, which places its window
/// where that connection's window was left; quick connects have none.
fn launch(
    app: &AppHandle,
    state: &AppState,
    target: Resolved,
    id: Option<Uuid>,
    open_in: OpenIn,
) -> Result<ConnectOutcome> {
    let title = target.name.clone();
    match target.protocol {
        Protocol::Rdp => {
            if rdp::needs_credentials(&target) {
                return Ok(ConnectOutcome::NeedCredentials {
                    username: target.username,
                    domain: target.domain,
                });
            }
            // "Open with Remote Desktop Connection" is Windows only: on Linux RDP
            // always opens in Reach.
            #[cfg(windows)]
            if matches!(open_in, OpenIn::External) {
                rdp::launch(app, &target, id)?;
                return Ok(ConnectOutcome::Launched { tree: None });
            }
            // Full screen keeps a window to itself: it would cover every other tab.
            let own = target.rdp_screen == RdpScreen::Fullscreen;
            let session = state.rdp.prepare(target);
            let tab = Tab { session: session.clone(), title, kind: Kind::Rdp };
            if let Err(e) = open_tab(app, state, tab, id, open_in, own) {
                state.rdp.close(&session);
                return Err(e);
            }
        }
        Protocol::Ssh => {
            let session = state.ssh.prepare(target);
            let tab = Tab { session: session.clone(), title, kind: Kind::Ssh };
            if let Err(e) = open_tab(app, state, tab, id, open_in, false) {
                state.ssh.close(&session);
                return Err(e);
            }
        }
    }
    Ok(ConnectOutcome::Launched { tree: None })
}

/// Put a new session's tab where `open_in` and Settings say.
/// Open a session as a tab, or in a window of its own: `own` (full-screen RDP)
/// always gets a window that takes no other tabs.
fn open_tab(app: &AppHandle, state: &AppState, tab: Tab, id: Option<Uuid>, open_in: OpenIn, own: bool) -> Result<()> {
    if own {
        // No saved place: it fills the screen, and shouldn't become the tab windows' size.
        return new_window(app, state, tab, None, true, true);
    }
    let tabs_on = state.read(|d| Ok(d.settings.session_tabs)).unwrap_or(true);
    // A window asked for on its own (Shift, "Open in new window", or tabs off
    // in Settings) has no tab strip until a second tab joins it.
    let solo = matches!(open_in, OpenIn::NewWindow) || (matches!(open_in, OpenIn::Default) && !tabs_on);
    let window = match open_in {
        OpenIn::Default if tabs_on => state.tabs.last(),
        OpenIn::Default | OpenIn::NewWindow | OpenIn::External => None,
        OpenIn::Tab => state.tabs.last(),
        OpenIn::Window { label } => Some(label),
    };
    match window.filter(|label| state.tabs.takes_tabs(label) && app.get_webview_window(label).is_some()) {
        Some(label) => add_tab(app, state, &label, tab),
        // Tabs off: the window keeps the place of the connection it was
        // opened for, as before tabs.
        None => new_window(app, state, tab, if tabs_on { Some(Key::Tabs) } else { id.map(Key::Connection) }, solo, false),
    }
}

/// Open a session window with one tab. Built hidden, then placed before it
/// appears; 960×600 is only used if there's no saved place and the screen can't
/// be read. A `solo` window shows no tab strip while it has one tab; others
/// always show it, so a session doesn't change size when a second tab joins.
fn new_window(app: &AppHandle, state: &AppState, tab: Tab, key: Option<Key>, solo: bool, own: bool) -> Result<()> {
    let label = format!("{}{}", tabs::PREFIX, Uuid::new_v4().simple());
    let title = window_title(&tab);
    // Known before the window loads, so its interface finds the tab.
    state.tabs.open_window(&label, vec![tab], own);
    let builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::App(if solo { "index.html?view=tabs&solo=1" } else { "index.html?view=tabs" }.into()))
        .title(title)
        .inner_size(960.0, 600.0)
        .min_inner_size(420.0, 260.0)
        // Sessions are always dark, so their title bar is too (Windows 11
        // would draw a white one in light mode).
        .theme(Some(tauri::Theme::Dark))
        .visible(false);
    // Paste reads the webview's own clipboard on Linux: the clipboard plugin
    // can't reach it from the Flatpak sandbox on Wayland (see src/lib/clipboard.ts).
    #[cfg(target_os = "linux")]
    let builder = builder.enable_clipboard_access();
    match builder.build() {
        Ok(window) => {
            state.windows.show_session(&window, key);
            Ok(())
        }
        Err(e) => {
            state.tabs.close_window(&label);
            Err(e.into())
        }
    }
}

/// A session window's title while `tab` is showing. The interface keeps it up
/// to date as you switch tabs.
fn window_title(tab: &Tab) -> String {
    let kind = match tab.kind {
        Kind::Ssh => "SSH",
        Kind::Rdp => "RDP",
    };
    format!("{} — {kind}", tab.title)
}

/// Add a tab to a session window that's open, and bring that window forward.
fn add_tab(app: &AppHandle, state: &AppState, label: &str, tab: Tab) -> Result<()> {
    let window = app.get_webview_window(label).ok_or_else(|| msg("That window was closed."))?;
    if !state.tabs.add(label, tab.clone()) {
        return Err(msg("That window was closed."));
    }
    app.emit_to(label, tabs::TAB_ADDED, &tab)?;
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    Ok(())
}

/// A session window's tabs, asked for when it loads.
#[tauri::command]
pub fn tabs_list(window: WebviewWindow, state: State<'_, AppState>) -> Vec<Tab> {
    state.tabs.tabs(window.label())
}

/// Open session windows, for the "Open in" and "Move to" menus.
#[tauri::command]
pub fn tab_windows(state: State<'_, AppState>) -> Vec<WindowInfo> {
    state.tabs.list()
}

/// Close a tab of this window, ending its session.
#[tauri::command]
pub fn tab_close(window: WebviewWindow, state: State<'_, AppState>, session: String) {
    if state.tabs.remove(window.label(), &session).is_some() {
        state.end_session(&session);
    }
}

/// The tabs of this window were dragged into a new order.
#[tauri::command]
pub fn tab_reorder(window: WebviewWindow, state: State<'_, AppState>, sessions: Vec<String>) {
    state.tabs.reorder(window.label(), &sessions);
}

/// Move a tab of this window to another session window, or to a new one, with
/// `handoff`: what the tab was showing. The session keeps running. On failure
/// the tab stays where it was, and must take its session back with `ssh_attach`.
#[tauri::command]
pub fn tab_move(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    session: String,
    to: OpenIn,
    handoff: serde_json::Value,
) -> Result<()> {
    let from = window.label();
    let tab = state.tabs.remove(from, &session).ok_or_else(|| msg("That tab is already closed."))?;
    let detached = if state.rdp.has(&session) { state.rdp.detach(&session) } else { state.ssh.detach(&session, handoff) };
    let moved = detached.and_then(|()| match to {
        OpenIn::Window { label } if label != from && state.tabs.takes_tabs(&label) && app.get_webview_window(&label).is_some() => {
            add_tab(&app, &state, &label, tab.clone())
        }
        _ => new_window(&app, &state, tab.clone(), Some(Key::Tabs), false, false),
    });
    if moved.is_err() {
        state.tabs.add(from, tab);
    }
    moved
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

/// Take over a session that a tab in another window let go of. Returns what that
/// tab was showing, or `None` if the session is new (then call `ssh_start`).
#[tauri::command]
pub async fn ssh_attach(
    state: State<'_, AppState>,
    session: String,
    output: Channel<InvokeResponseBody>,
    events: Channel<SshEvent>,
) -> Result<Option<serde_json::Value>> {
    state.ssh.attach(&session, output, events)
}

/// Connect an RDP tab with a desktop of `width`×`height` pixels.
#[tauri::command]
pub fn rdp_tab_start(
    state: State<'_, AppState>,
    session: String,
    width: u16,
    height: u16,
    scale: u32,
    frames: Channel<InvokeResponseBody>,
    events: Channel<RdpEvent>,
) -> Result<()> {
    state.rdp.start(&session, width, height, scale, frames, events)
}

/// Take over an RDP session a tab in another window let go of.
/// False if the session is new (then call `rdp_tab_start`).
#[tauri::command]
pub fn rdp_tab_attach(
    state: State<'_, AppState>,
    session: String,
    frames: Channel<InvokeResponseBody>,
    events: Channel<RdpEvent>,
) -> Result<bool> {
    state.rdp.attach(&session, frames, events)
}

/// How an RDP tab shows its desktop: fitted, a fixed size scaled to fit, or full screen.
#[tauri::command]
pub fn rdp_tab_screen(state: State<'_, AppState>, session: String) -> Result<crate::model::RdpScreen> {
    state.rdp.screen(&session)
}

/// Your answer to an RDP tab's certificate question.
#[tauri::command]
pub fn rdp_tab_trust(state: State<'_, AppState>, session: String, accept: bool) {
    state.rdp.trust(&session, accept);
}

/// This computer's clipboard text, for an RDP tab to offer the remote (Linux).
#[tauri::command]
pub fn rdp_tab_clipboard(state: State<'_, AppState>, session: String, text: String) {
    state.rdp.clipboard(&session, text);
}

#[tauri::command]
pub fn rdp_tab_input(state: State<'_, AppState>, session: String, input: Vec<RdpInput>) {
    state.rdp.input(&session, input);
}

#[tauri::command]
pub fn rdp_tab_resize(state: State<'_, AppState>, session: String, width: u16, height: u16, scale: u32) {
    state.rdp.resize(&session, width, height, scale);
}

/// A fixed-size RDP session joined a window with other tabs: fit it to the tab.
#[tauri::command]
pub fn rdp_tab_fit(state: State<'_, AppState>, session: String) {
    state.rdp.fit_tab(&session);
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
