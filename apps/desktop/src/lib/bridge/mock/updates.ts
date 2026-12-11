import type { UpdateErrorCode, UpdateStatus } from "../contract";
import { save } from "./storage";

/** What the pretend update server answers (dev controls: updateAvailable / updateFails / updateUpToDate). */
type Mode =
  | { kind: "upToDate" }
  | { kind: "available"; version: string; downloadMs: number }
  | { kind: "fails"; code: UpdateErrorCode };

// Like Rust (§5.5): the first check 10 s after start, then every 6 hours.
const FIRST_CHECK_MS = 10_000;
const CHECK_EVERY_MS = 6 * 60 * 60_000;
const CHECK_MS = 1200;
const DOWNLOAD_MS = 6000;
// About the size of the macOS update (KOOMPI Remote.app.tar.gz).
const DOWNLOAD_BYTES = 19_293_798;
// Progress events at most ~4 per second, like Rust.
const TICK_MS = 250;
const INSTALL_MS = 1800;

/** The version a failing scenario pretends to find: the patch number + 1. */
function nextVersion(version: string): string {
  const [major = "0", minor = "1", patch = "0"] = version.split(/[.-]/);
  return `${major}.${minor}.${Number(patch) + 1 || 1}`;
}

/**
 * The updater half of the mock backend: automatic checks, the background
 * download with progress, `ready`, and an install that "restarts" by
 * reloading the page into the new version (kept in localStorage).
 */
export class MockUpdater {
  private status: UpdateStatus;
  private mode: Mode = { kind: "upToDate" };
  private timers: ReturnType<typeof setTimeout>[] = [];
  private running: Promise<UpdateStatus> | null = null;
  /** Resolves `running` early when a dev control replaces the check. */
  private settle: ((status: UpdateStatus) => void) | null = null;

  private readonly emit: (status: UpdateStatus) => void;
  private readonly sessionConnected: () => boolean;

  constructor(currentVersion: string, emit: (status: UpdateStatus) => void, sessionConnected: () => boolean) {
    this.emit = emit;
    this.sessionConnected = sessionConnected;
    this.status = {
      state: "idle",
      currentVersion,
      version: null,
      downloaded: 0,
      total: null,
      errorCode: null,
      checkedAt: null,
    };
    setTimeout(() => void this.check(), FIRST_CHECK_MS);
    setInterval(() => void this.check(), CHECK_EVERY_MS);
  }

  get(): UpdateStatus {
    return this.status;
  }

  /** A check (automatic or `check_for_update`); resolves when the check is done, before any download. */
  check(): Promise<UpdateStatus> {
    const { state } = this.status;
    // Already found: like Rust, a newer check doesn't start the download again.
    if (state === "downloading" || state === "ready" || state === "installing") return Promise.resolve(this.status);
    this.running ??= new Promise((resolve) => {
      this.settle = resolve;
      this.set({ state: "checking", version: null, downloaded: 0, total: null, errorCode: null });
      this.later(CHECK_MS, () => {
        this.running = null;
        this.settle = null;
        const mode = this.mode;
        if (mode.kind === "upToDate") {
          this.set({ state: "up_to_date", checkedAt: Date.now() });
        } else if (mode.kind === "fails" && mode.code === "offline") {
          // The server was never reached: the last successful check time stays.
          this.set({ state: "error", errorCode: "offline" });
        } else {
          const version = mode.kind === "available" ? mode.version : nextVersion(this.status.currentVersion);
          this.set({ state: "downloading", version, downloaded: 0, total: DOWNLOAD_BYTES, checkedAt: Date.now() });
          this.download(mode.kind === "available" ? mode.downloadMs : DOWNLOAD_MS);
        }
        resolve(this.status);
      });
    });
    return this.running;
  }

  private download(durationMs: number) {
    const step = Math.max(1, Math.round((DOWNLOAD_BYTES * TICK_MS) / Math.max(TICK_MS, durationMs)));
    const failAt = this.mode.kind === "fails" && this.mode.code === "failed" ? Math.round(DOWNLOAD_BYTES * 0.6) : null;
    const tick = () => {
      const downloaded = Math.min(DOWNLOAD_BYTES, this.status.downloaded + step);
      if (failAt !== null && downloaded >= failAt) {
        this.set({ state: "error", errorCode: "failed", version: null, downloaded: 0, total: null });
        return;
      }
      if (downloaded < DOWNLOAD_BYTES) {
        this.set({ downloaded });
        this.later(TICK_MS, tick);
        return;
      }
      // Verified against the KOOMPI key before it is offered.
      if (this.mode.kind === "fails" && this.mode.code === "bad_signature") {
        this.set({ state: "error", errorCode: "bad_signature", version: null, downloaded: 0, total: null });
      } else {
        this.set({ state: "ready", downloaded: DOWNLOAD_BYTES });
      }
    };
    this.later(TICK_MS, tick);
  }

  /** `install_update`: refused during a session; otherwise "installing", then the page reloads as the new version. */
  install() {
    if (this.status.state !== "ready" || !this.status.version) throw new Error("failed");
    // updateFails("session_active") makes Rust's refusal reachable without a session.
    if (this.sessionConnected() || (this.mode.kind === "fails" && this.mode.code === "session_active")) {
      throw new Error("session_active");
    }
    const version = this.status.version;
    this.set({ state: "installing" });
    this.later(INSTALL_MS, () => {
      save("updateInstalled", version);
      location.reload();
    });
  }

  releaseNotesUrl(): string {
    return `https://github.com/koompi/koompi-remote/releases/tag/v${this.status.version ?? this.status.currentVersion}`;
  }

  // ------------------------------------------------------------------ dev controls

  /** The server offers `version` (default: the next patch); a check runs now and downloads it over `downloadMs`. */
  available(version = nextVersion(this.status.currentVersion), downloadMs = DOWNLOAD_MS) {
    this.restart({ kind: "available", version, downloadMs });
  }

  /**
   * Checks fail with `code` from now on (run one now): offline at the check,
   * bad_signature after the download, failed partway through it;
   * session_active downloads fine and makes install_update refuse.
   */
  fails(code: UpdateErrorCode) {
    this.restart({ kind: "fails", code });
  }

  upToDate() {
    this.restart({ kind: "upToDate" });
  }

  /** Drop whatever is running and check again with the new answer (as an automatic check). */
  private restart(mode: Mode) {
    if (this.status.state === "installing") return;
    for (const timer of this.timers) clearTimeout(timer);
    this.timers = [];
    this.running = null;
    this.mode = mode;
    // A check_for_update still waiting gets an answer: the replacement check follows as events.
    this.settle?.(this.status);
    this.settle = null;
    this.status = { ...this.status, state: "idle" };
    void this.check();
  }

  private later(ms: number, fn: () => void) {
    this.timers.push(setTimeout(fn, ms));
  }

  private set(patch: Partial<UpdateStatus>) {
    this.status = { ...this.status, ...patch };
    this.emit(this.status);
  }
}
