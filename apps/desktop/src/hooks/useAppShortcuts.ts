import { useEffect } from "react";
import { openSettings, selectTab, showHome } from "../app/actions";
import { appStore, HOME_TAB } from "../app/store";

/** ⌘ on macOS, Ctrl on Windows and Linux. */
export function isMac(): boolean {
  const platform = document.documentElement.dataset.platform;
  if (platform) return platform === "macos";
  return /mac/i.test(navigator.platform);
}

/** The shortcut as people read it: "⌘," on macOS, "Ctrl+," elsewhere. */
export function shortcutLabel(key: string): string {
  return isMac() ? `⌘${key}` : `Ctrl+${key}`;
}

/** The same shortcut for `aria-keyshortcuts`. */
export function ariaShortcut(key: string): string {
  return `${isMac() ? "Meta" : "Control"}+${key === "," ? "Comma" : key}`;
}

/** Put the cursor in "Help someone"'s address field, on Home. */
export function focusAddressField() {
  showHome();
  // The Home panel is hidden while a session tab is active: focus after it shows.
  requestAnimationFrame(() => {
    const input = document.querySelector<HTMLInputElement>(".home-address-input");
    input?.focus();
    input?.select();
  });
}

/**
 * App-wide keyboard shortcuts, the ones people already know from Safari and
 * System Settings (HIG: Keyboards, Settings):
 *   ⌘,        Settings
 *   ⌘L        the address field ("Help someone"), from anywhere
 *   ⌘1 … ⌘8   Home, then each session tab in order; ⌘9 the last tab
 *   ⌘[        Back, from the KOOMPI products page to Home
 * Ctrl replaces ⌘ on Windows and Linux.
 *
 * While the remote screen has the keyboard, every key belongs to the remote
 * computer: its handler calls preventDefault, and nothing here runs. Holding
 * Escape hands the keyboard back.
 */
export function useAppShortcuts() {
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.repeat) return;
      const mod = isMac() ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
      if (!mod || event.altKey || event.shiftKey) return;

      if (event.key === ",") {
        event.preventDefault();
        openSettings();
        return;
      }

      // Navigation stays put while a dialog (Settings, a prompt) is open.
      if (document.querySelector('[role="dialog"][aria-modal="true"], [role="alertdialog"]')) return;

      if (event.key.toLowerCase() === "l") {
        event.preventDefault();
        focusAddressField();
        return;
      }

      if (/^[1-9]$/.test(event.key)) {
        const order = [HOME_TAB, ...appStore.get().tabs];
        const n = Number(event.key);
        const tab = n === 9 ? order[order.length - 1] : order[n - 1];
        if (tab) {
          event.preventDefault();
          if (tab === HOME_TAB) showHome();
          else selectTab(tab);
        }
        return;
      }

      // ⌘[ is Back, as in Safari and Finder: from the products page to Home.
      if (event.key === "[") {
        const { activeTab, homePage } = appStore.get();
        if (activeTab === HOME_TAB && homePage === "products") {
          event.preventDefault();
          showHome();
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}
