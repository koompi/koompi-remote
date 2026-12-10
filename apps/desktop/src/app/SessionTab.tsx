import { CircleXmark, Display, PlugConnection, ShieldExclamation } from "@gravity-ui/icons";
import { Chip, CloseButton, Spinner, Tabs, Tooltip } from "@heroui/react";
import { reasonText, useT } from "../i18n";
import { closeTab, sessionLabel } from "./actions";
import { useApp } from "./store";

/** One viewer session in the title-bar tab strip. */
export function SessionTab({ sessionId }: { sessionId: string }) {
  const t = useT();
  const info = useApp((s) => s.sessions[sessionId]);
  const unread = useApp((s) => s.unread[sessionId] ?? 0);
  // Re-render when contact aliases change.
  useApp((s) => s.contacts);
  if (!info) return null;

  const label = sessionLabel(info);
  const busy = info.state === "connecting" || info.state === "authenticating" || info.state === "awaiting_accept";
  const failed = info.state === "failed";
  const closed = info.state === "closed";
  const why = failed || closed ? reasonText(t, info, failed ? t.session.failedTitle : t.session.closedTitle) : "";
  // Red is kept for security warnings: only a changed key turns the tab red.
  const security = info.reasonCode === "identity_changed" || info.reasonCode === "identity_mismatch";

  return (
    <Tabs.Tab
      id={sessionId}
      aria-label={label}
      className="w-auto max-w-60 min-w-28 shrink justify-start gap-2 ps-3 pe-1 text-[13px]"
    >
      {busy ? (
        <Spinner size="sm" color="current" className="shrink-0" />
      ) : failed || closed ? (
        // Why it failed/ended, on hover over the status icon.
        <Tooltip delay={300}>
          <Tooltip.Trigger aria-label={why} className="flex shrink-0 rounded-full">
            {security ? (
              <ShieldExclamation className="size-4 text-danger-soft-foreground" aria-hidden="true" />
            ) : failed ? (
              <CircleXmark className="size-4" aria-hidden="true" />
            ) : (
              <PlugConnection className="size-4" aria-hidden="true" />
            )}
          </Tooltip.Trigger>
          <Tooltip.Content placement="bottom" className="max-w-72">
            {why}
          </Tooltip.Content>
        </Tooltip>
      ) : (
        <span className="relative flex shrink-0" aria-hidden="true">
          <Display className="size-3.5" />
          {/* The trust colour marks a live connection. */}
          {info.state === "connected" && <span className="live-dot live-dot--sm absolute -end-1 -bottom-0.5" />}
        </span>
      )}
      <span className="min-w-0 flex-1 truncate text-start">{label}</span>
      {unread > 0 && (
        <Chip color="accent" variant="primary" size="sm" className="shrink-0" aria-label={t.chat.newMessage(label)}>
          {unread}
        </Chip>
      )}
      <CloseButton
        aria-label={t.app.closeTab(label)}
        excludeFromTabOrder
        className="size-5 shrink-0"
        onPress={() => closeTab(sessionId)}
      />
      <Tabs.Indicator />
    </Tabs.Tab>
  );
}
