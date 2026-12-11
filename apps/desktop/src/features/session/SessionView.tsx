import { useRef, useState } from "react";
import { sessionLabel, setDockPanel } from "../../app/actions";
import { useApp } from "../../app/store";
import { useT } from "../../i18n";
import { ChatDrawer } from "./ChatDrawer";
import { FileDropOverlay } from "./FileDropOverlay";
import { PasswordModal } from "./PasswordModal";
import { RemoteCanvas } from "./RemoteCanvas";
import { SessionDock } from "./SessionDock";
import { SessionOverlay } from "./SessionOverlay";

/**
 * One viewer session: remote screen, dock, state overlays, chat. The remote screen
 * gets everything above the dock's own band, so the dock never covers any of it:
 * a Windows taskbar or a macOS Dock at the bottom of the remote screen stays
 * clickable (owner, 2026-12-11; it used to float over the screen and tuck away).
 */
export function SessionView({ sessionId, isActive }: { sessionId: string; isActive: boolean }) {
  const t = useT();
  const info = useApp((s) => s.sessions[sessionId]);
  const view = useApp((s) => s.views[sessionId]);
  const stats = useApp((s) => s.stats[sessionId]);
  useApp((s) => s.contacts); // re-render when aliases change
  const [hasFrame, setHasFrame] = useState(false);
  const [wasConnected, setWasConnected] = useState(false);
  const connected = info?.state === "connected";
  const rootRef = useRef<HTMLDivElement>(null);

  if (!info || !view) return null;
  if (connected && !wasConnected) setWasConnected(true);

  const who = sessionLabel(info);
  // §5.2.1: `authenticating` + password_required / wrong_password asks for the
  // password; `authenticating` with no reasonCode is a check in progress.
  const passwordPrompt =
    info.state === "authenticating" &&
    (info.reasonCode === "password_required" || info.reasonCode === "wrong_password");

  return (
    <div ref={rootRef} className="flex h-full flex-col overflow-hidden bg-stage">
      {/* The remote screen is where files dragged from this computer are dropped (app/files.ts). */}
      <div className="relative min-h-0 flex-1" data-file-drop={sessionId}>
        {(connected || wasConnected) && (
          <RemoteCanvas
            sessionId={sessionId}
            streaming={connected}
            isActive={isActive}
            scale={view.scale}
            inputEnabled={connected && (info.granted?.controlInput ?? false)}
            onFirstFrame={setHasFrame}
            onKeyboardRelease={() => rootRef.current?.querySelector<HTMLElement>(".kr-dock button")?.focus()}
            label={t.session.remoteScreen(who)}
            releaseHint={t.session.releaseHint}
          />
        )}

        <SessionOverlay info={info} who={who} passwordPrompt={passwordPrompt} waitingForVideo={!hasFrame} />
        <FileDropOverlay info={info} who={who} />
      </div>

      {connected && (
        <div className="kr-dock-band">
          <SessionDock
            sessionId={sessionId}
            who={who}
            view={view}
            granted={info.granted}
            fingerprint={info.peerFingerprint}
            stats={stats}
            panel={view.panel}
            onPanelChange={(panel) => setDockPanel(sessionId, panel)}
          />
        </div>
      )}

      <PasswordModal
        sessionId={sessionId}
        who={who}
        isOpen={isActive && passwordPrompt}
        wrong={info.reasonCode === "wrong_password"}
        attemptsLeft={info.attemptsLeft}
      />
      <ChatDrawer sessionId={sessionId} who={who} isOpen={isActive && view.chatOpen} />
    </div>
  );
}
