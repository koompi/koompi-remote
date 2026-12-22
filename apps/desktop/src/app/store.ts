import type {
  ChatMessage,
  Contact,
  DisplayInfo,
  FileTransfer,
  IncomingRequest,
  LocalInfo,
  AdminStatus,
  OsPermissions,
  Quality,
  RecentSession,
  SessionInfo,
  SessionStats,
  Settings,
  UpdateErrorCode,
  UpdateStatus,
} from "../lib/bridge";
import { setLanguage } from "../i18n";
import { createStore, useStore } from "../lib/store";
import type { ScaleMode } from "../lib/video/geometry";

export const HOME_TAB = "home";

export type SettingsTab = "general" | "security" | "network" | "display" | "permissions" | "shortcuts" | "about";

/** The session dock's popovers (at most one open). */
export type DockPanel = "security" | "screen" | "keys" | "files";

/** Files dragged over the window from Finder / File Explorer (app/files.ts). */
export interface FileDrag {
  /** How many files (or folders) are being dragged. */
  count: number;
  /** The viewer session whose remote screen is under the pointer, if any. */
  target: string | null;
}

/** Per viewer-session UI state (not part of the Rust contract). */
export interface SessionView {
  scale: ScaleMode;
  quality: Quality;
  clipboardSync: boolean;
  chatOpen: boolean;
  /** Here, not in the dock, so the macOS menu bar can open a panel too. */
  panel: DockPanel | null;
}

export type DevicesTab = "recent" | "contacts";

/** What the Home tab shows: Home itself, or the KOOMPI products page. */
export type HomePage = "home" | "products";

export interface ContactEditor {
  contact: Contact;
  isNew: boolean;
}

export interface SessionDisplays {
  displays: DisplayInfo[];
  active: number;
}

/** localStorage: the user answered "Not now" on Home. */
export const ADMIN_ASK_KEY = "kr.adminAskDismissed";

export interface AppState {
  booted: boolean;
  localInfo: LocalInfo | null;
  settings: Settings | null;
  osPermissions: OsPermissions | null;
  /** Windows: may others control windows that run as administrator? */
  admin: AdminStatus;
  /** "Not now" to the question on Home (kept on this computer). */
  adminAskDismissed: boolean;
  adminRestartOpen: boolean;
  permissionsBannerDismissed: boolean;

  /** All known sessions (viewer + host), keyed by sessionId. */
  sessions: Record<string, SessionInfo>;
  /** Viewer session ids, in tab order. */
  tabs: string[];
  /** HOME_TAB or a viewer sessionId. */
  activeTab: string;
  homePage: HomePage;
  displays: Record<string, SessionDisplays>;
  stats: Record<string, SessionStats>;
  chat: Record<string, ChatMessage[]>;
  unread: Record<string, number>;
  views: Record<string, SessionView>;
  /** Host side: the incoming session whose chat drawer is open (host sessions have no tab). */
  hostChat: string | null;
  /** File transfers per session (viewer and host), in the order they first appeared. */
  transfers: Record<string, FileTransfer[]>;
  /** Host side: the incoming session whose Files panel is open (from the host banner). */
  hostFiles: string | null;
  /** Files are being dragged over the window. */
  fileDrag: FileDrag | null;

  /** Host side: pending connection requests, oldest first. */
  incoming: IncomingRequest[];

  recent: RecentSession[];
  contacts: Contact[];
  devicesTab: DevicesTab;
  contactEditor: ContactEditor | null;

  settingsOpen: boolean;
  settingsTab: SettingsTab;
  unattendedDialogOpen: boolean;
  /** Report a Problem… (Settings › About, Help menu): features/problems. */
  reportProblemOpen: boolean;
  fullscreen: boolean;

  /** Automatic updates (app/updates.ts); null until Rust answers (or if it can't). */
  update: UpdateStatus | null;
  /**
   * The user asked for the latest check (Settings › About › Check for
   * updates), so its offline error is shown. Automatic checks that fail
   * offline stay quiet; the next automatic check clears this.
   */
  updateCheckRequested: boolean;
  /** "Later" on the Home notice: the version it hides, for this run only. */
  updateNoticeDismissed: string | null;
  /** The user pressed Restart to update in this run (a failure then shows on Home too). */
  updateInstallStarted: boolean;
  /** Why `install_update` refused (e.g. session_active), until the status changes or the user tries again. */
  updateInstallError: UpdateErrorCode | null;
}

export const appStore = createStore<AppState>({
  booted: false,
  localInfo: null,
  settings: null,
  osPermissions: null,
  admin: { mode: "not_applicable", always: false, canAlways: false, ask: false },
  adminAskDismissed: localStorage.getItem(ADMIN_ASK_KEY) !== null,
  adminRestartOpen: false,
  permissionsBannerDismissed: false,
  sessions: {},
  tabs: [],
  activeTab: HOME_TAB,
  homePage: "home",
  displays: {},
  stats: {},
  chat: {},
  unread: {},
  views: {},
  hostChat: null,
  transfers: {},
  hostFiles: null,
  fileDrag: null,
  incoming: [],
  recent: [],
  contacts: [],
  devicesTab: "recent",
  contactEditor: null,
  settingsOpen: false,
  settingsTab: "general",
  unattendedDialogOpen: false,
  reportProblemOpen: false,
  fullscreen: false,
  update: null,
  updateCheckRequested: false,
  updateNoticeDismissed: null,
  updateInstallStarted: false,
  updateInstallError: null,
});

// The UI language follows settings.language: Khmer until settings load, and
// whenever the value is missing or unknown.
appStore.subscribe(() => setLanguage(appStore.get().settings?.language));

export function useApp<S>(selector: (state: AppState) => S): S {
  return useStore(appStore, selector);
}

/** Returns a copy of `record` without `key`. */
export function omit<T>(record: Record<string, T>, key: string): Record<string, T> {
  if (!(key in record)) return record;
  const next = { ...record };
  delete next[key];
  return next;
}
