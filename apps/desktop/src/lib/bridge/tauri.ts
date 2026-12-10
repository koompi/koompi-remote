import { Channel, invoke as tauriInvoke, type InvokeArgs } from "@tauri-apps/api/core";
import { listen as tauriListen } from "@tauri-apps/api/event";
import type { Backend } from "./backend";

/** Raw channel payloads arrive as ArrayBuffer; tolerate JSON byte arrays too. */
function toArrayBuffer(message: unknown): ArrayBuffer | null {
  if (message instanceof ArrayBuffer) return message;
  if (ArrayBuffer.isView(message)) {
    const view = message as ArrayBufferView;
    return view.buffer.slice(view.byteOffset, view.byteOffset + view.byteLength) as ArrayBuffer;
  }
  if (Array.isArray(message)) return new Uint8Array(message as number[]).buffer;
  return null;
}

export const tauriBackend: Backend = {
  kind: "tauri",

  invoke(cmd, args) {
    return tauriInvoke(cmd, args as InvokeArgs);
  },

  listen(event, handler) {
    return tauriListen<Parameters<typeof handler>[0]>(event, (e) => handler(e.payload));
  },

  createVideoChannel(onPacket) {
    let open = true;
    const channel = new Channel<unknown>();
    channel.onmessage = (message) => {
      if (!open) return;
      const buffer = toArrayBuffer(message);
      if (buffer) onPacket(buffer);
    };
    return {
      channel,
      close() {
        open = false;
        channel.onmessage = () => {};
      },
    };
  },
};
