//! RDP sessions drawn inside a tab of a session window, with IronRDP.
//!
//! Works like SSH tabs (`ssh.rs`): the main window asks for a session
//! ([`Sessions::prepare`]) and puts it in a tab; the tab calls `rdp_tab_start`
//! with two channels. `frames` gets binary messages (see [`HEADER`]): changed
//! parts of the remote desktop and the mouse pointer's picture. `events` gets
//! [`RdpEvent`]s. Keyboard and mouse come back through `rdp_tab_input`.
//!
//! The whole desktop is also kept here, so a tab that moves to another window
//! can draw it at once ([`Sessions::attach`]).
//!
//! Certificates: a certificate the system trusts for the host name is accepted.
//! Any other (Windows' own self-signed one, usually) is shown to you the first
//! time, like mstsc does, and remembered by its SHA-256 fingerprint in
//! `rdp_known_hosts.json`. If it changes later, you're warned again.
//!
//! The clipboard (text) goes through the tab on Linux (`rdp_clipboard.rs`);
//! Windows uses IronRDP's own, which also copies files.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::Duration;

use ironrdp_client::config::{ConfigBuilder, Destination};
use ironrdp_client::output_channel::output_channel;
use ironrdp_client::rdp::{AutoReconnectDecision, RdpClient, RdpInputEvent, RdpInputSender, RdpOutputEvent};
use ironrdp_input::{Database, MouseButton, MousePosition, Operation, Scancode, WheelRotations};
use ironrdp_pdu::input::fast_path::FastPathInputEvent;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use smallvec::SmallVec;
use tauri::async_runtime::JoinHandle;
use tauri::ipc::{Channel, InvokeResponseBody};
use tokio::sync::oneshot;

use crate::error::{Result, msg};
use crate::model::{RdpScreen, Resolved};

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RdpEvent {
    /// A progress line to show over the desktop until it's connected.
    Status { message: String },
    /// Signed in; the desktop is showing.
    Connected,
    /// The connection dropped and is being made again.
    Reconnecting { message: String },
    /// Show or hide the mouse pointer over the desktop.
    Pointer { visible: bool },
    /// The server's certificate isn't one you've trusted: ask (`rdp_tab_trust`).
    /// `changed` when a different one was trusted before.
    Certificate { host: String, fingerprint: String, changed: bool },
    /// Text was copied on the remote: put it on this computer's clipboard.
    /// Linux only; Windows uses IronRDP's own clipboard.
    #[cfg_attr(windows, allow(dead_code))]
    Clipboard { text: String },
    /// The session ended normally (signed out, disconnected).
    Closed { message: String },
    /// The session couldn't be opened, or ended with an error.
    Failed { message: String },
}

/// Keyboard and mouse from the tab. Coordinates are desktop pixels.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RdpInput {
    /// `code` is a PC scancode; 0xE0xx for extended keys.
    Key { code: u16, down: bool },
    Move { x: u16, y: u16 },
    /// `button` as in the browser's MouseEvent.button.
    Button { button: u8, down: bool },
    Wheel { vertical: bool, amount: i16 },
    /// Set the remote's lock keys to match this keyboard's.
    Locks { caps: bool, num: bool, scroll: bool },
    /// The tab lost focus: let go of every key and button held down.
    ReleaseAll,
}

/// Every `frames` message starts with 16 bytes: kind (u8: 0 = desktop region,
/// 1 = pointer picture), three unused bytes, then six little-endian u16s, then
/// RGBA pixels.
/// - Region: desktop width, desktop height, x, y, width, height.
/// - Pointer: width, height, hotspot x, hotspot y, 0, 0. No pixels: the normal arrow.
pub const HEADER: usize = 16;

fn message(kind: u8, numbers: [u16; 6], pixels: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + pixels * 4);
    out.extend_from_slice(&[kind, 0, 0, 0]);
    for n in numbers {
        out.extend_from_slice(&n.to_le_bytes());
    }
    out
}

/// 0x00RRGGBB pixels to RGBA bytes.
fn push_rgba(out: &mut Vec<u8>, pixels: &[u32]) {
    for p in pixels {
        out.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]);
    }
}

/// What a tab needs to show the session, kept for a tab that takes it over.
#[derive(Default)]
struct View {
    frames: Option<Channel<InvokeResponseBody>>,
    events: Option<Channel<RdpEvent>>,
    desktop: Vec<u32>,
    width: u16,
    height: u16,
    pointer: Option<Vec<u8>>,
    pointer_visible: bool,
    /// The last Connected, Reconnecting, Certificate, Closed or Failed.
    state: Option<RdpEvent>,
}

impl View {
    fn send(&self, data: Vec<u8>) {
        if let Some(frames) = &self.frames {
            let _ = frames.send(InvokeResponseBody::Raw(data));
        }
    }

    fn event(&mut self, event: RdpEvent) {
        match &event {
            RdpEvent::Connected
            | RdpEvent::Reconnecting { .. }
            | RdpEvent::Certificate { .. }
            | RdpEvent::Closed { .. }
            | RdpEvent::Failed { .. } => self.state = Some(event.clone()),
            RdpEvent::Pointer { visible } => self.pointer_visible = *visible,
            _ => {}
        }
        if let Some(events) = &self.events {
            let _ = events.send(event);
        }
    }

    /// A changed part of the desktop: keep it, and send it to the tab.
    fn region(&mut self, update: &ironrdp_client::rdp::DesktopUpdate) {
        let (w, h) = (update.width().get(), update.height().get());
        if (w, h) != (self.width, self.height) {
            self.width = w;
            self.height = h;
            self.desktop = vec![0; usize::from(w) * usize::from(h)];
        }
        let r = update.region();
        let (rw, rh) = (usize::from(r.right - r.left + 1), usize::from(r.bottom - r.top + 1));
        let pixels = update.buffer();
        for row in 0..rh {
            let at = (usize::from(r.top) + row) * usize::from(w) + usize::from(r.left);
            self.desktop[at..at + rw].copy_from_slice(&pixels[row * rw..(row + 1) * rw]);
        }
        if self.frames.is_some() {
            let mut out = message(0, [w, h, r.left, r.top, rw as u16, rh as u16], pixels.len());
            push_rgba(&mut out, pixels);
            self.send(out);
        }
    }

    /// Send everything to a tab that just took the session over.
    fn connect(&mut self, frames: Channel<InvokeResponseBody>, events: Channel<RdpEvent>) {
        self.frames = Some(frames);
        self.events = Some(events);
        if self.width > 0 {
            let mut out = message(0, [self.width, self.height, 0, 0, self.width, self.height], self.desktop.len());
            push_rgba(&mut out, &self.desktop);
            self.send(out);
        }
        if let Some(pointer) = self.pointer.clone() {
            self.send(pointer);
        }
        self.event(RdpEvent::Pointer { visible: self.pointer_visible });
        if let Some(state) = self.state.clone() {
            self.event(state);
        }
    }
}

/// Certificates of RDP servers you've trusted: "host:port" → SHA-256 fingerprint.
pub struct KnownCerts {
    path: PathBuf,
    saved: Mutex<BTreeMap<String, String>>,
}

impl KnownCerts {
    pub fn load(path: PathBuf) -> Self {
        let saved = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { path, saved: Mutex::new(saved) }
    }

    fn get(&self, key: &str) -> Option<String> {
        lock(&self.saved).get(key).cloned()
    }

    fn trust(&self, key: &str, fingerprint: &str) {
        let mut saved = lock(&self.saved);
        saved.insert(key.to_string(), fingerprint.to_string());
        if let Ok(json) = serde_json::to_vec_pretty(&*saved) {
            let temp = self.path.with_extension("json.tmp");
            if std::fs::write(&temp, json).is_ok() {
                let _ = std::fs::rename(&temp, &self.path);
            }
        }
    }
}

/// "AB:CD:…", as Windows shows certificate thumbprints.
fn fingerprint(der: &[u8]) -> String {
    Sha256::digest(der).iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

/// Waits for your answer to a certificate question.
type Answer = Arc<Mutex<Option<mpsc::Sender<bool>>>>;

struct Entry {
    target: Resolved,
    input: Option<RdpInputSender>,
    keys: Database,
    /// Ends the connection's thread at once (see [`stop`]).
    cancel: Option<oneshot::Sender<()>>,
    pump: Option<JoinHandle<()>>,
    view: Arc<Mutex<View>>,
    answer: Answer,
    #[cfg(not(windows))]
    clipboard: Option<crate::rdp_clipboard::WebClipboard>,
}

#[derive(Clone)]
pub struct Sessions {
    map: Arc<Mutex<HashMap<String, Entry>>>,
    known: Arc<KnownCerts>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Sessions {
    /// `known` is where trusted certificates are kept.
    pub fn new(known: PathBuf) -> Self {
        Self { map: Arc::default(), known: Arc::new(KnownCerts::load(known)) }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Entry>> {
        lock(&self.map)
    }

    pub fn has(&self, id: &str) -> bool {
        self.lock().contains_key(id)
    }

    /// Register a session for a tab that is about to open. Returns its id.
    pub fn prepare(&self, target: Resolved) -> String {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let entry = Entry {
            target,
            input: None,
            keys: Database::new(),
            cancel: None,
            pump: None,
            view: Arc::default(),
            answer: Arc::default(),
            #[cfg(not(windows))]
            clipboard: None,
        };
        self.lock().insert(id.clone(), entry);
        id
    }

    /// How the connection's desktop is shown: fitted to the tab, a fixed size
    /// scaled to fit, or full screen.
    pub fn screen(&self, id: &str) -> Result<RdpScreen> {
        self.lock().get(id).map(|e| e.target.rdp_screen).ok_or_else(|| msg("This session has expired."))
    }

    /// A fixed-size session joined a window that has other tabs: from now on its
    /// desktop fits the tab, like the window's other sessions. Only this session
    /// changes, not the saved connection.
    pub fn fit_tab(&self, id: &str) {
        if let Some(entry) = self.lock().get_mut(id)
            && entry.target.rdp_screen == RdpScreen::Fixed
        {
            entry.target.rdp_screen = RdpScreen::Window;
        }
    }

    /// Connect (or reconnect) with a desktop of `width`×`height` pixels, or the
    /// connection's fixed size.
    pub fn start(
        &self,
        id: &str,
        width: u16,
        height: u16,
        scale: u32,
        frames: Channel<InvokeResponseBody>,
        events: Channel<RdpEvent>,
    ) -> Result<()> {
        let mut map = self.lock();
        let entry = map.get_mut(id).ok_or_else(|| msg("This session has expired."))?;
        stop(entry);
        let view = Arc::new(Mutex::new(View::default()));
        lock(&view).connect(frames, events);
        entry.view = view.clone();
        entry.keys = Database::new();

        let (width, height) = match entry.target.rdp_screen {
            RdpScreen::Fixed => (
                u16::try_from(entry.target.rdp_size.width).unwrap_or(u16::MAX),
                u16::try_from(entry.target.rdp_size.height).unwrap_or(u16::MAX),
            ),
            RdpScreen::Window | RdpScreen::Fullscreen => (width, height),
        };
        let check = certificate_check(&entry.target, &self.known, &view, &entry.answer);
        let config = match config(&entry.target, width, height, scale, check) {
            Ok(config) => config,
            Err(e) => {
                lock(&view).event(RdpEvent::Failed { message: e });
                return Ok(());
            }
        };
        lock(&view).event(RdpEvent::Status { message: format!("Connecting to {}…", entry.target.host) });

        let (output, mut received) = output_channel(64);
        let client = RdpClient::new(config, output).with_desktop_updates().with_auto_reconnect(5);
        #[cfg(not(windows))]
        let client = {
            let to_tab = view.clone();
            let clipboard = crate::rdp_clipboard::WebClipboard::new(move |text| {
                lock(&to_tab).event(RdpEvent::Clipboard { text });
            });
            clipboard.connect(client.input_sender());
            entry.clipboard = Some(clipboard.clone());
            client.with_cliprdr_backend_factory(Box::new(clipboard))
        };
        entry.input = Some(client.input_sender());
        entry.cancel = Some(run(client)?);
        entry.pump = Some(tauri::async_runtime::spawn(async move {
            let mut ended = false;
            while let Some(event) = received.recv().await {
                ended |= handle(&view, event);
            }
            if !ended {
                lock(&view).event(RdpEvent::Closed { message: "The session ended.".into() });
            }
        }));
        Ok(())
    }

    /// Your answer to [`RdpEvent::Certificate`].
    pub fn trust(&self, id: &str, accept: bool) {
        let answer = self.lock().get(id).map(|e| e.answer.clone());
        if let Some(tx) = answer.and_then(|a| lock(&a).take()) {
            let _ = tx.send(accept);
        }
    }

    /// This computer's clipboard holds `text` (Linux; see `rdp_clipboard.rs`).
    pub fn clipboard(&self, id: &str, text: String) {
        #[cfg(not(windows))]
        if let Some(clipboard) = self.lock().get(id).and_then(|e| e.clipboard.clone()) {
            clipboard.set_local(text);
        }
        #[cfg(windows)]
        let _ = (id, text);
    }

    /// A tab takes over a session another tab let go of (moved). False for a
    /// session no tab has started yet: the tab then calls `start`.
    pub fn attach(&self, id: &str, frames: Channel<InvokeResponseBody>, events: Channel<RdpEvent>) -> Result<bool> {
        let map = self.lock();
        let entry = map.get(id).ok_or_else(|| msg("This session has expired."))?;
        if entry.cancel.is_none() {
            return Ok(false);
        }
        lock(&entry.view).connect(frames, events);
        Ok(true)
    }

    /// The tab is moving to another window. The desktop is still kept up to date.
    pub fn detach(&self, id: &str) -> Result<()> {
        let mut map = self.lock();
        let entry = map.get_mut(id).ok_or_else(|| msg("This session has ended."))?;
        let mut view = lock(&entry.view);
        view.frames = None;
        view.events = None;
        drop(view);
        let release = entry.keys.release_all();
        send(entry, release);
        Ok(())
    }

    pub fn input(&self, id: &str, input: Vec<RdpInput>) {
        let mut map = self.lock();
        let Some(entry) = map.get_mut(id) else { return };
        let mut ops = Vec::with_capacity(input.len());
        let mut out = SmallVec::new();
        for i in input {
            match i {
                RdpInput::Key { code, down } => {
                    let code = Scancode::from_u16(code);
                    ops.push(if down { Operation::KeyPressed(code) } else { Operation::KeyReleased(code) });
                }
                RdpInput::Move { x, y } => ops.push(Operation::MouseMove(MousePosition { x, y })),
                RdpInput::Button { button, down } => {
                    if let Some(b) = MouseButton::from_web_button(button) {
                        ops.push(if down { Operation::MouseButtonPressed(b) } else { Operation::MouseButtonReleased(b) });
                    }
                }
                RdpInput::Wheel { vertical, amount } => {
                    ops.push(Operation::WheelRotations(WheelRotations { is_vertical: vertical, rotation_units: amount }));
                }
                RdpInput::Locks { caps, num, scroll } => {
                    out.extend(entry.keys.apply(std::mem::take(&mut ops)));
                    out.push(ironrdp_input::synchronize_event(scroll, num, caps, false));
                }
                RdpInput::ReleaseAll => {
                    out.extend(entry.keys.apply(std::mem::take(&mut ops)));
                    out.extend(entry.keys.release_all());
                }
            }
        }
        out.extend(entry.keys.apply(ops));
        send(entry, out);
    }

    /// The tab changed size: ask Windows for a desktop that fits.
    pub fn resize(&self, id: &str, width: u16, height: u16, scale: u32) {
        let map = self.lock();
        let Some(entry) = map.get(id) else { return };
        if entry.target.rdp_screen == RdpScreen::Fixed {
            return;
        }
        if let Some(input) = &entry.input {
            let (width, height) = fit(width, height);
            let _ = input.try_send(RdpInputEvent::Resize { width, height, scale_factor: scale, physical_size: None });
        }
    }

    /// The tab or its window was closed: sign the connection off and forget it.
    pub fn close(&self, id: &str) {
        if let Some(mut entry) = self.lock().remove(id) {
            stop(&mut entry);
        }
    }
}

/// IronRDP's session loop must stay on one thread, so each connection gets
/// its own. Returns what ends it.
fn run(client: RdpClient) -> Result<oneshot::Sender<()>> {
    let (cancel, cancelled) = oneshot::channel::<()>();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    std::thread::Builder::new().name("rdp-session".into()).spawn(move || {
        let local = tokio::task::LocalSet::new();
        local.block_on(&runtime, async move {
            tokio::select! {
                () = client.run() => {}
                _ = cancelled => {}
            }
        });
    })?;
    Ok(cancel)
}

/// Ask a running connection to sign off, and end it if it hasn't after a moment.
fn stop(entry: &mut Entry) {
    // A certificate question still open is answered "no".
    lock(&entry.answer).take();
    if let Some(input) = entry.input.take() {
        let _ = input.try_send(RdpInputEvent::Close);
    }
    let cancel = entry.cancel.take();
    let pump = entry.pump.take();
    if cancel.is_some() || pump.is_some() {
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(3)).await;
            if let Some(cancel) = cancel {
                let _ = cancel.send(());
            }
            pump.inspect(JoinHandle::abort);
        });
    }
}

fn send(entry: &Entry, events: SmallVec<[FastPathInputEvent; 2]>) {
    if events.is_empty() {
        return;
    }
    if let Some(input) = &entry.input {
        let _ = input.try_send(RdpInputEvent::FastPath(events));
    }
}

/// Windows wants an even width, and 200 to 8192 pixels each way.
fn fit(width: u16, height: u16) -> (u16, u16) {
    ((width & !1).clamp(200, 8192), height.clamp(200, 8192))
}

/// Called during the TLS handshake when the system doesn't trust the server's
/// certificate. Runs on the connection's thread, which waits for your answer.
fn certificate_check(
    target: &Resolved,
    known: &Arc<KnownCerts>,
    view: &Arc<Mutex<View>>,
    answer: &Answer,
) -> ironrdp_tls::CertificateValidationCallback {
    let key = format!("{}:{}", target.host.to_lowercase(), target.port);
    let host = target.host.clone();
    let (known, view, answer) = (known.clone(), view.clone(), answer.clone());
    Arc::new(move |der: &[u8], _endpoint: &str, _reason: &str| {
        let fingerprint = fingerprint(der);
        let saved = known.get(&key);
        if saved.as_deref() == Some(fingerprint.as_str()) {
            return true;
        }
        let (tx, rx) = mpsc::channel();
        *lock(&answer) = Some(tx);
        lock(&view).event(RdpEvent::Certificate {
            host: host.clone(),
            fingerprint: fingerprint.clone(),
            changed: saved.is_some(),
        });
        let accept = rx.recv_timeout(Duration::from_secs(600)).unwrap_or(false);
        if accept {
            known.trust(&key, &fingerprint);
            lock(&view).event(RdpEvent::Status { message: "Signing in…".into() });
        } else {
            lock(&view).event(RdpEvent::Failed { message: "Not connected: the certificate wasn't trusted.".into() });
        }
        accept
    })
}

fn config(
    c: &Resolved,
    width: u16,
    height: u16,
    scale: u32,
    check: ironrdp_tls::CertificateValidationCallback,
) -> std::result::Result<ironrdp_client::config::Config, String> {
    let address = if c.host.contains(':') { format!("[{}]:{}", c.host, c.port) } else { format!("{}:{}", c.host, c.port) };
    let destination = Destination::new(address).map_err(|e| format!("{e:#}"))?;
    // "CORP\user" carries its domain; "user@corp" is passed as it is.
    let (domain, username) = match c.username.split_once('\\') {
        Some((domain, user)) => (Some(domain), user),
        None => (c.separate_domain(), c.username.as_str()),
    };
    let (width, height) = fit(width, height);
    let mut builder = ConfigBuilder::new()
        .with_destination(destination)
        .with_username(username)
        .with_password(c.password.clone().unwrap_or_default())
        // Sign in with the password even without NLA, as FreeRDP and mstsc do,
        // instead of stopping at the server's own login screen.
        .with_autologon(c.password.is_some())
        .with_desktop_width(width)
        .with_desktop_height(height)
        .with_certificate_validation(ironrdp_tls::CertificateValidation::Strict)
        .with_certificate_validation_callback(check)
        .with_client_name("Corestart Reach")
        // Required. The build and folder are only shown to the server's admin.
        .with_client_build(client_build())
        .with_client_dir("C:\\")
        .with_platform(platform());
    if let Some(domain) = domain {
        builder = builder.with_domain(domain);
    }
    if scale > 100 {
        builder = builder.with_desktop_scale_factor(scale);
    }
    builder.build().map_err(|e| format!("{e:#}"))
}

/// Reach's version as a number: 0.4.0 is 400.
fn client_build() -> u32 {
    let part = |s: &str| s.parse::<u32>().unwrap_or(0);
    part(env!("CARGO_PKG_VERSION_MAJOR")) * 10_000 + part(env!("CARGO_PKG_VERSION_MINOR")) * 100
        + part(env!("CARGO_PKG_VERSION_PATCH"))
}

fn platform() -> ironrdp_pdu::rdp::capability_sets::MajorPlatformType {
    use ironrdp_pdu::rdp::capability_sets::MajorPlatformType;
    if cfg!(windows) { MajorPlatformType::WINDOWS } else { MajorPlatformType::UNIX }
}

/// Pass one event from IronRDP to the tab. True when the session is over.
fn handle(view: &Mutex<View>, event: RdpOutputEvent) -> bool {
    let mut view = lock(view);
    match event {
        RdpOutputEvent::DesktopUpdate(update) => view.region(&update),
        RdpOutputEvent::Connected | RdpOutputEvent::AutoReconnected => view.event(RdpEvent::Connected),
        RdpOutputEvent::AutoReconnecting { attempt, maximum_attempts, response, .. } => {
            let _ = response.send(AutoReconnectDecision::Continue);
            view.event(RdpEvent::Reconnecting {
                message: format!("The connection dropped. Reconnecting ({attempt} of {maximum_attempts})…"),
            });
        }
        RdpOutputEvent::PointerDefault => {
            view.pointer = None;
            view.event(RdpEvent::Pointer { visible: true });
            view.send(message(1, [0; 6], 0));
        }
        RdpOutputEvent::PointerHidden => view.event(RdpEvent::Pointer { visible: false }),
        RdpOutputEvent::PointerBitmap(p) => {
            let mut out = message(1, [p.width, p.height, p.hotspot_x, p.hotspot_y, 0, 0], p.bitmap_data.len() / 4);
            out.extend_from_slice(&p.bitmap_data);
            view.pointer = Some(out.clone());
            view.event(RdpEvent::Pointer { visible: true });
            view.send(out);
        }
        RdpOutputEvent::ServerStatus(status) => view.event(RdpEvent::Status {
            message: status.description().map_or_else(|| format!("{status:?}"), str::to_string),
        }),
        RdpOutputEvent::ConnectionFailure(e) => {
            // Already reported when you turned the certificate down.
            if !matches!(view.state, Some(RdpEvent::Failed { .. })) {
                view.event(RdpEvent::Failed { message: failure(&e.to_string()) });
            }
            return true;
        }
        RdpOutputEvent::Terminated(Ok(reason)) => {
            view.event(RdpEvent::Closed { message: reason.to_string() });
            return true;
        }
        RdpOutputEvent::Terminated(Err(e)) => {
            view.event(RdpEvent::Failed { message: failure(&e.to_string()) });
            return true;
        }
        _ => {}
    }
    false
}

/// IronRDP's error text, with the common cases said plainly first.
fn failure(error: &str) -> String {
    let lower = error.to_lowercase();
    let plain = if lower.contains("logon_failure") || lower.contains("logon failure") || lower.contains("0xc000006d") {
        Some("The user name or password is wrong.")
    } else if lower.contains("connection refused") {
        Some("The computer refused the connection. Is Remote Desktop turned on, and is the port right?")
    } else if lower.contains("timed out") || lower.contains("no route") || lower.contains("unreachable") {
        Some("The computer can't be reached.")
    } else if lower.contains("failed to lookup") || lower.contains("name or service not known") || lower.contains("no such host") {
        Some("The computer's name can't be found.")
    } else {
        None
    };
    match plain {
        Some(plain) => format!("{plain}\n\n{error}"),
        None => format!("Couldn't connect.\n\n{error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Protocol, RdpSize};

    #[test]
    fn desktop_sizes_windows_accepts() {
        assert_eq!(fit(1001, 700), (1000, 700));
        assert_eq!(fit(50, 9000), (200, 8192));
    }

    #[test]
    fn region_messages_carry_rgba() {
        let mut out = message(0, [4, 2, 1, 0, 2, 1], 2);
        push_rgba(&mut out, &[0x00_11_22_33, 0x00_ff_00_80]);
        assert_eq!(out.len(), HEADER + 8);
        assert_eq!(&out[..6], &[0, 0, 0, 0, 4, 0]);
        assert_eq!(&out[HEADER..], &[0x11, 0x22, 0x33, 255, 0xff, 0x00, 0x80, 255]);
    }

    #[test]
    fn trusted_certificates_are_remembered() {
        let path = std::env::temp_dir().join(format!("reach-known-{}.json", uuid::Uuid::new_v4().simple()));
        let known = KnownCerts::load(path.clone());
        assert_eq!(known.get("pc:3389"), None);
        known.trust("pc:3389", "AB:CD");
        assert_eq!(KnownCerts::load(path.clone()).get("pc:3389").as_deref(), Some("AB:CD"));
        let _ = std::fs::remove_file(path);
        assert_eq!(fingerprint(b"x").len(), 32 * 3 - 1);
    }

    #[test]
    fn common_failures_are_said_plainly() {
        assert!(failure("CredSSP: STATUS_LOGON_FAILURE").starts_with("The user name or password is wrong."));
        assert!(failure("Connection refused (os error 111)").starts_with("The computer refused"));
        assert!(failure("something odd").starts_with("Couldn't connect."));
    }

    #[test]
    fn a_fixed_session_joining_a_window_fits_it() {
        let path = std::env::temp_dir().join(format!("reach-known-{}.json", uuid::Uuid::new_v4().simple()));
        let sessions = Sessions::new(path);
        let target = |rdp_screen| Resolved {
            name: "pc".into(),
            protocol: Protocol::Rdp,
            host: "pc".into(),
            port: 3389,
            username: "me".into(),
            domain: String::new(),
            password: Some("pw".into()),
            ssh_key_path: String::new(),
            ssh_key_passphrase: None,
            rdp_screen,
            rdp_size: RdpSize { width: 1440, height: 900 },
        };
        let fixed = sessions.prepare(target(RdpScreen::Fixed));
        let full = sessions.prepare(target(RdpScreen::Fullscreen));
        sessions.fit_tab(&fixed);
        sessions.fit_tab(&full);
        assert_eq!(sessions.screen(&fixed).unwrap(), RdpScreen::Window);
        assert_eq!(sessions.screen(&full).unwrap(), RdpScreen::Fullscreen, "only fixed sizes change");
        sessions.fit_tab("gone");
    }

    /// Connects to a real RDP server and saves what it drew as a PPM picture.
    /// `REACH_RDP_TEST=host:port,user,password REACH_RDP_SHOT=/path/out.ppm`
    /// Accepts the server's certificate.
    #[test]
    #[ignore = "needs an RDP server"]
    fn connects_and_draws() {
        let spec = std::env::var("REACH_RDP_TEST").expect("REACH_RDP_TEST");
        let mut parts = spec.splitn(3, ',');
        let (address, user, password) = (parts.next().unwrap(), parts.next().unwrap(), parts.next().unwrap());
        let (host, port) = address.rsplit_once(':').unwrap();
        let target = Resolved {
            name: "test".into(),
            protocol: Protocol::Rdp,
            host: host.into(),
            port: port.parse().unwrap(),
            username: user.into(),
            domain: String::new(),
            password: Some(password.into()),
            ssh_key_path: String::new(),
            ssh_key_passphrase: None,
            rdp_screen: RdpScreen::default(),
            rdp_size: RdpSize { width: 1024, height: 768 },
        };
        let asked = Arc::new(Mutex::new(None::<String>));
        let seen = asked.clone();
        let check: ironrdp_tls::CertificateValidationCallback = Arc::new(move |der: &[u8], _: &str, _: &str| {
            *lock(&seen) = Some(fingerprint(der));
            true
        });
        let config = config(&target, 1024, 700, 100, check).expect("config");
        let (output, mut received) = output_channel(64);
        let client = RdpClient::new(config, output).with_desktop_updates();
        let input = client.input_sender();
        let cancel = run(client).expect("thread");

        let view = Mutex::new(View::default());
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let (connected, updates) = runtime.block_on(async {
            let (mut connected, mut updates) = (false, 0);
            let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
            loop {
                let event = tokio::time::timeout_at(deadline, received.recv()).await;
                let Ok(Some(event)) = event else { break };
                match &event {
                    RdpOutputEvent::Connected => connected = true,
                    RdpOutputEvent::DesktopUpdate(_) => updates += 1,
                    RdpOutputEvent::ConnectionFailure(e) => panic!("failed: {e}"),
                    RdpOutputEvent::Terminated(r) => panic!("ended: {r:?}"),
                    _ => {}
                }
                handle(&view, event);
                if connected && updates > 0 && tokio::time::Instant::now() + Duration::from_secs(16) > deadline {
                    break;
                }
            }
            (connected, updates)
        });
        let _ = input.try_send(RdpInputEvent::Close);
        std::thread::sleep(Duration::from_millis(500));
        let _ = cancel.send(());

        let view = lock(&view);
        println!(
            "connected={connected} updates={updates} desktop={}x{} certificate asked: {:?}",
            view.width,
            view.height,
            lock(&asked)
        );
        assert!(connected && updates > 0 && view.width > 0);
        assert!(lock(&asked).is_some(), "a self-signed certificate must go to the check");
        if let Ok(path) = std::env::var("REACH_RDP_SHOT") {
            let mut ppm = format!("P6 {} {} 255\n", view.width, view.height).into_bytes();
            for p in &view.desktop {
                ppm.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
            }
            std::fs::write(path, ppm).unwrap();
        }
    }
}
