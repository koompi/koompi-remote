import { Copy, Eye, FolderOpen, Hand } from "@gravity-ui/icons";
import { Avatar, Button, Chip, Label, Modal, ProgressBar, Separator } from "@heroui/react";
import { useEffect, useRef, useState } from "react";
import { respondIncoming } from "../../app/actions";
import { useApp } from "../../app/store";
import { OsIcon } from "../../components/OsIcon";
import { PermissionSwitch } from "../../components/PermissionSwitch";
import { useNow } from "../../hooks/useNow";
import { useT } from "../../i18n";
import type { IncomingRequest, Permissions } from "../../lib/bridge";
import { displayPeerId, initials } from "../../lib/format";

/** Used when Rust sends no usable `expiresMs` (§5.2.1: Rust waits at least 30 s). */
const FALLBACK_SECONDS = 30;
/**
 * Accept/Dismiss stay disabled this long after a request appears, so a click
 * meant for the previous request (or for the window underneath) can't answer it.
 */
const ARM_DELAY_MS = 600;

/** Host side: "X wants to connect" prompt with permissions and a 30 s countdown. */
export function IncomingRequestDialog() {
  const t = useT();
  const live = useApp((s) => s.incoming[0]);
  const queued = useApp((s) => Math.max(0, s.incoming.length - 1));
  // Keep the last request on screen while the dialog animates closed, so it
  // doesn't flash empty (and keeps its accessible title).
  const [shown, setShown] = useState(live);
  if (live && live !== shown) setShown(live);
  const request = live ?? shown;

  return (
    <Modal.Backdrop
      isOpen={!!live}
      isDismissable={false}
      onOpenChange={(open) => {
        if (!open && live) void respondIncoming(live, false, null);
      }}
    >
      <Modal.Container size="sm" placement="center">
        <Modal.Dialog aria-label={request ? t.incoming.title(request.peerName) : t.incoming.permissionsTitle}>
          {request && (
            <IncomingRequestContent key={request.requestId} request={request} queued={queued} active={!!live} />
          )}
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}

function IncomingRequestContent({
  request,
  queued,
  active,
}: {
  request: IncomingRequest;
  queued: number;
  /** False while the dialog animates out after the request was answered. */
  active: boolean;
}) {
  const t = useT();
  const defaults = useApp((s) => s.settings?.defaultPermissions);
  const [granted, setGranted] = useState<Permissions>(() => ({
    view: true,
    controlInput: request.requested.controlInput && (defaults?.controlInput ?? true),
    clipboard: request.requested.clipboard && (defaults?.clipboard ?? true),
    // Both directions (§3.1); on when asked for and the default allows it.
    fileTransfer: request.requested.fileTransfer && (defaults?.fileTransfer ?? true),
  }));
  // Rust auto-declines at `expiresMs`; the countdown runs to that moment.
  const [{ deadline, total }] = useState(() => {
    const received = Date.now();
    const end = request.expiresMs > received ? request.expiresMs : received + FALLBACK_SECONDS * 1000;
    return { deadline: end, total: Math.max(1, Math.ceil((end - received) / 1000)) };
  });
  const now = useNow(250);
  const remaining = Math.max(0, Math.ceil((deadline - now) / 1000));

  // The content is keyed by requestId, so a queued request remounts and re-arms.
  const [armed, setArmed] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setArmed(true), ARM_DELAY_MS);
    return () => clearTimeout(timer);
  }, []);

  const answered = useRef(false);
  const answer = (accept: boolean) => {
    if (answered.current) return;
    answered.current = true;
    void respondIncoming(request, accept, accept ? granted : null);
  };

  useEffect(() => {
    if (remaining === 0 && !answered.current) {
      answered.current = true;
      void respondIncoming(request, false, null);
    }
  }, [remaining, request]);

  const toggle = (key: keyof Permissions) => (value: boolean) => setGranted((g) => ({ ...g, [key]: value }));

  return (
    <>
      <Modal.Header className="flex-row items-center gap-3">
        <Avatar size="lg" className="glass-flat text-foreground">
          <Avatar.Fallback>{initials(request.peerName)}</Avatar.Fallback>
        </Avatar>
        <div className="flex min-w-0 flex-col">
          <Modal.Heading className="text-base">{t.incoming.title(request.peerName)}</Modal.Heading>
          <span className="flex items-center gap-1.5 text-sm text-muted">
            <OsIcon os={request.peerOs} className="size-3.5" />
            <span className="tabular">{t.incoming.subtitle(displayPeerId(request.peerId), request.peerOs)}</span>
          </span>
        </div>
      </Modal.Header>

      <Modal.Body className="flex flex-col gap-3">
        <Label className="text-xs font-medium text-muted">{t.incoming.permissionsTitle}</Label>
        <div className="flex flex-col gap-3">
          <PermissionSwitch
            icon={<Eye className="size-4" />}
            label={t.incoming.view}
            description={t.incoming.viewHint}
            isSelected
            isDisabled
          />
          <PermissionSwitch
            icon={<Hand className="size-4" />}
            label={t.incoming.control}
            description={request.requested.controlInput ? undefined : t.incoming.notRequested}
            isSelected={granted.controlInput}
            isDisabled={!request.requested.controlInput}
            onChange={toggle("controlInput")}
          />
          <PermissionSwitch
            icon={<Copy className="size-4" />}
            label={t.incoming.clipboard}
            description={request.requested.clipboard ? undefined : t.incoming.notRequested}
            isSelected={granted.clipboard}
            isDisabled={!request.requested.clipboard}
            onChange={toggle("clipboard")}
          />
          <PermissionSwitch
            icon={<FolderOpen className="size-4" />}
            label={t.incoming.files}
            description={request.requested.fileTransfer ? t.incoming.filesHint : t.incoming.notRequested}
            isSelected={granted.fileTransfer}
            isDisabled={!request.requested.fileTransfer}
            onChange={toggle("fileTransfer")}
          />
        </div>

        <Separator className="my-1" />

        <ProgressBar
          aria-label={t.incoming.timeLeft}
          value={remaining}
          maxValue={total}
          size="sm"
          color={remaining <= 10 ? "warning" : "accent"}
          valueLabel={`${remaining} s`}
        >
          <Label className="text-xs text-muted">{t.incoming.countdown(remaining)}</Label>
          <ProgressBar.Track>
            <ProgressBar.Fill />
          </ProgressBar.Track>
        </ProgressBar>
      </Modal.Body>

      <Modal.Footer className="items-center">
        {queued > 0 && (
          <Chip size="sm" className="glass-flat me-auto rounded-full">
            {t.incoming.queued(queued)}
          </Chip>
        )}
        <Button variant="secondary" isDisabled={!armed || !active} onPress={() => answer(false)}>
          {t.incoming.dismiss}
        </Button>
        <Button variant="primary" isDisabled={!armed || !active} onPress={() => answer(true)}>
          {t.incoming.accept}
        </Button>
      </Modal.Footer>
    </>
  );
}
