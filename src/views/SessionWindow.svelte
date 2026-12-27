<script lang="ts">
  import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
  import { onMount, tick } from 'svelte';
  import { api, windowName, type OpenIn, type Tab } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import { toastError } from '../lib/toast.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import ContextMenu, { type MenuItem } from './ContextMenu.svelte';
  import RdpView from './RdpView.svelte';
  import SshTerminal, { type Mode } from './SshTerminal.svelte';
  import Toasts from './Toasts.svelte';

  // A session window: SSH and RDP sessions in tabs. New sessions join the
  // session window used last (Settings can give each its own window instead).
  // Tabs can be dragged into another order and moved to other windows; their
  // sessions keep running. Closing the window ends its sessions, after asking if
  // there are several.
  const win = getCurrentWebviewWindow();

  type OpenTab = Tab & { mode: Mode };
  let tabs = $state<OpenTab[]>([]);
  let active = $state<string | null>(null);
  const terminals: Record<string, SshTerminal | RdpView> = {};

  // A window opened on its own has no tab strip until a second tab joins; then
  // the strip stays, so the session doesn't change size again. Tab windows
  // always show it.
  const solo = new URLSearchParams(location.search).get('solo') === '1';
  let stripShown = $state(false);
  const showStrip = $derived(!solo || tabs.length > 1 || stripShown);
  $effect(() => {
    if (tabs.length > 1) stripShown = true;
  });

  let ctx = $state<{ x: number; y: number; items: MenuItem[]; for: string } | null>(null);
  let confirmClose = $state(false);

  const activeTab = $derived(tabs.find((t) => t.session === active));

  // The window's title follows the tab you're looking at.
  $effect(() => {
    if (activeTab) win.setTitle(`${activeTab.title} — ${activeTab.kind === 'rdp' ? 'RDP' : 'SSH'}`).catch(() => {});
  });

  function add(tab: Tab, show: boolean) {
    if (!tabs.some((t) => t.session === tab.session)) tabs.push({ ...tab, mode: 'connecting' });
    if (show || !active) select(tab.session);
  }

  async function select(session: string) {
    active = session;
    await tick();
    terminals[session]?.focus();
  }

  /** Take a tab off this window (closed or moved away). The window closes with its last tab. */
  function drop(session: string) {
    const i = tabs.findIndex((t) => t.session === session);
    if (i < 0) return;
    tabs.splice(i, 1);
    delete terminals[session];
    if (!tabs.length) {
      win.destroy().catch(() => {});
    } else if (active === session) {
      select(tabs[Math.min(i, tabs.length - 1)].session);
    }
  }

  function closeTab(session: string) {
    api.tabClose(session).catch(() => {});
    drop(session);
  }

  function closeOthers(session: string) {
    for (const t of tabs.filter((t) => t.session !== session)) closeTab(t.session);
  }

  async function move(session: string, to: OpenIn) {
    const terminal = terminals[session];
    if (!terminal) return;
    try {
      await api.tabMove(session, to, terminal.handoff());
      drop(session);
    } catch (e) {
      toastError(e);
      terminal.reattach();
    }
  }

  async function toggleFullscreen() {
    await win.setFullscreen(!(await win.isFullscreen())).catch(toastError);
  }

  // ---- full screen: there's no window frame, so say how to leave, and drop a
  // bar down from the top edge of the screen with the ways out ----
  let fullscreen = $state(false);
  let fullscreenHint = $state(false);
  let bar = $state(false);
  let hintTimer = 0;
  let barTimer = 0;

  async function checkFullscreen() {
    const now = await win.isFullscreen().catch(() => false);
    if (now === fullscreen) return;
    fullscreen = now;
    bar = false;
    clearTimeout(hintTimer);
    fullscreenHint = now;
    if (now) hintTimer = window.setTimeout(() => (fullscreenHint = false), 4000);
  }

  /** The pointer at the very top of the screen shows the bar; away from it, the
   *  bar goes after a moment. Only watched, so the session still gets the pointer. */
  function pointerMove(e: PointerEvent) {
    if (!fullscreen) return;
    if (e.clientY <= 2) {
      clearTimeout(barTimer);
      bar = true;
    } else if (bar && e.clientY > 64) {
      clearTimeout(barTimer);
      barTimer = window.setTimeout(() => (bar = false), 600);
    }
  }

  async function leaveFullscreen() {
    bar = false;
    await win.setFullscreen(false).catch(toastError);
    if (active) terminals[active]?.focus();
  }

  function minimize() {
    bar = false;
    win.minimize().catch(toastError);
  }

  function step(by: number) {
    const i = tabs.findIndex((t) => t.session === active);
    if (i < 0 || tabs.length < 2) return;
    select(tabs[(i + by + tabs.length) % tabs.length].session);
  }

  /** Move the open tab left or right in the strip. */
  function shift(by: number) {
    const i = tabs.findIndex((t) => t.session === active);
    const j = i + by;
    if (i < 0 || j < 0 || j >= tabs.length) return;
    const [tab] = tabs.splice(i, 1);
    tabs.splice(j, 0, tab);
    saveOrder();
  }

  function saveOrder() {
    api.tabReorder(tabs.map((t) => t.session)).catch(() => {});
  }

  // Tab keys work everywhere in the window, so they're caught before the session
  // sees them. Ctrl+Tab and Ctrl+Page Up/Down switch tabs, with Shift+Page Up/Down
  // they move the tab, and Ctrl+Shift+W closes it (Ctrl+W is the shell's). F11
  // turns full screen on and off.
  function key(e: KeyboardEvent) {
    if (fullscreenKey(e)) {
      e.preventDefault();
      e.stopPropagation();
      toggleFullscreen();
      return;
    }
    if (!e.ctrlKey || e.altKey || e.metaKey || confirmClose) return;
    let run: (() => void) | null = null;
    if (e.key === 'Tab') run = () => step(e.shiftKey ? -1 : 1);
    else if (e.key === 'PageDown') run = () => (e.shiftKey ? shift(1) : step(1));
    else if (e.key === 'PageUp') run = () => (e.shiftKey ? shift(-1) : step(-1));
    else if (e.shiftKey && e.key.toLowerCase() === 'w') run = () => active && closeTab(active);
    if (!run) return;
    e.preventDefault();
    e.stopPropagation();
    run();
  }

  /** F11, or Ctrl+Alt+Enter as in Remote Desktop Connection. */
  function fullscreenKey(e: KeyboardEvent) {
    const plain = !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey;
    return (e.key === 'F11' && plain) || (e.key === 'Enter' && e.ctrlKey && e.altKey && !e.shiftKey && !e.metaKey);
  }

  /** Its key-up mustn't reach the session either. */
  function keyUp(e: KeyboardEvent) {
    if (e.key === 'F11' || (e.key === 'Enter' && e.ctrlKey && e.altKey)) {
      e.preventDefault();
      e.stopPropagation();
    }
  }

  async function tabMenu(e: MouseEvent, tab: OpenTab) {
    e.preventDefault();
    const x = e.clientX;
    const y = e.clientY;
    const others = (await api.tabWindows().catch(() => [])).filter((w) => w.label !== win.label);
    const items: MenuItem[] = [];
    if (tabs.length > 1) {
      items.push({ label: 'Move to new window', icon: 'window', action: () => move(tab.session, { kind: 'newWindow' }) });
    }
    for (const w of others.slice(0, 5)) {
      items.push({ label: `Move to “${windowName(w)}”`, action: () => move(tab.session, { kind: 'window', label: w.label }) });
    }
    if (items.length) items.push('separator');
    if (tabs.length > 1) items.push({ label: 'Close other tabs', action: () => closeOthers(tab.session) });
    items.push({ label: 'Close tab', icon: 'x', action: () => closeTab(tab.session) });
    ctx = { x, y, items, for: tab.session };
  }

  // ---- dragging tabs into another order ----
  let dragging = $state<string | null>(null);

  function dragOver(e: DragEvent, over: string) {
    if (!dragging || dragging === over) return;
    e.preventDefault();
    const from = tabs.findIndex((t) => t.session === dragging);
    const to = tabs.findIndex((t) => t.session === over);
    const [tab] = tabs.splice(from, 1);
    tabs.splice(to, 0, tab);
  }

  function dragEnd() {
    if (dragging) saveOrder();
    dragging = null;
  }

  onMount(() => {
    // Listen before asking for the tabs, so none added in between is missed.
    const unlisten = Promise.all([
      win.listen<Tab>('tab-added', (e) => add(e.payload, true)),
      win.onResized(() => checkFullscreen()),
      win.onCloseRequested((e) => {
        if (tabs.length > 1) {
          e.preventDefault();
          confirmClose = true;
        }
      }),
    ]);
    unlisten.then(() => api.tabsList()).then((list) => list.forEach((t) => add(t, false)), toastError);
    checkFullscreen();
    return () => {
      clearTimeout(hintTimer);
      clearTimeout(barTimer);
      unlisten.then((fns) => fns.forEach((f) => f()));
    };
  });
</script>

<svelte:window onkeydowncapture={key} onkeyupcapture={keyUp} onpointermovecapture={pointerMove} />

<div class="window">
  {#if showStrip}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="strip" role="tablist" tabindex="-1" ondragover={(e) => dragging && e.preventDefault()}>
      {#each tabs as tab (tab.session)}
        <div
          class="tab"
          class:on={tab.session === active}
          class:menu-on={ctx?.for === tab.session}
          class:dragging={dragging === tab.session}
          role="tab"
          tabindex="0"
          aria-selected={tab.session === active}
          title={tab.title}
          draggable="true"
          onclick={() => select(tab.session)}
          onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && select(tab.session)}
          onauxclick={(e) => e.button === 1 && closeTab(tab.session)}
          oncontextmenu={(e) => tabMenu(e, tab)}
          ondragstart={(e) => {
            dragging = tab.session;
            e.dataTransfer?.setData('text/plain', tab.title);
          }}
          ondragover={(e) => dragOver(e, tab.session)}
          ondragend={dragEnd}
          ondrop={(e) => e.preventDefault()}
        >
          <span class="dot {tab.mode}"></span>
          <span class="title">{tab.title}</span>
          <button
            class="close"
            title="Close tab (Ctrl+Shift+W)"
            aria-label="Close {tab.title}"
            onclick={(e) => {
              e.stopPropagation();
              closeTab(tab.session);
            }}
          >
            <Icon name="x" size={12} />
          </button>
        </div>
      {/each}
    </div>
  {/if}

  <div class="stack">
    {#each tabs as tab (tab.session)}
      <div class="pane" class:hidden={tab.session !== active}>
        {#if tab.kind === 'rdp'}
          <RdpView
            session={tab.session}
            active={tab.session === active}
            alone={tabs.length === 1}
            bind:this={terminals[tab.session]}
            bind:mode={tab.mode}
            onexit={() => closeTab(tab.session)}
          />
        {:else}
          <SshTerminal
            session={tab.session}
            bind:this={terminals[tab.session]}
            bind:mode={tab.mode}
            onexit={() => closeTab(tab.session)}
          />
        {/if}
      </div>
    {/each}
  </div>
</div>

{#if fullscreen && (bar || fullscreenHint)}
  <div class="fs-bar" class:hint={!bar} role="toolbar" aria-label="Full screen">
    {#if bar}
      <span class="fs-title">{activeTab?.title ?? ''}</span>
      <button class="fs-btn" title="Minimise" aria-label="Minimise" onclick={minimize}>
        <Icon name="minimize" size={14} />
      </button>
      <button class="fs-btn" title="Leave full screen (F11)" aria-label="Leave full screen" onclick={leaveFullscreen}>
        <Icon name="shrink" size={14} />
      </button>
      <button
        class="fs-btn"
        title={tabs.length > 1 ? 'Close window' : 'Disconnect'}
        aria-label={tabs.length > 1 ? 'Close window' : 'Disconnect'}
        onclick={() => {
          bar = false;
          win.close().catch(toastError);
        }}
      >
        <Icon name="x" size={14} />
      </button>
    {:else}
      <span>Press F11 to leave full screen, or move the pointer to the top of the screen</span>
    {/if}
  </div>
{/if}

{#if ctx}
  <ContextMenu x={ctx.x} y={ctx.y} items={ctx.items} onclose={() => (ctx = null)} />
{/if}

{#if confirmClose}
  <ConfirmDialog
    title="Close {tabs.length} tabs?"
    message="Closing this window ends all {tabs.length} sessions in it."
    confirmLabel="Close window"
    cancelFirst
    onconfirm={() => {
      confirmClose = false;
      win.destroy().catch(toastError);
    }}
    oncancel={() => {
      confirmClose = false;
      if (active) terminals[active]?.focus();
    }}
  />
{/if}

<Toasts />

<style>
  .window {
    height: 100%;
    display: flex;
    flex-direction: column;
    background: #141415;
  }
  .strip {
    display: flex;
    align-items: stretch;
    gap: 2px;
    height: 34px;
    padding: 4px 6px 0;
    overflow-x: auto;
    scrollbar-width: none;
    border-bottom: 1px solid #2a2a2d;
    background: #1b1b1c;
  }
  .tab {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 0 1 200px;
    min-width: 90px;
    padding: 0 6px 0 12px;
    border: 1px solid transparent;
    border-bottom: 0;
    border-radius: 6px 6px 0 0;
    color: #a2a6ad;
    font-size: 13px;
    cursor: default;
    user-select: none;
    outline: none;
  }
  .tab:hover,
  .tab.menu-on {
    background: #232325;
    color: #e4e4e4;
  }
  .tab.on {
    margin-bottom: -1px;
    border-color: #2a2a2d;
    background: #141415;
    color: #e4e4e4;
  }
  .tab:focus-visible {
    box-shadow: inset 0 0 0 1px #23a0f3;
  }
  .tab.dragging {
    opacity: 0.5;
  }
  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .close {
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    padding: 0;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: inherit;
    opacity: 0;
    cursor: pointer;
  }
  .tab:hover .close,
  .tab.on .close,
  .close:focus-visible {
    opacity: 1;
  }
  .close:hover {
    background: #34343a;
  }
  .dot {
    flex: none;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: #c69026;
  }
  .dot.shell {
    background: #4caf7d;
  }
  .dot.closed {
    background: #ef5350;
  }
  .fs-bar {
    position: fixed;
    top: 0;
    left: 50%;
    z-index: 50;
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: 4px;
    max-width: calc(100vw - 32px);
    padding: 4px 6px 4px 14px;
    border: 1px solid #34343a;
    border-top: 0;
    border-radius: 0 0 8px 8px;
    background: rgba(27, 27, 28, 0.96);
    color: #e4e4e4;
    font-size: 13px;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.4);
  }
  .fs-bar.hint {
    padding: 8px 16px;
    color: #c8cbd0;
    pointer-events: none;
  }
  .fs-title {
    min-width: 0;
    margin-right: 8px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .fs-btn {
    display: grid;
    place-items: center;
    width: 28px;
    height: 26px;
    padding: 0;
    border: 0;
    border-radius: 5px;
    background: transparent;
    color: inherit;
    cursor: pointer;
  }
  .fs-btn:hover {
    background: #34343a;
  }
  .stack {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .pane {
    position: absolute;
    inset: 0;
  }
  /* Hidden, not removed: the terminal keeps its size and contents. */
  .pane.hidden {
    visibility: hidden;
  }
</style>
