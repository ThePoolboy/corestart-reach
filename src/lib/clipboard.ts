// Copy and paste text. In the Flatpak on Wayland the clipboard plugin can't reach
// the clipboard (the sandbox has no X11, and the compositor keeps clipboard
// managers' access to itself), so Linux uses the webview's own clipboard. Reading
// needs the window built with clipboard access (SSH windows are). Windows keeps
// the plugin.
import { readText, writeText } from '@tauri-apps/plugin-clipboard-manager';

const linux = !navigator.userAgent.includes('Windows');

/** Put text on the clipboard. Call it from a click or key press. */
export function copyText(text: string): Promise<void> {
  return linux ? navigator.clipboard.writeText(text) : writeText(text);
}

/** The clipboard's text. Call it from a key press. */
export function pasteText(): Promise<string> {
  return linux ? navigator.clipboard.readText() : readText();
}
