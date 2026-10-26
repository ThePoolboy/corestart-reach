<script lang="ts">
  import { untrack } from 'svelte';
  import type { Protocol, QuickConnect } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import Modal from './Modal.svelte';

  // Connect to a host without saving it as a connection. RDP then asks for a
  // login in the "Log in" dialog; SSH asks inside its terminal window.
  let {
    initial = '',
    history = [],
    onsubmit,
    oncancel,
  }: {
    initial?: string;
    /** Earlier quick connects, newest first, offered as you type. */
    history?: QuickConnect[];
    onsubmit: (protocol: Protocol, address: string) => void;
    oncancel: () => void;
  } = $props();

  const PROTOCOL_KEY = 'reach.quickProtocol';

  function lastProtocol(): Protocol {
    try {
      return localStorage.getItem(PROTOCOL_KEY) === 'ssh' ? 'ssh' : 'rdp';
    } catch {
      return 'rdp';
    }
  }

  let protocol = $state<Protocol>(lastProtocol());
  let address = $state(untrack(() => initial));

  /** Earlier addresses containing what's typed, either protocol. */
  const suggestions = $derived.by(() => {
    const typed = address.trim().toLowerCase();
    return history.filter((q) => q.address.toLowerCase().includes(typed)).slice(0, 5);
  });
  /** The suggestion picked with the arrow keys; -1 for none. */
  let active = $state(-1);

  function connect(p: Protocol, a: string) {
    try {
      localStorage.setItem(PROTOCOL_KEY, p);
    } catch {
      // only a convenience
    }
    onsubmit(p, a);
  }

  function submit(e: SubmitEvent) {
    e.preventDefault();
    const picked = suggestions[active];
    if (picked) connect(picked.protocol, picked.address);
    else if (address.trim()) connect(protocol, address.trim());
  }

  function arrows(e: KeyboardEvent) {
    if (!suggestions.length || (e.key !== 'ArrowDown' && e.key !== 'ArrowUp')) return;
    e.preventDefault();
    const step = e.key === 'ArrowDown' ? 1 : -1;
    // Past either end goes back to what you typed.
    active = ((active + 1 + step + suggestions.length + 1) % (suggestions.length + 1)) - 1;
  }

  function focus(node: HTMLInputElement) {
    node.focus();
    node.select();
  }
</script>

<Modal title="Quick connect" {oncancel}>
  <form onsubmit={submit} class="form">
    <div class="segmented">
      <button type="button" class:on={protocol === 'rdp'} onclick={() => (protocol = 'rdp')}>RDP</button>
      <button type="button" class:on={protocol === 'ssh'} onclick={() => (protocol = 'ssh')}>SSH</button>
    </div>
    <label class="field">
      <span>Host</span>
      <input
        class="input"
        bind:value={address}
        oninput={() => (active = -1)}
        onkeydown={arrows}
        role="combobox"
        aria-expanded={suggestions.length > 0}
        aria-controls="quick-suggestions"
        aria-autocomplete="list"
        aria-activedescendant={active >= 0 ? `quick-suggestion-${active}` : undefined}
        placeholder={protocol === 'ssh' ? 'server, 10.0.0.5, user@host:2222' : 'server, 10.0.0.5, pc01.corp.example.com'}
        spellcheck="false"
        autocomplete="off"
        use:focus
      />
      <span class="hint">
        Host name, FQDN or IP, with an optional <code>:port</code>.
        {protocol === 'ssh' ? 'You log in inside the terminal window.' : "You'll be asked for a login next; it isn't saved."}
      </span>
    </label>
    {#if suggestions.length}
      <!-- Clicking one connects to it; mousedown keeps the focus in the Host box,
           whose arrow keys and Enter are the keyboard way to pick one. -->
      <ul class="suggestions" id="quick-suggestions" role="listbox" aria-label="Recent quick connects">
        {#each suggestions as q, i (q.id)}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <li
            id="quick-suggestion-{i}"
            role="option"
            aria-selected={i === active}
            class:on={i === active}
            onmousedown={(e) => e.preventDefault()}
            onclick={() => connect(q.protocol, q.address)}
          >
            <span class="proto {q.protocol}" role="img" aria-label={q.protocol.toUpperCase()}>
              <Icon name={q.protocol === 'rdp' ? 'monitor' : 'terminal'} />
            </span>
            {q.address}
          </li>
        {/each}
      </ul>
    {/if}
    <div class="actions">
      <button type="button" class="btn" onclick={oncancel}>Cancel</button>
      <button type="submit" class="btn primary" disabled={!address.trim() && active < 0}>Connect</button>
    </div>
  </form>
</Modal>

<style>
  .form {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .segmented {
    align-self: flex-start;
  }
  code {
    font-family: var(--mono);
    font-size: 11.5px;
  }
  .suggestions {
    margin: -6px 0 0;
    padding: 0;
    list-style: none;
  }
  .suggestions li {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 30px;
    padding: 0 8px;
    border-radius: var(--radius-sm);
    cursor: pointer;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .suggestions li:hover,
  .suggestions li.on {
    background: var(--bg-hover);
  }
  .suggestions li.on {
    background: var(--bg-selected);
  }
  .proto {
    flex: none;
    display: grid;
  }
  .proto.rdp {
    color: var(--rdp);
  }
  .proto.ssh {
    color: var(--ssh);
  }
</style>
