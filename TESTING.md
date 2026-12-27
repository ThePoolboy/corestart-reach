# Test checklist

Run through this on each system: Fedora KDE Plasma (Wayland), Linux Mint Cinnamon (X11)
and Windows 11. Other systems are a bonus: GNOME and Ubuntu notes are kept below for when
someone tries them. Note the system and the build (commit or version) with anything that
fails, plus the exact error text or a screenshot.

Get the packages from the latest green run under **Actions → Build → Artifacts**
(see the README's Install section).

## 1. Install

- [ ] **Windows:** run `Corestart-Reach_…_x64-setup.exe`. SmartScreen warns (unsigned test
      build): **More info → Run anyway**. Reach is in the Start menu.
- [ ] **Fedora (GNOME and KDE) and Linux Mint:** `flatpak install --user ./corestart-reach.flatpak`.
      It downloads the GNOME 51 runtime from Flathub the first time.
- [ ] **Ubuntu:** first `sudo apt install flatpak`, add Flathub
      (`flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo`),
      log out and back in, then install the file as above.
- [ ] Reach shows up in the app menu / Activities search when you type "RDP" or "SSH",
      with the Corestart icon.
- [ ] Opening it shows the Reach icon in the title bar and the taskbar / dock (not the generic
      Wayland "W" or a gear). RDP and SSH windows do too and group with Reach.
- [ ] On a dark taskbar the icon's blue rim shows, so it doesn't fade into the panel; on a light
      taskbar it's a clear dark tile.
- [ ] GNOME Software / KDE Discover show Reach with its description (from the metainfo).
- [ ] Nothing else needs installing: RDP works without a system FreeRDP.

## 2. Master password and settings

- [ ] First start asks you to create a master password (8+ characters, typed twice).
- [ ] Lock (the padlock at the end of the search row, or Ctrl+L), then unlock with the right
      password. A wrong password is refused.
- [ ] Turn Caps Lock on and type in the master password box: "Caps Lock is on." shows under it.
      It goes away when you turn Caps Lock off or click outside the box. It also shows on first
      start, in **Change master password…**, the backup password, the RDP login box and a
      connection's password, but not in boxes that aren't passwords (Host, Username).
- [ ] Quit and restart: your connections are still there.
- [ ] Linux: `ls -l ~/.var/app/io.github.thepoolboy.corestart-reach/data/io.github.thepoolboy.corestart-reach/` shows
      `vault.json` as `-rw-------`.
- [ ] Settings → **Change master password…** opens the form; **Cancel** closes it and clears
      what you typed. Change the password: the old one no longer unlocks; the new one does.
      A wrong "current password" is refused.
- [ ] Settings → Security → **Lock Reach when idle**: after 5 minutes. Leave Reach alone for 5
      minutes: it locks and says why. An open SSH window keeps working.
- [ ] Put the computer to sleep for longer than the auto-lock time: Reach is locked when it wakes.
- [ ] Auto-lock "Never": it stays unlocked. The setting survives a restart.
- [ ] Settings → **Source code on GitHub**, **Sponsor on GitHub** and **Support on Ko-fi** open
      in the web browser (in the Flatpak too). **Donate with crypto** shows the addresses: the
      copy buttons copy each one; **Show QR codes** shows both.
- [ ] Settings → About shows where the data file is, matching the table in the README.
- [ ] Settings → Keyboard shortcuts: click Quick connect's keys and press Ctrl+J. Ctrl+J now
      opens Quick connect and Ctrl+K doesn't; the ⚡ button's tooltip says Ctrl+J. It survives a
      restart. **Reset** brings back Ctrl+K. Ctrl+C, a plain letter and a combination another
      action uses are refused with a reason; Escape cancels.
- [ ] Settings → Backup → **Export backup…**: the save dialog suggests
      `Reach backup <today>.reachbackup` in Documents. A wrong master password is refused and
      nothing is written; the right one saves the file (Linux: `-rw-------`).
- [ ] Change a connection, the theme and a shortcut, then **Import backup…** that file. A wrong
      password is refused. The right one shows the backup's date and counts; **Cancel** changes
      nothing. **Replace everything** brings back the connections, settings, theme and open
      folders as they were, and `vault.before-import.json` appears next to the data file.
- [ ] After importing a backup made with a different master password, Reach unlocks with the
      backup's password and no longer with the old one.
- [ ] New install (or an empty data folder): **Restore from a backup…** under **Get started**
      restores everything without asking for a new master password. **Back** returns to setup.
- [ ] A backup copied from Windows to Linux (or the other way) imports; RDP and SSH connections
      open, apart from SSH key files that aren't on the new computer.
- [ ] Choosing a file that isn't a backup says so.
- [ ] Settings → Appearance: Light and Dark switch the look at once. System follows the
      desktop. The choice survives a restart and shows on the lock screen.

## 3. Organising

- [ ] Create folders and subfolders; add RDP and SSH connections into them.
- [ ] Drag a connection onto a folder, onto another connection (joins its folder), and onto
      empty space (top level). Drag a folder into another folder.
- [ ] Connections show a monitor (RDP) or terminal (SSH) icon. Closed folders show how many
      connections they hold; open ones don't.
- [ ] Right-click → **Move to…**, **Rename…**, **Duplicate**, **Delete** all work.
- [ ] In a connection, **⋯** → **Duplicate** and **Delete** work. Pressing **⋯** again, Escape
      or clicking elsewhere closes the menu.
- [ ] Changing **Protocol** in a connection swaps the RDP and SSH fields and the default port.
- [ ] A folder can't be dragged or moved into itself or its own subfolder.
- [ ] From a connection, folder, Credentials or Settings, **Home** (bottom left) returns to the
      start screen. With unsaved edits it asks first. Home shows how many connections there are,
      or "No connections yet" before any are added, and its **Quick connect** and **New
      connection** buttons work.
- [ ] Open a few connections and quick connects: Home lists the last eight under **Recent**,
      newest first, connections with their folder and quick connects with ⚡ and "Quick connect,
      RDP/SSH". A single click only selects one; a double-click or Enter connects and moves it
      to the top (a quick connect asks for the login again). Right-click → **Remove from
      Recent** takes it off. Copies made with **Duplicate** aren't listed. The list survives a
      restart, and importing a backup brings back the backup's list.
- [ ] Right-click a quick connect → **Save as connection…**: a new connection opens with its
      host, port and (SSH `user@host`) username filled in.
- [ ] ⋯ beside **Recent** → **Clear Recent** asks first, then empties the list; the
      connections themselves stay.
- [ ] Quick connect (Ctrl+K) lists earlier addresses under the Host box and narrows them as you
      type. Arrow keys and Enter, or a click, connect with that address's protocol; a new
      address still connects as typed.
- [ ] Search (Ctrl+F) finds by name, host and folder; Enter connects to the first result.
- [ ] Saved credentials: create one, use it on two connections, change its password once,
      and both connections use the new one. **Edit** next to the credential in a connection
      opens it under Credentials.
- [ ] Right-clicking anywhere other than the sidebar shows **no** browser menu
      (Back / Reload / Inspect).

## 4. RDP in Remote Desktop Connection (Windows)

RDP opens in a tab now (section 5b). This section covers right-click → **Open with Remote
Desktop Connection**, which only Windows has. Check the first three items in a tab too.

- [ ] Connection with saved username, domain and password: opens already logged in.
- [ ] Connection with no saved password: the login box asks, then connects. Try
      username + Domain field, `CORP\user`, and `user@corp.example.com`.
- [ ] Quick connect (Ctrl+K) → RDP → host name, FQDN and IP (also `host:3390` if you
      have a non-standard port).
- [ ] **Window** mode opens at about 80% of the screen. **Full screen** mode fills the screen.
- [ ] **Window** mode on a laptop at 125% or 150% display scaling (Windows): the window
      fits on the screen with no scroll bars.
- [ ] **Fixed size** (try 1280 × 720 and a custom size): the remote desktop has exactly
      that resolution (check in the remote Settings → Display). The picture is never
      stretched; a window smaller than the size gets scroll bars.
- [ ] **Window** mode (Windows): move and resize the window, disconnect, then open the
      connection again: it opens in the same place at the same size, with no scroll bars and
      the remote desktop filling it. Maximise it, disconnect, connect again: it opens maximised
      and filled. Another connection, a quick connect, or a session after one that used
      **Fullscreen** opens as a normal window at about 80%. (Known: the remote desktop keeps
      the size it opened at when you resize the window.)
- [ ] **Fixed size** (Windows): move the window, reconnect: same place, never maximised.
      Change the fixed size: it opens like a new window again.
- [ ] Windows: leave an RDP window on a second screen, unplug that screen, reconnect: it opens
      on the remaining screen. Also on a laptop at 125% or 150% scaling: same place, no
      scroll bars.
- [ ] Switch a connection from Fixed size back to Window: it opens at the window's size again
      (Windows: Reach resets mstsc's settings in `Documents\Default.rdp` each time).
- [ ] Copy and paste text both ways between the remote desktop and your machine.
- [ ] Sign out of Windows, and Start → Disconnect: no error appears in Reach.
- [ ] A wrong password shows mstsc's own message.
- [ ] No "unknown remote connection" / publisher warning appears.
      `cmdkey /list` shows a `TERMSRV/<host>` entry while you're signed in.

## 5. SSH

- [ ] An SSH window opens centred at about 80% of the screen, the same size as an RDP window
      in **Window** mode, with no visible jump in size. Also on a laptop at 125% or 150% scaling.
- [ ] First connection to a server asks you to trust its key (type `yes`); the second
      doesn't ask again.
- [ ] Password login, saved and typed in the terminal.
- [ ] Key file set on the connection (with and without a passphrase), typed in and picked with
      **Browse…**. On Linux, also try a key kept outside `~/.ssh` (the Flatpak can only see it
      when picked with Browse…).
- [ ] No key set, but you have `~/.ssh/id_ed25519` or keys in ssh-agent: logs in without
      a password, like the `ssh` command. (Windows: the "OpenSSH Authentication Agent"
      service, if you use it.)
- [ ] A server that only accepts keys, with no key available: a clear "only accepts SSH
      keys" message, no password prompt.
- [ ] Take more than 20 seconds to answer the host-key question: still connects.
- [ ] `htop`, `vim` or `nano` draw correctly; Backspace, arrows and Ctrl+R (history search)
      work; non-English characters type correctly.
- [ ] Resize the window: the remote side follows (`htop` redraws to fit).
- [ ] Move and resize a saved connection's window, close it, open it again: same size, and on
      Windows (and Linux on X11) the same place. Maximised stays maximised. On Wayland the
      desktop chooses the place. Quick connects always open centred at 80%; so does a window
      whose screen was unplugged.
- [ ] Ctrl+Shift+C / Ctrl+Shift+V copy and paste, both ways with other apps (on Linux, in the
      Flatpak on Wayland too).
- [ ] `exit` closes the tab (and the window, if it was the last tab). Rebooting the server
      instead leaves it open with "Connection lost. Press Enter to reconnect", and Enter
      reconnects afterwards.

## 5a. Tabs (SSH and RDP)

With **Settings → Sessions → As tabs in one window** (the default):

- [ ] Open two SSH connections: the second one is a tab in the first one's window, which
      comes to the front. The window title follows the tab you pick.
- [ ] Shift+double-click (and Shift+Enter in the tree, in Recent and in search) opens a new
      window. Right-click a connection → **Open in new window** does too.
- [ ] With two session windows, click into one, then connect from the main window: the tab
      goes to the window you used last. Right-click a connection → **Open in “…”** puts it in
      the window you pick.
- [ ] Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+Page Up/Down switch tabs, also while typing in a
      shell. Ctrl+Shift+Page Up/Down move the tab. Ctrl+Shift+W, the ×, and a middle-click
      close it (Ctrl+W still deletes a word in bash). Dragging tabs reorders them.
- [ ] Right-click a tab → **Move to new window** while `htop` or `vim` is running: the
      session keeps going in the new window, the screen comes along, and `htop` redraws to the
      new size. Same with **Move to “…”** into another window. Moving the last tab out of a
      window closes that window.
- [ ] Move a tab while it's asking for a password or the host key: answer it in the new
      window and it logs in.
- [ ] Close a window with two or more tabs: it asks first; **Cancel** keeps everything open.
      A window with one tab closes without asking.
- [ ] Move, resize or maximise a session window, close it, open a session: the new window
      opens there. A second window opens a little down and right of it (not on Wayland).
- [ ] **Linux (Wayland):** a tab added to a window behind other windows: the window comes to
      the front, or at least its taskbar entry asks for attention.
- [ ] **Windows:** with sessions open, **Update and restart** on the update banner says how
      many open sessions it will end.

With **Each in its own window**:

- [ ] Every session opens in its own window, which reopens where that connection's window
      was left. Shift+double-click or right-click → **Open as a tab** adds it to the window you
      used last.

## 5b. RDP in tabs

Test on Windows and Linux, against a Windows PC (NLA on) and, if you have one, a Windows
Server.

- [ ] First connection to a computer: Reach shows **Trust …?** with the certificate's
      fingerprint. **Don't connect** stops with a message; **Trust and connect** signs in with
      the saved password. Connecting again doesn't ask.
- [ ] Change the certificate (or delete the entry in `rdp_known_hosts.json` and trust a
      different one): Reach warns that it changed before connecting.
- [ ] Wrong password, computer off, wrong port, unknown name: each gives a plain message
      and **Reconnect** / **Close tab**.
- [ ] Keyboard: typing, Shift, Ctrl+C / Ctrl+V inside the remote, arrows, Home/End, Delete,
      F1–F12 (not F11), numpad. Caps Lock on before you click in: the remote matches.
      Switching tabs while holding a key doesn't leave it stuck.
- [ ] Mouse: clicks, right-click menus, double-click, drag, wheel and touchpad scrolling. The
      pointer changes shape (text cursor, resize arrows) and hides where the remote hides it.
- [ ] Clipboard: copy text on this computer, click into the tab, paste: it arrives. Copy text
      in the remote, paste on this computer. **Windows:** files copy both ways.
- [ ] **Window** screen: resize the window or maximise it: the remote desktop follows.
      **Fixed size**: alone in a new window, the window fits the desktop (up to
      the screen); if the window is made smaller it's scaled down, never stretched.
      **Full screen**: the window opens full screen; F11 leaves and re-enters full screen.
- [ ] The first session decides the window. Open a **Fixed size** connection, then a
      **Window** one and another **Fixed size** one (a different size) into the same window:
      both later ones fill the tab exactly, with no bars, and follow the window when you
      resize it. The first one keeps its fixed size. Move the first (fixed) tab into another tab
      window: it fits that window, and stays fitted for the rest of the session, even if it's
      later moved to a window of its own.
- [ ] Display scaling above 100%: text in the remote is sharp and sized like local apps.
- [ ] Pull the network cable (or turn off Wi-Fi) for a few seconds: the tab says it's
      reconnecting and comes back.
- [ ] Move an RDP tab to another window: the desktop comes along and keeps working.
- [ ] Sign out of Windows in the tab: the tab closes. Close the tab: the remote session
      disconnects (signing in again reconnects to it).
- [ ] RDP and SSH tabs side by side in one window; Ctrl+Tab moves between them.
- [ ] Windows: right-click an RDP connection → **Open with Remote Desktop Connection**: it
      opens in mstsc as before. On Linux the item isn't there, even with FreeRDP installed.
- [ ] A tab window shows the strip even with one tab. Open a second session into it: the
      first session's desktop (fitted or fixed) doesn't change size.
- [ ] A **Full screen** RDP connection opens in its own full-screen window with no tab
      strip, even when a tab window is open. Connect something else: it goes to the tab
      window, not the full-screen one. The full-screen window isn't offered under **Move to**
      or **Open in**. A hint says how to leave; F11 or Ctrl+Alt+Enter leaves and enters full
      screen (the remote doesn't get the key). Move the pointer to the top edge: a bar drops
      down with Minimise, Leave full screen and Disconnect, and goes when you move away.
- [ ] A session opened with Shift or **Open in new window** has no tab strip. Move a tab
      into that window: the strip appears and stays. Ctrl+Shift+W still closes a lone tab.

## 6. Desktop behaviour

- [ ] Start Reach again while it's open: the existing window comes to the front; no second
      copy starts.
- [ ] Close the main window while a session window is open, then start Reach again: the main
      window comes back, still unlocked.
- [ ] F5 and Ctrl+R in the main window do nothing (they must not reload the app).
- [ ] Light and dark system themes both look right.
- [ ] A small screen or high display scaling: the window fits, and the unlock screen
      scrolls instead of being cut off.

## 7. Uninstall

- [ ] **Windows:** Settings → Apps → Corestart Reach → Uninstall.
- [ ] **Linux:** `flatpak uninstall io.github.thepoolboy.corestart-reach`
- [ ] Your data file stays in place (see the README for where), so reinstalling keeps your
      connections. On Linux, `flatpak uninstall --delete-data io.github.thepoolboy.corestart-reach` removes
      it too.

## System notes

- **Fedora GNOME / Ubuntu:** GNOME has no system tray; Reach doesn't use one.
- **Any Linux:** if the window doesn't open or is blank, run
  `flatpak run io.github.thepoolboy.corestart-reach` from a terminal and send the output.
- **NVIDIA:** the Wayland crash fix is built in. Flatpak also needs its NVIDIA driver
  add-on to match your driver; `flatpak update` installs it.
