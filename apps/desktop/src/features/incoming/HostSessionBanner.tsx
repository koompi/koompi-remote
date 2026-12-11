import { Comment, Copy, Hand, PersonsLock, PlugConnection } from "@gravity-ui/icons";
import { Badge, Button, Switch } from "@heroui/react";
import { useMemo, type ReactNode } from "react";
import { endHostSession, openChat, updateHostPermissions } from "../../app/actions";
import { useApp } from "../../app/store";
import { useT } from "../../i18n";
import type { SessionInfo } from "../../lib/bridge";
import { clockTime, displayPeerId } from "../../lib/format";
import { ChatDrawer } from "../session/ChatDrawer";

/**
 * Host side: a saffron-rimmed navy banner, top centre, for every session that is
 * on this device: who, what they may do, Chat and End. Always shown while anyone
 * is connected (full screen included); never collapses. Host sessions have no
 * tab, so their chat opens from here (and from the new-message toast); the
 * drawers themselves are in {@link HostChatDrawers}.
 */
export function HostSessionBanner() {
  const t = useT();
  const sessions = useApp((s) => s.sessions);
  const hosts = useMemo(
    () => Object.values(sessions).filter((s) => s.role === "host" && s.state === "connected"),
    [sessions],
  );
  if (hosts.length === 0) return null;

  return (
    <div
      role="region"
      aria-label={t.hostBanner.regionLabel}
      className="relative z-20 flex shrink-0 flex-col items-center gap-2 px-4 pt-3 pb-1"
    >
      {hosts.map((session) => (
        <HostSessionRow key={session.sessionId} session={session} />
      ))}
    </div>
  );
}

/**
 * Chat drawers for the sessions on this device. Mount OUTSIDE `<Tabs>`: React Aria
 * renders a Tabs' children a second time, hidden, to build its collection, and a
 * drawer's portal escapes that copy, so the banner (which sits inside Tabs) would
 * get two drawers fighting over focus. Tab panels are skipped in that pass, which
 * is why the viewer's drawer in SessionView is fine.
 */
export function HostChatDrawers() {
  const sessions = useApp((s) => s.sessions);
  const hostChat = useApp((s) => s.hostChat);
  const hosts = useMemo(
    () => Object.values(sessions).filter((s) => s.role === "host" && s.state === "connected"),
    [sessions],
  );
  return hosts.map((session) => (
    <ChatDrawer
      key={session.sessionId}
      sessionId={session.sessionId}
      who={session.peerName ?? displayPeerId(session.peerId)}
      isOpen={hostChat === session.sessionId}
    />
  ));
}

function CompactSwitch({
  label,
  icon,
  isSelected,
  onChange,
}: {
  label: string;
  icon: ReactNode;
  isSelected: boolean;
  onChange: (value: boolean) => void;
}) {
  return (
    <Switch size="sm" isSelected={isSelected} onChange={onChange}>
      <Switch.Content className="gap-2">
        <Switch.Control>
          <Switch.Thumb />
        </Switch.Control>
        <span className="flex items-center gap-1.5 text-sm whitespace-nowrap">
          {icon}
          {label}
        </span>
      </Switch.Content>
    </Switch>
  );
}

function HostSessionRow({ session }: { session: SessionInfo }) {
  const t = useT();
  const granted = session.granted ?? { view: true, controlInput: false, clipboard: false, fileTransfer: false };
  const who = session.peerName ?? displayPeerId(session.peerId);
  const unread = useApp((s) => s.unread[session.sessionId] ?? 0);
  const set = (patch: Partial<typeof granted>) => void updateHostPermissions(session.sessionId, { ...granted, ...patch });

  return (
    <div data-theme="dark" className="trust-banner glass kr-rise flex w-full max-w-[960px] flex-wrap items-center gap-x-5 gap-y-2 rounded-2xl py-2.5 ps-3 pe-2.5 text-foreground">
      <span aria-hidden="true" className="grid size-9 shrink-0 place-items-center rounded-full bg-default text-foreground">
        <PersonsLock className="size-4.5" />
      </span>
      <div className="flex min-w-48 flex-1 flex-col">
        <span className="truncate text-sm font-medium">{t.hostBanner.title(who)}</span>
        <span className="tabular truncate text-xs text-muted">
          {displayPeerId(session.peerId)}
          {session.peerOs ? ` · ${session.peerOs}` : ""} · {t.hostBanner.since(clockTime(session.startedMs))}
        </span>
      </div>
      <div className="flex shrink-0 flex-wrap items-center gap-x-5 gap-y-2">
        <CompactSwitch
          label={t.hostBanner.control}
          icon={<Hand className="size-3.5 text-muted" />}
          isSelected={granted.controlInput}
          onChange={(controlInput) => set({ controlInput })}
        />
        <CompactSwitch
          label={t.hostBanner.clipboard}
          icon={<Copy className="size-3.5 text-muted" />}
          isSelected={granted.clipboard}
          onChange={(clipboard) => set({ clipboard })}
        />
        <Badge.Anchor>
          <Button
            variant="secondary"
            size="sm"
            className="h-9 gap-2 rounded-full ps-3.5 pe-4"
            aria-label={unread > 0 ? `${t.toolbar.chat} (${unread})` : undefined}
            onPress={() => openChat(session.sessionId)}
          >
            <Comment className="size-4" />
            {t.toolbar.chat}
          </Button>
          {unread > 0 && (
            <Badge color="accent" size="sm" aria-hidden="true" className="tabular">
              {unread}
            </Badge>
          )}
        </Badge.Anchor>
        <Button variant="danger" size="sm" className="h-9 gap-2 rounded-full ps-3.5 pe-4" onPress={() => endHostSession(session.sessionId)}>
          <PlugConnection className="size-4" />
          {t.hostBanner.end}
        </Button>
      </div>
    </div>
  );
}
