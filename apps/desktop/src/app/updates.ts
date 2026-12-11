/**
 * Automatic updates (docs/ARCHITECTURE.md §5.5). Rust checks 10 s after start
 * and every 6 hours, downloads a newer version in the background and reaches
 * `ready`; nothing installs until the user presses Restart to update (the Home
 * notice or Settings › About), and never while a session is connected.
 *
 * The UI keeps the latest `UpdateStatus` in the store, plus what only it
 * knows: whether the user asked for the check (an offline failure of an
 * automatic check stays quiet), "Later" on the Home notice (this run only),
 * and why `install_update` refused.
 */
import { getT } from "../i18n";
import { errorMessage, invoke, listen, type Unlisten, type UpdateErrorCode, type UpdateStatus } from "../lib/bridge";
import { notifyError } from "./actions";
import { appStore, useApp } from "./store";

const { get, set } = appStore;

const ERROR_CODES = ["offline", "bad_signature", "session_active", "failed"] as const satisfies readonly UpdateErrorCode[];

/** A rejection's message is an UpdateErrorCode when Rust says why; anything else is "failed". */
function toErrorCode(error: unknown): UpdateErrorCode {
  const message = errorMessage(error).trim();
  return (ERROR_CODES as readonly string[]).includes(message) ? (message as UpdateErrorCode) : "failed";
}

/** Manual checks in flight: their own `checking` event must not mark the check automatic. */
let manualChecks = 0;
/** An event arrived first: the start-up answer of get_update_status is older, so it is dropped. */
let heardEvent = false;

function onStatus(update: UpdateStatus) {
  heardEvent = true;
  set((s) => {
    const newCheck = update.state === "checking" && s.update?.state !== "checking";
    return {
      update,
      // A check this window didn't ask for (start-up, every 6 hours) is automatic: quiet when offline.
      updateCheckRequested: newCheck && manualChecks === 0 ? false : s.updateCheckRequested,
      updateInstallStarted: newCheck ? false : s.updateInstallStarted,
      // A new state means the last refusal no longer applies.
      updateInstallError: s.update?.state === update.state ? s.updateInstallError : null,
    };
  });
}

/** Subscribe to `update-status` and ask for the current status. */
export async function startUpdates(): Promise<Unlisten> {
  const unlisten = await listen("update-status", onStatus);
  try {
    const update = await invoke("get_update_status");
    if (!heardEvent) set({ update });
  } catch (error) {
    // An older backend without updates: the UI shows the version only.
    console.warn("get_update_status failed", error);
  }
  return unlisten;
}

/** Settings › About › Check for updates. Its result shows in About, offline included. */
export async function checkForUpdate() {
  const before = get().update;
  if (!before || before.state === "checking" || before.state === "downloading" || before.state === "installing") return;
  manualChecks++;
  set((s) => ({
    updateCheckRequested: true,
    // The spinner shows at once; Rust's own `checking` event follows.
    update: s.update && { ...s.update, state: "checking", errorCode: null },
  }));
  try {
    const update = await invoke("check_for_update");
    // Download progress may already have arrived as events; those are newer.
    set((s) => (s.update?.state === "checking" ? { update } : {}));
  } catch (error) {
    set((s) => ({ update: s.update && { ...s.update, state: "error", errorCode: toErrorCode(error) } }));
  } finally {
    manualChecks--;
  }
}

/**
 * Restart to update. Rust refuses with "session_active" while a session is
 * connected (the UI disables the button then, but Rust has the last word);
 * the refusal is shown where the button is.
 */
export async function installUpdate() {
  set({ updateInstallStarted: true, updateInstallError: null });
  try {
    await invoke("install_update");
  } catch (error) {
    // The outcome is known and shown with the button: no failure notice on Home.
    set({ updateInstallStarted: false, updateInstallError: toErrorCode(error) });
  }
}

/** What's new: the release page of the new version (or this one) in the browser, opened by Rust. */
export function openReleaseNotes() {
  invoke("open_release_notes").catch((error) => notifyError(getT().updates.notesFailed, error));
}

/** "Later" on the Home notice: hidden until a newer version is ready, or the app starts again. */
export function dismissUpdateNotice() {
  set((s) => ({ updateNoticeDismissed: s.update?.version ?? null, updateInstallStarted: false }));
}

// ---------------------------------------------------------------- hooks

/** A session (viewer or host) is connected: installing would drop it, so Restart waits. */
export function useSessionConnected(): boolean {
  return useApp((s) => Object.values(s.sessions).some((info) => info.state === "connected"));
}

/** What the Home notice shows: the update is ready, the app is restarting, or the restart failed. */
export type UpdateNotice = "ready" | "installing" | "failed";

export function useUpdateNotice(): UpdateNotice | null {
  return useApp((s) => {
    const update = s.update;
    if (!update) return null;
    if (update.state === "installing") return "installing";
    if (update.state === "ready") return update.version !== null && update.version === s.updateNoticeDismissed ? null : "ready";
    // The user pressed Restart to update and it went wrong after Rust accepted it.
    if (update.state === "error" && s.updateInstallStarted) return "failed";
    return null;
  });
}

/** An update is downloaded and waiting (the gear's dot). */
export function useUpdateReady(): boolean {
  return useApp((s) => s.update?.state === "ready");
}
