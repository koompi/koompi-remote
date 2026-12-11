import { Channel, invoke as tauriInvoke, type InvokeArgs } from "@tauri-apps/api/core";
import { listen as tauriListen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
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

  // The webview's native drag and drop: Tauri reports positions in physical
  // pixels from the webview's top left; the UI works in CSS pixels.
  onFileDrag(handler) {
    return getCurrentWebview().onDragDropEvent(({ payload }) => {
      const ratio = window.devicePixelRatio || 1;
      switch (payload.type) {
        case "enter":
        case "drop":
          handler({ type: payload.type, paths: payload.paths, x: payload.position.x / ratio, y: payload.position.y / ratio });
          break;
        case "over":
          handler({ type: "over", x: payload.position.x / ratio, y: payload.position.y / ratio });
          break;
        case "leave":
          handler({ type: "leave" });
          break;
      }
    });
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
