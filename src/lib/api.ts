// Typed wrappers around the Rust commands in src-tauri/src/commands.rs.
import { Channel, invoke } from '@tauri-apps/api/core';

export type Protocol = 'rdp' | 'ssh';
export type RdpScreen = 'window' | 'fixed' | 'fullscreen';

/** The remote desktop's resolution when the screen is 'fixed'. */
export interface RdpSize {
  width: number;
  height: number;
}

export interface Folder {
  id: string;
  name: string;
  parentId: string | null;
}

export interface Connection {
  id: string;
  name: string;
  folderId: string | null;
  protocol: Protocol;
  host: string;
  port: number | null;
  credentialId: string | null;
  username: string;
  domain: string;
  hasPassword: boolean;
  sshKeyPath: string;
  hasKeyPassphrase: boolean;
  rdpScreen: RdpScreen;
  rdpSize: RdpSize;
  notes: string;
  /** When it was last opened, in seconds since 1970 (Recent on Home); null if never. */
  lastConnected: number | null;
}

/** A host opened with Quick connect, for Recent on Home. Never with a login. */
export interface QuickConnect {
  id: string;
  protocol: Protocol;
  /** As it was typed: `server`, `10.0.0.5:3390`, `admin@web1`. */
  address: string;
  /** In seconds since 1970. */
  lastConnected: number;
  /** The address taken apart, for "Save as connection…". */
  username: string;
  host: string;
  /** null for the protocol's usual port. */
  port: number | null;
}

export interface Credential {
  id: string;
  name: string;
  username: string;
  domain: string;
  hasPassword: boolean;
}

export interface Settings {
  /** Lock after this many minutes without using Reach; 0 = never. */
  autoLockMinutes: number;
  /** Look for a new version after unlocking and every 12 hours (Windows only). */
  checkForUpdates: boolean;
  /** Keyboard shortcuts the user changed, by action (see lib/shortcuts.ts). */
  shortcuts: Record<string, string>;
}

export interface Tree {
  folders: Folder[];
  connections: Connection[];
  credentials: Credential[];
  settings: Settings;
  /** Newest first. */
  quickConnects: QuickConnect[];
}

export interface Saved {
  id: string;
  tree: Tree;
}

/** Keep the stored secret, remove it, or replace it. */
export type SecretUpdate = 'keep' | 'clear' | { set: string };

export interface ConnectionInput {
  id: string | null;
  name: string;
  folderId: string | null;
  protocol: Protocol;
  host: string;
  port: number | null;
  credentialId: string | null;
  username: string;
  domain: string;
  password: SecretUpdate;
  sshKeyPath: string;
  sshKeyPassphrase: SecretUpdate;
  rdpScreen: RdpScreen;
  rdpSize: RdpSize;
  notes: string;
}

export interface CredentialInput {
  id: string | null;
  name: string;
  username: string;
  domain: string;
  password: SecretUpdate;
}

export interface VaultStatus {
  exists: boolean;
  unlocked: boolean;
  path: string;
  minPasswordLength: number;
}

/** A login typed at connect time. Used once, never saved. */
export interface Login {
  username: string;
  domain: string;
  password: string;
}

export type ConnectOutcome =
  /** `tree` has the connection first under Recent (null if that couldn't be saved). */
  | { status: 'launched'; tree: Tree | null }
  | { status: 'needCredentials'; username: string; domain: string };

export type SshEvent =
  | { type: 'status'; message: string }
  | { type: 'hostKey'; host: string; port: number; algorithm: string; fingerprint: string }
  | { type: 'prompt'; prompt: string; secret: boolean }
  | { type: 'connected' }
  | { type: 'closed'; message: string; exited: boolean }
  | { type: 'failed'; message: string };

export type SshAnswer =
  | { type: 'hostKey'; accept: boolean }
  | { type: 'prompt'; value: string | null };

/** What's in a backup, shown before importing it. */
export interface BackupSummary {
  /** When it was made, in seconds since 1970. */
  created: number;
  appVersion: string;
  folders: number;
  connections: number;
  credentials: number;
}

/** Choices the interface keeps in local storage, by key (`reach.theme`…). */
export type UiState = Record<string, string>;

export interface Restored {
  tree: Tree;
  ui: UiState;
}

/** A newer published version of Reach. */
export interface UpdateInfo {
  version: string;
}

export const api = {
  vaultStatus: () => invoke<VaultStatus>('vault_status'),
  vaultCreate: (password: string) => invoke<Tree>('vault_create', { password }),
  vaultUnlock: (password: string) => invoke<Tree>('vault_unlock', { password }),
  vaultLock: () => invoke<void>('vault_lock'),
  vaultTouch: () => invoke<void>('vault_touch'),
  vaultChangePassword: (current: string, next: string) =>
    invoke<void>('vault_change_password', { current, new: next }),
  saveSettings: (settings: Settings) => invoke<Tree>('save_settings', { settings }),

  /** Save everything to `path`; `password` must be the master password. */
  backupExport: (path: string, password: string, ui: UiState) =>
    invoke<void>('backup_export', { path, password, ui }),
  /** Decrypt a backup and say what's in it. Nothing changes yet. */
  backupOpen: (path: string, password: string) => invoke<BackupSummary>('backup_open', { path, password }),
  /** Replace everything with the opened backup. */
  backupRestore: () => invoke<Restored>('backup_restore'),
  backupCancel: () => invoke<void>('backup_cancel'),
  getTree: () => invoke<Tree>('get_tree'),

  saveConnection: (input: ConnectionInput) => invoke<Saved>('save_connection', { input }),
  duplicateConnection: (id: string) => invoke<Saved>('duplicate_connection', { id }),
  deleteConnection: (id: string) => invoke<Tree>('delete_connection', { id }),
  saveFolder: (input: { id: string | null; name: string; parentId: string | null }) =>
    invoke<Saved>('save_folder', { input }),
  deleteFolder: (id: string) => invoke<Tree>('delete_folder', { id }),
  /** Move a connection or folder into `folderId` (null = top level). */
  moveItem: (kind: 'connection' | 'folder', id: string, folderId: string | null) =>
    invoke<Tree>('move_item', { kind, id, folderId }),
  /** Take a connection or quick connect off Recent on Home. */
  removeRecent: (id: string) => invoke<Tree>('remove_recent', { id }),
  clearRecent: () => invoke<Tree>('clear_recent'),
  saveCredential: (input: CredentialInput) => invoke<Saved>('save_credential', { input }),
  deleteCredential: (id: string) => invoke<Tree>('delete_credential', { id }),

  connect: (id: string, login?: Login) => invoke<ConnectOutcome>('connect', { id, login: login ?? null }),
  quickConnect: (protocol: Protocol, address: string, login?: Login) =>
    invoke<ConnectOutcome>('quick_connect', { protocol, address, login: login ?? null }),

  sshStart: (
    session: string,
    cols: number,
    rows: number,
    output: Channel<ArrayBuffer | number[]>,
    events: Channel<SshEvent>,
  ) => invoke<void>('ssh_start', { session, cols, rows, output, events }),
  sshWrite: (session: string, data: string) => invoke<void>('ssh_write', { session, data }),
  sshResize: (session: string, cols: number, rows: number) =>
    invoke<void>('ssh_resize', { session, cols, rows }),
  sshAnswer: (session: string, answer: SshAnswer) =>
    invoke<void>('ssh_answer', { session, answer }),

  /** Open one of Reach's web pages in the browser. */
  openLink: (link: 'source' | 'sponsors' | 'kofi' | 'releases') => invoke<void>('open_link', { link }),

  /** False on Linux, where Flatpak updates Reach. */
  updateSupported: () => invoke<boolean>('update_supported'),
  /** Null when this is the latest version. */
  updateCheck: () => invoke<UpdateInfo | null>('update_check'),
  /** Downloads and starts the installer; on success Reach exits and restarts. */
  updateInstall: () => invoke<void>('update_install'),
  sshWindowCount: () => invoke<number>('ssh_window_count'),
};

/** Errors from Rust arrive as plain strings. */
export function errorText(e: unknown): string {
  if (typeof e === 'string') return e;
  if (e instanceof Error) return e.message;
  return String(e);
}
