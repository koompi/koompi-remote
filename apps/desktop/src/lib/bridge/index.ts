/**
 * Typed frontend <-> Rust bridge.
 *
 * Inside Tauri this talks to the real backend over IPC. In a plain browser
 * (`pnpm dev`) the mock backend is loaded with a dynamic import, so it is a
 * separate chunk that the Tauri build never executes.
 */
import type { Backend, FileDragEvent, MockControls, Unlisten } from "./backend";
import type { CommandName, Commands, EventName, Events } from "./contract";
import { tauriBackend } from "./tauri";

export * from "./contract";
export type { FileDragEvent, MockControls, Unlisten } from "./backend";

export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

let backendPromise: Promise<Backend> | undefined;

function getBackend(): Promise<Backend> {
  backendPromise ??= isTauri()
    ? Promise.resolve(tauriBackend)
    : import("./mock").then((m) => m.createMockBackend());
  return backendPromise;
}

type NoArgs = Record<string, never>;
type ArgsTuple<K extends CommandName> = Commands[K]["args"] extends NoArgs
  ? [args?: NoArgs]
  : [args: Commands[K]["args"]];

/** Call a Rust command. Rejects with an Error whose message is the backend's error string. */
export async function invoke<K extends CommandName>(
  cmd: K,
  ...rest: ArgsTuple<K>
): Promise<Commands[K]["result"]> {
  const backend = await getBackend();
  try {
    return await backend.invoke(cmd, (rest[0] ?? {}) as Commands[K]["args"]);
  } catch (error) {
    throw error instanceof Error ? error : new Error(errorMessage(error));
  }
}

/** Subscribe to a backend event. Resolves to an unlisten function. */
export async function listen<E extends EventName>(
  event: E,
  handler: (payload: Events[E]) => void,
): Promise<Unlisten> {
  const backend = await getBackend();
  return backend.listen(event, handler);
}

/**
 * Attach to a viewer session's binary video stream (§5.3 packets).
 * Re-attaching replaces the previous channel and makes the host send a keyframe.
 * Resolves to a detach function that stops delivering packets to `onPacket`.
 */
export async function attachVideo(
  sessionId: string,
  onPacket: (packet: ArrayBuffer) => void,
): Promise<() => void> {
  const backend = await getBackend();
  const handle = backend.createVideoChannel(onPacket);
  try {
    await backend.invoke("attach_video", { sessionId, onFrame: handle.channel });
  } catch (error) {
    handle.close();
    throw error instanceof Error ? error : new Error(errorMessage(error));
  }
  return handle.close;
}

/** Files dragged from Finder / File Explorer over the window (Tauri's native drag and drop). */
export async function onFileDrag(handler: (event: FileDragEvent) => void): Promise<Unlisten> {
  const backend = await getBackend();
  return backend.onFileDrag(handler);
}

/** Dev controls of the mock backend; null when running inside Tauri. */
export async function getMockControls(): Promise<MockControls | null> {
  const backend = await getBackend();
  return backend.dev ?? null;
}

export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  if (error && typeof error === "object" && "message" in error) return String(error.message);
  return String(error);
}
