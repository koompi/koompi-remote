/**
 * Frontend <-> Rust (Tauri) contract. SINGLE SOURCE OF TRUTH for the UI side.
 *
 * The Rust side (apps/desktop/src-tauri) must implement exactly these command
 * names / payload shapes (serde `rename_all = "camelCase"` on structs,
 * `rename_all = "snake_case"` on unit enums) and emit these events.
 * See docs/ARCHITECTURE.md §5 for the prose version.
 *
 * Change process: edit this file AND docs/ARCHITECTURE.md in the same change,
 * then tell the lead.
 */

// ---------------------------------------------------------------- shared types

/** 9 plain digits, e.g. "123456789". Format for display with formatPeerId(). */
export type PeerIdString = string;

export type NetworkStatus = "offline" | "connecting" | "online";

export interface LocalInfo {
  /** null until the rendezvous server has registered us */
  id: PeerIdString | null;
  status: NetworkStatus;
  displayName: string;
  os: string;
  appVersion: string;
  /** "host:port" of the rendezvous server in use */
  server: string;
  /**
   * Fingerprint of this device's ed25519 identity key, pre-formatted for
   * display (e.g. 8 groups of 4 hex chars of BLAKE3(public key)). Shown in
   * Settings > About so users can verify a peer out of band.
   */
  fingerprint: string;
}

export type Quality = "speed" | "balanced" | "best";
export type ThemePref = "system" | "light" | "dark";
/** UI language. Khmer is the default for new installs. */
export type Language = "km" | "en";
export const DEFAULT_LANGUAGE: Language = "km";

export interface Permissions {
  view: boolean;
  controlInput: boolean;
  clipboard: boolean;
  fileTransfer: boolean;
}

export interface Settings {
  displayName: string;
  /** "host", "host:port" (port defaults to 47800) or "wss://host[:port]" */
  server: string;
  /** whether an unattended-access password is set (the password itself never leaves Rust) */
  unattendedPasswordSet: boolean;
  /** Ask the local user to Accept every incoming session even when a password is set */
  alwaysAsk: boolean;
  /** Default permissions granted to incoming sessions */
  defaultPermissions: Permissions;
  quality: Quality;
  theme: ThemePref;
  /** defaults to "km" when missing (older settings files) */
  language: Language;
  /** Allow this device to be controlled at all */
  acceptIncoming: boolean;
  /**
   * Send anonymous usage counts to KOOMPI about once a week (docs/ARCHITECTURE.md §5.6).
   * On by default. Turning it off stops sending at once and deletes counts not yet sent.
   */
  usageCounts: boolean;
}

export interface Contact {
  peerId: PeerIdString;
  alias: string;
  /** free-form, e.g. "Office", "Family" */
  tags: string[];
  favorite: boolean;
  lastConnectedMs: number | null;
}

export interface RecentSession {
  peerId: PeerIdString;
  peerName: string | null;
  os: string | null;
  lastConnectedMs: number;
  /** optional small JPEG thumbnail (data URL) of the remote screen */
  thumbnail: string | null;
  /**
   * Presence of the device on the rendezvous server, when known. Absent or
   * null = unknown (M1 Rust does not report presence yet); the UI then shows
   * no online/offline label.
   */
  online?: boolean | null;
}

export type PermissionState = "granted" | "denied" | "not_determined" | "not_applicable";

/**
 * Windows: can others control windows that run as administrator (Windows
 * Terminal (Admin), an installer)? docs/ARCHITECTURE.md §5.8.
 * "on": yes, until the app closes. "available": after `restart_as_admin`. "standard_account": no, the
 * Windows account is not an administrator. "not_applicable": not Windows.
 */
export type AdminMode = "not_applicable" | "on" | "available" | "standard_account";

export interface AdminStatus {
  mode: AdminMode;
  /** The app opens as administrator every time, without a prompt. */
  always: boolean;
  /** `always` can be turned on here (Windows, installed in Program Files). */
  canAlways: boolean;
  /** Neither setup nor the app has had an answer to the question yet. */
  ask: boolean;
}

export interface OsPermissions {
  /** macOS Screen Recording (TCC). Required to be controlled. */
  screenRecording: PermissionState;
  /** macOS Accessibility (TCC). Required for remote input. */
  accessibility: PermissionState;
}

export interface DisplayInfo {
  index: number;
  name: string;
  width: number;
  height: number;
  scale: number;
  primary: boolean;
}

export type SessionRole = "viewer" | "host";

/**
 * Why a session is waiting, failed or ended (kr_session::ReasonCode, snake_case).
 * Password prompt rule: state "authenticating" + reasonCode "password_required"
 * or "wrong_password" ⇒ show the password dialog; "authenticating" with
 * reasonCode null ⇒ check in progress.
 */
export type SessionReasonCode =
  // viewer: authentication
  | "password_required"
  | "wrong_password"
  | "too_many_attempts"
  | "declined"
  | "accept_timeout"
  | "incoming_disabled"
  // viewer: reaching the peer
  | "peer_offline"
  | "peer_not_found"
  | "self_connect"
  | "rate_limited"
  | "server_busy"
  | "server_unreachable"
  // both: channel / network
  | "identity_mismatch"
  /** the device's key differs from the one pinned on first connect — possible impersonation */
  | "identity_changed"
  /** viewer: we did not finish authentication (password) in time */
  | "auth_timeout"
  | "handshake_timeout"
  | "network_error"
  | "connection_lost"
  | "timed_out"
  | "protocol_error"
  // endings
  | "ended_by_me"
  | "ended_by_peer"
  // host side
  | "declined_by_me"
  | "viewer_cancelled"
  | "viewer_left"
  | "capture_failed"
  | "other";

export type SessionState =
  | "connecting" // rendezvous + relay + E2E handshake
  | "authenticating" // waiting for password check
  | "awaiting_accept" // waiting for the remote user to click Accept
  | "connected"
  | "closed"
  | "failed";

export interface SessionInfo {
  sessionId: string;
  role: SessionRole;
  peerId: PeerIdString;
  peerName: string | null;
  peerOs: string | null;
  state: SessionState;
  /**
   * English diagnostic text (logs / tooltips only). The UI must render
   * `reasonCode` through i18n instead — never show `reason` as the message.
   */
  reason: string | null;
  /** Machine-readable reason; set whenever `reason` is. */
  reasonCode: SessionReasonCode | null;
  /** With reasonCode "wrong_password": attempts the viewer has left. */
  attemptsLeft: number | null;
  /** Verified identity-key fingerprint of the peer once the secure channel is up. */
  peerFingerprint: string | null;
  granted: Permissions | null;
  startedMs: number;
}

export interface SessionStats {
  sessionId: string;
  fps: number;
  kbps: number;
  latencyMs: number | null;
}

export interface ChatMessage {
  sessionId: string;
  from: "me" | "peer";
  text: string;
  ts: number;
}

/**
 * File transfer (docs/ARCHITECTURE.md §3.1). Works in both directions while the
 * host has granted `fileTransfer`: the viewer sends to the host and the host to
 * the viewer. Received files are saved in the Downloads folder.
 */
export type TransferDirection = "send" | "receive";
/**
 * waiting: queued, or offered and not yet accepted · active: bytes moving ·
 * done: sent (send) / saved (receive) · failed / cancelled: see `reasonCode`.
 */
export type TransferState = "waiting" | "active" | "done" | "failed" | "cancelled";
/** Why a transfer stopped. The UI translates these; Rust sends no prose. */
export type TransferReasonCode =
  /** this side cancelled it */
  | "cancelled"
  /** the other side cancelled it */
  | "peer_cancelled"
  /** file transfer is not granted, or was turned off during the transfer */
  | "not_allowed"
  /** the receiver already has its maximum of files coming in */
  | "too_many"
  /** a folder was chosen; only files can be sent (for now) */
  | "folder"
  /** the file could not be read (sender) */
  | "read_failed"
  /** the file could not be written, e.g. the disk is full (receiver) */
  | "write_failed"
  /** the other side sent something that breaks the rules (bad name, size or data) */
  | "invalid"
  /** the session ended before the transfer finished */
  | "connection_lost";

export interface FileTransfer {
  sessionId: string;
  /** Unique within a session (viewer-sent ids are odd, host-sent ids even). */
  transferId: number;
  direction: TransferDirection;
  /** File name only, never a path. Receive: as offered, after cleaning. */
  name: string;
  /** bytes */
  size: number;
  /** bytes the receiver has written so far (on the send side: acknowledged, up to 512 KiB behind what was sent) */
  transferred: number;
  state: TransferState;
  /** set when state is "failed" or "cancelled" */
  reasonCode: TransferReasonCode | null;
  /**
   * receive + done: the name it was saved under in Downloads (may differ from
   * `name`, e.g. "report (1).pdf"). null otherwise. The full path stays in Rust.
   */
  savedName: string | null;
}

/**
 * Automatic updates (docs/ARCHITECTURE.md §5.5). Rust checks a signed update
 * manifest at start and every 6 hours, downloads a newer version in the
 * background, and installs it only when the user asks (never during a session).
 *
 * - `idle`: no check has finished yet (or the last one was cleared).
 * - `checking`: a check is running.
 * - `up_to_date`: the last check found nothing newer.
 * - `downloading`: a newer version is being downloaded (`downloaded` / `total`).
 * - `ready`: downloaded and verified; `install_update` installs it and restarts.
 * - `installing`: installing; the app is about to restart.
 * - `error`: the last check or download failed (`errorCode`). The next
 *   automatic check tries again.
 */
export type UpdateState = "idle" | "checking" | "up_to_date" | "downloading" | "ready" | "installing" | "error";
export type UpdateErrorCode =
  /** the update server could not be reached */
  | "offline"
  /** the download's signature did not match the KOOMPI key: refused */
  | "bad_signature"
  /** a session is connected: finish it first (install_update only) */
  | "session_active"
  /** anything else (disk, installer…) */
  | "failed";
export interface UpdateStatus {
  state: UpdateState;
  /** this app's version, e.g. "0.1.5" */
  currentVersion: string;
  /** the newer version when downloading / ready / installing, else null */
  version: string | null;
  /** bytes so far while downloading */
  downloaded: number;
  /** total bytes while downloading, if the server said */
  total: number | null;
  errorCode: UpdateErrorCode | null;
  /** when the last check finished, ms since the epoch; null before the first */
  checkedAt: number | null;
}

/**
 * What the anonymous usage counts send (docs/ARCHITECTURE.md §5.6), for Settings.
 * Shown as-is; Rust builds both JSON texts with the code that sends them.
 */
export interface UsagePreview {
  /** false in development builds: they count nothing and send nothing */
  sends: boolean;
  /** where reports go, e.g. "https://dash.lab.koompi.com/api/public/remote/usage"; null when this build never sends */
  destination: string | null;
  /** the next report exactly as it would be sent (pretty-printed JSON); null while no finished day is waiting or counts are off */
  report: string | null;
  /** today's counts so far, in the form of one `days` entry (pretty-printed JSON); sent after the day is over */
  today: string | null;
}

/**
 * Report a Problem… (docs/ARCHITECTURE.md §5.7; the admin's contract is docs/problems.md in
 * the onelab repository). Rust builds the report, queues it in the data dir and sends it to
 * KOOMPI's admin, now and later, until the admin has it.
 */
/** An error message the UI showed: kept in its memory only (about the last 8), never saved. */
export interface ShownError {
  /** when it was shown, ms since the epoch */
  atMs: number;
  /** the message, in English where the UI has it */
  text: string;
}

/** What the person filled in. Rust trims and checks every limit again before queueing. */
export interface ProblemDraft {
  /** "What happened?": 1 to 2000 characters once trimmed (Khmer counts per character), at most 40 lines */
  what: string;
  /** "How can KOOMPI reach you?" (phone or Telegram): 0 to 120 characters, one line; "" = no answer wanted */
  contact: string;
  /** "Include my Remote ID", off by default: only then does the report carry this computer's ID */
  includeRemoteId: boolean;
  /** the last error messages the UI showed, oldest first (Rust sends the newest that fit) */
  lastErrors: ShownError[];
}

export interface ProblemPreview {
  /**
   * The report exactly as Send would queue it now (pretty-printed JSON). Its `id` stays the
   * same until that report is sent; `written` becomes the time Send is pressed.
   */
  report: string;
  /** false when this build never sends reports (development builds without KR_PROBLEMS_URL): Send keeps them on this computer */
  sends: boolean;
  /** where reports go, e.g. "https://dash.lab.koompi.com/api/public/problems"; null when this build never sends */
  destination: string | null;
  /** earlier reports still waiting to be sent */
  waiting: number;
}

/**
 * sent: KOOMPI's admin has it. queued: saved on this computer and sent later (offline, the
 * admin busy, or a build that never sends: see `ProblemPreview.sends`).
 */
export type ProblemSendResult = "sent" | "queued";

/** Text for system notifications, in the UI's language (Rust holds no prose). */
export interface NotificationLabels {
  /** Body of the notification for a received file; "{file}" is replaced by its name. */
  fileReceived: string;
}

export interface IncomingRequest {
  requestId: string;
  peerId: PeerIdString;
  peerName: string;
  peerOs: string;
  /** permissions the viewer asked for */
  requested: Permissions;
  /** ms since epoch when Rust auto-declines; drive the countdown from this */
  expiresMs: number;
}

export type MouseButton = "left" | "right" | "middle" | "back" | "forward";

/** Coordinates normalised 0..1 relative to the remote display. */
export type InputEvent =
  | { type: "mouseMove"; x: number; y: number }
  | { type: "mouseButton"; button: MouseButton; down: boolean; x: number; y: number }
  /**
   * Scroll delta in CSS pixels with WheelEvent sign convention (positive dy =
   * content scrolls down / wheel towards the user). The UI converts line/page
   * deltas to pixels (1 line = 16 px) and coalesces one batch per frame.
   */
  | { type: "wheel"; dx: number; dy: number }
  /** `code` = KeyboardEvent.code, e.g. "KeyA", "ShiftLeft" */
  | { type: "key"; code: string; down: boolean }
  | { type: "text"; text: string }
  | { type: "releaseAll" };

// ---------------------------------------------------------------- commands

/**
 * invoke(name, args) map. Args are camelCase (Tauri converts to snake_case for Rust).
 * Every command may reject with a string error message.
 */
export interface Commands {
  get_local_info: { args: Record<string, never>; result: LocalInfo };
  get_settings: { args: Record<string, never>; result: Settings };
  update_settings: { args: { settings: Settings }; result: Settings };
  /** null clears the password (disables unattended access) */
  set_unattended_password: { args: { password: string | null }; result: void };

  get_os_permissions: { args: Record<string, never>; result: OsPermissions };
  /** opens System Settings at the right privacy pane */
  open_os_permission_settings: { args: { kind: keyof OsPermissions }; result: void };
  get_admin_status: { args: Record<string, never>; result: AdminStatus };
  /** Only while `mode` is "on" and `canAlways`: open as administrator every time, or stop that. */
  set_admin_always: { args: { on: boolean }; result: AdminStatus };
  /**
   * Windows, `AdminMode` "available": Windows asks the user, then the app starts
   * again as administrator (running sessions end). `always` (needs `canAlways`):
   * from now on it opens that way every time. false: the user said No.
   */
  restart_as_admin: { args: { always: boolean }; result: boolean };

  /** starts an outgoing session; returns immediately with state "connecting" */
  connect: { args: { peerId: PeerIdString; password: string | null }; result: SessionInfo };
  disconnect: { args: { sessionId: string }; result: void };
  list_sessions: { args: Record<string, never>; result: SessionInfo[] };
  /** provide the password after state went to "authenticating" with a wrong/missing password */
  submit_password: { args: { sessionId: string; password: string }; result: void };

  /**
   * Subscribe to the binary video stream of a viewer session. `onFrame` is a
   * Tauri `Channel<ArrayBuffer>`; each message is one packet in the format
   * described in docs/ARCHITECTURE.md §5.3. Re-attaching replaces the old channel
   * and triggers a keyframe.
   */
  attach_video: { args: { sessionId: string; onFrame: unknown }; result: void };
  send_input: { args: { sessionId: string; events: InputEvent[] }; result: void };
  select_display: { args: { sessionId: string; index: number }; result: void };
  set_session_quality: { args: { sessionId: string; quality: Quality }; result: void };
  send_chat: { args: { sessionId: string; text: string }; result: void };
  /** push local clipboard text to the peer immediately */
  send_clipboard_text: { args: { sessionId: string; text: string }; result: void };
  /**
   * viewer side: turn automatic two-way clipboard sync on/off for a session
   * (toolbar toggle). Default on when the host granted `clipboard`.
   */
  set_clipboard_sync: { args: { sessionId: string; enabled: boolean }; result: void };

  /** host side: answer an incoming request */
  respond_incoming: {
    args: { requestId: string; accept: boolean; granted: Permissions | null };
    result: void;
  };
  /** host side: change permissions of a running incoming session */
  update_session_permissions: { args: { sessionId: string; granted: Permissions }; result: void };

  list_recent: { args: Record<string, never>; result: RecentSession[] };
  remove_recent: { args: { peerId: PeerIdString }; result: void };
  list_contacts: { args: Record<string, never>; result: Contact[] };
  save_contact: { args: { contact: Contact }; result: Contact[] };
  delete_contact: { args: { peerId: PeerIdString }; result: Contact[] };
  /**
   * Forget the pinned identity key of a peer (after the user confirmed an
   * "identity_changed" warning). The next connect pins the new key.
   */
  forget_peer_key: { args: { peerId: PeerIdString }; result: void };

  /**
   * The macOS menu bar, in the UI's language (src-tauri/src/menu.rs). Sent at
   * start and whenever the language or the selected tab changes; the menu is
   * rebuilt each time. A no-op on Windows and Linux.
   */
  set_app_menu: { args: { menu: AppMenu }; result: void };

  // ---- file transfer (§3.1); needs `fileTransfer` granted on a connected session
  /**
   * Send these files (absolute paths, e.g. from a drag and drop onto the remote
   * screen) to the other side. Returns one transfer per path, in order; a folder
   * or an unreadable path comes back already "failed" ("folder" / "read_failed").
   * Files go one at a time per session; the rest wait.
   */
  send_files: { args: { sessionId: string; paths: string[] }; result: FileTransfer[] };
  /** Open the system's multi-file picker, then send what was chosen. [] if cancelled. */
  choose_files_to_send: { args: { sessionId: string }; result: FileTransfer[] };
  /** Stop a waiting or active transfer (either direction). */
  cancel_transfer: { args: { sessionId: string; transferId: number }; result: void };
  /**
   * Show a received, saved file in Finder / File Explorer (selected, never
   * opened). Only for direction "receive" + state "done"; keeps working after
   * the session ended (until the app quits). Rejects if the file was moved.
   */
  reveal_transfer: { args: { sessionId: string; transferId: number }; result: void };
  /** Notification text in the UI's language; sent at start and when the language changes. */
  set_notification_labels: { args: { labels: NotificationLabels }; result: void };
  /** The current update status (the UI asks at start; then `update-status` events). */
  get_update_status: { args: Record<string, never>; result: UpdateStatus };
  /**
   * Check now (Settings › About › Check for updates). Resolves with the status
   * once the check has finished (`ready` may follow later, after the download).
   */
  check_for_update: { args: Record<string, never>; result: UpdateStatus };
  /**
   * Install the downloaded version and restart the app. Only in state `ready`.
   * Rejects with "session_active" while any session (viewer or host) is
   * connected; the app is not restarted then.
   */
  install_update: { args: Record<string, never>; result: void };
  /** Open the release page of the version in `UpdateStatus.version` (or this version) in the browser. */
  open_release_notes: { args: Record<string, never>; result: void };
  /** What the anonymous usage counts send: the next report and today's counts (Settings › General). */
  get_usage_report: { args: Record<string, never>; result: UsagePreview };
  /** Report a Problem…: the exact JSON Send would queue now, whether this build sends, and how many wait. */
  preview_problem_report: { args: { draft: ProblemDraft }; result: ProblemPreview };
  /**
   * Queue the report and try to send what is waiting. Resolves "sent" or "queued"; rejects
   * with English text when the report breaks a limit or KOOMPI's admin refused it. Never
   * blocked by the usage-counts switch.
   */
  send_problem_report: { args: { draft: ProblemDraft }; result: ProblemSendResult };
}

/** Every label of the macOS menu bar (`i18n` `menu`). */
export interface MenuLabels {
  about: string;
  settings: string;
  services: string;
  hide: string;
  hideOthers: string;
  showAll: string;
  quit: string;
  file: string;
  connect: string;
  addDevice: string;
  closeWindow: string;
  edit: string;
  undo: string;
  redo: string;
  cut: string;
  copy: string;
  paste: string;
  selectAll: string;
  view: string;
  home: string;
  products: string;
  previousTab: string;
  nextTab: string;
  fullScreen: string;
  session: string;
  screen: string;
  keyboard: string;
  files: string;
  chat: string;
  releaseKeyboard: string;
  endSession: string;
  window: string;
  minimize: string;
  zoom: string;
  bringAllToFront: string;
  help: string;
  reportProblem: string;
}

export interface AppMenu {
  labels: MenuLabels;
  /** A viewer session's tab is selected (End Session). */
  sessionTab: boolean;
  /** …and it is connected (Screen, Keyboard, Files, Chat, Release Keyboard). */
  sessionLive: boolean;
  /** At least one session tab is open (Previous / Next Tab). */
  hasTabs: boolean;
}

/** Menu bar items the UI handles; Close Window stays in Rust. */
export type MenuCommand =
  | "about"
  | "settings"
  | "connect"
  | "add-device"
  | "show-home"
  | "show-products"
  | "previous-tab"
  | "next-tab"
  | "session-screen"
  | "session-keys"
  | "session-files"
  | "session-chat"
  | "release-keyboard"
  | "end-session"
  /** Help › Report a Problem…: the same dialog as Settings › About */
  | "report-problem";

export type CommandName = keyof Commands;

// ---------------------------------------------------------------- events

/** listen(name, handler) map — payload types emitted by Rust. */
export interface Events {
  "local-info": LocalInfo;
  "session-updated": SessionInfo;
  "session-displays": { sessionId: string; displays: DisplayInfo[]; active: number };
  "session-stats": SessionStats;
  "session-chat": ChatMessage;
  "session-clipboard": { sessionId: string; text: string };
  "incoming-request": IncomingRequest;
  /** the request was withdrawn / timed out before the user answered */
  "incoming-cancelled": { requestId: string };
  /**
   * Host side: someone entered a wrong unattended-access password. Show it to
   * the local user. `lockedUntilMs` set ⇒ password logins are paused until then.
   */
  "auth-failed": { peerId: PeerIdString; peerName: string | null; failures: number; lockedUntilMs: number | null };
  /** macOS: a menu bar item was chosen; run the same action as its button. */
  "menu-command": { command: MenuCommand };
  /**
   * The user clicked a chat notification: Rust shows one for a message from the
   * other side while this window is minimized or behind other windows, and has
   * already brought the window forward. Open that session's chat.
   */
  "open-chat": { sessionId: string };
  /**
   * A transfer changed: created, state change, or progress (at most ~4 per
   * second per transfer, and always at the end). Always the full snapshot.
   */
  "file-transfer": FileTransfer;
  /**
   * The user clicked a "file received" notification: Rust has brought the window
   * forward. Open that session's Files panel.
   */
  "open-files": { sessionId: string };
  /** The update status changed (check started / finished, download progress at most ~4/s, ready, error). */
  "update-status": UpdateStatus;
}

export type EventName = keyof Events;

// ---------------------------------------------------------------- helpers

/** "123456789" -> "123 456 789" */
export function formatPeerId(id: string): string {
  const d = id.replace(/\D/g, "");
  return d.length === 9 ? `${d.slice(0, 3)} ${d.slice(3, 6)} ${d.slice(6)}` : id;
}

/** Accepts "123 456 789", "123-456-789" etc. Returns 9 digits or null. */
export function parsePeerId(input: string): PeerIdString | null {
  const d = input.replace(/[\s-]/g, "");
  return /^[1-9]\d{8}$/.test(d) ? d : null;
}
