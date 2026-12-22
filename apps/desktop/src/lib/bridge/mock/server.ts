import type {
  ChatMessage,
  CommandName,
  Commands,
  Contact,
  IncomingRequest,
  LocalInfo,
  AdminStatus,
  OsPermissions,
  Permissions,
  Quality,
  RecentSession,
  SessionInfo,
  SessionReasonCode,
  SessionState,
  Settings,
  UsagePreview,
} from "../contract";
import { DEFAULT_LANGUAGE } from "../contract";
import type { FileDragEvent, MockControls } from "../backend";
import { MockEmitter } from "./emitter";
import {
  MOCK_PASSWORD,
  PEER_FILES,
  PICKED_FILES,
  SCENARIO,
  defaultOsPermissions,
  defaultSettings,
  fakeFileSize,
  fakePeerName,
  fakePeerOs,
  randomFingerprint,
  randomPeerId,
  seedContacts,
  seedRecent,
} from "./seed";
import { MockProblems } from "./problems";
import { clearAll, load, save } from "./storage";
import { MockTransfers, baseName } from "./transfers";
import { MockUpdater } from "./updates";
import { MOCK_DISPLAYS, SyntheticStream } from "./videoSource";

const NO_ADMIN: AdminStatus = { mode: "not_applicable", always: false, canAlways: false, ask: false };

interface MockChannel {
  onmessage: (packet: ArrayBuffer) => void;
  closed: boolean;
}

interface MockSession {
  info: SessionInfo;
  timers: ReturnType<typeof setTimeout>[];
  stream: SyntheticStream | null;
  channel: MockChannel | null;
  statsTimer: ReturnType<typeof setInterval> | null;
  wrongAttempts: number;
  quality: Quality;
  replies: number;
}

interface PendingIncoming {
  request: IncomingRequest;
  timer: ReturnType<typeof setTimeout>;
}

type Handlers = {
  [K in CommandName]: (args: Commands[K]["args"]) => Commands[K]["result"] | Promise<Commands[K]["result"]>;
};

const IPC_DELAY_MS = 40;
/** The mock's own version, until a pretend update installs a newer one. */
const MOCK_APP_VERSION = "0.1.4";
// A little longer than the UI's 30 s countdown, which answers first.
const ACCEPT_TIMEOUT_MS = 31_000;
// Viewers request everything, file transfer included (§3.1), and hosts allow it by default.
const FULL_PERMISSIONS: Permissions = { view: true, controlInput: true, clipboard: true, fileTransfer: true };

const PEER_REPLIES = [
  "Hi! I can see your cursor.",
  "Got it — go ahead.",
  "Thanks, that fixed it.",
  "Can you open the settings window?",
];

const INCOMING_PEERS = [
  { name: "Sokha's MacBook", os: "macOS 15.2" },
  { name: "Vanna — KOOMPI E13", os: "KOOMPI OS 3.1" },
  { name: "IT helpdesk", os: "Windows 11" },
  { name: "Bopha's iMac", os: "macOS 14.6" },
];

function delay(ms: number) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function uid(prefix: string) {
  return `${prefix}-${crypto.randomUUID()}`;
}

export class MockServer {
  readonly emitter = new MockEmitter();
  private settings: Settings;
  private contacts: Contact[];
  private recent: RecentSession[];
  private osPermissions: OsPermissions;
  private local: LocalInfo;
  private readonly identityId: string;
  private readonly sessions = new Map<string, MockSession>();
  private readonly incoming = new Map<string, PendingIncoming>();
  private incomingCounter = 0;
  /** Peers whose pinned key the user chose to forget (scenario 666 666 666). */
  private readonly forgottenKeys = new Set<string>();
  private authFailures = 0;
  private readonly transfers = new MockTransfers((transfer) => this.emitter.emit("file-transfer", transfer));
  private readonly dragHandlers = new Set<(event: FileDragEvent) => void>();
  private picks = 0;
  private peerFiles = 0;
  private readonly updater: MockUpdater;
  private readonly problems = new MockProblems();

  constructor() {
    // Settings saved before the language setting existed default to Khmer, like Rust.
    const stored: Partial<Settings> = load("settings", defaultSettings);
    this.settings = { ...defaultSettings(), ...stored, language: stored.language ?? DEFAULT_LANGUAGE };
    // Like Rust (§3.1): existing installs get file transfer turned on once in
    // their default permissions.
    if (!load("fileTransferDefaultOn", () => false)) {
      this.settings = { ...this.settings, defaultPermissions: { ...this.settings.defaultPermissions, fileTransfer: true } };
      save("settings", this.settings);
      save("fileTransferDefaultOn", true);
    }
    this.contacts = load("contacts", seedContacts);
    this.recent = load("recent", seedRecent);
    this.osPermissions = load("osPermissions", defaultOsPermissions);
    const identity = load("identity", () => ({ id: randomPeerId(), fingerprint: randomFingerprint() }));
    this.identityId = identity.id;
    // The version a pretend update installed (install_update reloads the page into it).
    const appVersion = load<string>("updateInstalled", () => MOCK_APP_VERSION);
    this.updater = new MockUpdater(
      appVersion,
      (status) => this.emitter.emit("update-status", status),
      () => [...this.sessions.values()].some((s) => s.info.state === "connected"),
    );
    this.local = {
      id: null,
      status: "connecting",
      displayName: this.settings.displayName,
      os: "macOS 15.2 (mock)",
      appVersion,
      server: this.withPort(this.settings.server),
      fingerprint: identity.fingerprint,
    };
    // Registration with the rendezvous server "completes" shortly after start.
    setTimeout(() => this.setLocal({ id: identity.id, status: "online" }), 700);
  }

  // ------------------------------------------------------------------ dispatch

  async handle<K extends CommandName>(cmd: K, args: Commands[K]["args"]): Promise<Commands[K]["result"]> {
    await delay(IPC_DELAY_MS);
    const handler = this.handlers[cmd] as (a: Commands[K]["args"]) => Commands[K]["result"] | Promise<Commands[K]["result"]>;
    // Like Tauri IPC, results are copies (never live references to mock state).
    const result = await handler(args);
    return result === undefined ? result : structuredClone(result);
  }

  readonly controls: MockControls = {
    simulateIncoming: (options) => this.simulateIncoming(options?.withdrawAfterMs),
    simulateAuthFailed: () => {
      // The third failure in a row pauses password logins for 5 minutes, like Rust.
      this.authFailures++;
      this.emitter.emit("auth-failed", {
        peerId: "731554208",
        peerName: this.authFailures % 2 ? null : "Dara's laptop",
        failures: this.authFailures,
        lockedUntilMs: this.authFailures >= 3 ? Date.now() + 5 * 60_000 : null,
      });
    },
    peerChat: () => {
      const live = [...this.sessions.values()].filter((s) => s.info.state === "connected");
      const session = live.find((s) => s.info.role === "viewer") ?? live.find((s) => s.info.role === "host");
      if (session) this.peerSays(session, PEER_REPLIES[session.replies++ % PEER_REPLIES.length]);
    },
    peerSendsFile: (options) => {
      const live = [...this.sessions.values()].filter((s) => s.info.state === "connected" && s.info.granted?.fileTransfer);
      const session = options?.role
        ? live.find((s) => s.info.role === options.role)
        : (live.find((s) => s.info.role === "viewer") ?? live.find((s) => s.info.role === "host"));
      if (!session) {
        console.info("[mock] no connected session with file transfer allowed");
        return;
      }
      const sample = PEER_FILES[this.peerFiles++ % PEER_FILES.length];
      this.transfers.receive(session.info.sessionId, session.info.role, {
        name: options?.name ?? sample.name,
        size: options?.size ?? sample.size,
        failWith: options?.fail,
        failAt: options?.fail ? 0.45 : undefined,
      });
    },
    failTransfer: (reason) => this.transfers.failActive(reason ?? "write_failed"),
    peerSetsFileTransfer: (allowed) => {
      const session = [...this.sessions.values()].find((s) => s.info.role === "viewer" && s.info.state === "connected");
      if (!session?.info.granted) return;
      this.update(session, { granted: { ...session.info.granted, fileTransfer: allowed } });
      if (!allowed) this.transfers.stopAll(session.info.sessionId, "not_allowed");
    },
    fileDrag: (phase, options) => {
      const x = options?.x ?? window.innerWidth / 2;
      const y = options?.y ?? window.innerHeight / 2;
      const names = options?.names ?? ["Quarterly report.pdf", "Screenshot 2026-12-11 at 10.42.png"];
      const paths = names.map((name) => `/Users/me/Desktop/${name}`);
      const event: FileDragEvent =
        phase === "enter" || phase === "drop" ? { type: phase, paths, x, y } : phase === "over" ? { type: "over", x, y } : { type: "leave" };
      for (const handler of this.dragHandlers) handler(event);
    },
    menuCommand: (command) => this.emitter.emit("menu-command", { command }),
    toggleNetwork: () => {
      const online = this.local.status === "online";
      this.setLocal({ status: online ? "offline" : "connecting" });
      if (!online) setTimeout(() => this.setLocal({ status: "online" }), 800);
    },
    setNetwork: (status, options) => {
      this.setLocal({ status, id: options?.registered === false ? null : this.identityId });
    },
    resetPermissions: () => {
      this.osPermissions = defaultOsPermissions();
      save("osPermissions", this.osPermissions);
    },
    updateAvailable: (version, options) => this.updater.available(version, options?.downloadMs),
    updateFails: (code) => this.updater.fails(code),
    updateUpToDate: () => this.updater.upToDate(),
    reset: () => {
      clearAll();
      location.reload();
    },
  };

  private readonly handlers: Handlers = {
    // The browser has no menu bar; `menuCommand` in the dev controls stands in for it.
    set_app_menu: () => undefined,
    get_local_info: () => this.local,
    get_settings: () => this.settings,
    update_settings: ({ settings }) => this.updateSettings(settings),
    set_unattended_password: ({ password }) => {
      if (password !== null && password.length === 0) throw new Error("Password must not be empty");
      this.settings = { ...this.settings, unattendedPasswordSet: password !== null };
      save("settings", this.settings);
    },

    get_os_permissions: () => this.osPermissions,
    open_os_permission_settings: ({ kind }) => {
      // Pretend the user flips the switch in System Settings.
      setTimeout(() => {
        this.osPermissions = { ...this.osPermissions, [kind]: "granted" };
        save("osPermissions", this.osPermissions);
      }, 1200);
    },

    // Try the Windows states with localStorage["kr.mock.admin"] =
    // '{"mode":"available","always":false,"canAlways":true,"ask":true}'.
    get_admin_status: () => load<AdminStatus>("admin", () => NO_ADMIN),
    set_admin_always: ({ on }) => {
      const status: AdminStatus = { ...load<AdminStatus>("admin", () => NO_ADMIN), always: on, ask: false };
      save("admin", status);
      return status;
    },
    restart_as_admin: ({ always }) => {
      save<AdminStatus>("admin", { ...load<AdminStatus>("admin", () => NO_ADMIN), mode: "on", always, ask: false });
      setTimeout(() => location.reload(), 300);
      return true;
    },

    connect: ({ peerId, password }) => this.connect(peerId, password),
    disconnect: ({ sessionId }) => this.endSession(sessionId, "ended_by_me", "Session ended locally"),
    list_sessions: () => [...this.sessions.values()].map((s) => s.info),
    submit_password: ({ sessionId, password }) => this.submitPassword(sessionId, password),

    attach_video: ({ sessionId, onFrame }) => {
      const session = this.requireSession(sessionId);
      if (session.channel) session.channel.closed = true;
      const channel = onFrame as MockChannel;
      session.channel = channel;
      session.stream?.setSink((packet) => {
        if (!channel.closed) channel.onmessage(packet);
      });
    },
    send_input: ({ sessionId, events }) => {
      const session = this.requireSession(sessionId);
      if (!session.info.granted?.controlInput) throw new Error("Input is not permitted in this session");
      session.stream?.input(events);
    },
    select_display: ({ sessionId, index }) => {
      const session = this.requireSession(sessionId);
      session.stream?.setDisplay(index);
      this.emitter.emit("session-displays", { sessionId, displays: MOCK_DISPLAYS, active: index });
    },
    set_session_quality: ({ sessionId, quality }) => {
      const session = this.requireSession(sessionId);
      session.quality = quality;
      session.stream?.setQuality(quality);
    },
    send_chat: ({ sessionId, text }) => {
      const session = this.requireSession(sessionId);
      this.emitChat(session, "me", text);
      if (session.replies < 2) {
        const reply = PEER_REPLIES[session.replies++ % PEER_REPLIES.length];
        session.timers.push(setTimeout(() => this.peerSays(session, reply), 1400));
      }
    },
    send_clipboard_text: ({ sessionId, text }) => {
      this.requireSession(sessionId).stream?.receiveClipboard(text);
    },
    set_clipboard_sync: ({ sessionId, enabled }) => {
      this.requireSession(sessionId).stream?.setClipboardSync(enabled);
    },

    respond_incoming: ({ requestId, accept, granted }) => this.respondIncoming(requestId, accept, granted),
    update_session_permissions: ({ sessionId, granted }) => {
      const session = this.requireSession(sessionId);
      const revoked = session.info.granted?.fileTransfer && !granted.fileTransfer;
      this.update(session, { granted });
      // §3.1: turning file transfer off cancels every transfer of the session.
      if (revoked) this.transfers.stopAll(sessionId, "not_allowed");
    },

    send_files: ({ sessionId, paths }) => {
      const session = this.requireFiles(sessionId);
      return this.transfers.send(
        sessionId,
        session.info.role,
        paths.map((path) => {
          const name = baseName(path);
          return {
            name,
            size: fakeFileSize(name),
            // A trailing separator or no extension stands for a folder; "unreadable" for a file we can't read.
            folder: /[/\\]$/.test(path) || !name.includes("."),
            unreadable: /unreadable/i.test(name),
          };
        }),
      );
    },
    choose_files_to_send: ({ sessionId }) => {
      const session = this.requireFiles(sessionId);
      const picked = PICKED_FILES[this.picks++ % PICKED_FILES.length];
      return this.transfers.send(sessionId, session.info.role, picked);
    },
    cancel_transfer: ({ sessionId, transferId }) => {
      this.requireSession(sessionId);
      this.transfers.cancel(sessionId, transferId);
    },
    reveal_transfer: ({ sessionId, transferId }) => {
      const name = this.transfers.saved(sessionId, transferId);
      console.info(`[mock] would show ~/Downloads/${name} in the file manager (selected, not opened)`);
    },
    // The browser can't show system notifications for the mock; nothing to keep.
    set_notification_labels: () => undefined,

    get_update_status: () => this.updater.get(),
    check_for_update: () => this.updater.check(),
    install_update: () => this.updater.install(),
    open_release_notes: () => {
      console.info(`[mock] would open ${this.updater.releaseNotesUrl()} in the browser`);
    },
    // Rust builds these from the counts it keeps (usage.rs); the mock shows the same shapes.
    get_usage_report: () => mockUsagePreview(this.settings),
    // Rust builds, queues and sends these (problems.rs); the mock "sends" while it is online.
    preview_problem_report: ({ draft }) => this.problems.preview(draft, this.problemFacts()),
    send_problem_report: ({ draft }) => this.problems.send(draft, this.problemFacts()),

    list_recent: () => this.recent,
    remove_recent: ({ peerId }) => {
      this.recent = this.recent.filter((r) => r.peerId !== peerId);
      save("recent", this.recent);
    },
    list_contacts: () => this.contacts,
    save_contact: ({ contact }) => {
      const exists = this.contacts.some((c) => c.peerId === contact.peerId);
      this.contacts = exists
        ? this.contacts.map((c) => (c.peerId === contact.peerId ? contact : c))
        : [...this.contacts, contact];
      save("contacts", this.contacts);
      return this.contacts;
    },
    forget_peer_key: ({ peerId }) => {
      this.forgottenKeys.add(peerId);
    },
    delete_contact: ({ peerId }) => {
      this.contacts = this.contacts.filter((c) => c.peerId !== peerId);
      save("contacts", this.contacts);
      return this.contacts;
    },
  };

  // ------------------------------------------------------------------ local / settings

  private withPort(server: string) {
    if (/^wss?:\/\//.test(server)) return server;
    return /:\d+$/.test(server) ? server : `${server}:47800`;
  }

  private setLocal(patch: Partial<LocalInfo>) {
    this.local = { ...this.local, ...patch };
    this.emitter.emit("local-info", this.local);
  }

  /** What a problem report adds (Rust: problems::facts). "Offline" in the dev menu = no internet. */
  private problemFacts() {
    return {
      version: this.local.appVersion,
      language: this.settings.language,
      unattended: this.settings.unattendedPasswordSet,
      remoteId: this.local.id ?? this.identityId,
      online: this.local.status === "online",
    };
  }

  private updateSettings(next: Settings): Settings {
    const server = next.server.trim();
    if (!/^(?:wss?:\/\/[A-Za-z0-9.-]+(?::\d{1,5})?(?:\/\S*)?|[A-Za-z0-9.-]+(?::\d{1,5})?)$/.test(server)) throw new Error("Invalid server address");
    const previous = this.settings;
    this.settings = { ...next, server, unattendedPasswordSet: previous.unattendedPasswordSet };
    save("settings", this.settings);
    if (previous.server !== server) {
      this.setLocal({ server: this.withPort(server), status: "connecting", displayName: this.settings.displayName });
      setTimeout(() => this.setLocal({ status: "online" }), 900);
    } else if (previous.displayName !== this.settings.displayName) {
      this.setLocal({ displayName: this.settings.displayName });
    }
    return this.settings;
  }

  // ------------------------------------------------------------------ viewer sessions

  private requireSession(sessionId: string): MockSession {
    const session = this.sessions.get(sessionId);
    if (!session) throw new Error("Unknown session");
    return session;
  }

  /** Like Rust: file commands need a connected session with `fileTransfer` granted. */
  private requireFiles(sessionId: string): MockSession {
    const session = this.requireSession(sessionId);
    if (session.info.state !== "connected") throw new Error("The session is not connected");
    if (!session.info.granted?.fileTransfer) throw new Error("File transfer is not allowed in this session");
    return session;
  }

  onFileDrag(handler: (event: FileDragEvent) => void): () => void {
    // One entry per subscription, like Tauri (see MockEmitter.on): StrictMode
    // subscribes the same function twice and unsubscribes once.
    const entry = (event: FileDragEvent) => handler(event);
    this.dragHandlers.add(entry);
    return () => {
      this.dragHandlers.delete(entry);
    };
  }

  private update(session: MockSession, patch: Partial<SessionInfo>) {
    session.info = { ...session.info, ...patch };
    this.emitter.emit("session-updated", session.info);
  }

  private later(session: MockSession, ms: number, fn: () => void) {
    session.timers.push(setTimeout(fn, ms));
  }

  private connect(peerId: string, password: string | null): SessionInfo {
    if (!/^[1-9]\d{8}$/.test(peerId)) throw new Error("Invalid address");
    if (peerId === this.local.id) throw new Error("You can't connect to this device itself");
    if (this.local.status !== "online") throw new Error("Not connected to the rendezvous server");

    const session: MockSession = {
      info: {
        sessionId: uid("view"),
        role: "viewer",
        peerId,
        peerName: null,
        peerOs: null,
        state: "connecting",
        reason: null,
        reasonCode: null,
        attemptsLeft: null,
        peerFingerprint: null,
        granted: null,
        startedMs: Date.now(),
      },
      timers: [],
      stream: null,
      channel: null,
      statsTimer: null,
      wrongAttempts: 0,
      quality: this.settings.quality,
      replies: 0,
    };
    this.sessions.set(session.info.sessionId, session);

    this.later(session, 900, () => this.afterHandshake(session, password));
    return session.info;
  }

  private afterHandshake(session: MockSession, password: string | null) {
    const { peerId } = session.info;
    if (peerId === SCENARIO.offline) {
      this.fail(session, "peer_offline", "Peer is not registered with the rendezvous server");
      return;
    }
    if (peerId === SCENARIO.identity && !this.forgottenKeys.has(peerId)) {
      this.fail(session, "identity_changed", "Peer key differs from the pinned key");
      return;
    }
    const hello = { peerName: fakePeerName(peerId), peerOs: fakePeerOs(peerId), peerFingerprint: randomFingerprint() };

    if (peerId === SCENARIO.password) {
      if (password === MOCK_PASSWORD) {
        this.update(session, { ...hello, state: "authenticating" });
        this.later(session, 500, () => this.connected(session));
      } else {
        if (password) session.wrongAttempts++;
        this.update(session, {
          ...hello,
          state: "authenticating",
          ...(password ? this.wrongPassword(session) : this.passwordRequired()),
        });
      }
      return;
    }

    if (peerId === SCENARIO.reject) {
      this.update(session, { ...hello, state: "awaiting_accept" });
      this.later(session, 2500, () => this.fail(session, "declined", "Remote user declined the request"));
      return;
    }

    if (password) {
      // Unattended access: accepted by password, no prompt on the other side.
      this.update(session, { ...hello, state: "authenticating" });
      this.later(session, 500, () => this.connected(session));
      return;
    }

    this.update(session, { ...hello, state: "awaiting_accept" });
    this.later(session, 2000, () => this.connected(session));
  }

  private passwordRequired(): Partial<SessionInfo> {
    return { reason: "Password required", reasonCode: "password_required", attemptsLeft: null };
  }

  private wrongPassword(session: MockSession): Partial<SessionInfo> {
    const left = 3 - session.wrongAttempts;
    return { reason: `Wrong password (${left} left)`, reasonCode: "wrong_password", attemptsLeft: left };
  }

  private submitPassword(sessionId: string, password: string) {
    const session = this.requireSession(sessionId);
    if (session.info.state !== "authenticating") throw new Error("This session is not waiting for a password");
    // authenticating + no reasonCode = the check is in progress.
    this.update(session, { reason: null, reasonCode: null, attemptsLeft: null });
    this.later(session, 500, () => {
      if (password === MOCK_PASSWORD) {
        this.connected(session);
        return;
      }
      session.wrongAttempts++;
      if (session.wrongAttempts >= 3) this.fail(session, "too_many_attempts", "Too many wrong password attempts");
      else this.update(session, this.wrongPassword(session));
    });
  }

  private connected(session: MockSession) {
    if (!this.sessions.has(session.info.sessionId)) return;
    const viewOnly = session.info.peerId === SCENARIO.viewOnly;
    const granted: Permissions = viewOnly
      ? { view: true, controlInput: false, clipboard: false, fileTransfer: false }
      : { ...FULL_PERMISSIONS };
    this.update(session, { state: "connected", reason: null, reasonCode: null, attemptsLeft: null, granted });

    try {
      session.stream = new SyntheticStream(session.info.peerName ?? session.info.peerId, session.quality);
      session.stream.setClipboardSync(granted.clipboard);
      const channel = session.channel;
      if (channel) {
        session.stream.setSink((packet) => {
          if (!channel.closed) channel.onmessage(packet);
        });
      }
    } catch (error) {
      console.warn("[mock] synthetic video unavailable", error);
    }
    this.emitter.emit("session-displays", { sessionId: session.info.sessionId, displays: MOCK_DISPLAYS, active: 0 });

    session.statsTimer = setInterval(() => {
      const stats = session.stream?.takeStats() ?? { frames: 0, bytes: 0 };
      this.emitter.emit("session-stats", {
        sessionId: session.info.sessionId,
        fps: stats.frames,
        kbps: Math.round((stats.bytes * 8) / 1000),
        latencyMs: 18 + Math.round(Math.random() * 22),
      });
    }, 1000);

    this.touchRecent(session);
    this.later(session, 1500, async () => {
      const thumbnail = (await session.stream?.thumbnail()) ?? null;
      if (thumbnail) this.touchRecent(session, thumbnail);
    });

    if (session.info.peerId === SCENARIO.drop) {
      this.later(session, 20_000, () => this.close(session, "connection_lost", "No heartbeat from peer for 10 s"));
    }
  }

  private touchRecent(session: MockSession, thumbnail?: string) {
    const { peerId, peerName, peerOs } = session.info;
    const previous = this.recent.find((r) => r.peerId === peerId);
    const entry: RecentSession = {
      peerId,
      peerName,
      os: peerOs,
      lastConnectedMs: Date.now(),
      thumbnail: thumbnail ?? previous?.thumbnail ?? null,
      // It just answered, so it is reachable.
      online: true,
    };
    this.recent = [entry, ...this.recent.filter((r) => r.peerId !== peerId)].slice(0, 24);
    save("recent", this.recent);
    this.contacts = this.contacts.map((c) => (c.peerId === peerId ? { ...c, lastConnectedMs: Date.now() } : c));
    save("contacts", this.contacts);
  }

  private teardown(session: MockSession) {
    for (const timer of session.timers) clearTimeout(timer);
    session.timers = [];
    if (session.statsTimer) clearInterval(session.statsTimer);
    session.statsTimer = null;
    session.stream?.stop();
    session.stream = null;
    if (session.channel) session.channel.closed = true;
  }

  // `reason` is English diagnostic text, as from Rust; the UI shows `reasonCode`.
  private fail(session: MockSession, code: SessionReasonCode, reason: string) {
    this.finish(session, "failed", code, reason);
  }

  private close(session: MockSession, code: SessionReasonCode, reason: string) {
    this.finish(session, "closed", code, reason);
  }

  private finish(session: MockSession, state: SessionState, reasonCode: SessionReasonCode, reason: string) {
    if (!this.sessions.has(session.info.sessionId)) return;
    this.teardown(session);
    this.update(session, { state, reason, reasonCode, attemptsLeft: null });
    this.sessions.delete(session.info.sessionId);
    // §3.1: the session ending fails every unfinished transfer with connection_lost.
    this.transfers.close(session.info.sessionId);
  }

  private endSession(sessionId: string, code: SessionReasonCode, reason: string) {
    const session = this.sessions.get(sessionId);
    if (session) this.close(session, code, reason);
  }

  private emitChat(session: MockSession, from: ChatMessage["from"], text: string) {
    this.emitter.emit("session-chat", { sessionId: session.info.sessionId, from, text, ts: Date.now() });
  }

  private peerSays(session: MockSession, text: string) {
    if (this.sessions.has(session.info.sessionId)) this.emitChat(session, "peer", text);
  }

  // ------------------------------------------------------------------ host side

  private simulateIncoming(withdrawAfterMs?: number) {
    if (!this.settings.acceptIncoming) {
      console.info("[mock] incoming connections are disabled in settings; request rejected");
      return;
    }
    const peer = INCOMING_PEERS[this.incomingCounter++ % INCOMING_PEERS.length];
    const request: IncomingRequest = {
      requestId: uid("req"),
      peerId: randomPeerId(),
      peerName: peer.name,
      peerOs: peer.os,
      requested: { ...FULL_PERMISSIONS },
      expiresMs: Date.now() + ACCEPT_TIMEOUT_MS,
    };
    const timeout = withdrawAfterMs ?? ACCEPT_TIMEOUT_MS;
    const timer = setTimeout(() => {
      this.incoming.delete(request.requestId);
      this.emitter.emit("incoming-cancelled", { requestId: request.requestId });
    }, timeout);
    this.incoming.set(request.requestId, { request, timer });
    this.emitter.emit("incoming-request", request);
  }

  private respondIncoming(requestId: string, accept: boolean, granted: Permissions | null) {
    const pending = this.incoming.get(requestId);
    if (!pending) throw new Error("The request is no longer pending");
    clearTimeout(pending.timer);
    this.incoming.delete(requestId);
    if (!accept) return;

    const { request } = pending;
    const session: MockSession = {
      info: {
        sessionId: uid("host"),
        role: "host",
        peerId: request.peerId,
        peerName: request.peerName,
        peerOs: request.peerOs,
        state: "connected",
        reason: null,
        reasonCode: null,
        attemptsLeft: null,
        peerFingerprint: randomFingerprint(),
        granted: granted ?? this.settings.defaultPermissions,
        startedMs: Date.now(),
      },
      timers: [],
      stream: null,
      channel: null,
      statsTimer: null,
      wrongAttempts: 0,
      quality: this.settings.quality,
      replies: 0,
    };
    this.sessions.set(session.info.sessionId, session);
    this.emitter.emit("session-updated", session.info);
  }
}

/** A plausible `get_usage_report` answer: yesterday's report and today's counts so far. */
function mockUsagePreview(settings: Settings): UsagePreview {
  const destination = "https://dash.lab.koompi.com/api/public/remote/usage";
  if (!settings.usageCounts) return { sends: true, destination, report: null, today: null };
  const day = (offset: number) => {
    const d = new Date(Date.now() + offset * 86_400_000);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  };
  const yesterday = {
    day: day(-1),
    app_minutes: 95,
    hosted: 2,
    hosted_minutes: 30,
    viewed: 1,
    viewed_minutes: 12,
    relayed: 3,
    failed: { peer_offline: 2 },
  };
  const report = {
    schema: 1,
    install: "9f2c4e8a1b3d5f7092e4c6a8b0d2f416",
    version: "0.1.6",
    os: "macos",
    language: settings.language,
    days: [yesterday],
  };
  const today = { ...yesterday, day: day(0), app_minutes: 14, hosted: 0, hosted_minutes: 0, relayed: 1, failed: {} };
  return { sends: true, destination, report: JSON.stringify(report, null, 2), today: JSON.stringify(today, null, 2) };
}
