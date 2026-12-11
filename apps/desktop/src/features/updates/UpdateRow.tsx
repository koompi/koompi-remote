import { CircleCheck, TriangleExclamation } from "@gravity-ui/icons";
import { Button, ProgressBar, Spinner } from "@heroui/react";
import { useId, type ReactNode } from "react";
import { useApp } from "../../app/store";
import { checkForUpdate, openReleaseNotes, useSessionConnected } from "../../app/updates";
import { useT, type Strings } from "../../i18n";
import type { UpdateErrorCode, UpdateStatus } from "../../lib/bridge";
import { clockTime, formatBytes, relativeTime } from "../../lib/format";
import { SettingRow } from "../settings/SettingRow";
import { RestartButton } from "./RestartButton";

/** "3:05 PM" for a check today; "Yesterday", "3 days ago" or a date before that. */
function checkedWhen(ms: number): string {
  return new Date(ms).toDateString() === new Date().toDateString() ? clockTime(ms) : relativeTime(ms);
}

/**
 * Settings › About: "Version 0.1.4" with what the updater is doing under
 * it, and its actions at the end: Check for updates (a spinner while it
 * checks), the download's progress, Restart to update and What's new once
 * the new version is ready, or why the last check failed. An offline
 * failure shows only when the user asked for the check; automatic ones are
 * quiet (docs/ARCHITECTURE.md §5.5).
 */
export function UpdateRow({ fallbackVersion }: { fallbackVersion: string | null }) {
  const t = useT();
  const update = useApp((s) => s.update);
  const requested = useApp((s) => s.updateCheckRequested);
  const installError = useApp((s) => s.updateInstallError);
  const inSession = useSessionConnected();
  const reasonId = useId();

  // No updater (an older backend): the version only, as before.
  if (!update) {
    return (
      <SettingRow label={t.settings.version}>
        <span className="tabular text-sm text-muted select-text">{fallbackVersion ?? t.settings.unavailable}</span>
      </SettingRow>
    );
  }

  const label = t.updates.version(update.currentVersion);
  const quietOffline = update.state === "error" && update.errorCode === "offline" && !requested;
  const checkButton = (
    <Button
      size="sm"
      variant="secondary"
      className="rounded-full"
      isPending={update.state === "checking"}
      onPress={() => void checkForUpdate()}
    >
      {({ isPending }) => (
        <>
          {isPending && <Spinner color="current" size="sm" />}
          {t.updates.check}
        </>
      )}
    </Button>
  );

  const autoHint = (
    <Status>
      <Line>{t.updates.autoHint}</Line>
    </Status>
  );

  switch (update.state) {
    case "idle":
      return (
        <SettingRow label={label} description={autoHint}>
          {checkButton}
        </SettingRow>
      );

    case "checking":
      return (
        <SettingRow
          label={label}
          description={
            <Status>
              <Line>{t.updates.checking}</Line>
            </Status>
          }
        >
          {checkButton}
        </SettingRow>
      );

    case "up_to_date":
      return (
        <SettingRow
          label={label}
          description={
            <Status>
              <Line icon={<CircleCheck className="size-3.5 text-success-soft-foreground" />} strong>
                {t.updates.upToDate}
              </Line>
              {update.checkedAt !== null && <Line>{t.updates.lastChecked(checkedWhen(update.checkedAt))}</Line>}
            </Status>
          }
        >
          {checkButton}
        </SettingRow>
      );

    case "downloading":
      return <SettingRow label={label} description={<Downloading t={t} update={update} />} />;

    case "ready":
    case "installing": {
      const version = update.version ?? update.currentVersion;
      const reason =
        update.state === "installing"
          ? t.updates.restartingTitle
          : // Rust's own refusal counts too: it may know of a session this window doesn't.
            inSession || installError === "session_active"
            ? t.updates.finishSession
            : installError
              ? t.updateErrors[installError]
              : t.updates.readyBody;
      return (
        <SettingRow
          label={label}
          description={
            <Status>
              <Line strong>{t.updates.ready(version)}</Line>
              <Line id={reasonId}>{reason}</Line>
            </Status>
          }
        >
          <Button size="sm" variant="ghost" className="rounded-full" onPress={openReleaseNotes}>
            {t.updates.whatsNew}
          </Button>
          <RestartButton variant="primary" describedBy={reasonId} />
        </SettingRow>
      );
    }

    case "error":
      return (
        <SettingRow
          label={label}
          description={
            // An automatic check that couldn't reach the server stays quiet, like before any check.
            quietOffline ? (
              autoHint
            ) : (
              <Status>
                <ErrorLine t={t} code={update.errorCode ?? "failed"} />
              </Status>
            )
          }
        >
          {checkButton}
        </SettingRow>
      );
  }
}

/** The lines under the version (14px in Khmer: the Khmer floor rule). */
function Status({ children }: { children: ReactNode }) {
  return <span className="kr-update-status flex flex-col gap-0.5">{children}</span>;
}

/** One line under the version: muted, or `strong` (the text colour) for the result itself. */
function Line({ children, icon, strong, id }: { children: ReactNode; icon?: ReactNode; strong?: boolean; id?: string }) {
  return (
    <span id={id} className={`flex items-start gap-1.5 ${strong ? "text-foreground" : ""}`}>
      {icon && (
        <span aria-hidden="true" className="mt-[0.15em] flex shrink-0">
          {icon}
        </span>
      )}
      <span className="min-w-0 text-pretty">{children}</span>
    </span>
  );
}

/** Why it failed, after a small amber warning glyph: a nudge, never red. */
function ErrorLine({ t, code }: { t: Strings; code: UpdateErrorCode }) {
  return (
    <Line icon={<TriangleExclamation className="size-3.5 text-warning-soft-foreground" />}>{t.updateErrors[code]}</Line>
  );
}

function Downloading({ t, update }: { t: Strings; update: UpdateStatus }) {
  const version = update.version ?? "";
  const { downloaded, total } = update;
  return (
    <span className="kr-update-status flex w-72 max-w-full flex-col gap-1.5 pt-0.5">
      <Line strong>{t.updates.downloading(version)}</Line>
      <ProgressBar
        aria-label={t.updates.downloading(version)}
        value={downloaded}
        maxValue={Math.max(1, total ?? 1)}
        isIndeterminate={total === null}
        size="sm"
        color="accent"
      >
        <ProgressBar.Track>
          <ProgressBar.Fill />
        </ProgressBar.Track>
      </ProgressBar>
      <span className="tabular">
        {total === null ? formatBytes(downloaded) : t.updates.downloadProgress(formatBytes(downloaded), formatBytes(total))}
      </span>
    </span>
  );
}
