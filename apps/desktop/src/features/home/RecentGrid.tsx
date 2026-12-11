import { ArrowRight, Display, EllipsisVertical, PersonPlus, Plus, TrashBin } from "@gravity-ui/icons";
import { Button, Dropdown, EmptyState, Label, type Key } from "@heroui/react";
import { useMemo, useRef, useState, type MouseEvent } from "react";
import { connect, editContact, removeRecent, sessionLabel } from "../../app/actions";
import { useApp } from "../../app/store";
import { OsIcon } from "../../components/OsIcon";
import { useNow } from "../../hooks/useNow";
import { useT } from "../../i18n";
import type { RecentSession } from "../../lib/bridge";
import { displayPeerId, relativeTime } from "../../lib/format";

/** What a tile knows about its device right now. */
type Presence = "session" | "online" | "offline" | "unknown";

/**
 * Recently connected devices as tiles. A device that is live (a session with
 * it is open, or the server says it is online) gets a solid tile with a
 * hairline inlay; the rest stay translucent. The state is always also in words.
 */
export function RecentGrid() {
  const t = useT();
  const recent = useApp((s) => s.recent);
  const contacts = useApp((s) => s.contacts);
  const sessions = useApp((s) => s.sessions);
  const now = useNow();

  const inSession = useMemo(
    () =>
      new Set(
        Object.values(sessions)
          .filter((s) => s.role === "viewer" && s.state === "connected")
          .map((s) => s.peerId),
      ),
    [sessions],
  );

  if (recent.length === 0) {
    return (
      <EmptyState className="devices-empty">
        <Display className="devices-empty__icon" aria-hidden="true" />
        <span className="text-base font-medium text-foreground">{t.home.recentEmptyTitle}</span>
        <span className="text-sm text-muted">{t.home.recentEmpty}</span>
        <Button size="sm" variant="ghost" className="devices-empty__action mt-2 gap-1.5 rounded-full" onPress={() => editContact()}>
          <Plus className="size-4" />
          {t.contacts.add}
        </Button>
      </EmptyState>
    );
  }

  return (
    <ul
      className="grid grid-cols-2 gap-4 min-[860px]:grid-cols-3 min-[1100px]:gap-6 min-[1140px]:grid-cols-4"
      aria-label={t.home.recent}
    >
      {recent.map((item) => {
        const presence: Presence = inSession.has(item.peerId)
          ? "session"
          : item.online === true
            ? "online"
            : item.online === false
              ? "offline"
              : "unknown";
        return (
          <li key={item.peerId} className="min-w-0">
            <RecentTile
              item={item}
              now={now}
              presence={presence}
              inContacts={contacts.some((c) => c.peerId === item.peerId)}
            />
          </li>
        );
      })}
    </ul>
  );
}

function RecentTile({
  item,
  now,
  presence,
  inContacts,
}: {
  item: RecentSession;
  now: number;
  presence: Presence;
  inContacts: boolean;
}) {
  const t = useT();
  const name = sessionLabel({ peerId: item.peerId, peerName: item.peerName });
  const live = presence === "session" || presence === "online";

  const onAction = (key: Key) => {
    if (key === "connect") void connect(item.peerId, null);
    if (key === "contact") editContact(item.peerId, item.peerName);
    if (key === "remove") void removeRecent(item.peerId);
  };

  // Right-click anywhere on the tile opens its actions at the pointer, as a
  // context menu does on the desktop; the ⋮ button opens the same menu.
  const [menuOpen, setMenuOpen] = useState(false);
  const [atPointer, setAtPointer] = useState(false);
  const pointerAnchor = useRef<HTMLSpanElement>(null);
  const onContextMenu = (event: MouseEvent<HTMLElement>) => {
    event.preventDefault();
    const anchor = pointerAnchor.current;
    if (anchor) {
      const box = event.currentTarget.getBoundingClientRect();
      anchor.style.left = `${event.clientX - box.left}px`;
      anchor.style.top = `${event.clientY - box.top}px`;
    }
    setAtPointer(true);
    setMenuOpen(true);
  };

  return (
    <article className="tile flex h-full flex-col" data-live={live} onContextMenu={onContextMenu}>
      <span ref={pointerAnchor} aria-hidden="true" className="pointer-events-none absolute size-0" />
      <div className="flex p-3 pb-0">
        {/* The whole tile connects (its ::after covers the tile); the name
            and address are part of the target, not dead space. */}
        <Button
          variant="ghost"
          aria-label={`${t.common.connect} — ${name}`}
          onPress={() => void connect(item.peerId, null)}
          className="tile__open h-auto min-h-0 w-full rounded-lg p-0"
        >
          <span className="tile__plate relative flex aspect-video w-full items-center justify-center overflow-hidden rounded-lg bg-plate text-plate-foreground shadow-[inset_0_0_0_1px_var(--glass-border)]">
            {item.thumbnail ? (
              <img src={item.thumbnail} alt="" className="absolute inset-0 size-full object-cover" draggable={false} />
            ) : (
              <span className="flex flex-col items-center gap-2 text-[13px] text-plate-foreground">
                <OsIcon os={item.os} className="size-7" />
                <span className="tile__plate-label">{t.recent.noPreview}</span>
              </span>
            )}
          </span>
        </Button>
      </div>

      <div className="flex min-w-0 flex-col gap-1 ps-5 pe-3 pt-3.5 pb-3 home-short:pt-2 home-short:pb-2">
        <div className="flex min-w-0 items-center gap-2">
          <span className="tile__name min-w-0 flex-1 truncate text-base font-medium">{name}</span>
          <PresenceLabel presence={presence} />
        </div>
        {/* The time never truncates; on a very narrow tile the address
            wraps at its group spaces instead. */}
        <div className="tile__meta flex min-w-0 items-center gap-2 text-[13px] text-muted">
          <span className="tabular min-w-0 tracking-[0.02em]">{displayPeerId(item.peerId)}</span>
          <span className="ms-auto shrink-0 text-end whitespace-nowrap">{relativeTime(item.lastConnectedMs, now)}</span>
          <Dropdown
            isOpen={menuOpen}
            onOpenChange={(open) => {
              setMenuOpen(open);
              if (!open) setAtPointer(false);
            }}
          >
            <Button isIconOnly size="sm" variant="ghost" className="tile__menu -my-1 size-7 min-w-7" aria-label={t.recent.actions(name)}>
              <EllipsisVertical className="size-4" />
            </Button>
            <Dropdown.Popover
              placement={atPointer ? "bottom start" : "bottom end"}
              triggerRef={atPointer ? pointerAnchor : undefined}
              offset={atPointer ? 2 : undefined}
            >
              <Dropdown.Menu onAction={onAction} disabledKeys={inContacts ? ["contact"] : []}>
                <Dropdown.Item id="connect" textValue={t.common.connect}>
                  <ArrowRight className="size-4" />
                  <Label>{t.common.connect}</Label>
                </Dropdown.Item>
                <Dropdown.Item id="contact" textValue={t.recent.addToAddressBook}>
                  <PersonPlus className="size-4" />
                  <Label>{inContacts ? t.recent.inAddressBook : t.recent.addToAddressBook}</Label>
                </Dropdown.Item>
                <Dropdown.Item id="remove" textValue={t.recent.remove}>
                  <TrashBin className="size-4" />
                  <Label>{t.recent.remove}</Label>
                </Dropdown.Item>
              </Dropdown.Menu>
            </Dropdown.Popover>
          </Dropdown>
        </div>
      </div>
    </article>
  );
}

/** The tile's state in words, with a success dot (live) or a hollow ring. */
function PresenceLabel({ presence }: { presence: Presence }) {
  const t = useT();
  if (presence === "unknown") return null;
  const live = presence !== "offline";
  const text = presence === "session" ? t.recent.inSession : presence === "online" ? t.network.online : t.network.offline;
  return (
    <span className={`flex shrink-0 items-center gap-1.5 text-[13px] ${live ? "text-foreground" : "text-muted"}`}>
      <span aria-hidden="true" className={live ? "live-dot" : "quiet-dot"} />
      {text}
    </span>
  );
}
