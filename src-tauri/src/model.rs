//! Everything stored inside the vault, plus the secret-free views sent to the UI.
//!
//! Passwords never leave the Rust side: the UI only sees `has_password` flags and
//! sends back a [`SecretUpdate`] saying whether to keep, clear or replace a secret.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{Result, msg};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultData {
    #[serde(default)]
    pub folders: Vec<Folder>,
    #[serde(default)]
    pub connections: Vec<Connection>,
    #[serde(default)]
    pub credentials: Vec<Credential>,
    #[serde(default)]
    pub settings: Settings,
    /// Hosts opened with Quick connect, newest first, for Recent on Home.
    #[serde(default)]
    pub quick_connects: Vec<QuickConnect>,
}

/// How many quick connects Recent remembers, and how many items it shows in all.
pub const RECENT_LIMIT: usize = 8;

/// App settings. Kept inside the encrypted vault so nobody can, say, turn
/// auto-lock off by editing a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Lock the vault after this many minutes without using Reach. 0 = never.
    pub auto_lock_minutes: u32,
    /// Look for a new version after unlocking and every 12 hours (Windows only;
    /// Flatpak updates the Linux version).
    pub check_for_updates: bool,
    /// Keyboard shortcuts the user changed, by action: `"quickConnect": "Ctrl+J"`.
    /// The actions and their defaults live in the interface (lib/shortcuts.ts).
    pub shortcuts: BTreeMap<String, String>,
    /// Open new sessions as tabs in the session window used last. Off: each gets a
    /// window of its own. Only SSH sessions open in tabs so far.
    pub session_tabs: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { auto_lock_minutes: 15, check_for_updates: true, shortcuts: BTreeMap::new(), session_tabs: true }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<()> {
        if self.auto_lock_minutes > 24 * 60 {
            return Err(msg("Auto-lock can be at most 24 hours."));
        }
        // The interface checks what keys make sense; this only keeps junk out.
        let sane = |s: &String| !s.is_empty() && s.len() <= 40 && !s.contains(char::is_control);
        if self.shortcuts.len() > 32 || !self.shortcuts.iter().all(|(action, keys)| sane(action) && sane(keys)) {
            return Err(msg("Those keyboard shortcuts can't be saved."));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Rdp,
    Ssh,
}

impl Protocol {
    pub fn default_port(self) -> u16 {
        match self {
            Protocol::Rdp => 3389,
            Protocol::Ssh => 22,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RdpScreen {
    /// The remote desktop follows the window's size.
    #[default]
    Window,
    /// The remote desktop is always [`RdpSize`]. On Linux the window scales the
    /// picture; mstsc shows it at its real size, with scroll bars if needed.
    Fixed,
    Fullscreen,
}

/// The remote desktop's resolution for [`RdpScreen::Fixed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RdpSize {
    pub width: u32,
    pub height: u32,
}

impl Default for RdpSize {
    fn default() -> Self {
        Self { width: 1920, height: 1080 }
    }
}

impl RdpSize {
    /// What both RDP clients and servers accept.
    pub const MIN: Self = Self { width: 640, height: 480 };
    pub const MAX: Self = Self { width: 8192, height: 8192 };

    pub fn validate(self) -> Result<()> {
        let (min, max) = (Self::MIN, Self::MAX);
        if !(min.width..=max.width).contains(&self.width) || !(min.height..=max.height).contains(&self.height) {
            return Err(msg(format!(
                "Screen size must be from {}×{} to {}×{}.",
                min.width, min.height, max.width, max.height
            )));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub folder_id: Option<Uuid>,
    pub protocol: Protocol,
    pub host: String,
    #[serde(default)]
    pub port: Option<u16>,
    /// When set, username/domain/password come from this saved credential.
    #[serde(default)]
    pub credential_id: Option<Uuid>,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub ssh_key_path: String,
    #[serde(default)]
    pub ssh_key_passphrase: Option<String>,
    #[serde(default)]
    pub rdp_screen: RdpScreen,
    #[serde(default)]
    pub rdp_size: RdpSize,
    #[serde(default)]
    pub notes: String,
    /// When it was last opened, in seconds since 1970, for Recent on Home.
    #[serde(default)]
    pub last_connected: Option<u64>,
}

/// A host opened with Quick connect, for Recent on Home. Never a password: opening
/// it again asks for the login, like the first time.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickConnect {
    pub id: Uuid,
    pub protocol: Protocol,
    /// As it was typed: `server`, `10.0.0.5:3390`, `admin@web1`.
    pub address: String,
    /// When it was last opened, in seconds since 1970.
    pub last_connected: u64,
}

/// A reusable username/password, e.g. a domain admin account shared by many servers.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Credential {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub password: Option<String>,
}

// ---------------------------------------------------------------------------
// Views sent to the UI (no secrets)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionView {
    pub id: Uuid,
    pub name: String,
    pub folder_id: Option<Uuid>,
    pub protocol: Protocol,
    pub host: String,
    pub port: Option<u16>,
    pub credential_id: Option<Uuid>,
    pub username: String,
    pub domain: String,
    pub has_password: bool,
    pub ssh_key_path: String,
    pub has_key_passphrase: bool,
    pub rdp_screen: RdpScreen,
    pub rdp_size: RdpSize,
    pub notes: String,
    pub last_connected: Option<u64>,
}

impl From<&Connection> for ConnectionView {
    fn from(c: &Connection) -> Self {
        Self {
            id: c.id,
            name: c.name.clone(),
            folder_id: c.folder_id,
            protocol: c.protocol,
            host: c.host.clone(),
            port: c.port,
            credential_id: c.credential_id,
            username: c.username.clone(),
            domain: c.domain.clone(),
            has_password: c.password.is_some(),
            ssh_key_path: c.ssh_key_path.clone(),
            has_key_passphrase: c.ssh_key_passphrase.is_some(),
            rdp_screen: c.rdp_screen,
            rdp_size: c.rdp_size,
            notes: c.notes.clone(),
            last_connected: c.last_connected,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialView {
    pub id: Uuid,
    pub name: String,
    pub username: String,
    pub domain: String,
    pub has_password: bool,
}

impl From<&Credential> for CredentialView {
    fn from(c: &Credential) -> Self {
        Self {
            id: c.id,
            name: c.name.clone(),
            username: c.username.clone(),
            domain: c.domain.clone(),
            has_password: c.password.is_some(),
        }
    }
}

/// A quick connect under Recent, with its address taken apart for "Save as
/// connection…".
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickConnectView {
    pub id: Uuid,
    pub protocol: Protocol,
    pub address: String,
    pub last_connected: u64,
    pub username: String,
    pub host: String,
    /// `None` for the protocol's usual port.
    pub port: Option<u16>,
}

impl From<&QuickConnect> for QuickConnectView {
    fn from(q: &QuickConnect) -> Self {
        let (username, host, port) = match split_quick_address(q.protocol, &q.address) {
            Ok((user, host, port)) => (user, host, Some(port).filter(|p| *p != q.protocol.default_port())),
            Err(_) => (String::new(), q.address.clone(), None),
        };
        Self {
            id: q.id,
            protocol: q.protocol,
            address: q.address.clone(),
            last_connected: q.last_connected,
            username,
            host,
            port,
        }
    }
}

/// The whole vault as the UI sees it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tree {
    pub folders: Vec<Folder>,
    pub connections: Vec<ConnectionView>,
    pub credentials: Vec<CredentialView>,
    pub settings: Settings,
    pub quick_connects: Vec<QuickConnectView>,
}

impl From<&VaultData> for Tree {
    fn from(d: &VaultData) -> Self {
        Self {
            folders: d.folders.clone(),
            connections: d.connections.iter().map(Into::into).collect(),
            credentials: d.credentials.iter().map(Into::into).collect(),
            settings: d.settings.clone(),
            quick_connects: d.quick_connects.iter().map(Into::into).collect(),
        }
    }
}

// ---------------------------------------------------------------------------
// Input from the UI
// ---------------------------------------------------------------------------

/// What to do with a stored secret: `"keep"`, `"clear"` or `{"set": "..."}`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SecretUpdate {
    #[default]
    Keep,
    Clear,
    Set(String),
}

impl SecretUpdate {
    fn apply(self, slot: &mut Option<String>) {
        match self {
            SecretUpdate::Keep => {}
            SecretUpdate::Clear => *slot = None,
            SecretUpdate::Set(value) => *slot = Some(value),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionInput {
    pub id: Option<Uuid>,
    pub name: String,
    pub folder_id: Option<Uuid>,
    pub protocol: Protocol,
    pub host: String,
    pub port: Option<u16>,
    pub credential_id: Option<Uuid>,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub password: SecretUpdate,
    #[serde(default)]
    pub ssh_key_path: String,
    #[serde(default)]
    pub ssh_key_passphrase: SecretUpdate,
    #[serde(default)]
    pub rdp_screen: RdpScreen,
    #[serde(default)]
    pub rdp_size: RdpSize,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderInput {
    pub id: Option<Uuid>,
    pub name: String,
    pub parent_id: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialInput {
    pub id: Option<Uuid>,
    pub name: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub password: SecretUpdate,
}

// ---------------------------------------------------------------------------
// Mutations
// ---------------------------------------------------------------------------

impl VaultData {
    /// Insert or update a connection. Returns its id.
    pub fn save_connection(&mut self, input: ConnectionInput) -> Result<Uuid> {
        let host = input.host.trim().to_string();
        if host.is_empty() || host.contains(char::is_whitespace) {
            return Err(msg("Enter a host name or IP address (no spaces)."));
        }
        if input.port == Some(0) {
            return Err(msg("Port must be between 1 and 65535."));
        }
        if input.protocol == Protocol::Rdp && input.rdp_screen == RdpScreen::Fixed {
            input.rdp_size.validate()?;
        }
        self.check_folder(input.folder_id)?;
        if let Some(cid) = input.credential_id
            && !self.credentials.iter().any(|c| c.id == cid)
        {
            return Err(msg("That saved credential no longer exists."));
        }
        let name = match input.name.trim() {
            "" => host.clone(),
            n => n.to_string(),
        };

        let id = input.id.unwrap_or_else(Uuid::new_v4);
        let index = match self.connections.iter().position(|c| c.id == id) {
            Some(i) => i,
            None => {
                self.connections.push(Connection {
                    id,
                    name: String::new(),
                    folder_id: None,
                    protocol: input.protocol,
                    host: String::new(),
                    port: None,
                    credential_id: None,
                    username: String::new(),
                    domain: String::new(),
                    password: None,
                    ssh_key_path: String::new(),
                    ssh_key_passphrase: None,
                    rdp_screen: RdpScreen::default(),
                    rdp_size: RdpSize::default(),
                    notes: String::new(),
                    last_connected: None,
                });
                self.connections.len() - 1
            }
        };
        let c = &mut self.connections[index];
        c.name = name;
        c.folder_id = input.folder_id;
        c.protocol = input.protocol;
        c.host = host;
        c.port = input.port;
        c.credential_id = input.credential_id;
        c.username = input.username.trim().to_string();
        c.domain = input.domain.trim().to_string();
        input.password.apply(&mut c.password);
        c.ssh_key_path = input.ssh_key_path.trim().to_string();
        input.ssh_key_passphrase.apply(&mut c.ssh_key_passphrase);
        c.rdp_screen = input.rdp_screen;
        c.rdp_size = input.rdp_size;
        c.notes = input.notes;
        Ok(id)
    }

    pub fn duplicate_connection(&mut self, id: Uuid) -> Result<Uuid> {
        let mut copy = self.connection(id)?.clone();
        copy.id = Uuid::new_v4();
        copy.name = format!("{} (copy)", copy.name);
        copy.last_connected = None; // a copy hasn't been opened yet
        let new_id = copy.id;
        self.connections.push(copy);
        Ok(new_id)
    }

    pub fn delete_connection(&mut self, id: Uuid) {
        self.connections.retain(|c| c.id != id);
    }

    pub fn save_folder(&mut self, input: FolderInput) -> Result<Uuid> {
        let name = input.name.trim();
        if name.is_empty() {
            return Err(msg("Folder name can't be empty."));
        }
        self.check_folder(input.parent_id)?;
        let id = input.id.unwrap_or_else(Uuid::new_v4);
        // Refuse to move a folder inside itself or one of its own subfolders.
        let mut cursor = input.parent_id;
        while let Some(p) = cursor {
            if p == id {
                return Err(msg("A folder can't be moved inside itself."));
            }
            cursor = self.folders.iter().find(|f| f.id == p).and_then(|f| f.parent_id);
        }
        match self.folders.iter_mut().find(|f| f.id == id) {
            Some(f) => {
                f.name = name.to_string();
                f.parent_id = input.parent_id;
            }
            None => self.folders.push(Folder {
                id,
                name: name.to_string(),
                parent_id: input.parent_id,
            }),
        }
        Ok(id)
    }

    /// Delete a folder. Its contents move up to the folder's parent.
    pub fn delete_folder(&mut self, id: Uuid) {
        let parent = self.folders.iter().find(|f| f.id == id).and_then(|f| f.parent_id);
        for f in &mut self.folders {
            if f.parent_id == Some(id) {
                f.parent_id = parent;
            }
        }
        for c in &mut self.connections {
            if c.folder_id == Some(id) {
                c.folder_id = parent;
            }
        }
        self.folders.retain(|f| f.id != id);
    }

    /// Move a connection into a folder (`None` = top level).
    pub fn move_connection(&mut self, id: Uuid, folder: Option<Uuid>) -> Result<()> {
        self.check_folder(folder)?;
        let c = self
            .connections
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| msg("That connection no longer exists."))?;
        c.folder_id = folder;
        Ok(())
    }

    /// Note when a connection was opened, for Recent on Home (`None` takes it off).
    pub fn set_last_connected(&mut self, id: Uuid, when: Option<u64>) -> Result<()> {
        let c = self
            .connections
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| msg("That connection no longer exists."))?;
        c.last_connected = when;
        Ok(())
    }

    /// Note a quick connect for Recent on Home. The same address again moves it to
    /// the top; only the newest [`RECENT_LIMIT`] are kept.
    pub fn note_quick_connect(&mut self, protocol: Protocol, address: &str, when: u64) {
        let address = address.trim();
        match self.quick_connects.iter_mut().find(|q| q.protocol == protocol && q.address == address) {
            Some(q) => q.last_connected = when,
            None => self.quick_connects.push(QuickConnect {
                id: Uuid::new_v4(),
                protocol,
                address: address.to_string(),
                last_connected: when,
            }),
        }
        self.quick_connects.sort_by_key(|q| std::cmp::Reverse(q.last_connected));
        self.quick_connects.truncate(RECENT_LIMIT);
    }

    /// Take a connection or quick connect off Recent on Home.
    pub fn remove_recent(&mut self, id: Uuid) -> Result<()> {
        let before = self.quick_connects.len();
        self.quick_connects.retain(|q| q.id != id);
        if self.quick_connects.len() == before {
            self.set_last_connected(id, None)?;
        }
        Ok(())
    }

    /// Empty Recent on Home. The connections themselves stay.
    pub fn clear_recent(&mut self) {
        for c in &mut self.connections {
            c.last_connected = None;
        }
        self.quick_connects.clear();
    }

    /// Move a folder, with everything in it, into another folder (`None` = top level).
    pub fn move_folder(&mut self, id: Uuid, parent: Option<Uuid>) -> Result<()> {
        let name = self
            .folders
            .iter()
            .find(|f| f.id == id)
            .map(|f| f.name.clone())
            .ok_or_else(|| msg("That folder no longer exists."))?;
        self.save_folder(FolderInput { id: Some(id), name, parent_id: parent }).map(|_| ())
    }

    pub fn save_credential(&mut self, input: CredentialInput) -> Result<Uuid> {
        let name = match input.name.trim() {
            "" if input.username.trim().is_empty() => {
                return Err(msg("Give the credential a name or a username."));
            }
            "" => input.username.trim().to_string(),
            n => n.to_string(),
        };
        let id = input.id.unwrap_or_else(Uuid::new_v4);
        let index = match self.credentials.iter().position(|c| c.id == id) {
            Some(i) => i,
            None => {
                self.credentials.push(Credential {
                    id,
                    name: String::new(),
                    username: String::new(),
                    domain: String::new(),
                    password: None,
                });
                self.credentials.len() - 1
            }
        };
        let c = &mut self.credentials[index];
        c.name = name;
        c.username = input.username.trim().to_string();
        c.domain = input.domain.trim().to_string();
        input.password.apply(&mut c.password);
        Ok(id)
    }

    /// Delete a saved credential. Connections using it fall back to their own fields.
    pub fn delete_credential(&mut self, id: Uuid) {
        for c in &mut self.connections {
            if c.credential_id == Some(id) {
                c.credential_id = None;
            }
        }
        self.credentials.retain(|c| c.id != id);
    }

    pub fn connection(&self, id: Uuid) -> Result<&Connection> {
        self.connections
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| msg("That connection no longer exists."))
    }

    fn check_folder(&self, id: Option<Uuid>) -> Result<()> {
        match id {
            Some(id) if !self.folders.iter().any(|f| f.id == id) => {
                Err(msg("That folder no longer exists."))
            }
            _ => Ok(()),
        }
    }

    /// Everything needed to open a session, with saved credentials merged in.
    pub fn resolve(&self, id: Uuid) -> Result<Resolved> {
        let c = self.connection(id)?;
        let (username, domain, password) = match c.credential_id {
            Some(cid) => {
                let cred = self
                    .credentials
                    .iter()
                    .find(|x| x.id == cid)
                    .ok_or_else(|| msg("The saved credential for this connection is missing."))?;
                (cred.username.clone(), cred.domain.clone(), cred.password.clone())
            }
            None => (c.username.clone(), c.domain.clone(), c.password.clone()),
        };
        Ok(Resolved {
            name: c.name.clone(),
            protocol: c.protocol,
            host: c.host.clone(),
            port: c.port.unwrap_or(c.protocol.default_port()),
            username,
            domain,
            password,
            ssh_key_path: c.ssh_key_path.clone(),
            ssh_key_passphrase: c.ssh_key_passphrase.clone(),
            rdp_screen: c.rdp_screen,
            rdp_size: c.rdp_size,
        })
    }
}

/// Split a typed address into host and port: `server`, `server:3390`,
/// `10.0.0.5`, `fe80::1`, `[fe80::1]:22`. A pasted `rdp://` or `ssh://` prefix is ignored.
pub fn parse_address(input: &str, default_port: u16) -> Result<(String, u16)> {
    let s = input.trim();
    let s = s.split_once("://").map_or(s, |(_, rest)| rest).trim_end_matches('/');
    if s.is_empty() || s.contains(char::is_whitespace) {
        return Err(msg("Enter a host name, FQDN or IP address (no spaces)."));
    }
    let port = |p: &str| {
        p.parse::<u16>()
            .ok()
            .filter(|p| *p != 0)
            .ok_or_else(|| msg(format!("'{p}' isn't a valid port. Use a number from 1 to 65535.")))
    };
    // [IPv6]:port
    if let Some(rest) = s.strip_prefix('[') {
        let (host, after) = rest.split_once(']').ok_or_else(|| msg("Missing ']' after the IPv6 address."))?;
        let p = match after {
            "" => default_port,
            a => port(a.strip_prefix(':').unwrap_or(a))?,
        };
        return Ok((host.to_string(), p));
    }
    match s.split_once(':') {
        // More than one colon: a bare IPv6 address with no port.
        Some((_, rest)) if rest.contains(':') => Ok((s.to_string(), default_port)),
        Some(("", _)) => Err(msg("Enter a host name before the port.")),
        Some((host, p)) => Ok((host.to_string(), port(p)?)),
        None => Ok((s.to_string(), default_port)),
    }
}

/// Take a quick connect address apart: `(username, host, port)`. `user@host` is
/// SSH shorthand; for RDP an @ belongs to a UPN login, not the address.
pub fn split_quick_address(protocol: Protocol, address: &str) -> Result<(String, String, u16)> {
    let address = address.trim();
    let (user, address) = match (protocol, address.rsplit_once('@')) {
        (Protocol::Ssh, Some((user, host))) if !user.is_empty() => (user, host),
        _ => ("", address),
    };
    let (host, port) = parse_address(address, protocol.default_port())?;
    Ok((user.to_string(), host, port))
}

/// A connection ready to launch.
#[derive(Debug, Clone)]
pub struct Resolved {
    pub name: String,
    pub protocol: Protocol,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub domain: String,
    pub password: Option<String>,
    pub ssh_key_path: String,
    pub ssh_key_passphrase: Option<String>,
    pub rdp_screen: RdpScreen,
    pub rdp_size: RdpSize,
}

impl Resolved {
    /// The domain to send on its own, if any. A username already written as
    /// `CORP\user` or `user@corp.example.com` carries its domain, so a Domain
    /// field saved alongside it is ignored rather than doubled up.
    pub fn separate_domain(&self) -> Option<&str> {
        if self.domain.is_empty() || self.username.contains(['\\', '@']) {
            None
        } else {
            Some(&self.domain)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(host: &str) -> ConnectionInput {
        ConnectionInput {
            id: None,
            name: String::new(),
            folder_id: None,
            protocol: Protocol::Ssh,
            host: host.into(),
            port: None,
            credential_id: None,
            username: "admin".into(),
            domain: String::new(),
            password: SecretUpdate::Set("pw".into()),
            ssh_key_path: String::new(),
            ssh_key_passphrase: SecretUpdate::Keep,
            rdp_screen: RdpScreen::Window,
            rdp_size: RdpSize::default(),
            notes: String::new(),
        }
    }

    #[test]
    fn older_vaults_get_update_checks_on() {
        let settings: Settings = serde_json::from_str(r#"{"autoLockMinutes":5}"#).unwrap();
        assert_eq!(settings, Settings { auto_lock_minutes: 5, ..Settings::default() });
    }

    #[test]
    fn shortcut_settings_are_sanity_checked() {
        let with = |action: &str, keys: &str| Settings {
            shortcuts: BTreeMap::from([(action.to_string(), keys.to_string())]),
            ..Settings::default()
        };
        assert!(with("quickConnect", "Ctrl+J").validate().is_ok());
        assert!(with("quickConnect", "").validate().is_err());
        assert!(with("quickConnect", "Ctrl+\nJ").validate().is_err());
        assert!(with("quickConnect", &"K".repeat(41)).validate().is_err());
        let many = Settings {
            shortcuts: (0..33).map(|i| (format!("a{i}"), "Ctrl+J".to_string())).collect(),
            ..Settings::default()
        };
        assert!(many.validate().is_err());
    }

    #[test]
    fn fixed_screen_size_is_checked() {
        let rdp = |screen, width, height| ConnectionInput {
            protocol: Protocol::Rdp,
            rdp_screen: screen,
            rdp_size: RdpSize { width, height },
            ..input("srv1")
        };
        let mut d = VaultData::default();
        assert!(d.save_connection(rdp(RdpScreen::Fixed, 1280, 400)).is_err());
        let id = d.save_connection(rdp(RdpScreen::Fixed, 1280, 720)).unwrap();
        assert_eq!(d.resolve(id).unwrap().rdp_size, RdpSize { width: 1280, height: 720 });
        // Only checked when it's used.
        assert!(d.save_connection(rdp(RdpScreen::Window, 0, 0)).is_ok());

        // Vaults saved before fixed sizes existed.
        let c: Connection =
            serde_json::from_str(r#"{"id":"6f1c8c1e-6d3c-4a51-9f4e-1d2a3b4c5d6e","name":"a","protocol":"rdp","host":"a"}"#)
                .unwrap();
        assert_eq!((c.rdp_screen, c.rdp_size), (RdpScreen::Window, RdpSize::default()));
    }

    #[test]
    fn secrets_are_kept_unless_changed() {
        let mut d = VaultData::default();
        let id = d.save_connection(input("srv1")).unwrap();
        let mut update = input("srv1");
        update.id = Some(id);
        update.password = SecretUpdate::Keep;
        d.save_connection(update).unwrap();
        assert_eq!(d.connection(id).unwrap().password.as_deref(), Some("pw"));
        assert_eq!(d.connection(id).unwrap().name, "srv1");
    }

    #[test]
    fn recent_connections() {
        let mut d = VaultData::default();
        let id = d.save_connection(input("srv1")).unwrap();
        assert_eq!(d.connection(id).unwrap().last_connected, None);
        d.set_last_connected(id, Some(1_791_000_000)).unwrap();

        // Editing keeps it; a copy hasn't been opened yet.
        let mut update = input("srv1");
        update.id = Some(id);
        d.save_connection(update).unwrap();
        assert_eq!(d.connection(id).unwrap().last_connected, Some(1_791_000_000));
        let copy = d.duplicate_connection(id).unwrap();
        assert_eq!(d.connection(copy).unwrap().last_connected, None);

        d.set_last_connected(id, None).unwrap();
        assert_eq!(d.connection(id).unwrap().last_connected, None);
        assert!(d.set_last_connected(Uuid::new_v4(), Some(1)).is_err(), "missing connection");

        // Vaults saved before Recent existed.
        let c: Connection =
            serde_json::from_str(r#"{"id":"6f1c8c1e-6d3c-4a51-9f4e-1d2a3b4c5d6e","name":"a","protocol":"ssh","host":"a"}"#)
                .unwrap();
        assert_eq!(c.last_connected, None);
    }

    #[test]
    fn recent_quick_connects() {
        let mut d = VaultData::default();
        d.note_quick_connect(Protocol::Rdp, " 10.0.0.5:3390 ", 100);
        d.note_quick_connect(Protocol::Ssh, "admin@web1", 200);
        // The same address again moves it to the top; another protocol is another item.
        d.note_quick_connect(Protocol::Rdp, "10.0.0.5:3390", 300);
        d.note_quick_connect(Protocol::Ssh, "10.0.0.5:3390", 250);
        let list: Vec<_> = d.quick_connects.iter().map(|q| (q.protocol, q.address.as_str(), q.last_connected)).collect();
        assert_eq!(
            list,
            [
                (Protocol::Rdp, "10.0.0.5:3390", 300),
                (Protocol::Ssh, "10.0.0.5:3390", 250),
                (Protocol::Ssh, "admin@web1", 200)
            ]
        );

        // Taken apart for "Save as connection…".
        let tree = Tree::from(&d);
        let view = |i: usize| {
            let q = &tree.quick_connects[i];
            (q.username.as_str(), q.host.as_str(), q.port)
        };
        assert_eq!(view(0), ("", "10.0.0.5", Some(3390)));
        assert_eq!(view(2), ("admin", "web1", None));

        // Only the newest are kept.
        for i in 0..20 {
            d.note_quick_connect(Protocol::Ssh, &format!("host{i}"), 1000 + i);
        }
        assert_eq!(d.quick_connects.len(), RECENT_LIMIT);
        assert_eq!(d.quick_connects[0].address, "host19");

        // Removing one, or clearing Recent, which also clears saved connections' times.
        let first = d.quick_connects[0].id;
        d.remove_recent(first).unwrap();
        assert_eq!(d.quick_connects.len(), RECENT_LIMIT - 1);
        let id = d.save_connection(input("srv1")).unwrap();
        d.set_last_connected(id, Some(5)).unwrap();
        d.clear_recent();
        assert!(d.quick_connects.is_empty());
        assert_eq!(d.connection(id).unwrap().last_connected, None);
        assert!(d.remove_recent(Uuid::new_v4()).is_err(), "nothing with that id");

        // Data files saved before quick connects were remembered.
        let old: VaultData = serde_json::from_str(r#"{"folders":[],"connections":[]}"#).unwrap();
        assert!(old.quick_connects.is_empty());
    }

    #[test]
    fn saved_credential_overrides_inline() {
        let mut d = VaultData::default();
        let cred = d
            .save_credential(CredentialInput {
                id: None,
                name: "Domain admin".into(),
                username: "CORP\\admin".into(),
                domain: String::new(),
                password: SecretUpdate::Set("secret".into()),
            })
            .unwrap();
        let mut i = input("srv1");
        i.credential_id = Some(cred);
        let id = d.save_connection(i).unwrap();
        let r = d.resolve(id).unwrap();
        assert_eq!(r.username, "CORP\\admin");
        assert_eq!(r.password.as_deref(), Some("secret"));
        assert_eq!(r.port, 22);

        d.delete_credential(cred);
        assert_eq!(d.resolve(id).unwrap().username, "admin");
    }

    #[test]
    fn moving_items_between_folders() {
        let mut d = VaultData::default();
        let a = d.save_folder(FolderInput { id: None, name: "A".into(), parent_id: None }).unwrap();
        let b = d.save_folder(FolderInput { id: None, name: "B".into(), parent_id: Some(a) }).unwrap();
        let id = d.save_connection(input("srv1")).unwrap();

        d.move_connection(id, Some(b)).unwrap();
        assert_eq!(d.connection(id).unwrap().folder_id, Some(b));
        d.move_connection(id, None).unwrap();
        assert_eq!(d.connection(id).unwrap().folder_id, None);
        assert!(d.move_connection(id, Some(Uuid::new_v4())).is_err(), "missing folder");

        // A folder can't go inside itself or its own subfolder.
        assert!(d.move_folder(a, Some(b)).is_err());
        assert!(d.move_folder(a, Some(a)).is_err());
        d.move_folder(b, None).unwrap();
        assert_eq!(d.folders.iter().find(|f| f.id == b).unwrap().parent_id, None);
        assert_eq!(d.folders.iter().find(|f| f.id == b).unwrap().name, "B");
    }

    #[test]
    fn quick_connect_addresses() {
        let ok = |s: &str| parse_address(s, 3389).unwrap();
        assert_eq!(ok("server"), ("server".into(), 3389));
        assert_eq!(ok(" srv01.corp.example.com "), ("srv01.corp.example.com".into(), 3389));
        assert_eq!(ok("10.0.0.5:3390"), ("10.0.0.5".into(), 3390));
        assert_eq!(ok("fe80::1"), ("fe80::1".into(), 3389));
        assert_eq!(ok("[fe80::1]:22"), ("fe80::1".into(), 22));
        assert_eq!(ok("rdp://server/"), ("server".into(), 3389));
        for bad in ["", "two words", "server:0", "server:99999", "server:abc", ":22", "[fe80::1"] {
            assert!(parse_address(bad, 22).is_err(), "{bad:?} should be rejected");
        }

        let split = |p, s: &str| split_quick_address(p, s).unwrap();
        assert_eq!(split(Protocol::Ssh, "root@pve:2222"), ("root".into(), "pve".into(), 2222));
        // For RDP an @ is part of a login, not the address.
        assert!(split_quick_address(Protocol::Rdp, "admin@pc01 x").is_err());
        assert_eq!(split(Protocol::Rdp, "pc01"), ("".into(), "pc01".into(), 3389));
    }

    #[test]
    fn deleting_folder_moves_contents_up() {
        let mut d = VaultData::default();
        let outer = d.save_folder(FolderInput { id: None, name: "Outer".into(), parent_id: None }).unwrap();
        let inner = d
            .save_folder(FolderInput { id: None, name: "Inner".into(), parent_id: Some(outer) })
            .unwrap();
        let mut i = input("srv1");
        i.folder_id = Some(inner);
        let id = d.save_connection(i).unwrap();
        d.delete_folder(inner);
        assert_eq!(d.connection(id).unwrap().folder_id, Some(outer));
        assert!(
            d.save_folder(FolderInput { id: Some(outer), name: "Outer".into(), parent_id: Some(outer) })
                .is_err()
        );
    }
}
