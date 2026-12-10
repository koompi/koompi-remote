import type { EventName, Events } from "../contract";

type AnyHandler = (payload: never) => void;

/** Typed event bus mimicking Tauri events (delivery is asynchronous). */
export class MockEmitter {
  private readonly handlers = new Map<EventName, Set<AnyHandler>>();

  on<E extends EventName>(event: E, handler: (payload: Events[E]) => void): () => void {
    let set = this.handlers.get(event);
    if (!set) {
      set = new Set();
      this.handlers.set(event, set);
    }
    // Every subscription gets its own entry, exactly like Tauri's listen():
    // subscribing the same function twice and unsubscribing once must leave
    // one live subscription. (A Set of raw handlers deduplicated them, so
    // React StrictMode's double bootstrap removed the only `session-updated`
    // listener.)
    const entry: AnyHandler = (payload) => (handler as AnyHandler)(payload);
    set.add(entry);
    return () => {
      set.delete(entry);
    };
  }

  emit<E extends EventName>(event: E, payload: Events[E]): void {
    const set = this.handlers.get(event);
    if (!set) return;
    const snapshot = structuredClone(payload);
    setTimeout(() => {
      for (const handler of set) (handler as (p: Events[E]) => void)(snapshot);
    }, 0);
  }
}
