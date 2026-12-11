import type {
  CommandName,
  Commands,
  EventName,
  Events,
  MenuCommand,
  NetworkStatus,
  TransferReasonCode,
  UpdateErrorCode,
} from "./contract";

export type Unlisten = () => void;

/** A video channel handed to `attach_video` as `onFrame`. */
export interface VideoChannelHandle {
  /** Opaque object passed as the `onFrame` argument. */
  channel: unknown;
  /** Stop delivering packets to the handler (the backend drops it on re-attach). */
  close(): void;
}

/**
 * Files dragged from Finder / File Explorer over the window. Inside Tauri this
 * is the webview's native drag and drop (HTML5 drops carry no paths there);
 * the mock simulates it. `x` / `y` are CSS pixels from the window's top left.
 */
export type FileDragEvent =
  | { type: "enter"; paths: string[]; x: number; y: number }
  | { type: "over"; x: number; y: number }
  | { type: "drop"; paths: string[]; x: number; y: number }
  | { type: "leave" };

/** Dev-only controls, implemented by the mock backend only. */
export interface MockControls {
  simulateIncoming(options?: { withdrawAfterMs?: number }): void;
  /** Host side: someone typed a wrong unattended password (`auth-failed`). */
  simulateAuthFailed(): void;
  peerChat(): void;
  /**
   * The other side sends this device a file (`file-transfer`, direction
   * "receive"): a viewer session first, else a host session, unless `role`
   * picks one. It needs `fileTransfer` granted, like Rust. `fail` stops it
   * halfway with that reason.
   */
  peerSendsFile(options?: { name?: string; size?: number; fail?: TransferReasonCode; role?: "viewer" | "host" }): void;
  /** Every active transfer stops with this reason (default "write_failed"). */
  failTransfer(reason?: TransferReasonCode): void;
  /**
   * The host on the other side of the front viewer session turns file transfer
   * on or off (turning it off cancels its transfers with "not_allowed").
   */
  peerSetsFileTransfer(allowed: boolean): void;
  /**
   * Stands in for dragging files from Finder / File Explorer over the window.
   * `names` are file names (a name ending in "/" is a folder); the position is
   * in CSS pixels and defaults to the window's centre.
   */
  fileDrag(phase: FileDragEvent["type"], options?: { names?: string[]; x?: number; y?: number }): void;
  /** Stands in for the macOS menu bar, which the browser doesn't have. */
  menuCommand(command: MenuCommand): void;
  toggleNetwork(): void;
  /**
   * Holds the rendezvous status where it is put (no automatic recovery);
   * `registered: false` also clears the address, as on a first run.
   */
  setNetwork(status: NetworkStatus, options?: { registered?: boolean }): void;
  resetPermissions(): void;
  /**
   * The update server offers `version` (default: the next patch version,
   * "0.1.5" from 0.1.4): a check runs now
   * and downloads it in the background (over `downloadMs`, default 6 s) to
   * `ready`. Like an automatic check, so an offline failure stays quiet.
   */
  updateAvailable(version?: string, options?: { downloadMs?: number }): void;
  /**
   * Update checks fail with `code` from now on (one runs now): "offline" at
   * the check, "bad_signature" after the download, "failed" partway through;
   * "session_active" downloads fine and makes `install_update` refuse.
   */
  updateFails(code: UpdateErrorCode): void;
  /** The update server has nothing newer (a check runs now). */
  updateUpToDate(): void;
  reset(): void;
}

/** Transport-independent backend: real Tauri IPC or the in-browser mock. */
export interface Backend {
  readonly kind: "tauri" | "mock";
  invoke<K extends CommandName>(cmd: K, args: Commands[K]["args"]): Promise<Commands[K]["result"]>;
  listen<E extends EventName>(event: E, handler: (payload: Events[E]) => void): Promise<Unlisten>;
  createVideoChannel(onPacket: (packet: ArrayBuffer) => void): VideoChannelHandle;
  /** Files dragged over the window (see {@link FileDragEvent}). */
  onFileDrag(handler: (event: FileDragEvent) => void): Promise<Unlisten>;
  readonly dev?: MockControls;
}
