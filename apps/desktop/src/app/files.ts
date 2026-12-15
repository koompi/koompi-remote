import { toast } from "@heroui/react";
import { useEffect } from "react";
import { getT, useT } from "../i18n";
import { en } from "../i18n/en";
import { rememberError } from "./errorLog";
import { invoke, listen, onFileDrag, type FileDragEvent, type FileTransfer, type Unlisten } from "../lib/bridge";
import { shortFileName } from "../lib/format";
import { isDismissed, notifyError, selectTab, sessionLabel, setDockPanel } from "./actions";
import { appStore } from "./store";

/**
 * File transfer in the UI (docs/ARCHITECTURE.md §3.1): the per-session list fed
 * by `file-transfer`, the Files panels (session dock, host banner), files
 * dragged onto a remote screen, and the toasts. Rust does the moving.
 */

const { get, set } = appStore;

/** Toasts for received files stay a little longer than the default 4 s, failures longer still. */
const SAVED_TOAST_MS = 6000;
const FAILED_TOAST_MS = 8000;
/** The UI keeps at most this many transfers per session (Rust keeps the last 100 finished). */
const KEEP_PER_SESSION = 150;

export function isFinished(transfer: FileTransfer): boolean {
  return transfer.state === "done" || transfer.state === "failed" || transfer.state === "cancelled";
}

/** Waiting or moving: what the dock badge counts and what Cancel applies to. */
export function isBusy(transfer: FileTransfer): boolean {
  return transfer.state === "waiting" || transfer.state === "active";
}

/** Files can go either way: the session is connected and the host granted `fileTransfer`. */
export function canSendFiles(sessionId: string): boolean {
  const info = get().sessions[sessionId];
  return info?.state === "connected" && !!info.granted?.fileTransfer;
}

function who(sessionId: string): string {
  const info = get().sessions[sessionId];
  return info ? sessionLabel(info) : getT().common.unknown;
}

// ---------------------------------------------------------------- events

/** Subscribe to transfers, "open files" notifications and files dragged over the window. */
export async function startFileTransfers(): Promise<Unlisten> {
  // Once a session's Files panel is on screen it says what its toasts said.
  // A fresh closure: the store keeps listeners in a Set, so subscribing the same
  // function twice (StrictMode) and unsubscribing once would leave none.
  const unsubscribe = appStore.subscribe(() => closeSeenToasts());
  const unlisteners = await Promise.all([
    listen("file-transfer", onTransfer),
    listen("open-files", ({ sessionId }) => {
      if (get().sessions[sessionId] && !isDismissed(sessionId)) openFiles(sessionId);
    }),
    onFileDrag(onDrag),
  ]);
  return () => {
    unsubscribe();
    for (const unlisten of unlisteners) unlisten();
  };
}

/** Insert or replace a transfer; returns the one it replaced. `onlyIfNew` never overwrites (command results can be older than events). */
function upsert(transfer: FileTransfer, onlyIfNew = false): FileTransfer | undefined {
  let previous: FileTransfer | undefined;
  set((s) => {
    const list = s.transfers[transfer.sessionId] ?? [];
    const index = list.findIndex((t) => t.transferId === transfer.transferId);
    previous = index >= 0 ? list[index] : undefined;
    if (previous && onlyIfNew) return {};
    let next = previous ? list.map((t, i) => (i === index ? transfer : t)) : [...list, transfer];
    if (next.length > KEEP_PER_SESSION) {
      const drop = next.find(isFinished);
      if (drop) next = next.filter((t) => t !== drop);
    }
    return { transfers: { ...s.transfers, [transfer.sessionId]: next } };
  });
  return previous;
}

function onTransfer(transfer: FileTransfer) {
  if (isDismissed(transfer.sessionId)) return;
  const previous = upsert(transfer);
  // Progress, or a repeat of a state already announced.
  if (previous && (previous.state === transfer.state || isFinished(previous))) return;
  if (transfer.state === "done" && transfer.direction === "receive") announceSaved(transfer);
  // The user's own Cancel, or the host turning Files off here, needs no toast;
  // everything else that stops a file does.
  else if ((transfer.state === "failed" || transfer.state === "cancelled") && !stoppedHere(transfer)) {
    announceStopped(transfer);
  }
}

/** Stopped by the person at this computer: their Cancel, or (host) their Files switch. */
function stoppedHere(transfer: FileTransfer): boolean {
  if (transfer.reasonCode === "cancelled") return true;
  return transfer.reasonCode === "not_allowed" && get().sessions[transfer.sessionId]?.role === "host";
}

// ---------------------------------------------------------------- toasts

/** The Files panel of this session is on screen (then it shows what toasts would say). */
function filesVisible(sessionId: string): boolean {
  const s = get();
  if (s.sessions[sessionId]?.role === "host") return s.hostFiles === sessionId;
  return s.activeTab === sessionId && s.views[sessionId]?.panel === "files";
}

/**
 * One toast per session and kind, updated in place while it is showing, so
 * ten files arriving (or failing) at once make one toast that counts them,
 * never ten.
 */
const batches = new Map<string, { key: string; sessionId: string; items: FileTransfer[] }>();

function batchedToast(id: string, item: FileTransfer, show: (items: FileTransfer[], onClose: () => void, key?: string) => string) {
  const batch = batches.get(id);
  const items = batch ? [...batch.items, item] : [item];
  const onClose = () => {
    if (batches.get(id)?.key === key) batches.delete(id);
  };
  const key = show(items, onClose, batch?.key);
  batches.set(id, { key, sessionId: item.sessionId, items });
}

function closeSeenToasts() {
  for (const [id, batch] of batches) {
    if (filesVisible(batch.sessionId)) {
      batches.delete(id);
      toast.close(batch.key);
    }
  }
}

function announceSaved(transfer: FileTransfer) {
  if (filesVisible(transfer.sessionId)) return;
  batchedToast(`${transfer.sessionId}:saved`, transfer, (items, onClose, key) => {
    const t = getT();
    const last = items[items.length - 1];
    const title =
      items.length === 1 ? t.files.savedToast(shortFileName(last.savedName ?? last.name)) : t.files.savedManyToast(items.length);
    const options = {
      description: t.files.from(who(last.sessionId)),
      timeout: SAVED_TOAST_MS,
      onClose,
      actionProps: {
        children: t.files.showInFolder,
        variant: "secondary" as const,
        // Every file is in Downloads, so the last one shows the folder for all of them.
        onPress: () => void revealTransfer(last.sessionId, last.transferId),
      },
    };
    return key ? toast.update(key, title, { ...options, variant: "success" }) : toast.success(title, options);
  });
}

function announceStopped(transfer: FileTransfer) {
  // Shown here or in the Files panel: remembered for Report a Problem…, in English and
  // without the file's name (errorLog.ts; a burst of the same failure is kept once).
  rememberError(
    transfer.direction === "send" ? "A file wasn't sent" : "A file wasn't received",
    transfer.reasonCode ? en.transferReasons[transfer.direction][transfer.reasonCode] : undefined,
  );
  if (filesVisible(transfer.sessionId)) return;
  const direction = transfer.direction;
  batchedToast(`${transfer.sessionId}:${direction}:stopped`, transfer, (items, onClose, key) => {
    const t = getT();
    const last = items[items.length - 1];
    const name = shortFileName(last.name);
    const title =
      items.length === 1
        ? direction === "send"
          ? t.files.sendFailedToast(name)
          : t.files.receiveFailedToast(name)
        : direction === "send"
          ? t.files.sendFailedManyToast(items.length)
          : t.files.receiveFailedManyToast(items.length);
    // One reason for all of them (the usual case: the session ended, or files were turned off).
    const reasons = new Set(items.map((i) => i.reasonCode));
    const description = reasons.size === 1 && last.reasonCode ? t.transferReasons[direction][last.reasonCode] : undefined;

    const options = { description, timeout: FAILED_TOAST_MS, onClose };
    // Amber, not red: red is for hanging up and identity problems (DESIGN.md).
    return key ? toast.update(key, title, { ...options, variant: "warning" }) : toast.warning(title, options);
  });
}

// ---------------------------------------------------------------- commands

export async function sendFiles(sessionId: string, paths: string[]) {
  if (paths.length === 0) return;
  try {
    for (const transfer of await invoke("send_files", { sessionId, paths })) upsert(transfer, true);
  } catch (error) {
    notifyError((t) => t.errors.failed.sendFiles, error);
  }
}

/** The system's file picker (opened by Rust), then send what was chosen. */
export async function chooseFilesToSend(sessionId: string) {
  try {
    for (const transfer of await invoke("choose_files_to_send", { sessionId })) upsert(transfer, true);
  } catch (error) {
    notifyError((t) => t.errors.failed.sendFiles, error);
  }
}

export async function cancelTransfer(sessionId: string, transferId: number) {
  try {
    await invoke("cancel_transfer", { sessionId, transferId });
  } catch (error) {
    notifyError((t) => t.errors.failed.cancelTransfer, error);
  }
}

/** Select a received file in Finder / File Explorer (never opens it). */
export async function revealTransfer(sessionId: string, transferId: number) {
  try {
    await invoke("reveal_transfer", { sessionId, transferId });
  } catch (error) {
    notifyError((t) => t.errors.failed.showInFolder, error);
  }
}

/** Show a session's Files panel: the dock's popover (viewer) or the host banner's. */
export function openFiles(sessionId: string) {
  if (get().sessions[sessionId]?.role === "host") {
    set({ hostFiles: sessionId });
    return;
  }
  selectTab(sessionId);
  setDockPanel(sessionId, "files");
}

export function setHostFiles(sessionId: string | null) {
  set({ hostFiles: sessionId });
}

// ---------------------------------------------------------------- drag and drop

/** Paths from the `enter` event (some platforms send them only then). */
let dragPaths: string[] = [];

/** The viewer session whose remote screen is at this point (`data-file-drop` in SessionView). */
function dropZone(x: number, y: number): string | null {
  const element = document.elementFromPoint(x, y);
  return element?.closest<HTMLElement>("[data-file-drop]")?.dataset.fileDrop ?? null;
}

function onDrag(event: FileDragEvent) {
  switch (event.type) {
    case "enter":
      dragPaths = event.paths;
      // Text or a web image being dragged: nothing to send.
      if (event.paths.length > 0) set({ fileDrag: { count: event.paths.length, target: dropZone(event.x, event.y) } });
      return;
    case "over": {
      const current = get().fileDrag;
      if (!current) return;
      const target = dropZone(event.x, event.y);
      if (target !== current.target) set({ fileDrag: { ...current, target } });
      return;
    }
    case "drop": {
      const target = dropZone(event.x, event.y) ?? get().fileDrag?.target ?? null;
      const paths = event.paths.length > 0 ? event.paths : dragPaths;
      dragPaths = [];
      set({ fileDrag: null });
      // Not allowed or not connected: the overlay already said why; nothing happens.
      if (!target || paths.length === 0 || !canSendFiles(target)) return;
      // The panel shows the progress (own sends toast only when they fail).
      openFiles(target);
      void sendFiles(target, paths);
      return;
    }
    case "leave":
      dragPaths = [];
      set({ fileDrag: null });
      return;
  }
}

// ---------------------------------------------------------------- notifications

/**
 * Rust shows a system notification for a received file while the window is in
 * the background; it holds no prose, so the UI sends the text in its language,
 * at start and whenever the language changes (like `set_app_menu`).
 */
export function useNotificationLabels() {
  const t = useT();
  useEffect(() => {
    invoke("set_notification_labels", { labels: t.notifications }).catch((error) =>
      console.warn("notification labels not updated", error),
    );
  }, [t]);
}
