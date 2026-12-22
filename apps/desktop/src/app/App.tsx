import { Spinner, Toast, useTheme } from "@heroui/react";
import { useEffect } from "react";
import { ContactDialog } from "../features/contacts/ContactDialog";
import { IncomingRequestDialog } from "../features/incoming/IncomingRequestDialog";
import { SettingsModal } from "../features/settings/SettingsModal";
import { ReportProblemDialog } from "../features/problems/ReportProblemDialog";
import { AdminRestartDialog } from "../features/incoming/AdminRestartDialog";
import { UnattendedPasswordDialog } from "../features/settings/UnattendedPasswordDialog";
import { useDesktopWindow } from "../hooks/useDesktopWindow";
import { useFullscreenSync } from "../hooks/useFullscreenSync";
import { useT } from "../i18n";
import { applyPlatform } from "../lib/platform";
import { bootstrap, notifyError } from "./actions";
import { AppFrame } from "./AppFrame";
import { startFileTransfers } from "./files";
import { useApp } from "./store";
import { startUpdates } from "./updates";

/** Applies settings.theme ("system" | "light" | "dark") to <html> via HeroUI's useTheme. */
function useThemeFromSettings() {
  const preference = useApp((s) => s.settings?.theme);
  const { setTheme } = useTheme("system");
  useEffect(() => {
    if (preference) setTheme(preference);
  }, [preference, setTheme]);
}

/** LocalInfo.os is the authoritative platform (the UA string can be generic). */
function usePlatformFromLocalInfo() {
  const os = useApp((s) => s.localInfo?.os);
  useEffect(() => {
    if (os) applyPlatform(os);
  }, [os]);
}

export function App() {
  const t = useT();
  const booted = useApp((s) => s.booted);
  useThemeFromSettings();
  usePlatformFromLocalInfo();
  useFullscreenSync();
  useDesktopWindow();

  useEffect(() => {
    let cleanup: (() => void) | undefined;
    let cancelled = false;
    bootstrap()
      .then((unlisten) => {
        if (cancelled) unlisten();
        else cleanup = unlisten;
      })
      .catch((error) => notifyError((t) => t.errors.loadFailed, error));
    return () => {
      cancelled = true;
      cleanup?.();
    };
  }, []);

  // File transfers, "open files" notifications and files dragged over the window.
  useEffect(() => {
    let cleanup: (() => void) | undefined;
    let cancelled = false;
    startFileTransfers()
      .then((unlisten) => {
        if (cancelled) unlisten();
        else cleanup = unlisten;
      })
      .catch((error) => console.warn("file transfer events unavailable", error));
    return () => {
      cancelled = true;
      cleanup?.();
    };
  }, []);

  // Automatic updates: the current status, then `update-status` events.
  useEffect(() => {
    let cleanup: (() => void) | undefined;
    let cancelled = false;
    startUpdates()
      .then((unlisten) => {
        if (cancelled) unlisten();
        else cleanup = unlisten;
      })
      .catch((error) => console.warn("update events unavailable", error));
    return () => {
      cancelled = true;
      cleanup?.();
    };
  }, []);

  return (
    <>
      {booted ? (
        <AppFrame />
      ) : (
        <div className="flex h-full items-center justify-center" role="status" aria-label={t.app.name}>
          <Spinner size="lg" />
        </div>
      )}
      <IncomingRequestDialog />
      <SettingsModal />
      <UnattendedPasswordDialog />
      <AdminRestartDialog />
      <ReportProblemDialog />
      <ContactDialog />
      <Toast.Provider placement="bottom end" />
    </>
  );
}
