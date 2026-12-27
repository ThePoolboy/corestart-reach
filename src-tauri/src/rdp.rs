//! "Open with Remote Desktop Connection" on Windows: launch mstsc. The password
//! is stored as a session-only `TERMSRV/<host>` credential (what `cmdkey` does)
//! and mstsc is started with `/v:host`. No .rdp file: Windows 11 warns about
//! every unsigned .rdp file that gets opened. RDP in Reach's own tabs is
//! `rdp_tab`; on Linux that's the only way.

use crate::model::{RdpScreen, Resolved};
use crate::placement::{Area, Placement, on_screen};

/// Can we connect without asking for anything? Tabs sign in with the saved
/// login, and mstsc started with `/v` reads it from the stored credential.
pub fn needs_credentials(c: &Resolved) -> bool {
    c.username.is_empty() || c.password.is_none()
}

/// The mstsc settings, kept in `Default.rdp`, for a screen mode: either the remote
/// desktop follows the window (dynamic resolution), or it keeps its size. Smart
/// sizing (scaling the picture) is always off: it stretches the remote desktop out
/// of shape, and mstsc's window menu can still turn it on for a session.
///
/// Out of full screen, also undo what an earlier session left behind: a full
/// screen or all-monitors setting (dynamic resolution doesn't work across
/// monitors), and the window position. That's mstsc's last window, whichever
/// connection it was, and may be maximised; it's replaced by `winpos`, where this
/// connection's window was left ([`winposstr`]), or removed. `None` removes a
/// setting.
#[cfg_attr(not(windows), allow(dead_code))]
fn mstsc_options(screen: RdpScreen, winpos: Option<&str>) -> Vec<(&'static str, Option<&str>)> {
    let dynamic = if screen == RdpScreen::Fixed { "0" } else { "1" };
    let mut options = vec![("dynamic resolution:i:", Some(dynamic)), ("smart sizing:i:", Some("0"))];
    if screen != RdpScreen::Fullscreen {
        options.extend([("screen mode id:i:", Some("1")), ("use multimon:i:", Some("0")), ("winposstr:s:", winpos)]);
    }
    options
}

/// Where a connection's mstsc window opens: where it was left, if that was in the
/// same screen mode (and, for Fixed, the same size) and is still on a screen.
/// A Fixed window isn't maximised: it would only add empty space around the
/// remote desktop. Full screen has no window to place.
#[cfg_attr(not(windows), allow(dead_code))]
fn mstsc_placement(saved: Option<Placement>, c: &Resolved, screens: &[Area]) -> Option<Placement> {
    let p = saved?;
    let mstsc = p.mstsc?;
    if mstsc.screen != c.rdp_screen || !on_screen(p.position?, p.size, screens) {
        return None;
    }
    match c.rdp_screen {
        RdpScreen::Window => Some(p),
        RdpScreen::Fixed if mstsc.desktop == (c.rdp_size.width, c.rdp_size.height) => {
            Some(Placement { maximized: false, ..p })
        }
        _ => None,
    }
}

/// mstsc's `winposstr` value for a placement: `0,<show>,<left>,<top>,<right>,<bottom>`,
/// where show is 1 for a normal window and 3 for a maximised one.
#[cfg_attr(not(windows), allow(dead_code))]
fn winposstr(p: &Placement) -> Option<String> {
    let (x, y) = p.position?;
    let (w, h) = (i32::try_from(p.size.0).ok()?, i32::try_from(p.size.1).ok()?);
    let show = if p.maximized { 3 } else { 1 };
    Some(format!("0,{show},{x},{y},{},{}", x.checked_add(w)?, y.checked_add(h)?))
}

/// mstsc's `Default.rdp` with `options` set, or `None` if it already has them.
/// mstsc saves the file as UTF-16 with a byte order mark; it's written back the
/// same way it was read, and a new file is written the way mstsc writes it.
#[cfg_attr(not(windows), allow(dead_code))]
fn with_options(file: Option<&[u8]>, options: &[(&str, Option<&str>)]) -> Option<Vec<u8>> {
    let file = file.unwrap_or(&[0xFF, 0xFE]);
    let utf16 = file.starts_with(&[0xFF, 0xFE]);
    let text = if utf16 {
        let units: Vec<u16> = file[2..].as_chunks::<2>().0.iter().map(|&b| u16::from_le_bytes(b)).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(file.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(file)).into_owned()
    };

    let mut out = String::with_capacity(text.len() + 64);
    let mut missing = options.to_vec();
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        match options.iter().find(|(key, _)| body.starts_with(key)) {
            Some((key, value)) => {
                missing.retain(|(k, _)| k != key);
                if let Some(value) = value {
                    out.push_str(key);
                    out.push_str(value);
                    out.push_str(&line[body.len()..]);
                }
            }
            None => out.push_str(line),
        }
    }
    for (key, value) in missing {
        let Some(value) = value else { continue };
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str("\r\n");
        }
        out.push_str(&format!("{key}{value}\r\n"));
    }
    if out == text {
        return None;
    }

    Some(if utf16 {
        [0xFF, 0xFE].into_iter().chain(out.encode_utf16().flat_map(u16::to_le_bytes)).collect()
    } else {
        out.into_bytes()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::RdpSize;

    #[test]
    fn default_rdp_gets_the_screen_mode() {
        let utf16 = |s: &str| -> Vec<u8> {
            [0xFF, 0xFE].into_iter().chain(s.encode_utf16().flat_map(u16::to_le_bytes)).collect()
        };
        let follow = mstsc_options(RdpScreen::Window, None);
        let fixed = mstsc_options(RdpScreen::Fixed, None);
        let full = mstsc_options(RdpScreen::Fullscreen, None);

        // What an earlier session leaves behind: full screen across all monitors,
        // smart sizing on, and a maximised window position.
        let left = "screen mode id:i:2\r\nuse multimon:i:1\r\nsmart sizing:i:1\r\ndynamic resolution:i:0\r\n\
                    winposstr:s:0,3,0,0,800,600\r\nfull address:s:web1\r\n";
        let window = "screen mode id:i:1\r\nuse multimon:i:0\r\nsmart sizing:i:0\r\ndynamic resolution:i:1\r\n\
                      full address:s:web1\r\n";
        assert_eq!(with_options(Some(&utf16(left)), &follow), Some(utf16(window)));
        assert_eq!(with_options(Some(&utf16(window)), &follow), None);
        assert_eq!(
            with_options(Some(&utf16(window)), &fixed),
            Some(utf16(&window.replace("dynamic resolution:i:1", "dynamic resolution:i:0")))
        );
        // Full screen only gets dynamic resolution and no smart sizing.
        assert_eq!(
            with_options(Some(&utf16(left)), &full),
            Some(utf16(&left.replace("smart sizing:i:1", "smart sizing:i:0").replace("resolution:i:0", "resolution:i:1")))
        );

        // Missing settings are added; plain UTF-8 stays UTF-8; no file gets a new one.
        assert_eq!(
            with_options(Some(b"full address:s:web1"), &full).as_deref(),
            Some(&b"full address:s:web1\r\ndynamic resolution:i:1\r\nsmart sizing:i:0\r\n"[..])
        );
        assert_eq!(
            with_options(None, &fixed),
            Some(utf16("dynamic resolution:i:0\r\nsmart sizing:i:0\r\nscreen mode id:i:1\r\nuse multimon:i:0\r\n"))
        );

        // Where this connection's window was left replaces mstsc's last window.
        let placed = mstsc_options(RdpScreen::Window, Some("0,1,40,30,1240,830"));
        assert_eq!(
            with_options(Some(&utf16(left)), &placed),
            Some(utf16(&window.replace("full address", "winposstr:s:0,1,40,30,1240,830\r\nfull address")))
        );
    }

    fn resolved(screen: RdpScreen, width: u32, height: u32) -> Resolved {
        Resolved {
            name: "Web 1".into(),
            protocol: crate::model::Protocol::Rdp,
            host: "web1".into(),
            port: 3389,
            username: "admin".into(),
            domain: String::new(),
            password: Some("pw".into()),
            ssh_key_path: String::new(),
            ssh_key_passphrase: None,
            rdp_screen: screen,
            rdp_size: RdpSize { width, height },
        }
    }

    #[test]
    fn mstsc_windows_open_where_they_were_left() {
        use crate::placement::Mstsc;
        let screens = [Area { x: 0, y: 0, width: 1920, height: 1040 }];
        let left = |screen, desktop, maximized| Placement {
            position: Some((40, 30)),
            size: (1200, 800),
            maximized,
            mstsc: Some(Mstsc { screen, desktop }),
        };
        let window = resolved(RdpScreen::Window, 1920, 1080);
        let fixed = resolved(RdpScreen::Fixed, 1280, 720);

        let maximised = left(RdpScreen::Window, (1904, 961), true);
        assert_eq!(mstsc_placement(Some(maximised), &window, &screens), Some(maximised));
        assert_eq!(winposstr(&maximised).as_deref(), Some("0,3,40,30,1240,830"));

        // Fixed: only for the same size, and never maximised.
        let p = left(RdpScreen::Fixed, (1280, 720), true);
        assert_eq!(
            mstsc_placement(Some(p), &fixed, &screens).and_then(|p| winposstr(&p)).as_deref(),
            Some("0,1,40,30,1240,830")
        );
        assert_eq!(mstsc_placement(Some(left(RdpScreen::Fixed, (1024, 768), false)), &fixed, &screens), None);

        // Another screen mode, full screen, a screen that's gone, or nothing saved.
        assert_eq!(mstsc_placement(Some(maximised), &fixed, &screens), None);
        assert_eq!(mstsc_placement(Some(maximised), &resolved(RdpScreen::Fullscreen, 0, 0), &screens), None);
        let elsewhere = Placement { position: Some((-1500, 30)), ..maximised };
        assert_eq!(mstsc_placement(Some(elsewhere), &window, &screens), None);
        assert_eq!(mstsc_placement(None, &window, &screens), None);
        // An SSH window's place isn't an mstsc one.
        assert_eq!(mstsc_placement(Some(Placement { mstsc: None, ..maximised }), &window, &screens), None);
    }
}

#[cfg(windows)]
pub use windows_impl::launch;

#[cfg(windows)]
mod windows_impl {
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::{Child, Command};
    use std::time::Duration;

    use tauri::{AppHandle, Manager};
    use uuid::Uuid;
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::Security::Credentials::{
        CRED_PERSIST_SESSION, CRED_TYPE_GENERIC, CREDENTIALW, CredWriteW,
    };
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetWindowDpiAwarenessContext, SetThreadDpiAwarenessContext};
    use windows::Win32::UI::Shell::{FOLDERID_Documents, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GWL_STYLE, GetClassNameW, GetClientRect, GetWindowLongW, GetWindowPlacement,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_SHOWMAXIMIZED, WINDOWPLACEMENT, WS_CAPTION,
    };
    use windows::core::{BOOL, PWSTR};

    use super::{RdpScreen, Resolved, mstsc_options, mstsc_placement, winposstr, with_options};
    use crate::commands::AppState;
    use crate::error::{Result, msg};
    use crate::model::RdpSize;
    use crate::placement::{Area, Mstsc, Placement};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// `host:port`, with IPv6 addresses bracketed.
    fn address(c: &Resolved) -> String {
        if c.host.contains(':') && !c.host.starts_with('[') {
            format!("[{}]:{}", c.host, c.port)
        } else {
            format!("{}:{}", c.host, c.port)
        }
    }

    /// Same as `cmdkey /generic:TERMSRV/<host> /user:<user> /pass:<password>`,
    /// but only kept until you sign out of Windows.
    fn store_credential(host: &str, user: &str, password: &str) -> Result<()> {
        let mut target = wide(&format!("TERMSRV/{host}"));
        let mut user = wide(user);
        let blob: Vec<u8> = password.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_mut_ptr()),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_ptr() as *mut u8,
            Persist: CRED_PERSIST_SESSION,
            UserName: PWSTR(user.as_mut_ptr()),
            ..Default::default()
        };
        // SAFETY: every pointer in `cred` points into a buffer that outlives the call.
        unsafe { CredWriteW(&cred, 0) }
            .map_err(|e| msg(format!("Couldn't save the RDP password for mstsc: {e}")))
    }

    /// `/v:host:port`, then full screen, the fixed size, or for a window the
    /// remote desktop size that filled it when it was `left` (else 80% of `screen`).
    fn arguments(c: &Resolved, screen: Option<(u32, u32)>, left: Option<&Placement>) -> Vec<String> {
        let mut args = vec![format!("/v:{}", address(c))];
        let size = match (c.rdp_screen, screen) {
            (RdpScreen::Fullscreen, _) => {
                args.push("/f".into());
                None
            }
            (RdpScreen::Fixed, _) => Some((c.rdp_size.width, c.rdp_size.height)),
            (RdpScreen::Window, screen) => match left.and_then(|p| p.mstsc) {
                Some(m) => Some(m.desktop),
                None => screen.map(|(w, h)| (w * 8 / 10, h * 8 / 10)),
            },
        };
        if let Some((w, h)) = size {
            args.push(format!("/w:{w}"));
            args.push(format!("/h:{h}"));
        }
        args
    }

    /// mstsc's `Documents\Default.rdp`, where it keeps the settings it uses for
    /// `/v` connections. Documents may be redirected (OneDrive), so ask Windows.
    fn default_rdp() -> Option<PathBuf> {
        // SAFETY: the returned string is copied, then freed exactly once.
        unsafe {
            let path = SHGetKnownFolderPath(&FOLDERID_Documents, KNOWN_FOLDER_FLAG(0), None).ok()?;
            let documents = path.to_string();
            CoTaskMemFree(Some(path.0 as *const _));
            Some(PathBuf::from(documents.ok()?).join("Default.rdp"))
        }
    }

    /// Set mstsc up for this connection's screen mode ([`mstsc_options`]).
    /// mstsc has no switches for them; `/v` connections take them from
    /// `Default.rdp`. That file is mstsc's "last used settings", which it rewrites
    /// itself after connecting, so they're set again before every launch.
    fn set_screen_mode(screen: RdpScreen, winpos: Option<&str>) -> std::io::Result<()> {
        let Some(file) = default_rdp() else { return Ok(()) };
        let old = match std::fs::read(&file) {
            Ok(old) => Some(old),
            // No file means mstsc's defaults, which already follow the window.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && screen == RdpScreen::Window && winpos.is_none() => {
                return Ok(());
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        let Some(new) = with_options(old.as_deref(), &mstsc_options(screen, winpos)) else { return Ok(()) };
        // Rewrite the file in place (no truncate): Windows refuses to replace a
        // hidden file, and mstsc hides this one.
        let mut f = OpenOptions::new().write(true).create(true).truncate(false).open(&file)?;
        f.write_all(&new)?;
        f.set_len(new.len() as u64)
    }

    /// The screens' usable areas, in pixels.
    fn screens(app: &AppHandle) -> Vec<Area> {
        app.available_monitors().unwrap_or_default().iter().map(Area::usable).collect()
    }

    /// The usable area of the smallest screen, before display scaling: mstsc scales
    /// its window up by the scaling (125%, 150%…), so on a scaled laptop screen
    /// physical pixels make it taller than the screen, with scroll bars. The
    /// smallest, because mstsc may open on any of them.
    fn smallest_screen(app: &AppHandle) -> Option<(u32, u32)> {
        let screens: Vec<(u32, u32)> = app
            .available_monitors()
            .ok()?
            .iter()
            .map(|m| {
                let area = m.work_area().size;
                let area = if area.width > 0 && area.height > 0 { area } else { *m.size() };
                let unscaled = |px: u32| (f64::from(px) / m.scale_factor().max(1.0)) as u32;
                (unscaled(area.width), unscaled(area.height))
            })
            .collect();
        Some((screens.iter().map(|s| s.0).min()?, screens.iter().map(|s| s.1).min()?))
    }

    /// `id` is the saved connection's: its window opens where it was left, and is
    /// watched to see where that is this time.
    pub fn launch(app: &AppHandle, c: &Resolved, id: Option<Uuid>) -> Result<()> {
        let state = app.state::<AppState>();
        let left = mstsc_placement(id.and_then(|id| state.windows().get(id)), c, &screens(app));
        let winpos = left.as_ref().and_then(winposstr);
        if let Err(e) = set_screen_mode(c.rdp_screen, winpos.as_deref()) {
            // A fixed size can't stay fixed without it; a window just might not resize.
            if c.rdp_screen == RdpScreen::Fixed {
                return Err(msg(format!("Couldn't set mstsc to the fixed screen size (Documents\\Default.rdp): {e}")));
            }
        }

        let user = match c.separate_domain() {
            Some(domain) if !c.username.is_empty() => format!("{domain}\\{}", c.username),
            _ => c.username.clone(),
        };
        // `needs_credentials` makes the UI ask for these before we get here.
        let password = c.password.as_deref().ok_or_else(|| msg("There's no password to log in with."))?;
        store_credential(&c.host, &user, password)?;

        let child = Command::new("mstsc.exe")
            .args(arguments(c, smallest_screen(app), left.as_ref()))
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| msg(format!("Couldn't start mstsc: {e}")))?;
        if let Some(id) = id.filter(|_| c.rdp_screen != RdpScreen::Fullscreen) {
            watch_window(app.clone(), child, id, c.rdp_screen, c.rdp_size);
        }
        Ok(())
    }

    /// Note where the session's window is every second until mstsc exits, saving
    /// each change at once: closing Reach doesn't close mstsc.
    fn watch_window(app: AppHandle, mut child: Child, id: Uuid, screen: RdpScreen, size: RdpSize) {
        std::thread::spawn(move || {
            let pid = child.id();
            let mut last = None;
            loop {
                if let Some(p) = find_window(pid).and_then(|w| placement_of(w, screen, size))
                    && last != Some(p)
                {
                    app.state::<AppState>().windows().set(id, p);
                    last = Some(p);
                }
                match child.try_wait() {
                    Ok(None) => std::thread::sleep(Duration::from_secs(1)),
                    _ => break,
                }
            }
        });
    }

    /// The session window (not a login or certificate dialog) of the mstsc
    /// process `pid`.
    fn find_window(pid: u32) -> Option<HWND> {
        struct Search {
            pid: u32,
            found: Option<HWND>,
        }
        unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
            // SAFETY: `lparam` is the `Search` below, alive for the whole EnumWindows call.
            let search = unsafe { &mut *(lparam.0 as *mut Search) };
            let mut pid = 0;
            // SAFETY: plain queries on a window handle EnumWindows just gave us.
            unsafe {
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid != search.pid || !IsWindowVisible(hwnd).as_bool() {
                    return true.into();
                }
                let mut class = [0u16; 64];
                let len = GetClassNameW(hwnd, &mut class);
                if String::from_utf16_lossy(&class[..len.max(0) as usize]) == "TscShellContainerClass" {
                    search.found = Some(hwnd);
                    return false.into();
                }
            }
            true.into()
        }
        let mut search = Search { pid, found: None };
        // SAFETY: `visit` only uses `search` during the call. EnumWindows reports
        // an error when `visit` stops early, which is how it says "found".
        let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut search as *mut Search as isize)) };
        search.found
    }

    /// Where an mstsc window is, as mstsc itself sees it, so the numbers match its
    /// own `winposstr`. `None` while it's minimised or full screen.
    fn placement_of(hwnd: HWND, screen: RdpScreen, size: RdpSize) -> Option<Placement> {
        // SAFETY: plain queries on a window handle; the thread's DPI setting is put
        // back before returning.
        unsafe {
            let before = SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(hwnd));
            let read = || {
                // Full screen has no title bar.
                let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
                if IsIconic(hwnd).as_bool() || style & WS_CAPTION.0 != WS_CAPTION.0 {
                    return None;
                }
                let mut wp = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                GetWindowPlacement(hwnd, &mut wp).ok()?;
                let mut client = RECT::default();
                GetClientRect(hwnd, &mut client).ok()?;
                Some((wp, client, GetDpiForWindow(hwnd)))
            };
            let result = read();
            SetThreadDpiAwarenessContext(before);
            let (wp, client, dpi) = result?;

            let r = wp.rcNormalPosition;
            let desktop = match screen {
                RdpScreen::Fixed => (size.width, size.height),
                // /w and /h are before display scaling.
                _ => {
                    let scale = f64::from(dpi.max(96)) / 96.0;
                    let unscaled = |px: i32| (f64::from(px.max(0)) / scale).round() as u32;
                    let (min, max) = (RdpSize::MIN, RdpSize::MAX);
                    (
                        unscaled(client.right).clamp(min.width, max.width),
                        unscaled(client.bottom).clamp(min.height, max.height),
                    )
                }
            };
            Some(Placement {
                position: Some((r.left, r.top)),
                size: (u32::try_from(r.right - r.left).ok()?, u32::try_from(r.bottom - r.top).ok()?),
                maximized: wp.showCmd == SW_SHOWMAXIMIZED.0 as u32,
                mstsc: Some(Mstsc { screen, desktop }),
            })
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::model::Protocol;

        #[test]
        fn mstsc_arguments() {
            let mut c = Resolved {
                name: "Web 1".into(),
                protocol: Protocol::Rdp,
                host: "web1.corp.example.com".into(),
                port: 3390,
                username: "admin".into(),
                domain: "CORP".into(),
                password: Some("pw".into()),
                ssh_key_path: String::new(),
                ssh_key_passphrase: None,
                rdp_screen: RdpScreen::Window,
                rdp_size: RdpSize { width: 1280, height: 1024 },
            };
            assert_eq!(
                arguments(&c, Some((2560, 1440)), None),
                ["/v:web1.corp.example.com:3390", "/w:2048", "/h:1152"]
            );
            // A window that was left somewhere gets the remote desktop size that filled it.
            let left = Placement {
                position: Some((40, 30)),
                size: (1200, 800),
                maximized: false,
                mstsc: Some(Mstsc { screen: RdpScreen::Window, desktop: (1184, 761) }),
            };
            assert_eq!(
                arguments(&c, Some((2560, 1440)), Some(&left)),
                ["/v:web1.corp.example.com:3390", "/w:1184", "/h:761"]
            );
            c.rdp_screen = RdpScreen::Fixed;
            assert_eq!(
                arguments(&c, Some((2560, 1440)), Some(&left)),
                ["/v:web1.corp.example.com:3390", "/w:1280", "/h:1024"]
            );
            c.rdp_screen = RdpScreen::Fullscreen;
            assert_eq!(arguments(&c, None, None), ["/v:web1.corp.example.com:3390", "/f"]);
        }
    }
}
