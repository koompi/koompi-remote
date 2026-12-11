import type { FileTransfer, SessionRole, TransferDirection, TransferReasonCode } from "../contract";

/** A file as the mock "reads" it from disk. */
export interface MockFile {
  name: string;
  size: number;
  /** Stop at this fraction of the bytes with `failWith` (a simulated failure). */
  failAt?: number;
  failWith?: TransferReasonCode;
}

interface Live {
  info: FileTransfer;
  timer: ReturnType<typeof setTimeout> | null;
  file: MockFile;
}

interface SessionTransfers {
  /** Next id for files this device sends / the other side sends (odd for the viewer, even for the host). */
  nextOwn: number;
  nextPeer: number;
  list: Live[];
}

/** Progress events at most this often per transfer (§3.1: ≤ ~4 per second). */
const TICK_MS = 250;
/** Offer → accept round trip before the first bytes move. */
const ACCEPT_MS = 350;
/** Simulated link speed; each transfer still takes between MIN_MS and MAX_MS. */
const BYTES_PER_SECOND = 1.5 * 1024 * 1024;
const MIN_MS = 2500;
const MAX_MS = 7000;
/** Rust keeps a session's last 100 finished transfers. */
const KEEP_FINISHED = 100;

const TERMINAL = new Set<FileTransfer["state"]>(["done", "failed", "cancelled"]);

/** Base name of a path, split on / and \ like Rust (a trailing separator means a folder). */
export function baseName(path: string): string {
  const parts = path.split(/[/\\]/);
  return parts.at(-1) || parts.at(-2) || path;
}

/**
 * Simulated file transfers for the mock backend (docs/ARCHITECTURE.md §3.1):
 * one file at a time per side per session, the rest waiting; progress every
 * 250 ms; received files "saved" under a free name in a pretend Downloads.
 */
export class MockTransfers {
  private readonly sessions = new Map<string, SessionTransfers>();
  /** Names already in the pretend Downloads folder. */
  private readonly downloads = new Set<string>();

  private readonly emit: (transfer: FileTransfer) => void;

  constructor(emit: (transfer: FileTransfer) => void) {
    this.emit = emit;
  }

  private session(sessionId: string, role: SessionRole): SessionTransfers {
    let entry = this.sessions.get(sessionId);
    if (!entry) {
      entry = { nextOwn: role === "viewer" ? 1 : 2, nextPeer: role === "viewer" ? 2 : 1, list: [] };
      this.sessions.set(sessionId, entry);
    }
    return entry;
  }

  /** Files this device sends; returns one transfer per file, in order. */
  send(sessionId: string, role: SessionRole, files: (MockFile & { folder?: boolean; unreadable?: boolean })[]): FileTransfer[] {
    const entry = this.session(sessionId, role);
    const created = files.map((file) => {
      const transferId = entry.nextOwn;
      entry.nextOwn += 2;
      const stopped: TransferReasonCode | null = file.folder ? "folder" : file.unreadable ? "read_failed" : null;
      const live: Live = {
        file,
        timer: null,
        info: {
          sessionId,
          transferId,
          direction: "send",
          name: file.name,
          size: stopped ? 0 : file.size,
          transferred: 0,
          state: stopped ? "failed" : "waiting",
          reasonCode: stopped,
          savedName: null,
        },
      };
      entry.list.push(live);
      this.emit(live.info);
      return live.info;
    });
    this.pump(sessionId, "send");
    this.trim(entry);
    return created;
  }

  /** The other side offers a file. */
  receive(sessionId: string, role: SessionRole, file: MockFile): FileTransfer {
    const entry = this.session(sessionId, role);
    const transferId = entry.nextPeer;
    entry.nextPeer += 2;
    const live: Live = {
      file,
      timer: null,
      info: {
        sessionId,
        transferId,
        direction: "receive",
        name: file.name,
        size: file.size,
        transferred: 0,
        state: "waiting",
        reasonCode: null,
        savedName: null,
      },
    };
    entry.list.push(live);
    this.emit(live.info);
    this.pump(sessionId, "receive");
    this.trim(entry);
    return live.info;
  }

  /** Cancel a waiting or active transfer (either direction). Unknown or finished ids are ignored. */
  cancel(sessionId: string, transferId: number) {
    const live = this.find(sessionId, transferId);
    if (!live || TERMINAL.has(live.info.state)) return;
    this.stop(live, "cancelled", "cancelled");
    this.pump(sessionId, live.info.direction);
  }

  /** Saved name of a received, finished file ("show in folder"); throws otherwise. */
  saved(sessionId: string, transferId: number): string {
    const live = this.find(sessionId, transferId);
    if (!live || live.info.direction !== "receive" || live.info.state !== "done" || !live.info.savedName) {
      throw new Error("Only a received, saved file can be shown");
    }
    return live.info.savedName;
  }

  /** Every active transfer (any session) stops with `reason`. */
  failActive(reason: TransferReasonCode) {
    for (const [sessionId, entry] of this.sessions) {
      for (const live of entry.list) {
        if (live.info.state !== "active") continue;
        this.stop(live, reason === "cancelled" || reason === "peer_cancelled" ? "cancelled" : "failed", reason);
        this.pump(sessionId, live.info.direction);
      }
    }
  }

  /** Stop every unfinished transfer of a session: permission revoked ("not_allowed") or session over ("connection_lost"). */
  stopAll(sessionId: string, reason: TransferReasonCode) {
    const entry = this.sessions.get(sessionId);
    if (!entry) return;
    for (const live of entry.list) {
      if (!TERMINAL.has(live.info.state)) this.stop(live, "failed", reason);
    }
  }

  /** The session is gone: stop what is left and forget it. */
  close(sessionId: string) {
    this.stopAll(sessionId, "connection_lost");
    this.sessions.delete(sessionId);
  }

  // ------------------------------------------------------------------ internals

  private find(sessionId: string, transferId: number): Live | undefined {
    return this.sessions.get(sessionId)?.list.find((l) => l.info.transferId === transferId);
  }

  private update(live: Live, patch: Partial<FileTransfer>) {
    live.info = { ...live.info, ...patch };
    this.emit(live.info);
  }

  private stop(live: Live, state: "failed" | "cancelled", reasonCode: TransferReasonCode) {
    if (live.timer) clearTimeout(live.timer);
    live.timer = null;
    this.update(live, { state, reasonCode });
  }

  /** Start the next waiting transfer of a direction when none is active (one at a time per side). */
  private pump(sessionId: string, direction: TransferDirection) {
    const entry = this.sessions.get(sessionId);
    if (!entry) return;
    const mine = entry.list.filter((l) => l.info.direction === direction);
    if (mine.some((l) => l.info.state === "active" || (l.info.state === "waiting" && l.timer))) return;
    const next = mine.find((l) => l.info.state === "waiting");
    if (!next) return;
    next.timer = setTimeout(() => this.start(sessionId, next), ACCEPT_MS);
  }

  private start(sessionId: string, live: Live) {
    const { size } = live.info;
    const duration = Math.min(MAX_MS, Math.max(MIN_MS, (size / BYTES_PER_SECOND) * 1000));
    const step = Math.max(1, Math.ceil(size / (duration / TICK_MS)));
    const failAt = live.file.failWith ? Math.floor(size * (live.file.failAt ?? 0.5)) : null;
    this.update(live, { state: "active" });

    const tick = () => {
      const transferred = Math.min(size, live.info.transferred + step);
      if (failAt !== null && transferred >= failAt) {
        live.info = { ...live.info, transferred: failAt };
        const reason = live.file.failWith ?? "invalid";
        this.stop(live, reason === "peer_cancelled" ? "cancelled" : "failed", reason);
        this.pump(sessionId, live.info.direction);
        return;
      }
      if (transferred >= size) {
        live.timer = null;
        this.update(live, {
          transferred: size,
          state: "done",
          savedName: live.info.direction === "receive" ? this.freeName(live.info.name) : null,
        });
        this.pump(sessionId, live.info.direction);
        return;
      }
      this.update(live, { transferred });
      live.timer = setTimeout(tick, TICK_MS);
    };
    live.timer = setTimeout(tick, TICK_MS);
  }

  /** "report.pdf", then "report (1).pdf", "report (2).pdf"… like Rust's rename on save. */
  private freeName(name: string): string {
    const dot = name.lastIndexOf(".");
    const [stem, ext] = dot > 0 ? [name.slice(0, dot), name.slice(dot)] : [name, ""];
    let candidate = name;
    for (let n = 1; this.downloads.has(candidate); n++) candidate = `${stem} (${n})${ext}`;
    this.downloads.add(candidate);
    return candidate;
  }

  private trim(entry: SessionTransfers) {
    const finished = entry.list.filter((l) => TERMINAL.has(l.info.state));
    const extra = finished.length - KEEP_FINISHED;
    if (extra > 0) {
      const drop = new Set(finished.slice(0, extra));
      entry.list = entry.list.filter((l) => !drop.has(l));
    }
  }
}
