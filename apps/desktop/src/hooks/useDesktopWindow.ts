import { useEffect } from "react";
import { sessionLabel } from "../app/actions";
import { HOME_TAB, useApp } from "../app/store";
import { useT } from "../i18n";
import { isTauri } from "../lib/bridge";

// The installed app behaves like a desktop app, not a web page in a window
// (the same rules as KOOMPI Lab's console, apps/console/src/lib/window.ts):
// - the window's title names the computer on screen ("Office iMac – KOOMPI
//   Remote"), so the taskbar, the Dock's window list and Alt+Tab say which;
// - the title bar follows Appearance in Settings (Dark gives a dark title bar
//   on Windows too, where the system draws it);
// - the browser's own keys, right-click menu and the mouse's back button are
//   gone: F5 or Ctrl+R would reload the app in the middle of a session (and
//   end it), Ctrl+P print it, F7 ask about caret browsing.
// Text fields keep their right-click menu (cut, copy, paste), and so does
// selected text. The remote screen handles its own right-click and keys
// (lib/video/input.ts) and is left alone. In the browser mock (development)
// only the title changes.

/** Development builds keep reload and Inspect for whoever works on the app. */
const lockedDown = () => isTauri() && import.meta.env.PROD;

const EDITABLE = "input, textarea, [contenteditable]:not([contenteditable='false'])";

/** Keys a browser keeps for itself: reload, print, save, view source, find, caret browsing, back. */
function browserKey(event: KeyboardEvent): boolean {
  const key = event.key.toLowerCase();
  if (["f3", "f5", "f7", "f12", "browserback", "browserforward", "browserrefresh"].includes(key)) return true;
  // Ctrl only: on a Mac, ⌘H (hide) and ⌘Q (quit) are the system's and stay so.
  if (event.ctrlKey && ["r", "p", "s", "u", "g", "j", "h", "o", "f"].includes(key)) return true;
  if (event.ctrlKey && event.shiftKey && ["i", "j", "c"].includes(key)) return true;
  return event.altKey && (key === "arrowleft" || key === "arrowright");
}

async function tauriWindow() {
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  return getCurrentWindow();
}

export function useDesktopWindow() {
  const t = useT();
  const theme = useApp((s) => s.settings?.theme);
  const session = useApp((s) => (s.activeTab === HOME_TAB ? undefined : s.sessions[s.activeTab]));
  // The title follows a contact's new name too.
  useApp((s) => s.contacts);

  const title = session ? `${sessionLabel(session)} – ${t.app.name}` : t.app.name;
  useEffect(() => {
    document.title = title;
    if (isTauri())
      void tauriWindow()
        .then((win) => win.setTitle(title))
        .catch(() => {});
  }, [title]);

  useEffect(() => {
    if (!theme || !isTauri()) return;
    // null: follow the computer again.
    void tauriWindow()
      .then((win) => win.setTheme(theme === "system" ? null : theme))
      .catch(() => {});
  }, [theme]);

  useEffect(() => {
    if (!lockedDown()) return;
    const onKey = (event: KeyboardEvent) => {
      if (browserKey(event)) event.preventDefault();
    };
    const onMenu = (event: MouseEvent) => {
      if (event.defaultPrevented) return;
      const target = event.target as Element | null;
      if (target?.closest(EDITABLE)) return;
      const selection = window.getSelection();
      if (selection && !selection.isCollapsed && target && selection.containsNode(target, true)) return;
      event.preventDefault();
    };
    // The mouse's back and forward buttons would leave the app for a blank page.
    const onMouse = (event: MouseEvent) => {
      if (event.button === 3 || event.button === 4) event.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("contextmenu", onMenu);
    window.addEventListener("mouseup", onMouse);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("contextmenu", onMenu);
      window.removeEventListener("mouseup", onMouse);
    };
  }, []);
}
