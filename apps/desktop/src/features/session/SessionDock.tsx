import {
  ChevronsCollapseUpRight,
  ChevronsExpandUpRight,
  Comment,
  Copy,
  Display,
  FolderOpen,
  Keyboard,
  PlugConnection,
} from "@gravity-ui/icons";
import {
  Badge,
  Button,
  Chip,
  Description,
  Header,
  Kbd,
  Label,
  ListBox,
  Popover,
  Select,
  Separator,
  Switch,
  ToggleButton,
  ToggleButtonGroup,
  Toolbar,
  Tooltip,
  type Key,
} from "@heroui/react";
import type { ReactNode } from "react";
import {
  closeTab,
  openChat,
  selectDisplay,
  sendClipboardText,
  sendInput,
  setClipboardSync,
  setFullscreen,
  setQuality,
  setScale,
} from "../../app/actions";
import { isBusy } from "../../app/files";
import { useApp, type DockPanel, type SessionView } from "../../app/store";
import { VerifiedShield } from "../../components/VerifiedShield";
import { useT, type Strings } from "../../i18n";
import type { Permissions, Quality, SessionStats } from "../../lib/bridge";
import { formatRate } from "../../lib/format";
import type { ScaleMode } from "../../lib/video/geometry";
import { keyCombo } from "../../lib/video/input";
import { FilesPanel } from "./FilesPanel";

const SPECIAL_KEYS: { id: string; label: (t: Strings) => string; keys: string; codes: string[] }[] = [
  { id: "cad", label: (t) => t.keys.ctrlAltDel, keys: "Ctrl Alt Del", codes: ["ControlLeft", "AltLeft", "Delete"] },
  { id: "taskmgr", label: (t) => t.keys.ctrlShiftEsc, keys: "Ctrl Shift Esc", codes: ["ControlLeft", "ShiftLeft", "Escape"] },
  { id: "alttab", label: (t) => t.keys.altTab, keys: "Alt Tab", codes: ["AltLeft", "Tab"] },
  { id: "altf4", label: (t) => t.keys.altF4, keys: "Alt F4", codes: ["AltLeft", "F4"] },
  { id: "lock", label: (t) => t.keys.winL, keys: "Win L", codes: ["MetaLeft", "KeyL"] },
  { id: "super", label: (t) => t.keys.super, keys: "Win", codes: ["MetaLeft"] },
  { id: "spotlight", label: (t) => t.keys.cmdSpace, keys: "⌘ Space", codes: ["MetaLeft", "Space"] },
  { id: "cmdtab", label: (t) => t.keys.cmdTab, keys: "⌘ Tab", codes: ["MetaLeft", "Tab"] },
  { id: "print", label: (t) => t.keys.printScreen, keys: "PrtSc", codes: ["PrintScreen"] },
];

const QUALITIES: { id: Quality; label: (t: Strings) => string; hint: (t: Strings) => string }[] = [
  { id: "speed", label: (t) => t.toolbar.qualitySpeed, hint: (t) => t.toolbar.qualitySpeedHint },
  { id: "balanced", label: (t) => t.toolbar.qualityBalanced, hint: (t) => t.toolbar.qualityBalancedHint },
  { id: "best", label: (t) => t.toolbar.qualityBest, hint: (t) => t.toolbar.qualityBestHint },
];

export type { DockPanel } from "../../app/store";

/** A tall popover stops this far from the window top: the 48px title strip plus 8px. */
const STRIP_CLEARANCE_PX = 56;

interface SessionDockProps {
  sessionId: string;
  who: string;
  view: SessionView;
  granted: Permissions | null;
  /** Verified key fingerprint of the remote device (SessionInfo.peerFingerprint). */
  fingerprint: string | null;
  stats: SessionStats | undefined;
  /** Which popover is open. */
  panel: DockPanel | null;
  onPanelChange: (panel: DockPanel | null) => void;
}

/**
 * The session's control bar, in its own band under the remote screen (never over
 * it). Identity sits on the left; the panels and chat follow; the hang-up button
 * is spaced off at the far end. Compact: 32px buttons with short labels (the full
 * names are their accessible names and the popovers' titles).
 */
export function SessionDock({
  sessionId,
  who,
  view,
  granted,
  fingerprint,
  stats,
  panel,
  onPanelChange,
}: SessionDockProps) {
  const t = useT();
  const unread = useApp((s) => s.unread[sessionId] ?? 0);
  // Files waiting or moving, either way (the Files badge).
  const busyFiles = useApp((s) => s.transfers[sessionId]?.filter(isBusy).length ?? 0);
  const canControl = granted?.controlInput ?? false;

  const openChange = (which: DockPanel) => (open: boolean) => onPanelChange(open ? which : panel === which ? null : panel);
  const statsText = stats
    ? t.toolbar.stats(stats.fps, formatRate(stats.kbps), stats.latencyMs === null ? t.toolbar.latencyUnknown : `${stats.latencyMs} ms`)
    : null;

  return (
    <div className="kr-dock glass p-1">
      <Toolbar aria-label={t.toolbar.label} className="flex items-center gap-0.5">
        {/* Who, how safe, how fast. */}
        <div className="flex min-w-0 items-center gap-1 ps-2.5">
          <span className="max-w-44 truncate text-sm font-medium">{who}</span>
          <Popover isOpen={panel === "security"} onOpenChange={openChange("security")}>
            <Button isIconOnly size="sm" variant="ghost" aria-label={t.session.securityInfo} className="size-8 rounded-full">
              <VerifiedShield className="size-4" muted={!fingerprint} />
            </Button>
            <Popover.Content placement="top" offset={10} className="w-80">
              <Popover.Dialog className="flex flex-col gap-2 p-4">
                <Popover.Heading className="flex items-center gap-2 text-sm font-medium">
                  <VerifiedShield className="size-4" muted={!fingerprint} />
                  {t.session.encrypted}
                </Popover.Heading>
                <div className="flex flex-col gap-0.5">
                  <span className="text-xs text-muted">{t.session.fingerprintTitle}</span>
                  {fingerprint ? (
                    <span className="font-mono text-sm break-all text-foreground select-text">{fingerprint}</span>
                  ) : (
                    <span className="text-sm text-muted">{t.session.fingerprintPending}</span>
                  )}
                </div>
                <p className="text-xs text-pretty text-muted">{t.session.fingerprintHint}</p>
              </Popover.Dialog>
            </Popover.Content>
          </Popover>
          {!canControl && (
            <Tooltip>
              <Tooltip.Trigger aria-label={t.session.viewOnlyHint} className="rounded-full">
                <Chip size="sm" className="glass-flat h-6 rounded-full px-2.5 text-xs">
                  {t.session.viewOnly}
                </Chip>
              </Tooltip.Trigger>
              <Tooltip.Content placement="top">{t.session.viewOnlyHint}</Tooltip.Content>
            </Tooltip>
          )}
          {/* A fixed slot, held from the start: Lexend's digits are
              proportional, so a slot sized to its text grew when stats
              arrived and twitched every second after, moving every dock
              button under the pointer. */}
          <span className="tabular hidden w-44 shrink-0 truncate pe-1 text-xs whitespace-nowrap text-muted min-[1440px]:inline-block">
            {statsText}
          </span>
        </div>

        <Separator orientation="vertical" className="mx-1 h-5" />

        <Popover isOpen={panel === "screen"} onOpenChange={openChange("screen")}>
          <DockButton
            icon={<Display className="size-4" />}
            label={t.toolbar.screen}
            ariaLabel={t.toolbar.screenQuality}
            active={panel === "screen"}
          />
          <Popover.Content placement="top" offset={10} className="w-80">
            <Popover.Dialog className="p-4" aria-label={t.toolbar.screenQuality}>
              <ScreenPanel sessionId={sessionId} view={view} statsText={statsText} />
            </Popover.Dialog>
          </Popover.Content>
        </Popover>

        <Popover isOpen={panel === "keys"} onOpenChange={openChange("keys")}>
          <DockButton
            icon={<Keyboard className="size-4" />}
            label={t.toolbar.keyboard}
            ariaLabel={t.toolbar.keyboardClipboard}
            active={panel === "keys"}
          />
          {/* Sized to its content; on a short window it is capped below the
              title strip and scrolls, with a flat edge band as the cue. */}
          <Popover.Content
            placement="top"
            offset={10}
            containerPadding={STRIP_CLEARANCE_PX}
            className="w-[22rem] overflow-y-auto overscroll-contain"
          >
            <Popover.Dialog className="p-2 pb-0" aria-label={t.toolbar.keyboardClipboard}>
              <KeysPanel sessionId={sessionId} view={view} granted={granted} />
              <div aria-hidden="true" className="kr-scroll-edge" />
            </Popover.Dialog>
          </Popover.Content>
        </Popover>

        <Popover isOpen={panel === "files"} onOpenChange={openChange("files")}>
          <Badge.Anchor>
            <DockButton
              icon={<FolderOpen className="size-4" />}
              label={t.files.title}
              ariaLabel={busyFiles > 0 ? t.files.buttonLabel(busyFiles) : undefined}
              active={panel === "files"}
            />
            {busyFiles > 0 && (
              <Badge color="accent" size="sm" aria-hidden="true" className="tabular">
                {busyFiles}
              </Badge>
            )}
          </Badge.Anchor>
          {/* Grows with its list; on a short window it is capped below the
              title strip and scrolls, like Keyboard & clipboard. */}
          <Popover.Content
            placement="top"
            offset={10}
            containerPadding={STRIP_CLEARANCE_PX}
            className="w-[24rem] overflow-y-auto overscroll-contain"
          >
            <Popover.Dialog className="p-0">
              <FilesPanel sessionId={sessionId} who={who} side="viewer" />
              <div aria-hidden="true" className="kr-scroll-edge" />
            </Popover.Dialog>
          </Popover.Content>
        </Popover>

        <Badge.Anchor>
          <DockButton
            icon={<Comment className="size-4" />}
            label={t.toolbar.chat}
            ariaLabel={unread > 0 ? `${t.toolbar.chat} (${unread})` : undefined}
            onPress={() => openChat(sessionId)}
          />
          {unread > 0 && (
            <Badge color="accent" size="sm" aria-hidden="true" className="tabular">
              {unread}
            </Badge>
          )}
        </Badge.Anchor>

        {/* Set apart from everything else (a rule and a wider gap than any
            other in the dock), and the only red in it. */}
        <Separator orientation="vertical" className="ms-3 me-2 h-5" />
        <Button
          variant="danger"
          aria-label={t.toolbar.endSession}
          className="h-8 gap-2 rounded-full ps-3.5 pe-4 text-[13px]"
          onPress={() => closeTab(sessionId)}
        >
          <PlugConnection className="size-4" />
          {t.toolbar.end}
        </Button>
      </Toolbar>
    </div>
  );
}

function DockButton({
  icon,
  label,
  ariaLabel,
  active = false,
  onPress,
}: {
  icon: ReactNode;
  label: string;
  ariaLabel?: string;
  active?: boolean;
  onPress?: () => void;
}) {
  return (
    <Button
      variant="ghost"
      aria-label={ariaLabel}
      onPress={onPress}
      className={`h-8 gap-1.5 rounded-full ps-3 pe-3.5 text-[13px] whitespace-nowrap ${active ? "bg-default" : ""}`}
    >
      {icon}
      {label}
    </Button>
  );
}

/** Display, quality, fit / 1:1, full screen. */
function ScreenPanel({ sessionId, view, statsText }: { sessionId: string; view: SessionView; statsText: string | null }) {
  const t = useT();
  const displays = useApp((s) => s.displays[sessionId]);
  const fullscreen = useApp((s) => s.fullscreen);
  const quality = QUALITIES.find((q) => q.id === view.quality) ?? QUALITIES[1];

  return (
    <div className="flex flex-col gap-4">
      {displays && displays.displays.length > 0 && (
        <Select
          value={displays.active}
          onChange={(value) => value !== null && selectDisplay(sessionId, Number(value))}
          isDisabled={displays.displays.length < 2}
          fullWidth
        >
          <Label className="text-xs text-muted">{t.toolbar.display}</Label>
          <Select.Trigger className="rounded-xl">
            <Select.Value className="truncate text-sm" />
            <Select.Indicator />
          </Select.Trigger>
          <Select.Popover className="min-w-64">
            <ListBox>
              {displays.displays.map((d) => (
                <ListBox.Item key={d.index} id={d.index} textValue={d.name}>
                  <div className="flex flex-col">
                    <Label>{d.name}</Label>
                    <Description className="tabular">
                      {d.width} × {d.height}
                      {d.primary ? ` · ${t.toolbar.displayPrimary}` : ""}
                    </Description>
                  </div>
                  <ListBox.ItemIndicator />
                </ListBox.Item>
              ))}
            </ListBox>
          </Select.Popover>
        </Select>
      )}

      <div className="flex flex-col gap-1.5">
        <span id={`${sessionId}-quality`} className="text-xs text-muted">
          {t.toolbar.quality}
        </span>
        <ToggleButtonGroup
          aria-labelledby={`${sessionId}-quality`}
          size="sm"
          fullWidth
          selectionMode="single"
          disallowEmptySelection
          selectedKeys={new Set([view.quality])}
          onSelectionChange={(keys) => {
            const [next] = [...keys];
            if (next) setQuality(sessionId, next as Quality);
          }}
        >
          {QUALITIES.map((q, i) => (
            <ToggleButton key={q.id} id={q.id} className="flex-1">
              {i > 0 && <ToggleButtonGroup.Separator />}
              {q.label(t)}
            </ToggleButton>
          ))}
        </ToggleButtonGroup>
        <span className="text-xs text-pretty text-muted">{quality.hint(t)}</span>
      </div>

      <div className="flex flex-col gap-1.5">
        <span id={`${sessionId}-scaling`} className="text-xs text-muted">
          {t.toolbar.scaling}
        </span>
        <ToggleButtonGroup
          aria-labelledby={`${sessionId}-scaling`}
          size="sm"
          fullWidth
          selectionMode="single"
          disallowEmptySelection
          selectedKeys={new Set([view.scale])}
          onSelectionChange={(keys) => {
            const [next] = [...keys];
            if (next) setScale(sessionId, next as ScaleMode);
          }}
        >
          <ToggleButton id="fit" className="flex-1">
            {t.toolbar.fit}
          </ToggleButton>
          <ToggleButton id="actual" className="flex-1">
            <ToggleButtonGroup.Separator />
            {t.toolbar.actual}
          </ToggleButton>
        </ToggleButtonGroup>
        <span className="text-xs text-pretty text-muted">{view.scale === "fit" ? t.toolbar.fitHint : t.toolbar.actualHint}</span>
      </div>

      <Separator orientation="horizontal" />

      <div className="flex items-center justify-between gap-3">
        {statsText ? <span className="tabular text-xs text-muted">{statsText}</span> : <span />}
        <Button size="sm" variant="secondary" className="rounded-full" onPress={() => setFullscreen(!fullscreen)}>
          {fullscreen ? <ChevronsCollapseUpRight className="size-4" /> : <ChevronsExpandUpRight className="size-4" />}
          {fullscreen ? t.toolbar.exitFullscreen : t.toolbar.fullscreen}
        </Button>
      </div>
    </div>
  );
}

/** Special key combinations, clipboard sync and "send my clipboard". */
function KeysPanel({ sessionId, view, granted }: { sessionId: string; view: SessionView; granted: Permissions | null }) {
  const t = useT();
  const canControl = granted?.controlInput ?? false;
  const canClipboard = granted?.clipboard ?? false;

  const onKey = (key: Key) => {
    const combo = SPECIAL_KEYS.find((k) => k.id === key);
    if (combo) sendInput(sessionId, keyCombo(combo.codes));
  };

  return (
    <div className="flex flex-col gap-1">
      <ListBox
        aria-label={t.keys.sectionSystem}
        selectionMode="none"
        onAction={onKey}
        disabledKeys={canControl ? [] : SPECIAL_KEYS.map((k) => k.id)}
        className="p-0"
      >
        <ListBox.Section>
          <Header>{t.keys.sectionSystem}</Header>
          {SPECIAL_KEYS.map((k) => (
            <ListBox.Item key={k.id} id={k.id} textValue={k.label(t)}>
              <Label>{k.label(t)}</Label>
              <span className="ms-auto flex gap-1 ps-4">
                {k.keys.split(" ").map((key) => (
                  <Kbd key={key} className="glass-flat h-6 text-xs">
                    <Kbd.Content>{key}</Kbd.Content>
                  </Kbd>
                ))}
              </span>
            </ListBox.Item>
          ))}
        </ListBox.Section>
      </ListBox>

      <Separator orientation="horizontal" className="my-1" />

      <div className="flex flex-col gap-3 px-2 pt-1 pb-4">
        <span className="text-xs font-medium text-muted">{t.keys.sectionClipboard}</span>
        <Switch
          size="sm"
          isSelected={view.clipboardSync && canClipboard}
          isDisabled={!canClipboard}
          onChange={(enabled) => void setClipboardSync(sessionId, enabled)}
          className="w-full"
        >
          <Switch.Content className="w-full justify-between gap-4">
            <span className="flex min-w-0 flex-col">
              <span className="flex items-center gap-2 text-sm">
                <Copy className="size-4 shrink-0 text-muted" aria-hidden="true" />
                {t.toolbar.clipboard}
              </span>
              {!canClipboard && <Description className="text-xs">{t.toolbar.clipboardDenied}</Description>}
            </span>
            <Switch.Control>
              <Switch.Thumb />
            </Switch.Control>
          </Switch.Content>
        </Switch>
        <Button
          size="sm"
          variant="secondary"
          className="self-start rounded-full"
          isDisabled={!canClipboard}
          onPress={() => void sendClipboardText(sessionId)}
        >
          {t.keys.sendClipboard}
        </Button>
        <span className="-mt-1 text-xs text-muted">{t.keys.sendClipboardHint}</span>
      </div>
    </div>
  );
}
