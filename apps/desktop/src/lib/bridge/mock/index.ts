/**
 * In-browser mock of the Rust backend, used automatically when the UI runs
 * outside Tauri (`pnpm dev`). Loaded via dynamic import only.
 *
 * Scenario addresses (type them in "Remote address"):
 *   999 999 999  peer offline -> failed
 *   222 222 222  password required (password: "koompi"), 3 attempts
 *   333 333 333  awaiting accept -> declined
 *   444 444 444  connects, then drops after 20 s
 *   555 555 555  connects view-only (no input / clipboard)
 *   any other    connecting -> awaiting_accept -> connected
 *                (with any password: unattended, skips the accept step)
 *
 * Dev controls: the "Mock" menu in the title bar, or `window.__krMock`
 * (simulateIncoming(), peerChat(), peerSendsFile(), failTransfer(),
 * peerSetsFileTransfer(), fileDrag(), toggleNetwork(), resetPermissions(),
 * updateAvailable(version), updateFails(code), updateUpToDate(), reset()).
 *
 * Updates: the first automatic check runs 10 s after start and finds
 * nothing newer unless a dev control says otherwise; Restart to update
 * reloads the page as the new version (reset() goes back to 0.1.4).
 */
import type { Backend } from "../backend";
import { MockServer } from "./server";

declare global {
  interface Window {
    __krMock?: Backend["dev"];
  }
}

export function createMockBackend(): Backend {
  const server = new MockServer();
  window.__krMock = server.controls;
  console.info(
    "%cKOOMPI Remote%c mock backend active — try window.__krMock.simulateIncoming()",
    "font-weight:600",
    "",
  );

  return {
    kind: "mock",
    invoke: (cmd, args) => server.handle(cmd, args),
    listen: async (event, handler) => server.emitter.on(event, handler),
    onFileDrag: async (handler) => server.onFileDrag(handler),
    createVideoChannel(onPacket) {
      const channel = { onmessage: onPacket, closed: false };
      return {
        channel,
        close() {
          channel.closed = true;
        },
      };
    },
    dev: server.controls,
  };
}
