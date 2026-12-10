import { CloudSlash, Display } from "@gravity-ui/icons";
import { Alert, Button } from "@heroui/react";
import { useState, type ReactNode } from "react";
import {
  dismissPermissionsBanner,
  openPermissionSettings,
  openSettings,
  refreshLocalInfo,
  refreshPermissions,
} from "../../app/actions";
import { useApp } from "../../app/store";
import { useWindowFocus } from "../../hooks/useWindowFocus";
import { useT } from "../../i18n";
import { useMissingPermissions } from "./notices";

/** "Try again" shows its spinner at least this long, so a quick answer still reads as a check. */
const RETRY_MIN_MS = 900;

/**
 * Compact notices above Home, at most two, most urgent first: the server
 * can't be reached, then (macOS) the screen permissions still missing. Each
 * is one line of title, one short line of detail and its actions; they
 * replace the first-run banner and the offline line under the address field.
 * The container is a polite live region, so a notice that appears is read.
 */
export function HomeNotices() {
  const t = useT();
  const offline = useApp((s) => s.localInfo?.status === "offline");
  const missing = useMissingPermissions();
  const [checking, setChecking] = useState(false);

  // The user usually comes back from System Settings by focusing the window.
  useWindowFocus(() => void refreshPermissions());

  const retry = async () => {
    setChecking(true);
    await Promise.all([refreshLocalInfo(), new Promise((resolve) => setTimeout(resolve, RETRY_MIN_MS))]);
    setChecking(false);
  };

  const names = missing.map((kind) => t.notices[kind]).join(t.notices.and);

  return (
    <div role="status" className="home-notices flex flex-col gap-2">
      {offline && (
        <Notice icon={<CloudSlash className="size-4" />} title={t.notices.offlineTitle} body={t.notices.offlineBody}>
          <Button size="sm" variant="ghost" className="rounded-full" onPress={() => openSettings("network")}>
            {t.app.settings}
          </Button>
          <Button size="sm" variant="secondary" className="rounded-full" isPending={checking} onPress={() => void retry()}>
            {t.notices.retry}
          </Button>
        </Notice>
      )}
      {missing.length > 0 && (
        <Notice icon={<Display className="size-4" />} title={t.notices.permissionsTitle} body={t.notices.permissionsBody(names)}>
          <Button size="sm" variant="ghost" className="rounded-full" onPress={dismissPermissionsBanner}>
            {t.notices.later}
          </Button>
          <Button size="sm" variant="secondary" className="rounded-full" onPress={() => void openPermissionSettings(missing[0])}>
            {t.notices.openSettings}
          </Button>
        </Notice>
      )}
    </div>
  );
}

function Notice({ icon, title, body, children }: { icon: ReactNode; title: string; body: string; children: ReactNode }) {
  return (
    <Alert status="warning" className="home-notice home-surface glass kr-rise items-center gap-3 rounded-2xl">
      <Alert.Indicator className="home-notice__icon">{icon}</Alert.Indicator>
      <Alert.Content className="min-w-0">
        <Alert.Title>{title}</Alert.Title>
        <Alert.Description className="text-pretty">{body}</Alert.Description>
      </Alert.Content>
      <div className="flex shrink-0 items-center gap-1.5">{children}</div>
    </Alert>
  );
}
