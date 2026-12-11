import { ArrowDownToLine, ArrowUpFromLine, FileArrowUp, Files, FolderOpen, HandStop, TriangleExclamation, Xmark } from "@gravity-ui/icons";
import { Alert, Button, EmptyState, Popover, ProgressBar } from "@heroui/react";
import { useMemo, useState } from "react";
import { updateHostPermissions } from "../../app/actions";
import { cancelTransfer, chooseFilesToSend, isBusy, revealTransfer } from "../../app/files";
import { useApp } from "../../app/store";
import { IconButton } from "../../components/IconButton";
import { useT, type Strings } from "../../i18n";
import type { FileTransfer } from "../../lib/bridge";
import { formatBytes } from "../../lib/format";

const EMPTY: FileTransfer[] = [];

interface FilesPanelProps {
  sessionId: string;
  /** The other side's name. */
  who: string;
  /** "viewer": in the session dock; "host": from the host banner. */
  side: "viewer" | "host";
}

/**
 * One session's files, both directions: Send files…, then every transfer,
 * newest first, with its progress, why it stopped, Cancel and Show in folder.
 * The same panel opens from the session dock (viewer) and the host banner.
 */
export function FilesPanel({ sessionId, who, side }: FilesPanelProps) {
  const t = useT();
  const transfers = useApp((s) => s.transfers[sessionId] ?? EMPTY);
  const info = useApp((s) => s.sessions[sessionId]);
  const allowed = info?.granted?.fileTransfer ?? false;
  const connected = info?.state === "connected";
  const newestFirst = useMemo(() => [...transfers].reverse(), [transfers]);
  const [choosing, setChoosing] = useState(false);

  const choose = async () => {
    setChoosing(true);
    await chooseFilesToSend(sessionId);
    setChoosing(false);
  };

  return (
    <div className="flex flex-col">
      <div className="flex flex-col gap-1 px-4 pt-3.5 pb-3">
        <div className="flex items-center justify-between gap-3">
          <Popover.Heading className="text-sm font-medium">{t.files.title}</Popover.Heading>
          <Button
            size="sm"
            variant="primary"
            className="shrink-0 gap-1.5 rounded-full ps-3 pe-3.5"
            isDisabled={!allowed || !connected}
            isPending={choosing}
            onPress={() => void choose()}
          >
            <FileArrowUp className="size-4" />
            {t.files.send}
          </Button>
        </div>
        {/* One hint: where dropped files go is on every received row and toast. */}
        {allowed && <p className="text-xs text-pretty text-muted">{side === "viewer" ? t.files.dragHint : t.files.savedHint}</p>}
      </div>

      {!allowed && (
        <Alert status="warning" className="mx-3 mb-3 w-auto items-start gap-3 rounded-xl">
          <Alert.Indicator>
            <HandStop className="size-4" />
          </Alert.Indicator>
          <Alert.Content className="min-w-0">
            <Alert.Title>{side === "viewer" ? t.files.notAllowedTitle(who) : t.files.offTitle}</Alert.Title>
            <Alert.Description className="text-pretty">
              {side === "viewer" ? t.files.notAllowedBody : t.files.offBody}
            </Alert.Description>
            {side === "host" && info?.granted && connected && (
              <Button
                size="sm"
                variant="secondary"
                className="mt-2 rounded-full"
                onPress={() => info.granted && void updateHostPermissions(sessionId, { ...info.granted, fileTransfer: true })}
              >
                {t.files.turnOn}
              </Button>
            )}
          </Alert.Content>
        </Alert>
      )}

      {newestFirst.length > 0 ? (
        <ul aria-label={t.files.listLabel} className="flex flex-col gap-0.5 px-2 pb-3">
          {newestFirst.map((transfer) => (
            <TransferRow key={transfer.transferId} transfer={transfer} />
          ))}
        </ul>
      ) : (
        allowed && (
          <EmptyState className="flex flex-col items-center gap-1 px-6 pt-3 pb-7 text-center">
            <Files className="mb-1 size-6 text-muted" aria-hidden="true" />
            <span className="text-sm font-medium text-foreground">{t.files.emptyTitle}</span>
            <span className="text-xs text-pretty text-muted">{t.files.emptyBody}</span>
          </EmptyState>
        )
      )}
    </div>
  );
}

/** "Waiting · 2.4 MB", the dot bound to what follows so a wrap never leaves it dangling. */
function meta(label: string, detail: string): string {
  return `${label} ·\u00a0${detail}`;
}

/** The state line under a file's name. */
function stateLine(t: Strings, transfer: FileTransfer): string {
  const size = formatBytes(transfer.size);
  switch (transfer.state) {
    case "waiting":
      return meta(t.files.waiting, size);
    case "active":
      return meta(
        transfer.direction === "send" ? t.files.sendingNow : t.files.receivingNow,
        t.files.progress(formatBytes(transfer.transferred), size),
      );
    case "done":
      if (transfer.direction === "send") return meta(t.files.sent, size);
      return transfer.savedName && transfer.savedName !== transfer.name
        ? t.files.savedAs(transfer.savedName)
        : meta(t.files.savedTo, size);
    case "failed":
    case "cancelled":
      return transfer.reasonCode ? t.transferReasons[transfer.direction][transfer.reasonCode] : t.reasons.other;
  }
}

function TransferRow({ transfer }: { transfer: FileTransfer }) {
  const t = useT();
  const { sessionId, transferId, direction, name, state } = transfer;
  const busy = isBusy(transfer);
  // A stop the user didn't ask for gets the warning glyph; their own Cancel doesn't.
  const problem = (state === "failed" || state === "cancelled") && transfer.reasonCode !== "cancelled";
  const line = stateLine(t, transfer);

  return (
    <li className="grid grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-x-3 rounded-xl px-2 py-2">
      <span
        aria-hidden="true"
        className={`grid size-8 shrink-0 place-items-center rounded-full bg-default ${state === "done" ? "text-foreground" : "text-muted"}`}
      >
        {direction === "send" ? <ArrowUpFromLine className="size-4" /> : <ArrowDownToLine className="size-4" />}
      </span>

      <div className="flex min-w-0 flex-col gap-1">
        <FileName name={name} />
        {state === "active" && (
          <ProgressBar
            aria-label={direction === "send" ? t.files.sending(name) : t.files.receiving(name)}
            value={transfer.transferred}
            maxValue={Math.max(1, transfer.size)}
            size="sm"
            color="accent"
          >
            <ProgressBar.Track>
              <ProgressBar.Fill />
            </ProgressBar.Track>
          </ProgressBar>
        )}
        {/* Wraps rather than truncates: the size is at the end and must stay readable. */}
        <span className="flex min-w-0 items-start gap-1 text-xs text-muted">
          {problem && <TriangleExclamation className="mt-[0.2em] text-warning-soft-foreground size-3 shrink-0" aria-hidden="true" />}
          <span className={`min-w-0 text-pretty break-words ${problem ? "" : "tabular"}`}>{line}</span>
        </span>
      </div>

      {busy ? (
        <IconButton
          label={t.files.cancelLabel(name)}
          size="sm"
          tooltipPlacement="top"
          className="size-8 rounded-full"
          onPress={() => void cancelTransfer(sessionId, transferId)}
        >
          <Xmark className="size-4" />
        </IconButton>
      ) : direction === "receive" && state === "done" ? (
        <Button
          size="sm"
          variant="secondary"
          className="gap-1.5 rounded-full ps-2.5 pe-3"
          onPress={() => void revealTransfer(sessionId, transferId)}
        >
          <FolderOpen className="size-4" />
          {t.files.showInFolder}
        </Button>
      ) : (
        <span />
      )}
    </li>
  );
}

/**
 * A file name that shortens in the middle, so the extension always shows
 * ("Ministry of Education – sch….xlsx"); the full name is the tooltip.
 */
function FileName({ name }: { name: string }) {
  const dot = name.lastIndexOf(".");
  const hasExt = dot > 0 && name.length - dot <= 8;
  const stem = hasExt ? name.slice(0, dot) : name;
  const ext = hasExt ? name.slice(dot) : "";
  return (
    <span className="flex min-w-0 text-sm text-foreground" title={name}>
      <span className="truncate">{stem}</span>
      {ext && <span className="shrink-0">{ext}</span>}
    </span>
  );
}
