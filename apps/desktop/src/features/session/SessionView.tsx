import { useEffect, useRef, useState, type PointerEvent } from "react";
import { sessionLabel } from "../../app/actions";
import { useApp } from "../../app/store";
import { useT } from "../../i18n";
import { ChatDrawer } from "./ChatDrawer";
import { PasswordModal } from "./PasswordModal";
import { RemoteCanvas } from "./RemoteCanvas";
import { SessionDock, type DockPanel } from "./SessionDock";
import { SessionOverlay } from "./SessionOverlay";

/** The dock comes back when the pointer is this close to the bottom edge. */
const REVEAL_ZONE_PX = 120;
/** The pointer must rest in the remote screen this long before the dock tucks. */
const TUCK_DELAY_MS = 900;
/** After connecting, the dock stays out this long so nobody misses it. */
const FIRST_LOOK_MS = 5000;

/**
 * When the dock tucks away: only while the pointer is working in the remote
 * screen, away from the bottom edge. It comes back on pointer-near-bottom,
 * when the pointer leaves the screen, on keyboard focus, and never tucks
 * while one of its popovers is open or during the first few seconds.
 */
function useDockTuck(connected: boolean) {
  const [inScreen, setInScreen] = useState(false);
  const [firstLook, setFirstLook] = useState(true);
  const [focusWithin, setFocusWithin] = useState(false);
  const [panel, setPanel] = useState<DockPanel | null>(null);
  const timer = useRef<number | undefined>(undefined);

  useEffect(() => {
    if (!connected) return;
    const id = window.setTimeout(() => setFirstLook(false), FIRST_LOOK_MS);
    return () => {
      window.clearTimeout(id);
      setFirstLook(true);
    };
  }, [connected]);

  useEffect(() => () => window.clearTimeout(timer.current), []);

  const reveal = () => {
    window.clearTimeout(timer.current);
    timer.current = undefined;
    setInScreen(false);
  };

  const onPointerMove = (event: PointerEvent<HTMLElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    const nearBottom = event.clientY > rect.bottom - REVEAL_ZONE_PX;
    const overDock = (event.target as Element).closest?.(".kr-dock");
    if (nearBottom || overDock) {
      reveal();
    } else if (timer.current === undefined) {
      timer.current = window.setTimeout(() => {
        timer.current = undefined;
        setInScreen(true);
      }, TUCK_DELAY_MS);
    }
  };

  const tucked = connected && inScreen && !firstLook && !focusWithin && panel === null;
  return { tucked, panel, setPanel, setFocusWithin, onPointerMove, onPointerLeave: reveal };
}

/** One viewer session: remote screen, dock, state overlays, chat. */
export function SessionView({ sessionId, isActive }: { sessionId: string; isActive: boolean }) {
  const t = useT();
  const info = useApp((s) => s.sessions[sessionId]);
  const view = useApp((s) => s.views[sessionId]);
  const stats = useApp((s) => s.stats[sessionId]);
  useApp((s) => s.contacts); // re-render when aliases change
  const [hasFrame, setHasFrame] = useState(false);
  const [wasConnected, setWasConnected] = useState(false);
  const connected = info?.state === "connected";
  const dock = useDockTuck(connected);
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
    <div
      ref={rootRef}
      className="relative h-full overflow-hidden bg-stage"
      onPointerMove={connected ? dock.onPointerMove : undefined}
      onPointerLeave={connected ? dock.onPointerLeave : undefined}
    >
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

      {connected && (
        <SessionDock
          sessionId={sessionId}
          who={who}
          view={view}
          granted={info.granted}
          fingerprint={info.peerFingerprint}
          stats={stats}
          tucked={dock.tucked}
          panel={dock.panel}
          onPanelChange={dock.setPanel}
          onFocusWithinChange={dock.setFocusWithin}
        />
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
