import { CircleArrowDown, CloudSlash, Display, ShieldKeyhole, TriangleExclamation } from "@gravity-ui/icons";
import { Alert, Button, Spinner } from "@heroui/react";
import { useId, useState, type ReactNode } from "react";
import {
  dismissAdminAsk,
  dismissPermissionsBanner,
  openPermissionSettings,
  openSettings,
  refreshLocalInfo,
  refreshPermissions,
  setAdminRestartOpen,
} from "../../app/actions";
import { useApp } from "../../app/store";
import {
  dismissUpdateNotice,
  openReleaseNotes,
  useSessionConnected,
  useUpdateNotice,
  type UpdateNotice as UpdateNoticeKind,
} from "../../app/updates";
import { useWindowFocus } from "../../hooks/useWindowFocus";
import { useT } from "../../i18n";
import { isLinux } from "../../lib/platform";
import { RestartButton } from "../updates/RestartButton";
import { useMissingPermissions } from "./notices";

/** "Try again" shows its spinner at least this long, so a quick answer still reads as a check. */
const RETRY_MIN_MS = 900;

/** At most this many notices at once, most urgent first. */
const MAX_NOTICES = 2;

/**
 * Compact notices above Home, at most two, most urgent first: the server
 * can't be reached, then (macOS, Linux with Wayland) the screen permissions still missing, then
 * a downloaded update waiting for a restart, then (Windows, once) the question
 * about administrator apps (which wait their turn when two
 * are showing; Settings › About and the gear's dot still say so). Each is
 * one line of title, one short line of detail and its actions; they replace
 * the first-run banner and the offline line under the address field. The
 * container is a polite live region, so a notice that appears is read.
 */
export function HomeNotices() {
  const t = useT();
  const offline = useApp((s) => s.localInfo?.status === "offline");
  const missing = useMissingPermissions();
  const update = useUpdateNotice();
  const askAdmin = useApp((s) => s.admin.ask && !s.adminAskDismissed);
  const [checking, setChecking] = useState(false);

  // The user usually comes back from System Settings by focusing the window.
  useWindowFocus(() => void refreshPermissions());

  const retry = async () => {
    setChecking(true);
    await Promise.all([refreshLocalInfo(), new Promise((resolve) => setTimeout(resolve, RETRY_MIN_MS))]);
    setChecking(false);
  };

  const names = missing.map((kind) => t.notices[kind]).join(t.notices.and);
  // Linux with Wayland: the desktop asks one question, and may allow seeing without control.
  const linux = isLinux();
  const seeOnly = linux && !missing.includes("screenRecording");
  const permissionsNotice = linux
    ? seeOnly
      ? { title: t.notices.linuxSeeOnlyTitle, body: t.notices.linuxSeeOnlyBody }
      : { title: t.notices.linuxTitle, body: t.notices.linuxBody }
    : { title: t.notices.permissionsTitle, body: t.notices.permissionsBody(names) };

  const notices: ReactNode[] = [];
  if (offline) {
    notices.push(
      <Notice key="offline" icon={<CloudSlash className="size-4" />} title={t.notices.offlineTitle} body={t.notices.offlineBody}>
        <Button size="sm" variant="ghost" className="rounded-full" onPress={() => openSettings("network")}>
          {t.app.settings}
        </Button>
        <Button size="sm" variant="secondary" className="rounded-full" isPending={checking} onPress={() => void retry()}>
          {t.notices.retry}
        </Button>
      </Notice>,
    );
  }
  if (missing.length > 0) {
    notices.push(
      <Notice key="permissions" icon={<Display className="size-4" />} {...permissionsNotice}>
        <Button size="sm" variant="ghost" className="rounded-full" onPress={dismissPermissionsBanner}>
          {t.notices.later}
        </Button>
        <Button size="sm" variant="secondary" className="rounded-full" onPress={() => void openPermissionSettings(missing[0])}>
          {linux ? t.notices.linuxAllow : t.notices.openSettings}
        </Button>
      </Notice>,
    );
  }
  if (update) notices.push(<UpdateNotice key="update" kind={update} />);
  // Windows, once: setup asks this too, but an update shows no pages (§5.8).
  if (askAdmin) {
    notices.push(
      <Notice key="admin" status="default" icon={<ShieldKeyhole className="size-4" />} title={t.admin.askTitle} body={t.admin.askBody}>
        <Button size="sm" variant="ghost" className="rounded-full" onPress={dismissAdminAsk}>
          {t.admin.notNow}
        </Button>
        <Button size="sm" variant="secondary" className="rounded-full" onPress={() => setAdminRestartOpen(true)}>
          {t.admin.confirmAllow}
        </Button>
      </Notice>,
    );
  }

  return (
    <div role="status" className="home-notices flex flex-col gap-2">
      {notices.slice(0, MAX_NOTICES)}
    </div>
  );
}

/**
 * A downloaded update. It never interrupts: no dialog, no toast, nothing
 * during a session but this notice on Home, where Restart waits (disabled,
 * with the reason as its detail) until no session is connected.
 */
function UpdateNotice({ kind }: { kind: UpdateNoticeKind }) {
  const t = useT();
  const update = useApp((s) => s.update);
  const installError = useApp((s) => s.updateInstallError);
  const inSession = useSessionConnected();
  const reasonId = useId();
  if (!update) return null;

  if (kind === "installing") {
    return (
      <Notice
        status="default"
        icon={<Spinner color="current" size="sm" />}
        title={t.updates.restartingTitle}
        body={t.updates.restartingBody}
      />
    );
  }

  if (kind === "failed") {
    return (
      <Notice
        icon={<TriangleExclamation className="size-4" />}
        title={t.updates.failedTitle}
        body={t.updateErrors[update.errorCode ?? "failed"]}
      >
        <Button size="sm" variant="ghost" className="rounded-full" onPress={dismissUpdateNotice}>
          {t.common.close}
        </Button>
      </Notice>
    );
  }

  // Rust's own refusal counts too: it may know of a session this window doesn't.
  const body =
    inSession || installError === "session_active"
      ? t.updates.finishSession
      : installError
        ? t.updateErrors[installError]
        : t.updates.readyBody;

  return (
    <Notice
      status="default"
      icon={<CircleArrowDown className="size-4" />}
      title={t.updates.readyTitle(update.version ?? update.currentVersion)}
      body={body}
      bodyId={reasonId}
    >
      <Button size="sm" variant="ghost" className="rounded-full" onPress={dismissUpdateNotice}>
        {t.updates.later}
      </Button>
      <Button size="sm" variant="ghost" className="rounded-full" onPress={openReleaseNotes}>
        {t.updates.whatsNew}
      </Button>
      <RestartButton variant="secondary" describedBy={reasonId} />
    </Notice>
  );
}

function Notice({
  icon,
  title,
  body,
  bodyId,
  status = "warning",
  children,
}: {
  icon: ReactNode;
  title: string;
  body: string;
  bodyId?: string;
  /** Warning for a problem; default (the icon in the text colour) for news like an update. */
  status?: "warning" | "default";
  children?: ReactNode;
}) {
  return (
    <Alert status={status} className="home-notice home-surface glass kr-rise items-center gap-3 rounded-2xl">
      <Alert.Indicator className="home-notice__icon">{icon}</Alert.Indicator>
      <Alert.Content className="min-w-0">
        <Alert.Title>{title}</Alert.Title>
        <Alert.Description id={bodyId} className="text-pretty">
          {body}
        </Alert.Description>
      </Alert.Content>
      {children && <div className="flex shrink-0 items-center gap-1.5">{children}</div>}
    </Alert>
  );
}
