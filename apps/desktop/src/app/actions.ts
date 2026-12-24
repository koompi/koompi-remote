import { toast } from "@heroui/react";
import { getT, reasonText, type Strings } from "../i18n";
import { en } from "../i18n/en";
import {
  errorMessage,
  invoke,
  listen,
  type ChatMessage,
  type Contact,
  type IncomingRequest,
  type InputEvent,
  type OsPermissions,
  type Permissions,
  type ProblemDraft,
  type Quality,
  type SessionInfo,
  type Settings,
  type Unlisten,
} from "../lib/bridge";
import { clockTime, displayPeerId } from "../lib/format";
import { isLinux } from "../lib/platform";
import type { ScaleMode } from "../lib/video/geometry";
import { rememberError } from "./errorLog";
import { ADMIN_ASK_KEY, HOME_TAB, appStore, omit, type DevicesTab, type DockPanel, type SessionView, type SettingsTab } from "./store";

const { get, set } = appStore;

/** Passwords used for a session, kept only in memory so "Retry" can reuse them. */
const connectArgs = new Map<string, { peerId: string; password: string | null }>();
/** Sessions whose tab the user closed, and host sessions that ended: late events for them are ignored. */
const dismissed = new Set<string>();

/** The session's tab was closed (or its host session ended): ignore late events for it. */
export function isDismissed(sessionId: string): boolean {
  return dismissed.has(sessionId);
}

// ---------------------------------------------------------------- helpers

/** A toast title, picked from the strings so the error log can keep it in English (errorLog.ts). */
export type ErrorTitle = (t: Strings) => string;

/** A red toast; remembered (in English, memory only) for Report a Problem…. */
export function notifyError(title: ErrorTitle, error?: unknown) {
  const detail = error === undefined ? undefined : errorMessage(error);
  rememberError(title, detail);
  toast.danger(title(getT()), detail === undefined ? undefined : { description: detail });
}

async function attempt<T>(title: ErrorTitle, fn: () => Promise<T>): Promise<T | undefined> {
  try {
    return await fn();
  } catch (error) {
    notifyError(title, error);
    return undefined;
  }
}

export function sessionLabel(info: Pick<SessionInfo, "peerId" | "peerName">): string {
  const contact = get().contacts.find((c) => c.peerId === info.peerId);
  return contact?.alias || info.peerName || displayPeerId(info.peerId);
}

function isLive(info: SessionInfo | undefined) {
  return !!info && info.state !== "closed" && info.state !== "failed";
}

function defaultView(info: SessionInfo): SessionView {
  return {
    scale: "fit",
    quality: get().settings?.quality ?? "balanced",
    clipboardSync: info.granted?.clipboard ?? true,
    chatOpen: false,
    panel: null,
  };
}

function patchView(sessionId: string, patch: Partial<SessionView>) {
  set((s) => {
    const current = s.views[sessionId];
    if (!current) return {};
    return { views: { ...s.views, [sessionId]: { ...current, ...patch } } };
  });
}

// ---------------------------------------------------------------- bootstrap

export async function bootstrap(): Promise<Unlisten> {
  const unlisteners = await Promise.all([
    listen("local-info", (localInfo) => set({ localInfo })),
    listen("session-updated", onSessionUpdated),
    listen("session-displays", ({ sessionId, displays, active }) => {
      if (dismissed.has(sessionId)) return;
      set((s) => ({ displays: { ...s.displays, [sessionId]: { displays, active } } }));
    }),
    listen("session-stats", (stats) => {
      if (dismissed.has(stats.sessionId)) return;
      set((s) => ({ stats: { ...s.stats, [stats.sessionId]: stats } }));
      // Linux asks about the screen when somebody connects, so the answer comes
      // during a session: the notice on Home must not keep asking for it.
      const { osPermissions, sessions } = get();
      const unanswered = osPermissions?.screenRecording === "not_determined";
      if (unanswered && isLinux() && sessions[stats.sessionId]?.role === "host") void refreshPermissions();
    }),
    listen("session-chat", onChat),
    listen("open-chat", ({ sessionId }) => {
      if (get().sessions[sessionId] && !dismissed.has(sessionId)) openChat(sessionId);
    }),
    // "session-clipboard" is not subscribed: Rust's ClipboardSync applies
    // remote clipboard text to the OS clipboard itself.
    listen("incoming-request", (request) =>
      set((s) => ({ incoming: [...s.incoming.filter((r) => r.requestId !== request.requestId), request] })),
    ),
    listen("incoming-cancelled", ({ requestId }) => {
      const wasPending = get().incoming.some((r) => r.requestId === requestId);
      set((s) => ({ incoming: s.incoming.filter((r) => r.requestId !== requestId) }));
      if (wasPending) toast.warning(getT().incoming.cancelled);
    }),
    listen("auth-failed", ({ peerId, peerName, failures, lockedUntilMs }) => {
      const t = getT();
      const id = displayPeerId(peerId);
      const who = peerName ? `${peerName} (${id})` : id;
      const lines = [t.authFailed.attempts(failures)];
      if (lockedUntilMs) lines.push(t.authFailed.locked(clockTime(lockedUntilMs)));
      toast.warning(t.authFailed.title(who), { description: lines.join(" · ") });
    }),
  ]);

  const [localInfo, settings, sessions, recent, contacts, osPermissions, admin] = await Promise.allSettled([
    invoke("get_local_info"),
    invoke("get_settings"),
    invoke("list_sessions"),
    invoke("list_recent"),
    invoke("list_contacts"),
    invoke("get_os_permissions"),
    invoke("get_admin_status"),
  ]);
  const value = <T,>(result: PromiseSettledResult<T>) => (result.status === "fulfilled" ? result.value : null);
  const failed = [localInfo, settings, sessions].find((r) => r.status === "rejected");
  if (failed && failed.status === "rejected") notifyError((t) => t.errors.loadFailed, failed.reason);

  const sessionList = value(sessions) ?? [];
  set((s) => ({
    booted: true,
    localInfo: value(localInfo) ?? s.localInfo,
    settings: value(settings),
    recent: value(recent) ?? [],
    contacts: value(contacts) ?? [],
    osPermissions: value(osPermissions),
    admin: value(admin) ?? s.admin,
    sessions: Object.fromEntries(sessionList.map((info) => [info.sessionId, info])),
    // Every viewer session Rust still lists gets a tab — including one that
    // already failed before this window loaded (e.g. a command-line launch
    // refused with identity_changed): the user must see why. Closed tabs are
    // dismissed in Rust (closeTab → disconnect), so they don't come back.
    tabs: sessionList.filter((info) => info.role === "viewer").map((info) => info.sessionId),
    views: Object.fromEntries(
      sessionList.filter((info) => info.role === "viewer").map((info) => [info.sessionId, defaultView(info)]),
    ),
  }));
  // A session that already exists at boot (e.g. started from the command line:
  // `koompi-remote 123456789`) gets focus, like one the user just opened.
  const launched = get().tabs.at(-1);
  if (launched) selectNewTab(launched);

  return () => {
    for (const unlisten of unlisteners) unlisten();
  };
}

function onSessionUpdated(info: SessionInfo) {
  if (dismissed.has(info.sessionId)) return;
  const previous = get().sessions[info.sessionId];

  if (info.role === "host") {
    if (!isLive(info)) {
      closeChatToasts(info.sessionId);
      // Over for good: Rust's late `file-transfer` failures (connection_lost)
      // for it are covered by the "session ended" toast below.
      dismissed.add(info.sessionId);
      if (isLinux()) void refreshPermissions();
      set((s) => ({
        sessions: omit(s.sessions, info.sessionId),
        chat: omit(s.chat, info.sessionId),
        unread: omit(s.unread, info.sessionId),
        hostChat: s.hostChat === info.sessionId ? null : s.hostChat,
        transfers: omit(s.transfers, info.sessionId),
        hostFiles: s.hostFiles === info.sessionId ? null : s.hostFiles,
      }));
      // A declined/expired prompt never connected: no "session ended" toast for it.
      if (previous?.state === "connected") {
        const t = getT();
        toast(t.hostBanner.ended(sessionLabel(info)), {
          description: info.reasonCode ? reasonText(t, info) : undefined,
        });
      }
      return;
    }
    set((s) => ({ sessions: { ...s.sessions, [info.sessionId]: info } }));
    return;
  }

  set((s) => {
    // Dismissed sessions were filtered above, so an unknown one — even if it
    // already ended — is a session this window hasn't shown yet.
    const tabs = s.tabs.includes(info.sessionId) ? s.tabs : [...s.tabs, info.sessionId];
    const views = s.views[info.sessionId] ? s.views : { ...s.views, [info.sessionId]: defaultView(info) };
    return {
      sessions: { ...s.sessions, [info.sessionId]: info },
      tabs,
      views,
      stats: isLive(info) ? s.stats : omit(s.stats, info.sessionId),
    };
  });

  // A failed connection is shown (in its tab or as a toast): remember it for Report a Problem…,
  // in English and without the other device's name (errorLog.ts).
  if (info.state === "failed" && previous?.state !== "failed") {
    rememberError("Couldn't connect", reasonText(en, info));
  }

  // A session that fails or ends in a tab that isn't in front gets a toast.
  if (previous && isLive(previous) && !isLive(info) && get().activeTab !== info.sessionId) {
    const t = getT();
    const who = sessionLabel(info);
    const description = info.reasonCode ? reasonText(t, info) : undefined;
    if (info.state === "failed") toast.danger(t.session.failedToast(who), { description });
    else toast(t.session.endedToast(who), { description });
  }

  // A viewer session this window didn't start (command-line launch) still gets focus.
  if (!previous) selectNewTab(info.sessionId);

  if (info.state === "connected" && previous?.state !== "connected") {
    if (info.granted && !info.granted.clipboard) patchView(info.sessionId, { clipboardSync: false });
    void refreshRecent();
  }
  if ((info.state === "closed" || info.state === "failed") && previous?.state === "connected") {
    void refreshRecent();
  }
}

/** Open "new message" toasts per session, closed once its chat opens or it ends. */
const chatToasts = new Map<string, string[]>();

function closeChatToasts(sessionId: string) {
  for (const key of chatToasts.get(sessionId) ?? []) toast.close(key);
  chatToasts.delete(sessionId);
}

function onChat(message: ChatMessage) {
  if (dismissed.has(message.sessionId)) return;
  const state = get();
  const host = isHostSession(message.sessionId);
  const visible = host
    ? state.hostChat === message.sessionId
    : state.activeTab === message.sessionId && state.views[message.sessionId]?.chatOpen;
  set((s) => ({
    chat: { ...s.chat, [message.sessionId]: [...(s.chat[message.sessionId] ?? []), message] },
    unread:
      message.from === "peer" && !visible
        ? { ...s.unread, [message.sessionId]: (s.unread[message.sessionId] ?? 0) + 1 }
        : s.unread,
  }));
  // A toast unless the message can already be seen: a host with that chat open, or a
  // viewer in that session's tab (its dock shows the unread count).
  if (message.from === "peer" && (host ? !visible : state.activeTab !== message.sessionId)) {
    const info = state.sessions[message.sessionId];
    const key = toast(getT().chat.newMessage(info ? sessionLabel(info) : getT().common.unknown), {
      description: message.text,
      actionProps: {
        children: getT().chat.open,
        variant: "secondary",
        onPress: () => openChat(message.sessionId),
      },
    });
    chatToasts.set(message.sessionId, [...(chatToasts.get(message.sessionId) ?? []), key]);
  }
}

// ---------------------------------------------------------------- tabs & sessions

export function selectTab(tab: string) {
  set((s) => (tab === HOME_TAB || s.tabs.includes(tab) ? { activeTab: tab } : {}));
}

/** Home itself, in the Home tab (the menu bar's Home, ⌘1, Back on the products page). */
export function showHome() {
  set({ activeTab: HOME_TAB, homePage: "home" });
}

/** The KOOMPI products page, in the Home tab ("See all" in More from KOOMPI, the menu bar, About). */
export function showProducts() {
  set({ activeTab: HOME_TAB, homePage: "products", settingsOpen: false });
}

/**
 * Select a tab that is being added in the same update, one tick later.
 * HeroUI's tab indicator is a React Aria SharedElement; if a tab mounts
 * already selected, StrictMode's double effect leaves its FLIP `translate`
 * stuck (dev only), painting the indicator over the previous tab. Mounting
 * first and selecting after avoids that and keeps the slide animation.
 */
function selectNewTab(tab: string) {
  setTimeout(() => selectTab(tab), 0);
}

export async function connect(peerId: string, password: string | null): Promise<boolean> {
  const state = get();
  if (peerId === state.localInfo?.id) {
    notifyError((t) => t.errors.selfConnect);
    return false;
  }
  // One live tab per peer: focus it instead of opening a duplicate.
  const existing = state.tabs.find((id) => state.sessions[id]?.peerId === peerId && isLive(state.sessions[id]));
  if (existing) {
    selectTab(existing);
    return true;
  }
  // Right after start-up the device is still registering with the rendezvous
  // server; give it a moment instead of failing the first click.
  if (get().localInfo?.status !== "offline") await waitForOnline(5000);
  try {
    const info = await invoke("connect", { peerId, password: password || null });
    connectArgs.set(info.sessionId, { peerId, password: password || null });
    set((s) => ({
      sessions: { ...s.sessions, [info.sessionId]: s.sessions[info.sessionId] ?? info },
      tabs: s.tabs.includes(info.sessionId) ? s.tabs : [...s.tabs, info.sessionId],
      views: s.views[info.sessionId] ? s.views : { ...s.views, [info.sessionId]: defaultView(info) },
    }));
    selectNewTab(info.sessionId);
    return true;
  } catch (error) {
    notifyError((t) => t.errors.connectFailed, error);
    return false;
  }
}

/** Resolves once the rendezvous status is "online" (or after `timeoutMs`). */
function waitForOnline(timeoutMs: number): Promise<void> {
  if (get().localInfo?.status === "online") return Promise.resolve();
  return new Promise((resolve) => {
    const done = () => {
      clearTimeout(timer);
      unsubscribe();
      resolve();
    };
    const timer = setTimeout(done, timeoutMs);
    const unsubscribe = appStore.subscribe(() => {
      if (get().localInfo?.status === "online") done();
    });
  });
}

function forget(sessionId: string) {
  dismissed.add(sessionId);
  closeChatToasts(sessionId);
  connectArgs.delete(sessionId);
  set((s) => ({
    sessions: omit(s.sessions, sessionId),
    displays: omit(s.displays, sessionId),
    stats: omit(s.stats, sessionId),
    chat: omit(s.chat, sessionId),
    unread: omit(s.unread, sessionId),
    views: omit(s.views, sessionId),
    hostChat: s.hostChat === sessionId ? null : s.hostChat,
    transfers: omit(s.transfers, sessionId),
    hostFiles: s.hostFiles === sessionId ? null : s.hostFiles,
  }));
}

/** Close a viewer tab, disconnecting first if the session is still live. */
export function closeTab(sessionId: string) {
  const state = get();
  const info = state.sessions[sessionId];
  if (isLive(info)) {
    invoke("disconnect", { sessionId }).catch((error) => notifyError((t) => t.errors.failed.disconnect, error));
  } else {
    // An ended session stays in Rust's list until dismissed; release it so a
    // reload doesn't bring the tab back.
    invoke("disconnect", { sessionId }).catch(() => {});
  }
  const index = state.tabs.indexOf(sessionId);
  const tabs = state.tabs.filter((id) => id !== sessionId);
  const activeTab =
    state.activeTab === sessionId ? (tabs[Math.min(index, tabs.length - 1)] ?? HOME_TAB) : state.activeTab;
  set({ tabs, activeTab, fullscreen: activeTab === HOME_TAB ? false : state.fullscreen });
  forget(sessionId);
}

/** Retry a failed/closed session in the same tab position. */
export async function retry(sessionId: string) {
  const state = get();
  const info = state.sessions[sessionId];
  if (!info) return;
  const args = connectArgs.get(sessionId) ?? { peerId: info.peerId, password: null };
  try {
    const next = await invoke("connect", { peerId: args.peerId, password: args.password });
    connectArgs.set(next.sessionId, args);
    // Mount the new tab next to the old one first, then swap (see selectNewTab).
    set((s) => {
      const at = s.tabs.indexOf(sessionId);
      const tabs = s.tabs.includes(next.sessionId)
        ? s.tabs
        : at < 0
          ? [...s.tabs, next.sessionId]
          : [...s.tabs.slice(0, at + 1), next.sessionId, ...s.tabs.slice(at + 1)];
      return {
        sessions: { ...s.sessions, [next.sessionId]: s.sessions[next.sessionId] ?? next },
        tabs,
        views: { ...s.views, [next.sessionId]: s.views[sessionId] ?? defaultView(next) },
      };
    });
    setTimeout(() => {
      const wasActive = get().activeTab === sessionId;
      set((s) => ({
        tabs: s.tabs.filter((id) => id !== sessionId),
        activeTab: wasActive ? next.sessionId : s.activeTab,
      }));
      forget(sessionId);
      invoke("disconnect", { sessionId }).catch(() => {}); // dismiss the old ended session in Rust
    }, 0);
  } catch (error) {
    notifyError((t) => t.errors.connectFailed, error);
  }
}

/**
 * After an identity_changed warning the user confirmed: drop the pinned key
 * of the peer and connect again (the new key gets pinned).
 */
export async function trustNewKeyAndRetry(sessionId: string) {
  const info = get().sessions[sessionId];
  if (!info) return;
  try {
    await invoke("forget_peer_key", { peerId: info.peerId });
  } catch (error) {
    notifyError((t) => t.errors.failed.forgetKey, error);
    return;
  }
  await retry(sessionId);
}

export async function submitPassword(sessionId: string, password: string) {
  const args = connectArgs.get(sessionId);
  if (args) connectArgs.set(sessionId, { ...args, password });
  try {
    await invoke("submit_password", { sessionId, password });
  } catch (error) {
    notifyError((t) => t.errors.failed.sendPassword, error);
  }
}

export function sendInput(sessionId: string, events: InputEvent[]) {
  if (events.length === 0) return;
  invoke("send_input", { sessionId, events }).catch((error) => console.warn("send_input failed", error));
}

export function selectDisplay(sessionId: string, index: number) {
  set((s) => {
    const current = s.displays[sessionId];
    return current ? { displays: { ...s.displays, [sessionId]: { ...current, active: index } } } : {};
  });
  void attempt((t) => t.errors.failed.switchDisplay, () => invoke("select_display", { sessionId, index }));
}

export function setQuality(sessionId: string, quality: Quality) {
  patchView(sessionId, { quality });
  void attempt((t) => t.errors.failed.changeQuality, () =>
    invoke("set_session_quality", { sessionId, quality }),
  );
}

export function setScale(sessionId: string, scale: ScaleMode) {
  patchView(sessionId, { scale });
}

export async function setClipboardSync(sessionId: string, enabled: boolean) {
  patchView(sessionId, { clipboardSync: enabled });
  try {
    await invoke("set_clipboard_sync", { sessionId, enabled });
  } catch (error) {
    patchView(sessionId, { clipboardSync: !enabled });
    notifyError((t) => t.errors.failed.clipboardSync, error);
  }
}

export async function sendClipboardText(sessionId: string) {
  let text = "";
  try {
    text = await navigator.clipboard.readText();
  } catch (error) {
    notifyError((t) => t.keys.clipboardUnavailable, error);
    return;
  }
  if (!text) {
    toast.warning(getT().keys.clipboardEmpty);
    return;
  }
  const ok = await attempt((t) => t.errors.failed.sendClipboard, async () => {
    await invoke("send_clipboard_text", { sessionId, text });
    return true;
  });
  if (ok) toast.success(getT().keys.clipboardSent);
}

/** Host sessions (someone connected to this device) live in the banner, not in a tab. */
function isHostSession(sessionId: string) {
  return get().sessions[sessionId]?.role === "host";
}

/** Open (or close, with null) one of the session dock's popovers. */
export function setDockPanel(sessionId: string, panel: DockPanel | null) {
  patchView(sessionId, { panel });
}

export function openChat(sessionId: string) {
  if (!isHostSession(sessionId)) selectTab(sessionId);
  setChatOpen(sessionId, true);
}

export function setChatOpen(sessionId: string, chatOpen: boolean) {
  if (isHostSession(sessionId)) {
    set((s) => ({ hostChat: chatOpen ? sessionId : s.hostChat === sessionId ? null : s.hostChat }));
  } else {
    patchView(sessionId, { chatOpen });
  }
  if (chatOpen) {
    set((s) => ({ unread: omit(s.unread, sessionId) }));
    closeChatToasts(sessionId);
  }
}

export async function sendChat(sessionId: string, text: string): Promise<boolean> {
  const trimmed = text.trim();
  if (!trimmed) return false;
  // The message is shown when Rust echoes it back as a `session-chat` event (from: "me").
  const ok = await attempt((t) => t.errors.failed.sendChat, async () => {
    await invoke("send_chat", { sessionId, text: trimmed });
    return true;
  });
  return ok ?? false;
}

export function setFullscreen(fullscreen: boolean) {
  set({ fullscreen });
}

// ---------------------------------------------------------------- host side

export async function respondIncoming(request: IncomingRequest, accept: boolean, granted: Permissions | null) {
  set((s) => ({ incoming: s.incoming.filter((r) => r.requestId !== request.requestId) }));
  try {
    await invoke("respond_incoming", { requestId: request.requestId, accept, granted: accept ? granted : null });
  } catch (error) {
    // A dismiss that races with Rust's own timeout is not worth an error.
    if (accept) notifyError((t) => t.errors.failed.accept, error);
  }
}

export async function updateHostPermissions(sessionId: string, granted: Permissions) {
  const previous = get().sessions[sessionId];
  if (!previous) return;
  set((s) => ({ sessions: { ...s.sessions, [sessionId]: { ...previous, granted } } }));
  try {
    await invoke("update_session_permissions", { sessionId, granted });
  } catch (error) {
    set((s) => ({ sessions: { ...s.sessions, [sessionId]: previous } }));
    notifyError((t) => t.errors.failed.updatePermissions, error);
  }
}

export function endHostSession(sessionId: string) {
  void attempt((t) => t.errors.failed.endSession, () => invoke("disconnect", { sessionId }));
}

// ---------------------------------------------------------------- settings

export async function updateSettings(patch: Partial<Settings>): Promise<boolean> {
  const previous = get().settings;
  if (!previous) return false;
  const next = { ...previous, ...patch };
  set({ settings: next });
  try {
    const saved = await invoke("update_settings", { settings: next });
    set({ settings: saved });
    return true;
  } catch (error) {
    set({ settings: previous });
    notifyError((t) => t.errors.failed.save, error);
    return false;
  }
}

export async function setUnattendedPassword(password: string | null): Promise<boolean> {
  try {
    await invoke("set_unattended_password", { password });
    const settings = await invoke("get_settings");
    set({ settings });
    toast.success(password === null ? getT().settings.passwordCleared : getT().passwordDialog.saved);
    return true;
  } catch (error) {
    notifyError((t) => t.errors.failed.savePassword, error);
    return false;
  }
}

export function openSettings(tab: SettingsTab = "general") {
  set({ settingsOpen: true, settingsTab: tab });
}

export function closeSettings() {
  set({ settingsOpen: false });
}

export function setSettingsTab(settingsTab: SettingsTab) {
  set({ settingsTab });
}

export function setUnattendedDialogOpen(unattendedDialogOpen: boolean) {
  set({ unattendedDialogOpen });
}

/** Report a Problem… (Settings › About, Help › Report a Problem…): opens over whatever is showing. */
export function setReportProblemOpen(reportProblemOpen: boolean) {
  set({ reportProblemOpen });
}

/**
 * Send button of Report a Problem… (docs/ARCHITECTURE.md §5.7): Rust queues the report and
 * tries to send it. A toast says whether KOOMPI has it or it waits on this computer. False
 * when it couldn't be queued (or the admin refused it): the dialog stays open.
 */
export async function sendProblemReport(draft: ProblemDraft, sends: boolean): Promise<boolean> {
  try {
    const result = await invoke("send_problem_report", { draft });
    const t = getT();
    if (result === "sent") toast.success(t.problems.sent, { description: t.problems.sentHint });
    else toast(t.problems.queued, { description: sends ? t.problems.queuedHint : t.problems.queuedDevBuild });
    return true;
  } catch (error) {
    notifyError((t) => t.problems.failed, error);
    return false;
  }
}

export async function refreshPermissions() {
  try {
    const osPermissions: OsPermissions = await invoke("get_os_permissions");
    set({ osPermissions });
  } catch (error) {
    console.warn("get_os_permissions failed", error);
  }
}

/**
 * "Try again" on the offline notice. Rust keeps retrying the rendezvous
 * server on its own; this asks for the status now, so the notice clears as
 * soon as the server is back. (There is no command to force a new attempt.)
 */
export async function refreshLocalInfo() {
  try {
    set({ localInfo: await invoke("get_local_info") });
  } catch (error) {
    console.warn("get_local_info failed", error);
  }
}

export async function openPermissionSettings(kind: keyof OsPermissions) {
  await attempt((t) => t.errors.failed.openSettings, () => invoke("open_os_permission_settings", { kind }));
  setTimeout(() => void refreshPermissions(), 1600);
}

export function setAdminRestartOpen(adminRestartOpen: boolean) {
  set({ adminRestartOpen });
}

/** Windows asks the user first; on Yes the app closes and comes back as administrator, every time where it can. */
export async function restartAsAdmin() {
  const started = await attempt((t) => t.errors.failed.restartAsAdmin, () =>
    invoke("restart_as_admin", { always: get().admin.canAlways }),
  );
  if (started === false) toast(getT().admin.declined);
}

export async function setAdminAlways(on: boolean) {
  const admin = await attempt((t) => t.errors.failed.adminAlways, () => invoke("set_admin_always", { on }));
  if (admin) set({ admin });
}

/** "Not now": the question does not come back; Settings and the host banner still offer it. */
export function dismissAdminAsk() {
  localStorage.setItem(ADMIN_ASK_KEY, "1");
  set({ adminAskDismissed: true });
}

export function dismissPermissionsBanner() {
  set({ permissionsBannerDismissed: true });
}

// ---------------------------------------------------------------- recent & contacts

export async function refreshRecent() {
  try {
    set({ recent: await invoke("list_recent") });
  } catch (error) {
    console.warn("list_recent failed", error);
  }
}

export async function removeRecent(peerId: string) {
  set((s) => ({ recent: s.recent.filter((r) => r.peerId !== peerId) }));
  const ok = await attempt((t) => t.errors.failed.remove, async () => {
    await invoke("remove_recent", { peerId });
    return true;
  });
  if (ok) toast(getT().recent.removed);
  else void refreshRecent();
}

export async function saveContact(contact: Contact): Promise<boolean> {
  const contacts = await attempt((t) => t.errors.failed.save, () => invoke("save_contact", { contact }));
  if (!contacts) return false;
  set({ contacts });
  return true;
}

export async function deleteContact(peerId: string) {
  const contacts = await attempt((t) => t.errors.failed.delete, () => invoke("delete_contact", { peerId }));
  if (contacts) {
    set({ contacts });
    toast(getT().contacts.deleted);
  }
}

export function toggleFavourite(contact: Contact) {
  void saveContact({ ...contact, favorite: !contact.favorite });
}

export function setDevicesTab(devicesTab: DevicesTab) {
  set({ devicesTab });
}

/** Open the add/edit dialog. Pass a peer id (and name) to prefill a new entry. */
export function editContact(peerId?: string, suggestedName?: string | null) {
  const existing = peerId ? get().contacts.find((c) => c.peerId === peerId) : undefined;
  set({
    contactEditor: existing
      ? { contact: existing, isNew: false }
      : {
          isNew: true,
          contact: {
            peerId: peerId ?? "",
            alias: suggestedName ?? "",
            tags: [],
            favorite: false,
            lastConnectedMs: get().recent.find((r) => r.peerId === peerId)?.lastConnectedMs ?? null,
          },
        },
  });
}

export function closeContactEditor() {
  set({ contactEditor: null });
}
