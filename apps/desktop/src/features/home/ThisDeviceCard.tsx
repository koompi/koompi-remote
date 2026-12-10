import { Check, ChevronRight, CircleExclamation, Copy, Lock, LockOpen } from "@gravity-ui/icons";
import { Button, Spinner } from "@heroui/react";
import { openSettings, setUnattendedDialogOpen } from "../../app/actions";
import { useApp } from "../../app/store";
import { IconButton } from "../../components/IconButton";
import { OsIcon } from "../../components/OsIcon";
import { useCopy } from "../../hooks/useCopy";
import { useT } from "../../i18n";
import { displayPeerId } from "../../lib/format";

/**
 * "Get help", the first column of the connect surface: this device's
 * address in the trust colour (read it out to the helper), its name, and
 * unattended access as a quiet row at the foot.
 *
 * Before the server has given an address the digits are muted dots in the
 * same place, so nothing moves when it arrives: "getting your address"
 * (with a spinner) while online, or "appears when you're online" while
 * offline, which is never an endless spinner. The offline notice above Home
 * carries the reason and the retry.
 */
export function ThisDeviceCard() {
  const t = useT();
  const local = useApp((s) => s.localInfo);
  const settings = useApp((s) => s.settings);
  const [copied, copy] = useCopy();

  const id = local?.id ?? null;
  const offline = local?.status === "offline";
  const passwordSet = settings?.unattendedPasswordSet ?? false;
  const state = passwordSet ? t.home.unattendedStateOn : t.home.unattendedStateOff;
  const action = passwordSet ? t.home.changePassword : t.home.setPassword;

  return (
    <article aria-labelledby="get-help-title" className="home-half flex min-w-0 flex-col">
      <h2 id="get-help-title" className="home-title">
        {t.home.getHelp}
      </h2>
      <p className="home-half__hint flex items-center gap-2 text-sm text-muted">
        {!id && !offline && <Spinner size="sm" color="current" />}
        {id ? t.home.getHelpHint : offline ? t.home.idOffline : t.home.idPending}
      </p>

      <div className="home-id-row flex items-center gap-3">
        {id ? (
          <>
            <span className="sr-only">{t.home.yourId}</span>
            <span className="home-id tabular select-text">{displayPeerId(id)}</span>
            <IconButton label={t.home.copyId} variant="secondary" className="size-10 shrink-0 rounded-full" onPress={() => copy(id)}>
              {copied ? <Check className="size-4" /> : <Copy className="size-4" />}
            </IconButton>
          </>
        ) : (
          <span aria-hidden="true" className="home-id home-id--placeholder tabular">
            ••• ••• •••
          </span>
        )}
      </div>

      {local && (
        <span className="home-device mt-2 flex min-w-0 items-center gap-1.5 text-sm text-muted">
          <OsIcon os={local.os} className="size-3.5 shrink-0" />
          <span className="truncate">
            {local.displayName} · {local.os}
          </span>
        </span>
      )}

      {settings && !settings.acceptIncoming && (
        <div className="mt-3 flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
          <CircleExclamation className="size-4 shrink-0 text-warning-soft-foreground" aria-hidden="true" />
          <span>{t.home.incomingDisabled}</span>
          <Button size="sm" variant="ghost" className="-my-1 h-7" onPress={() => openSettings("security")}>
            {t.app.settings}
          </Button>
        </div>
      )}

      <div className="min-h-4 flex-1 home-short:min-h-2" />
      {/* A settings-style row: the name, its state, a chevron to change it. */}
      <div className="home-row">
        <Button
          variant="ghost"
          fullWidth
          isDisabled={!settings}
          aria-label={`${t.home.unattended}: ${state}. ${action}`}
          onPress={() => setUnattendedDialogOpen(true)}
          className="home-row__button h-11 justify-start gap-2.5 rounded-xl px-3 text-sm font-normal"
        >
          {passwordSet ? (
            <Lock className="size-4 shrink-0" aria-hidden="true" />
          ) : (
            <LockOpen className="size-4 shrink-0 text-muted" aria-hidden="true" />
          )}
          <span className="min-w-0 truncate text-foreground">{t.home.unattended}</span>
          <span className="ms-auto shrink-0 text-muted">{state}</span>
          <ChevronRight className="size-3.5 shrink-0 text-muted" aria-hidden="true" />
        </Button>
      </div>
    </article>
  );
}
