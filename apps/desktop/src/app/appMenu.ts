import { useEffect } from "react";
import { focusAddressField } from "../hooks/useAppShortcuts";
import { useT } from "../i18n";
import { invoke, listen, type MenuCommand } from "../lib/bridge";
import {
  closeTab,
  editContact,
  openChat,
  openSettings,
  selectTab,
  setDockPanel,
  setReportProblemOpen,
  showHome,
  showProducts,
} from "./actions";
import { openFiles } from "./files";
import { appStore, HOME_TAB, useApp } from "./store";

/** The selected tab's viewer session, if a session tab is selected. */
function activeSession(): string | null {
  const { activeTab, tabs } = appStore.get();
  return activeTab !== HOME_TAB && tabs.includes(activeTab) ? activeTab : null;
}

/** Hand the keyboard back from the remote screen: focus leaves it, so it releases every key. */
function releaseKeyboard() {
  const dock = [...document.querySelectorAll<HTMLElement>(".kr-dock")].find((el) => el.offsetParent !== null);
  dock?.querySelector<HTMLElement>("button")?.focus();
}

/** The remote screen (RemoteCanvas, role="application") has keyboard focus. */
function remoteHasKeyboard() {
  return document.activeElement instanceof HTMLCanvasElement && document.activeElement.getAttribute("role") === "application";
}

/** Step through Home and the session tabs, wrapping at either end. */
function stepTab(step: 1 | -1) {
  const { activeTab, tabs } = appStore.get();
  const order = [HOME_TAB, ...tabs];
  const index = order.indexOf(activeTab);
  selectTab(order[(index + step + order.length) % order.length]);
}

/** Each menu command runs the same action as its button. */
function run(command: MenuCommand) {
  const session = activeSession();
  switch (command) {
    case "about":
      openSettings("about");
      break;
    case "settings":
      openSettings();
      break;
    case "connect":
      focusAddressField();
      break;
    case "add-device":
      showHome();
      editContact();
      break;
    case "show-home":
      showHome();
      break;
    case "show-products":
      showProducts();
      break;
    case "previous-tab":
      stepTab(-1);
      break;
    case "next-tab":
      stepTab(1);
      break;
    case "session-screen":
      if (session) setDockPanel(session, "screen");
      break;
    case "session-keys":
      if (session) setDockPanel(session, "keys");
      break;
    case "session-files":
      if (session) openFiles(session);
      break;
    case "session-chat":
      if (session) openChat(session);
      break;
    case "release-keyboard":
      releaseKeyboard();
      break;
    case "end-session":
      // The same as the dock's End button. While the remote screen has the
      // keyboard, ⌘W belongs to the remote computer: WebKit lets its keydown
      // handler (which calls preventDefault) take it before the menu. Should
      // the menu still see it, the session must not end, so End Session does
      // nothing until the keyboard is handed back (hold Esc); the dock's End
      // button always works.
      if (session && !remoteHasKeyboard()) closeTab(session);
      break;
    case "report-problem":
      // Help › Report a Problem…: the same dialog as Settings › About's button.
      setReportProblemOpen(true);
      break;
  }
}

/**
 * The macOS menu bar (src-tauri/src/menu.rs): sends its labels in the UI's
 * language and what the selected tab allows, again whenever either changes,
 * and runs the commands it sends back. Rust ignores it on Windows and Linux;
 * in the browser mock, the dev controls' `menuCommand` stands in for the menu.
 */
export function useAppMenu() {
  const t = useT();
  const hasTabs = useApp((s) => s.tabs.length > 0);
  const sessionTab = useApp((s) => s.activeTab !== HOME_TAB && s.tabs.includes(s.activeTab));
  const sessionLive = useApp((s) => s.activeTab !== HOME_TAB && s.sessions[s.activeTab]?.state === "connected");

  useEffect(() => {
    invoke("set_app_menu", { menu: { labels: t.menu, sessionTab, sessionLive, hasTabs } }).catch((error) =>
      console.warn("menu bar not updated", error),
    );
  }, [t, sessionTab, sessionLive, hasTabs]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void listen("menu-command", ({ command }) => run(command)).then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);
}
