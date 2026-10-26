//! Where each saved connection's session window was left, so it opens there again.
//!
//! Kept in `windows.json` beside the data file, not inside it: a session can end
//! while Reach is locked, and window positions only make sense on the computer
//! they were recorded on, so backups leave them out. The file holds connection ids
//! and pixels, nothing else.
//!
//! Wayland doesn't tell apps where their windows are, or let them choose, so there
//! only the size is kept; the desktop places the window.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use tauri::{Monitor, PhysicalPosition, PhysicalSize, Runtime, WebviewWindow, Window};
use uuid::Uuid;

use crate::model::RdpScreen;

/// A window's place on screen, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    /// Top-left corner when not maximised. `None` where apps can't know it (Wayland).
    #[serde(default)]
    pub position: Option<(i32, i32)>,
    /// Size when not maximised: the inside of an SSH window, the whole of an mstsc
    /// window.
    pub size: (u32, u32),
    #[serde(default)]
    pub maximized: bool,
    /// mstsc windows only: what the window was opened for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mstsc: Option<Mstsc>,
}

/// An mstsc window's screen mode, and the remote desktop size (`/w`, `/h`) that
/// filled the window when it was left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mstsc {
    pub screen: RdpScreen,
    pub desktop: (u32, u32),
}

/// Part of a screen, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    /// The part of a screen windows can use. Wayland may not report a work area;
    /// then it's the full screen.
    pub fn usable(monitor: &Monitor) -> Self {
        let work = monitor.work_area();
        let (position, size) = if work.size.width > 0 && work.size.height > 0 {
            (work.position, work.size)
        } else {
            (*monitor.position(), *monitor.size())
        };
        Self { x: position.x, y: position.y, width: size.width, height: size.height }
    }

    fn contains(&self, (x, y): (i32, i32)) -> bool {
        let (x, y) = (i64::from(x), i64::from(y));
        let (left, top) = (i64::from(self.x), i64::from(self.y));
        (left..left + i64::from(self.width)).contains(&x) && (top..top + i64::from(self.height)).contains(&y)
    }
}

/// Whether enough of a window's title bar would be on one of `screens` to grab it:
/// at least 100 pixels across (or all of a narrower window), and the top edge on
/// the screen. Not the case after a screen was unplugged or rearranged.
pub fn on_screen(position: (i32, i32), size: (u32, u32), screens: &[Area]) -> bool {
    let (x, y) = (i64::from(position.0), i64::from(position.1));
    let width = i64::from(size.0);
    screens.iter().any(|s| {
        let (left, top) = (i64::from(s.x), i64::from(s.y));
        let across = (x + width).min(left + i64::from(s.width)) - x.max(left);
        // Windows puts the top edge a few pixels above a window snapped to the top.
        across >= width.min(100) && y >= top - 16 && y <= top + i64::from(s.height) - 40
    })
}

/// Whether this desktop lets apps see and set where their windows are.
pub fn positions_work() -> bool {
    if cfg!(target_os = "linux") {
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some()
            && !std::env::var("GDK_BACKEND").is_ok_and(|b| b.starts_with("x11"));
        !wayland
    } else {
        true
    }
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    windows: BTreeMap<Uuid, Placement>,
}

pub struct Store {
    path: PathBuf,
    saved: Mutex<BTreeMap<Uuid, Placement>>,
    /// Open SSH windows, by window label: their connection, and where the window
    /// is now (`None` until it's first moved or resized).
    open: Mutex<HashMap<String, (Uuid, Option<Placement>)>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Store {
    /// Read `path`. A missing or unreadable file just means no saved positions.
    pub fn load(path: PathBuf) -> Self {
        let saved = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<File>(&bytes).ok())
            .map(|f| f.windows)
            .unwrap_or_default();
        Self { path, saved: Mutex::new(saved), open: Mutex::default() }
    }

    pub fn get(&self, id: Uuid) -> Option<Placement> {
        lock(&self.saved).get(&id).copied()
    }

    pub fn set(&self, id: Uuid, placement: Placement) {
        let mut saved = lock(&self.saved);
        if saved.insert(id, placement) != Some(placement) {
            self.write(&saved);
        }
    }

    /// Drop the positions of connections that `keep` says are gone.
    pub fn retain(&self, keep: impl Fn(&Uuid) -> bool) {
        let mut saved = lock(&self.saved);
        let before = saved.len();
        saved.retain(|id, _| keep(id));
        if saved.len() != before {
            self.write(&saved);
        }
    }

    /// Only a convenience: if it can't be written, windows open at their usual size.
    fn write(&self, saved: &BTreeMap<Uuid, Placement>) {
        let file = File { windows: saved.clone() };
        let Ok(json) = serde_json::to_vec_pretty(&file) else { return };
        let temp = self.path.with_extension("json.tmp");
        if let Err(e) = std::fs::write(&temp, json).and_then(|_| std::fs::rename(&temp, &self.path)) {
            eprintln!("Couldn't save window positions to {}: {e}", self.path.display());
        }
    }

    /// Show an SSH window that was built hidden: where this connection's window was
    /// left, or else centred at 80% of the screen, the size of an RDP window in
    /// Window mode. Quick connects (`id` = `None`) always get the latter.
    pub fn show_ssh(&self, window: &WebviewWindow, id: Option<Uuid>) {
        let saved = id.and_then(|id| self.get(id));
        match saved {
            Some(p) => place(window, p),
            None => crate::show_sized(window, 0.8),
        }
        if let Some(id) = id {
            let now = saved.or_else(|| snapshot(&window.as_ref().window()));
            lock(&self.open).insert(window.label().to_string(), (id, now));
        }
    }

    /// An SSH window moved or changed size.
    pub fn window_changed<R: Runtime>(&self, window: &Window<R>) {
        let mut open = lock(&self.open);
        let Some((_, now)) = open.get_mut(window.label()) else { return };
        if window.is_minimized().unwrap_or(false) {
            return;
        }
        if window.is_maximized().unwrap_or(false) {
            // Keep the size and position from before it was maximised.
            if let Some(p) = now {
                p.maximized = true;
            }
        } else if let Some(p) = snapshot(window) {
            *now = Some(p);
        }
    }

    /// An SSH window closed: remember where it was.
    pub fn window_closed(&self, label: &str) {
        if let Some((id, Some(placement))) = lock(&self.open).remove(label) {
            self.set(id, placement);
        }
    }
}

/// Where a window that isn't maximised is now.
fn snapshot<R: Runtime>(window: &Window<R>) -> Option<Placement> {
    let size = window.inner_size().ok()?;
    let position = window.outer_position().ok().filter(|_| positions_work()).map(|p| (p.x, p.y));
    Some(Placement { position, size: (size.width, size.height), maximized: false, mstsc: None })
}

/// Size and place a hidden window as `p` says, then show it. A position that's no
/// longer on any screen is dropped and the window centred instead.
fn place(window: &WebviewWindow, p: Placement) {
    let screens: Vec<Area> =
        window.available_monitors().unwrap_or_default().iter().map(Area::usable).collect();
    let position = p.position.filter(|&pos| positions_work() && on_screen(pos, p.size, &screens));
    // No bigger than the screen it goes on (or its current one).
    let screen = position
        .and_then(|pos| screens.iter().find(|s| s.contains(pos)).copied())
        .or_else(|| crate::screen_of(window).map(|m| Area::usable(&m)));
    let size = match screen {
        Some(s) => (p.size.0.min(s.width), p.size.1.min(s.height)),
        None => p.size,
    };
    let _ = window.set_size(PhysicalSize::new(size.0, size.1));
    match position {
        Some((x, y)) => {
            let _ = window.set_position(PhysicalPosition::new(x, y));
        }
        None => {
            let _ = window.center();
        }
    }
    if p.maximized {
        let _ = window.maximize();
    }
    let _ = window.show();
    // Some platforms only maximise a window that's showing.
    if p.maximized && !window.is_maximized().unwrap_or(true) {
        let _ = window.maximize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: Area = Area { x: 0, y: 0, width: 1920, height: 1040 };
    const LEFT_OF_IT: Area = Area { x: -2560, y: 0, width: 2560, height: 1400 };

    #[test]
    fn windows_must_be_reachable() {
        let screens = [LAPTOP, LEFT_OF_IT];
        assert!(on_screen((100, 100), (1200, 800), &screens));
        assert!(on_screen((-2000, 50), (1200, 800), &screens), "on the second screen");
        assert!(on_screen((-8, -7), (1936, 1056), &screens), "snapped to the top");
        // Mostly off the right edge, but 100 pixels of title bar still showing.
        assert!(on_screen((1820, 300), (1200, 800), &screens));
        assert!(!on_screen((1850, 300), (1200, 800), &screens));
        // Title bar above or below the screens.
        assert!(!on_screen((100, -300), (1200, 800), &screens));
        assert!(!on_screen((100, 1020), (1200, 800), &screens));
        // That second screen was unplugged.
        assert!(!on_screen((-2000, 50), (1200, 800), &[LAPTOP]));
    }

    #[test]
    fn saved_positions_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("reach-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("windows.json");
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let ssh = Placement { position: Some((-1900, 40)), size: (1200, 700), maximized: false, mstsc: None };
        let rdp = Placement {
            position: Some((10, 20)),
            size: (1600, 900),
            maximized: true,
            mstsc: Some(Mstsc { screen: RdpScreen::Window, desktop: (1904, 961) }),
        };

        let store = Store::load(path.clone());
        assert_eq!(store.get(a), None, "no file yet");
        store.set(a, ssh);
        store.set(b, rdp);
        let store = Store::load(path.clone());
        assert_eq!((store.get(a), store.get(b)), (Some(ssh), Some(rdp)));

        // Deleted connections are forgotten.
        store.retain(|id| *id == b);
        assert_eq!(Store::load(path.clone()).get(a), None);

        // A broken file is ignored, not an error.
        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(Store::load(path).get(b), None);
    }
}
