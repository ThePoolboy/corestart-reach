# Changelog

## Unreleased

- **Sessions open as tabs, RDP and SSH alike.** A new session joins the session window you
  used last, as a tab, instead of opening a window of its own. Hold **Shift** as you
  double-click (or press Enter) to open it in a new window instead, or right-click a
  connection for **Open in new window**, or **Open in** one of your other session windows
  when you have several. Prefer a window for each session? Choose **Settings → Sessions →
  Each in its own window**; Shift then opens a tab
- **RDP is now built in**, on Windows and Linux alike, so it can live in a tab. The remote
  desktop fits the tab and follows it as you resize the window, on Windows too. **Fixed
  size** keeps the desktop at its size, and the window fits it. The first session in a
  window decides its size: a session that joins later fits the window, even if its
  connection has a fixed size, so there are no bars or scaling. **Full screen** opens in a
  window of its own (**F11** turns full screen on and off in any session window). Text copies both
  ways; on Windows, files too. A dropped connection reconnects by itself
- The first time you connect to a computer, Reach shows its certificate's fingerprint and
  asks whether to trust it, and remembers your answer. If the certificate changes later,
  you're warned before connecting
- A session opened in a window of its own (Shift, **Open in new window**, or tabs off in
  Settings) shows no tab strip: it looks like a plain RDP or SSH window. The strip appears
  if a tab is moved into it. Tab windows always show the strip, so a session keeps its
  size when more tabs join
- A full-screen RDP connection always opens in a window of its own, never as a tab, and
  other tabs don't join it or move into it. In full screen, a hint says how to leave
  (F11, or Ctrl+Alt+Enter), and touching the top edge of the screen drops down a bar to
  minimise, leave full screen or disconnect
- Session windows have a dark title bar to match, also when Windows is in light mode
- Reach no longer uses FreeRDP on Linux, and the Flatpak no longer includes it or asks
  for sound: RDP runs inside Reach. On Windows, right-click an RDP connection for **Open
  with Remote Desktop Connection** to open it in mstsc instead
- **Tabs move between windows** without disconnecting: right-click a tab for **Move to new
  window** or **Move to** another session window. Drag tabs to put them in another order
- Tab keys: **Ctrl+Tab** / **Ctrl+Shift+Tab** (or Ctrl+Page Down / Up) switch tabs,
  **Ctrl+Shift+Page Up / Down** move the tab, **Ctrl+Shift+W** closes it. A middle-click
  also closes a tab
- Closing a session window with more than one tab asks first, since it ends every session
  in it. Logging out of a shell (`exit`) closes just its tab
- Windows of tabs reopen where the last one was left. With **Each in its own window**, a
  saved connection's window opens where it was left, as before
- Installing an update says how many open sessions restarting will end

## 0.3.3 (2026-12-02)

- **Copy and paste in SSH windows works in the Flatpak.** On Wayland, Ctrl+Shift+C and
  Ctrl+Shift+V did nothing; so did the donation address **Copy** buttons in Settings. If copy
  or paste ever fails, the SSH window now says so at the bottom
- Security updates to the libraries Reach is built with, including the SSH library

## 0.3.2 (2026-10-25)

- **Windows reopen where you left them.** A saved connection's SSH window opens at the same
  place and size as last time, maximised if you left it maximised. On Windows, RDP windows do
  the same: in **Window** mode the remote desktop opens at the size that filled the window,
  and in **Fixed size** the window keeps its place (never maximised). If that place is no
  longer on a screen, the window opens centred as before. On Linux with Wayland, SSH windows
  keep their size and the desktop chooses where they go. Positions are kept in
  `windows.json` beside the data file, not in backups. Quick connects open as before
- **Quick connects in Recent.** Recent on Home now lists quick connects too (⚡), mixed in with
  your connections, newest first, up to eight in all. Right-click one for **Save as
  connection…**, which opens a new connection with its host, port and username filled in.
  Only the address is remembered, never the login
- **Quick connect** (Ctrl+K) suggests addresses you've used before as you type; pick one with
  the arrow keys and Enter, or click it
- **Clear Recent** in the ⋯ menu beside Recent empties the list

## 0.3.1 (2026-10-20)

- **Recent connections** on Home: the last five connections you opened, newest first, with
  their folder. Double-click one or press Enter to connect; right-click → **Remove from Recent**
  takes one off the list. Quick connects aren't listed, and the list is kept in your encrypted
  data file (and in backups)
- Password boxes say **Caps Lock is on.** while you type in them with Caps Lock on: on the lock
  screen, in Settings, in the RDP login box, and for passwords saved on connections and
  credentials

## 0.3.0 (2026-10-11)

- **Backups** in Settings: **Export backup…** saves everything in Reach (folders, connections,
  saved credentials with their passwords, settings, theme and open folders) to one
  `.reachbackup` file, encrypted with your master password. **Import backup…** shows the
  backup's date and what's in it, then replaces everything, master password included, and
  keeps what you had as `vault.before-import.json`. A new install can **Restore from a
  backup…** instead of setting a master password. Backups from a newer Reach are refused
- Windows: RDP windows no longer reopen maximised after a session that was maximised or
  full screen. Before every connection Reach also resets the window position, full screen and
  all-monitors settings an earlier mstsc session left in `Documents\Default.rdp`
- Windows: **Fixed size** shows the remote desktop at its real size, with scroll bars if the
  window is smaller, instead of stretching it
- New app icon: an R in the Corestart power ring

## 0.2.0 (2026-10-04)

- RDP connections can have a **Fixed size** screen: pick a common size or type your own
  (640 × 480 to 8192 × 8192). The remote desktop keeps that resolution, and resizing the
  window scales the picture to fit. On Linux the window opens small enough to fit the screen
- Windows: an RDP window in **Window** mode no longer opens bigger than the screen, with
  scroll bars, on laptops with display scaling (125%, 150%…) or a bigger second monitor.
  It starts at 80% of the smallest screen, after scaling
- Windows: mstsc has no switches for dynamic resolution or smart sizing, so before every
  connection Reach sets them in mstsc's `Documents\Default.rdp` to match the screen mode (as
  0.1.2 did, now also for Fixed size)
- SSH windows open centred at 80% of the screen, the same size as RDP windows in **Window**
  mode (they were 960×600)
- **Keyboard shortcuts** in Settings: see them all and click one to change it. **Reset** goes
  back to the default, and tooltips and the search box show your keys
- A calmer interface with the same features. The sidebar shows a small monitor (RDP) or
  terminal (SSH) icon instead of a text tag, counts only on closed folders, and no repeated
  logo and name; the lock button sits at the end of the search row
- Connections: Duplicate and Delete are in the **⋯** menu next to Connect (and still on
  right-click). Protocol sits next to Host and Port, a saved credential has an **Edit** button,
  and hints became tooltips or grey text in empty boxes
- Home shows how many connections you have, with **Quick connect** and **New connection**
- The lock screen keeps its look with less on it: the logo, the master password and
  **Unlock**. Reach now talks about your connections rather than a "vault"
- Settings: a clearer order, with auto-lock and the master password together under Security.
  Changing the master password and the crypto addresses each open from a button, and About
  shows where Reach keeps its data file. The sun/moon button is gone; choose Light or Dark
  under Appearance
- Settings → Support Reach links to [GitHub Sponsors](https://github.com/sponsors/ThePoolboy)
  as well as Ko-fi
- A clearer app icon: the charcoal tile has a blue rim and a bolder symbol, so it no longer
  fades into dark taskbars
- Once a connection uses **Fixed size**, Reach 0.1.x can't open your saved connections any
  more, so don't go back to an older version after using it

## 0.1.2 (2026-10-02)

- Windows: an RDP window always resizes the remote desktop to fit when you resize it, even
  if mstsc's own settings (`Documents\Default.rdp`) had dynamic resolution off or smart
  sizing on. Reach turns those two settings back on before it starts mstsc

## 0.1.1 (2026-10-02)

- Windows: the installer can install Reach for everyone on the computer (as an admin), or
  just for you as before. Silent install for everyone: `/S /AllUsers`
- Linux: Reach's own Flatpak repository at
  [thepoolboy.github.io/corestart-reach](https://thepoolboy.github.io/corestart-reach/).
  Installing from there, or from a release's `.flatpak` file, gets updates through the
  software center or `flatpak update`

## 0.1.0 (2026-10-02)

First public test release.

- One encrypted vault for connections, folders, saved credentials, notes and settings
  (Argon2id + XChaCha20-Poly1305)
- RDP through FreeRDP 3 on Linux (built into the Flatpak) and mstsc on Windows, logged in
  with the saved password; asks for a login when none is saved
- SSH in its own terminal window: saved password, key file, ssh-agent, the usual
  `~/.ssh` keys, and keyboard-interactive / 2FA prompts; host keys checked against
  `known_hosts`
- Quick connect to any host without saving it
- Folders with drag and drop, right-click menus, search and keyboard shortcuts
- Home button (and the Reach name in the sidebar) returns to the start screen
- Auto-lock when idle (default 15 minutes) and changing the master password
- Light and dark mode: follows the system, or pick one in Settings → Appearance or with the
  sun/moon button next to the lock button
- Settings → About links to the source code, and an optional Support Reach section
  (Ko-fi, Bitcoin and Ethereum)
- Flatpak for Linux, installer for Windows
- Updates on Windows: Reach checks GitHub Releases after unlocking and every 12 hours and
  offers "Update and restart" (Settings → Updates turns the check off)
