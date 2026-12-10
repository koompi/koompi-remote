import { useEffect } from "react";
import { notifyError, setFullscreen } from "../app/actions";
import { appStore, useApp } from "../app/store";
import { getT } from "../i18n";
import { isTauri } from "../lib/bridge";

async function tauriWindow() {
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  return getCurrentWindow();
}

/**
 * Keeps the window's full-screen state in sync with `appStore.fullscreen`.
 * Tauri: native window full screen (needs `core:window:allow-set-fullscreen`);
 * browser / fallback: the DOM Fullscreen API on <html>.
 */
export function useFullscreenSync() {
  const fullscreen = useApp((s) => s.fullscreen);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      if (isTauri()) {
        try {
          const win = await tauriWindow();
          if ((await win.isFullscreen()) !== fullscreen) await win.setFullscreen(fullscreen);
          return;
        } catch (error) {
          console.warn("Tauri full screen unavailable, using DOM API", error);
        }
      }
      try {
        if (fullscreen && !document.fullscreenElement) await document.documentElement.requestFullscreen();
        if (!fullscreen && document.fullscreenElement) await document.exitFullscreen();
      } catch (error) {
        if (fullscreen && !cancelled) {
          setFullscreen(false);
          notifyError(getT().errors.fullscreenFailed, error);
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [fullscreen]);

  // Leaving full screen from outside the app (Esc, window controls).
  useEffect(() => {
    const onDomChange = () => {
      if (!document.fullscreenElement && appStore.get().fullscreen && !isTauri()) setFullscreen(false);
    };
    document.addEventListener("fullscreenchange", onDomChange);

    let unlisten: (() => void) | undefined;
    let disposed = false;
    if (isTauri()) {
      void tauriWindow()
        .then((win) =>
          win.onResized(async () => {
            const native = await win.isFullscreen();
            if (native !== appStore.get().fullscreen) setFullscreen(native);
          }),
        )
        .then((fn) => {
          if (disposed) fn();
          else unlisten = fn;
        })
        .catch(() => {});
    }
    return () => {
      disposed = true;
      document.removeEventListener("fullscreenchange", onDomChange);
      unlisten?.();
    };
  }, []);
}
