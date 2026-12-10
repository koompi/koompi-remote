import { CircleXmark, Lock, PlugConnection, ShieldExclamation } from "@gravity-ui/icons";
import { AlertDialog, Button, Card, Spinner } from "@heroui/react";
import { useState, type ReactNode } from "react";
import { closeTab, retry, trustNewKeyAndRetry } from "../../app/actions";
import { reasonDetail, reasonText, useT } from "../../i18n";
import type { SessionInfo } from "../../lib/bridge";

interface SessionOverlayProps {
  info: SessionInfo;
  who: string;
  /** The password prompt is open for this session. */
  passwordPrompt: boolean;
  /** Connected, but no frame decoded yet. */
  waitingForVideo: boolean;
}

/** Centered status card over the stage for every state but a live picture. */
export function SessionOverlay({ info, who, passwordPrompt, waitingForVideo }: SessionOverlayProps) {
  const t = useT();
  const cancel = (
    <Button variant="secondary" className="rounded-full" onPress={() => closeTab(info.sessionId)}>
      {t.session.cancel}
    </Button>
  );

  switch (info.state) {
    case "connecting":
      return (
        <Panel icon={<Spinner color="current" />} title={t.session.connectingTitle} body={t.session.connectingTo(who)}>
          {cancel}
        </Panel>
      );
    case "awaiting_accept":
      return (
        <Panel icon={<Spinner color="current" />} title={t.session.awaitingTitle} body={t.session.awaitingBody(who)}>
          {cancel}
        </Panel>
      );
    case "authenticating":
      return passwordPrompt ? (
        <Panel icon={<Lock className="size-6" />} title={t.session.passwordTitle} body={t.session.passwordBody(who)}>
          {cancel}
        </Panel>
      ) : (
        <Panel icon={<Spinner color="current" />} title={t.session.authenticatingTitle} body={t.session.authenticatingBody}>
          {cancel}
        </Panel>
      );
    case "failed":
    case "closed": {
      if (info.reasonCode === "identity_changed") return <IdentityChangedPanel info={info} who={who} />;
      const failed = info.state === "failed";
      return (
        <Panel
          dim
          icon={failed ? <CircleXmark className="size-6" /> : <PlugConnection className="size-6" />}
          title={failed ? t.session.failedTitle : t.session.closedTitle}
          body={info.reasonCode || failed ? reasonText(t, info) : undefined}
          detail={reasonDetail(info)}
        >
          <Button variant="secondary" className="rounded-full" onPress={() => closeTab(info.sessionId)}>
            {t.session.closeTab}
          </Button>
          <Button variant="primary" className="rounded-full" onPress={() => void retry(info.sessionId)}>
            {failed ? t.common.retry : t.session.reconnect}
          </Button>
        </Panel>
      );
    }
    case "connected":
      return waitingForVideo ? (
        <div className="absolute inset-0 flex items-center justify-center" role="status">
          <span className="flex items-center gap-2 text-sm text-stage-foreground/70">
            <Spinner size="sm" color="current" />
            {t.session.waitingForVideo}
          </span>
        </div>
      ) : null;
  }
}

/**
 * Security warning: the peer's key differs from the one pinned on first
 * connect. Trusting the new key needs an explicit confirmation.
 */
function IdentityChangedPanel({ info, who }: { info: SessionInfo; who: string }) {
  const t = useT();
  const [confirming, setConfirming] = useState(false);

  return (
    <Panel
      dim
      danger
      icon={<ShieldExclamation className="size-7" />}
      title={t.identity.title}
      body={reasonText(t, info)}
    >
      <Button variant="primary" className="rounded-full" onPress={() => closeTab(info.sessionId)}>
        {t.common.cancel}
      </Button>
      <Button variant="danger-soft" className="rounded-full" onPress={() => setConfirming(true)}>
        {t.identity.trust}
      </Button>
      <AlertDialog.Backdrop isOpen={confirming} onOpenChange={setConfirming}>
        <AlertDialog.Container>
          <AlertDialog.Dialog className="sm:max-w-[420px]">
            <AlertDialog.Header>
              <AlertDialog.Icon status="danger" />
              <AlertDialog.Heading>{t.identity.confirmTitle}</AlertDialog.Heading>
            </AlertDialog.Header>
            <AlertDialog.Body>
              <p className="text-sm text-pretty text-muted">{t.identity.confirmBody(who)}</p>
            </AlertDialog.Body>
            <AlertDialog.Footer>
              <Button slot="close" variant="tertiary">
                {t.common.cancel}
              </Button>
              <Button slot="close" variant="danger" onPress={() => void trustNewKeyAndRetry(info.sessionId)}>
                {t.identity.confirm}
              </Button>
            </AlertDialog.Footer>
          </AlertDialog.Dialog>
        </AlertDialog.Container>
      </AlertDialog.Backdrop>
    </Panel>
  );
}

function Panel({
  icon,
  title,
  body,
  detail,
  children,
  dim = false,
  danger = false,
}: {
  icon: ReactNode;
  title: string;
  body?: string;
  /** English diagnostic text, only when the reason code says nothing specific. */
  detail?: string | null;
  children: ReactNode;
  dim?: boolean;
  /** Security warning: a red rim, red tint and red shield. Unmistakable. */
  danger?: boolean;
}) {
  const t = useT();
  return (
    <div
      className={`absolute inset-0 z-20 flex items-center justify-center p-6 ${dim ? "bg-stage/70" : ""}`}
      role={danger ? "alert" : "status"}
      aria-live={danger ? "assertive" : "polite"}
    >
      <Card
        className={`kr-rise w-full items-center gap-4 rounded-2xl p-7 text-center ${
          danger
            ? "max-w-md border-2 border-danger bg-[var(--alarm-fill)]"
            : "max-w-sm"
        }`}
      >
        <span
          aria-hidden="true"
          className={`grid size-14 place-items-center rounded-full ${
            danger ? "bg-danger text-danger-foreground" : "glass-flat text-foreground"
          }`}
        >
          {icon}
        </span>
        <Card.Header className="items-center gap-1.5">
          <Card.Title className={danger ? "text-lg font-medium" : "text-base font-medium"}>{title}</Card.Title>
          {body && <Card.Description className={`text-pretty ${danger ? "text-foreground" : ""}`}>{body}</Card.Description>}
          {detail && (
            <span className="text-xs text-muted select-text">{t.session.detail(detail)}</span>
          )}
        </Card.Header>
        <Card.Footer className="flex-wrap justify-center gap-2">{children}</Card.Footer>
      </Card>
    </div>
  );
}
