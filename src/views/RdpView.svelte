<script lang="ts" module>
  // PC (set 1) scancodes by KeyboardEvent.code; 0xE0xx are extended keys.
  // Keys go by position, so the remote keyboard layout decides the character.
  const SCANCODES: Record<string, number> = {
    Escape: 0x01, Digit1: 0x02, Digit2: 0x03, Digit3: 0x04, Digit4: 0x05, Digit5: 0x06,
    Digit6: 0x07, Digit7: 0x08, Digit8: 0x09, Digit9: 0x0a, Digit0: 0x0b, Minus: 0x0c,
    Equal: 0x0d, Backspace: 0x0e, Tab: 0x0f, KeyQ: 0x10, KeyW: 0x11, KeyE: 0x12, KeyR: 0x13,
    KeyT: 0x14, KeyY: 0x15, KeyU: 0x16, KeyI: 0x17, KeyO: 0x18, KeyP: 0x19, BracketLeft: 0x1a,
    BracketRight: 0x1b, Enter: 0x1c, ControlLeft: 0x1d, KeyA: 0x1e, KeyS: 0x1f, KeyD: 0x20,
    KeyF: 0x21, KeyG: 0x22, KeyH: 0x23, KeyJ: 0x24, KeyK: 0x25, KeyL: 0x26, Semicolon: 0x27,
    Quote: 0x28, Backquote: 0x29, ShiftLeft: 0x2a, Backslash: 0x2b, KeyZ: 0x2c, KeyX: 0x2d,
    KeyC: 0x2e, KeyV: 0x2f, KeyB: 0x30, KeyN: 0x31, KeyM: 0x32, Comma: 0x33, Period: 0x34,
    Slash: 0x35, ShiftRight: 0x36, NumpadMultiply: 0x37, AltLeft: 0x38, Space: 0x39,
    CapsLock: 0x3a, F1: 0x3b, F2: 0x3c, F3: 0x3d, F4: 0x3e, F5: 0x3f, F6: 0x40, F7: 0x41,
    F8: 0x42, F9: 0x43, F10: 0x44, NumLock: 0x45, ScrollLock: 0x46, Numpad7: 0x47,
    Numpad8: 0x48, Numpad9: 0x49, NumpadSubtract: 0x4a, Numpad4: 0x4b, Numpad5: 0x4c,
    Numpad6: 0x4d, NumpadAdd: 0x4e, Numpad1: 0x4f, Numpad2: 0x50, Numpad3: 0x51,
    Numpad0: 0x52, NumpadDecimal: 0x53, IntlBackslash: 0x56, F11: 0x57, F12: 0x58,
    IntlRo: 0x73, IntlYen: 0x7d,
    NumpadEnter: 0xe01c, ControlRight: 0xe01d, NumpadDivide: 0xe035, PrintScreen: 0xe037,
    AltRight: 0xe038, Home: 0xe047, ArrowUp: 0xe048, PageUp: 0xe049, ArrowLeft: 0xe04b,
    ArrowRight: 0xe04d, End: 0xe04f, ArrowDown: 0xe050, PageDown: 0xe051, Insert: 0xe052,
    Delete: 0xe053, MetaLeft: 0xe05b, MetaRight: 0xe05c, ContextMenu: 0xe05d,
  };
</script>

<script lang="ts">
  import { Channel } from '@tauri-apps/api/core';
  import { LogicalSize } from '@tauri-apps/api/dpi';
  import { currentMonitor } from '@tauri-apps/api/window';
  import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
  import { onMount } from 'svelte';
  import { api, errorText, type RdpEvent, type RdpInput, type RdpScreen } from '../lib/api';
  import { copyText, pasteText } from '../lib/clipboard';
  import type { Mode } from './SshTerminal.svelte';

  // One RDP session, drawn in a tab with IronRDP. Rust sends the changed parts
  // of the desktop (see rdp_tab.rs for the format); this draws them on a canvas
  // and sends keyboard and mouse back.
  let {
    session,
    mode = $bindable('connecting'),
    active = false,
    alone = false,
    onexit,
  }: {
    session: string;
    mode?: Mode;
    /** The tab is the one showing. */
    active?: boolean;
    /** The only tab in its window. */
    alone?: boolean;
    /** The session ended normally (signed out): the tab should close. */
    onexit: () => void;
  } = $props();

  // Windows uses IronRDP's own clipboard; Linux goes through the webview.
  const linux = !navigator.userAgent.includes('Windows');

  let pane: HTMLDivElement;
  let canvas: HTMLCanvasElement;
  let ctx: CanvasRenderingContext2D | null = null;
  let screen: RdpScreen = 'window';
  let status = $state('Connecting…');
  let failed = $state<string | null>(null);
  let reconnecting = $state<string | null>(null);
  let certificate = $state<{ host: string; fingerprint: string; changed: boolean } | null>(null);
  let cursor = $state('default');
  let pointerVisible = true;
  let pointerPicture = 'default';
  /** Desktop size in pixels, and the tab's size in CSS pixels. */
  let desktop = $state({ width: 0, height: 0 });
  let room = $state({ width: 0, height: 0 });
  let fixed = $state(false);
  const dpr = () => window.devicePixelRatio || 1;

  /** On screen: a fitted desktop at its own size. A fixed one at its own size too,
   *  centred, when the tab has room; scaled down to fit when it hasn't. Never
   *  stretched, which would blur it. */
  const shown = $derived.by(() => {
    if (!desktop.width) return { width: 0, height: 0, left: 0, top: 0 };
    if (!fixed) return { width: desktop.width / dpr(), height: desktop.height / dpr(), left: 0, top: 0 };
    const k = Math.min(1 / dpr(), room.width / desktop.width, room.height / desktop.height);
    const width = Math.round(desktop.width * k);
    const height = Math.round(desktop.height * k);
    return {
      width,
      height,
      left: Math.max(0, Math.floor((room.width - width) / 2)),
      top: Math.max(0, Math.floor((room.height - height) / 2)),
    };
  });

  /** A fixed-size desktop alone in its window: make the window fit it, up to the
   *  screen's free area, as when RDP had a window of its own. Once per session. */
  let fittedWindow = false;
  async function fitWindow() {
    if (fittedWindow || !fixed || !alone) return;
    fittedWindow = true;
    const win = getCurrentWebviewWindow();
    try {
      if ((await win.isMaximized()) || (await win.isFullscreen())) return;
      const monitor = await currentMonitor();
      const k = monitor?.scaleFactor ?? dpr();
      // The window's size beyond this tab's (the tab strip).
      const extraW = window.innerWidth - room.width;
      const extraH = window.innerHeight - room.height;
      let width = desktop.width / k + extraW;
      let height = desktop.height / k + extraH;
      if (monitor) {
        // Leave room for the title bar and window frame.
        width = Math.min(width, monitor.workArea.size.width / k - 16);
        height = Math.min(height, monitor.workArea.size.height / k - 48);
      }
      await win.setSize(new LogicalSize(Math.round(width), Math.round(height)));
    } catch {
      // Keep the window as it is.
    }
  }

  function draw(buffer: ArrayBuffer) {
    const view = new DataView(buffer);
    const kind = view.getUint8(0);
    const n = (i: number) => view.getUint16(4 + i * 2, true);
    if (kind === 0) {
      const [dw, dh, x, y, w, h] = [n(0), n(1), n(2), n(3), n(4), n(5)];
      if (canvas.width !== dw || canvas.height !== dh) {
        canvas.width = dw;
        canvas.height = dh;
        desktop = { width: dw, height: dh };
        // The desktop's size is known from its first picture.
        if (fixed) fitWindow();
      }
      ctx ??= canvas.getContext('2d', { alpha: false });
      ctx?.putImageData(new ImageData(new Uint8ClampedArray(buffer, 16, w * h * 4), w, h), x, y);
    } else if (kind === 1) {
      const [w, h, hx, hy] = [n(0), n(1), n(2), n(3)];
      if (!w || !h) {
        pointerPicture = 'default';
      } else {
        const c = document.createElement('canvas');
        c.width = w;
        c.height = h;
        c.getContext('2d')?.putImageData(new ImageData(new Uint8ClampedArray(buffer, 16, w * h * 4), w, h), 0, 0);
        pointerPicture = `url(${c.toDataURL()}) ${hx} ${hy}, default`;
      }
      cursor = pointerVisible ? pointerPicture : 'none';
    }
  }

  function event(e: RdpEvent) {
    switch (e.type) {
      case 'status':
        status = e.message;
        break;
      case 'connected':
        mode = 'shell';
        status = '';
        failed = null;
        reconnecting = null;
        certificate = null;
        if (active) offerClipboard();
        break;
      case 'reconnecting':
        mode = 'connecting';
        reconnecting = e.message;
        break;
      case 'pointer':
        pointerVisible = e.visible;
        cursor = e.visible ? pointerPicture : 'none';
        break;
      case 'certificate':
        certificate = { host: e.host, fingerprint: e.fingerprint, changed: e.changed };
        break;
      case 'clipboard':
        copyText(e.text).catch(() => {});
        break;
      case 'closed':
        mode = 'closed';
        onexit();
        break;
      case 'failed':
        mode = 'closed';
        certificate = null;
        reconnecting = null;
        failed = e.message;
        break;
    }
  }

  function trust(accept: boolean) {
    certificate = null;
    if (accept) status = 'Signing in…';
    api.rdpTabTrust(session, accept).catch(() => {});
  }

  function channels() {
    const frames = new Channel<ArrayBuffer | number[]>();
    frames.onmessage = (data) => draw(data instanceof ArrayBuffer ? data : new Uint8Array(data).buffer);
    const events = new Channel<RdpEvent>();
    events.onmessage = event;
    return { frames, events };
  }

  /** The desktop size that fills the tab, in pixels. */
  function size() {
    return {
      width: Math.round(pane.clientWidth * dpr()),
      height: Math.round(pane.clientHeight * dpr()),
      scale: Math.round(dpr() * 100),
    };
  }

  async function start() {
    failed = null;
    mode = 'connecting';
    status = 'Connecting…';
    const { frames, events } = channels();
    const { width, height, scale } = size();
    try {
      await api.rdpTabStart(session, width, height, scale, frames, events);
    } catch (e) {
      failed = errorText(e);
      mode = 'closed';
    }
  }

  /** Take the session over (a moved tab), or start it if it's new. The first
   *  session in a window decides its size; one that joins a window with other
   *  tabs fits the window, even if its connection has a fixed size. */
  async function attach(joined: boolean) {
    try {
      screen = await api.rdpTabScreen(session);
      if (screen === 'fixed' && joined) {
        await api.rdpTabFit(session);
        screen = 'window';
      }
      fixed = screen === 'fixed';
      const { frames, events } = channels();
      if (await api.rdpTabAttach(session, frames, events)) {
        // Moved here: fit this window if it has to.
        resized();
        return;
      }
      if (screen === 'fullscreen') {
        // Full screen first, so the desktop is made the size of the screen.
        await getCurrentWebviewWindow().setFullscreen(true);
        await new Promise((r) => setTimeout(r, 300));
      }
      await start();
    } catch (e) {
      failed = errorText(e);
      mode = 'closed';
    }
  }

  // ---- clipboard (Linux): offer this computer's text to the remote ----
  let offering = false;
  async function offerClipboard() {
    if (!linux || mode !== 'shell' || offering) return;
    offering = true;
    try {
      const text = await pasteText();
      if (text) await api.rdpTabClipboard(session, text);
    } catch {
      // Nothing to offer, or the clipboard can't be read right now.
    } finally {
      offering = false;
    }
  }

  // ---- input ----
  let queue: RdpInput[] = [];
  let move: RdpInput | null = null;
  let frame = 0;
  /** Set the remote's lock keys with the next key press after getting focus. */
  let syncLocks = true;

  function send(input: RdpInput) {
    if (move) queue.push(move);
    move = null;
    queue.push(input);
    flush();
  }

  function flush() {
    if (move) queue.push(move);
    move = null;
    if (!queue.length) return;
    const input = queue;
    queue = [];
    api.rdpTabInput(session, input).catch(() => {});
  }

  /** Mouse position in desktop pixels. */
  function at(e: MouseEvent) {
    const r = canvas.getBoundingClientRect();
    const x = Math.round(((e.clientX - r.left) * canvas.width) / r.width);
    const y = Math.round(((e.clientY - r.top) * canvas.height) / r.height);
    return {
      x: Math.max(0, Math.min(canvas.width - 1, x)),
      y: Math.max(0, Math.min(canvas.height - 1, y)),
    };
  }

  function pointerMove(e: PointerEvent) {
    if (mode !== 'shell') return;
    move = { type: 'move', ...at(e) };
    if (!frame) {
      frame = requestAnimationFrame(() => {
        frame = 0;
        flush();
      });
    }
  }

  function button(e: PointerEvent, down: boolean) {
    if (mode !== 'shell') return;
    e.preventDefault();
    if (down) {
      canvas.focus();
      canvas.setPointerCapture(e.pointerId);
    }
    move = { type: 'move', ...at(e) };
    send({ type: 'button', button: e.button, down });
  }

  const wheelRest = { x: 0, y: 0 };
  function wheel(e: WheelEvent) {
    if (mode !== 'shell') return;
    e.preventDefault();
    // Windows counts 120 per notch. Touchpads send many small steps: add them up.
    const k = e.deltaMode === 1 ? 40 : e.deltaMode === 2 ? 800 : 1;
    wheelRest.y -= e.deltaY * k;
    wheelRest.x += e.deltaX * k;
    for (const vertical of [true, false]) {
      const rest = vertical ? wheelRest.y : wheelRest.x;
      if (Math.abs(rest) < 30) continue;
      const amount = Math.max(-240, Math.min(240, Math.round(rest)));
      send({ type: 'wheel', vertical, amount });
      if (vertical) wheelRest.y = 0;
      else wheelRest.x = 0;
    }
  }

  function key(e: KeyboardEvent, down: boolean) {
    if (mode !== 'shell') return;
    const code = SCANCODES[e.code];
    if (code === undefined) return;
    e.preventDefault();
    if (down && syncLocks && !['CapsLock', 'NumLock', 'ScrollLock'].includes(e.code)) {
      syncLocks = false;
      send({
        type: 'locks',
        caps: e.getModifierState('CapsLock'),
        num: e.getModifierState('NumLock'),
        scroll: e.getModifierState('ScrollLock'),
      });
    }
    send({ type: 'key', code, down });
  }

  function focused() {
    syncLocks = true;
    offerClipboard();
  }

  function blur() {
    send({ type: 'releaseAll' });
  }

  // ---- size: ask Windows for a desktop that fits the tab ----
  let resizeTimer = 0;
  function resized() {
    room = { width: pane.clientWidth, height: pane.clientHeight };
    if (fixed) return;
    clearTimeout(resizeTimer);
    resizeTimer = window.setTimeout(() => {
      // Still signing in: try again once it's done.
      if (mode === 'connecting') return resized();
      if (mode !== 'shell') return;
      const { width, height, scale } = size();
      if (Math.abs(width - canvas.width) < 4 && Math.abs(height - canvas.height) < 4) return;
      api.rdpTabResize(session, width, height, scale).catch(() => {});
    }, 400);
  }

  /** Nothing to hand over: Rust keeps the desktop for the tab that takes it. */
  export function handoff(): unknown {
    return {};
  }

  /** Moving the tab failed: take the session back. */
  export function reattach() {
    attach(false);
  }

  export function focus() {
    canvas?.focus();
  }

  onMount(() => {
    // Read now: other tabs may join while this one starts.
    attach(!alone);
    const observer = new ResizeObserver(resized);
    observer.observe(pane);
    // Coming back to the window from another app: offer what was copied there.
    const windowFocus = () => active && offerClipboard();
    window.addEventListener('focus', windowFocus);
    return () => {
      observer.disconnect();
      window.removeEventListener('focus', windowFocus);
      clearTimeout(resizeTimer);
      if (frame) cancelAnimationFrame(frame);
    };
  });
</script>

<div class="pane" bind:this={pane}>
  <canvas
    bind:this={canvas}
    tabindex="0"
    style:cursor
    style:width="{shown.width}px"
    style:height="{shown.height}px"
    style:left="{shown.left}px"
    style:top="{shown.top}px"
    onpointermove={pointerMove}
    onpointerdown={(e) => button(e, true)}
    onpointerup={(e) => button(e, false)}
    onwheel={wheel}
    onkeydown={(e) => key(e, true)}
    onkeyup={(e) => key(e, false)}
    onfocus={focused}
    onblur={blur}
    oncontextmenu={(e) => e.preventDefault()}
  ></canvas>

  {#if certificate}
    <div class="overlay solid">
      <div class="card">
        {#if certificate.changed}
          <h2 class="warn">The certificate of {certificate.host} has changed</h2>
          <p>
            This can mean someone is intercepting the connection. It's also normal after Windows was reinstalled or its
            certificate renewed. Connect only if you expected this.
          </p>
        {:else}
          <h2>Trust {certificate.host}?</h2>
          <p>Its certificate isn't from an authority this computer knows, which is usual for Remote Desktop.</p>
        {/if}
        <p class="label">SHA-256 fingerprint</p>
        <!-- Breaks only between pairs. -->
        <code>{certificate.fingerprint.replaceAll(':', ':\u200b')}</code>
        <div class="actions">
          <button class="btn" onclick={() => trust(false)}>Don't connect</button>
          <button class="btn primary" onclick={() => trust(true)}>Trust and connect</button>
        </div>
      </div>
    </div>
  {:else if failed}
    <div class="overlay solid">
      <p class="error">{failed}</p>
      <div class="actions">
        <button class="btn primary" onclick={start}>Reconnect</button>
        <button class="btn" onclick={onexit}>Close tab</button>
      </div>
    </div>
  {:else if reconnecting}
    <div class="overlay dim"><p>{reconnecting}</p></div>
  {:else if mode !== 'shell'}
    <div class="overlay solid"><p>{status}</p></div>
  {/if}
</div>

<style>
  .pane {
    position: absolute;
    inset: 0;
    overflow: hidden;
    background: #0c0c0d;
  }
  canvas {
    position: absolute;
    display: block;
    outline: none;
  }
  .overlay {
    position: absolute;
    inset: 0;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 14px;
    padding: 24px;
    color: #a2a6ad;
    font-size: 14px;
    text-align: center;
  }
  .overlay.solid {
    background: #0c0c0d;
  }
  .overlay.dim {
    background: rgba(12, 12, 13, 0.7);
    color: #e4e4e4;
  }
  .card {
    max-width: 520px;
    display: grid;
    gap: 10px;
    justify-items: center;
  }
  h2 {
    margin: 0;
    color: #e4e4e4;
    font-size: 17px;
    font-weight: 600;
  }
  h2.warn {
    color: #ef9a9a;
  }
  p {
    margin: 0;
    line-height: 1.5;
  }
  .label {
    margin-top: 6px;
    font-size: 12px;
  }
  code {
    max-width: 100%;
    font-family: var(--mono, monospace);
    font-size: 12px;
    color: #e4e4e4;
  }
  .error {
    max-width: 560px;
    color: #ef9a9a;
    white-space: pre-wrap;
  }
  .actions {
    display: flex;
    gap: 8px;
    margin-top: 8px;
  }
</style>
