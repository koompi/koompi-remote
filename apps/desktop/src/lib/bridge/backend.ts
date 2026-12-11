import type { CommandName, Commands, EventName, Events, MenuCommand, NetworkStatus } from "./contract";

export type Unlisten = () => void;

/** A video channel handed to `attach_video` as `onFrame`. */
export interface VideoChannelHandle {
  /** Opaque object passed as the `onFrame` argument. */
  channel: unknown;
  /** Stop delivering packets to the handler (the backend drops it on re-attach). */
  close(): void;
}

/** Dev-only controls, implemented by the mock backend only. */
export interface MockControls {
  simulateIncoming(options?: { withdrawAfterMs?: number }): void;
  /** Host side: someone typed a wrong unattended password (`auth-failed`). */
  simulateAuthFailed(): void;
  peerChat(): void;
  /** Stands in for the macOS menu bar, which the browser doesn't have. */
  menuCommand(command: MenuCommand): void;
  toggleNetwork(): void;
  /**
   * Holds the rendezvous status where it is put (no automatic recovery);
   * `registered: false` also clears the address, as on a first run.
   */
  setNetwork(status: NetworkStatus, options?: { registered?: boolean }): void;
  resetPermissions(): void;
  reset(): void;
}

/** Transport-independent backend: real Tauri IPC or the in-browser mock. */
export interface Backend {
  readonly kind: "tauri" | "mock";
  invoke<K extends CommandName>(cmd: K, args: Commands[K]["args"]): Promise<Commands[K]["result"]>;
  listen<E extends EventName>(event: E, handler: (payload: Events[E]) => void): Promise<Unlisten>;
  createVideoChannel(onPacket: (packet: ArrayBuffer) => void): VideoChannelHandle;
  readonly dev?: MockControls;
}
