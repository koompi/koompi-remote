import { Check, Copy, Display, Moon, Sun } from "@gravity-ui/icons";
import {
  Button,
  Chip,
  Description,
  Disclosure,
  FieldError,
  Form,
  Input,
  Label,
  ListBox,
  Radio,
  RadioGroup,
  Select,
  Surface,
  Switch,
  TextField,
  ToggleButton,
  ToggleButtonGroup,
} from "@heroui/react";
import { useEffect, useState, type FormEvent } from "react";
import {
  openPermissionSettings,
  refreshPermissions,
  setAdminAlways,
  setAdminRestartOpen,
  setReportProblemOpen,
  setUnattendedDialogOpen,
  setUnattendedPassword,
  showProducts,
  updateSettings,
} from "../../app/actions";
import { useApp } from "../../app/store";
import appIcon from "../../assets/brand/koompi-remote-icon.svg";
import { BrandMark } from "../../components/BrandMark";
import { IconButton } from "../../components/IconButton";
import { PeerAddress } from "../../components/PeerAddress";
import { useCopy } from "../../hooks/useCopy";
import { LANGUAGE_NAMES, toLanguage, useT, type Strings } from "../../i18n";
import {
  invoke,
  type AdminStatus,
  type OsPermissions,
  type PermissionState,
  type Quality,
  type Settings,
  type ThemePref,
  type UsagePreview,
} from "../../lib/bridge";
import { isLinux } from "../../lib/platform";
import { UpdateRow } from "../updates/UpdateRow";
import { BackdropPicker } from "./BackdropPicker";
import { SettingRow, SettingSection } from "./SettingRow";

/** host, host:port, or a wss:// address (the backend validates fully). */
const SERVER_RE = /^(?:wss?:\/\/[A-Za-z0-9.-]+(?::\d{1,5})?(?:\/\S*)?|[A-Za-z0-9.-]+(?::\d{1,5})?)$/;

function SwitchControl({
  label,
  isSelected,
  isDisabled,
  onChange,
}: {
  label: string;
  isSelected: boolean;
  isDisabled?: boolean;
  onChange: (value: boolean) => void;
}) {
  return (
    <Switch aria-label={label} isSelected={isSelected} isDisabled={isDisabled} onChange={onChange}>
      <Switch.Content>
        <Switch.Control>
          <Switch.Thumb />
        </Switch.Control>
      </Switch.Content>
    </Switch>
  );
}

// ---------------------------------------------------------------- General

export function GeneralSettings({ settings }: { settings: Settings }) {
  const t = useT();
  const [name, setName] = useState(settings.displayName);

  const commitName = () => {
    const value = name.trim();
    if (!value) setName(settings.displayName);
    else if (value !== settings.displayName) void updateSettings({ displayName: value });
  };

  return (
    <div className="flex flex-col gap-2">
      <SettingSection>
        <div className="py-3">
          <TextField
            fullWidth
            value={name}
            onChange={setName}
            onBlur={commitName}
            onKeyDown={(e) => e.key === "Enter" && commitName()}
          >
            <Label>{t.settings.deviceName}</Label>
            <Input maxLength={64} />
            <Description>{t.settings.deviceNameHint}</Description>
          </TextField>
        </div>

        <SettingRow label={t.settings.theme} id="setting-theme">
          <ToggleButtonGroup
            aria-labelledby="setting-theme"
            size="sm"
            selectionMode="single"
            disallowEmptySelection
            selectedKeys={new Set([settings.theme])}
            onSelectionChange={(keys) => {
              const [next] = [...keys];
              if (next) void updateSettings({ theme: next as ThemePref });
            }}
          >
            <ToggleButton id="system">
              <Display className="size-4" />
              {t.settings.themeSystem}
            </ToggleButton>
            <ToggleButton id="light">
              <ToggleButtonGroup.Separator />
              <Sun className="size-4" />
              {t.settings.themeLight}
            </ToggleButton>
            <ToggleButton id="dark">
              <ToggleButtonGroup.Separator />
              <Moon className="size-4" />
              {t.settings.themeDark}
            </ToggleButton>
          </ToggleButtonGroup>
        </SettingRow>

        <SettingRow label={t.settings.language} id="setting-language">
          <Select
            aria-labelledby="setting-language"
            value={toLanguage(settings.language)}
            onChange={(key) => {
              if (key === "km" || key === "en") void updateSettings({ language: key });
            }}
            className="w-56"
            variant="secondary"
          >
            <Select.Trigger>
              <Select.Value />
              <Select.Indicator />
            </Select.Trigger>
            <Select.Popover>
              <ListBox>
                {/* Each language is named in its own script, whatever the UI language. */}
                {(["km", "en"] as const).map((language) => (
                  <ListBox.Item key={language} id={language} textValue={LANGUAGE_NAMES[language]} lang={language}>
                    {LANGUAGE_NAMES[language]}
                    <ListBox.ItemIndicator />
                  </ListBox.Item>
                ))}
              </ListBox>
            </Select.Popover>
          </Select>
        </SettingRow>

        <BackdropPicker />
      </SettingSection>

      <UsageCountsSection settings={settings} />
    </div>
  );
}

/**
 * Anonymous usage counts (docs/ARCHITECTURE.md §5.6): the switch, and a disclosure with
 * what a report contains in plain words plus the next report exactly as Rust would send it.
 */
function UsageCountsSection({ settings }: { settings: Settings }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [preview, setPreview] = useState<UsagePreview | null>(null);
  const [failed, setFailed] = useState(false);

  // Read again whenever the details open or the switch changes.
  useEffect(() => {
    if (!open) return;
    let current = true;
    invoke("get_usage_report")
      .then((next) => {
        if (!current) return;
        setPreview(next);
        setFailed(false);
      })
      .catch(() => current && setFailed(true));
    return () => {
      current = false;
    };
  }, [open, settings.usageCounts]);

  const codeBlock = (json: string) => (
    <Surface variant="secondary" className="overflow-x-auto rounded-xl p-3">
      <pre className="font-mono text-xs leading-relaxed text-foreground select-text">{json}</pre>
    </Surface>
  );

  let report;
  if (failed) report = <p className="text-xs text-muted">{t.settings.usageUnavailable}</p>;
  else if (!preview) report = null;
  else if (!preview.sends) report = <p className="text-xs text-muted">{t.settings.usageDevBuild}</p>;
  else if (!settings.usageCounts) report = <p className="text-xs text-muted">{t.settings.usageOff}</p>;
  else
    report = (
      <>
        <h4 className="text-xs font-medium text-muted">{t.settings.usageNext}</h4>
        {preview.report ? codeBlock(preview.report) : <p className="text-xs text-muted">{t.settings.usageNothingYet}</p>}
        {preview.today && (
          <>
            <h4 className="text-xs font-medium text-muted">{t.settings.usageToday}</h4>
            {codeBlock(preview.today)}
          </>
        )}
      </>
    );

  return (
    <SettingSection title={t.settings.privacy}>
      <SettingRow label={t.settings.usageCounts} description={t.settings.usageCountsHint}>
        <SwitchControl
          label={t.settings.usageCounts}
          isSelected={settings.usageCounts}
          onChange={(usageCounts) => void updateSettings({ usageCounts })}
        />
      </SettingRow>
      <Disclosure isExpanded={open} onExpandedChange={setOpen} className="py-2">
        <Disclosure.Heading>
          <Button slot="trigger" size="sm" variant="ghost" className="-ms-2">
            {t.settings.usageShow}
            <Disclosure.Indicator />
          </Button>
        </Disclosure.Heading>
        <Disclosure.Content>
          <Disclosure.Body className="flex flex-col gap-2 pt-1 pb-2">
            <h4 className="text-xs font-medium text-muted">{t.settings.usageFieldsTitle}</h4>
            <ul className="flex list-disc flex-col gap-1 ps-5 text-xs text-pretty text-muted">
              {t.settings.usageFields.map((field) => (
                <li key={field}>{field}</li>
              ))}
            </ul>
            {preview?.destination && (
              <p className="text-xs text-pretty text-muted">{t.settings.usageWhen(preview.destination)}</p>
            )}
            <p className="text-xs text-pretty text-muted">{t.settings.usageProblems}</p>
            {report}
          </Disclosure.Body>
        </Disclosure.Content>
      </Disclosure>
    </SettingSection>
  );
}

// ---------------------------------------------------------------- Security

export function SecuritySettings({ settings }: { settings: Settings }) {
  const t = useT();
  const perms = settings.defaultPermissions;
  const setPerm = (patch: Partial<typeof perms>) => void updateSettings({ defaultPermissions: { ...perms, ...patch } });

  return (
    <div className="flex flex-col gap-2">
      <SettingSection>
        <SettingRow label={t.settings.acceptIncoming} description={t.settings.acceptIncomingHint}>
          <SwitchControl
            label={t.settings.acceptIncoming}
            isSelected={settings.acceptIncoming}
            onChange={(acceptIncoming) => void updateSettings({ acceptIncoming })}
          />
        </SettingRow>
        <SettingRow
          label={t.settings.unattended}
          description={settings.unattendedPasswordSet ? t.settings.unattendedHintOn : t.settings.unattendedHintOff}
        >
          {settings.unattendedPasswordSet && (
            <Button size="sm" variant="ghost" onPress={() => void setUnattendedPassword(null)}>
              {t.settings.clearPassword}
            </Button>
          )}
          <Button size="sm" variant="secondary" onPress={() => setUnattendedDialogOpen(true)}>
            {settings.unattendedPasswordSet ? t.home.changePassword : t.home.setPassword}
          </Button>
        </SettingRow>
        <SettingRow label={t.settings.alwaysAsk} description={t.settings.alwaysAskHint}>
          <SwitchControl
            label={t.settings.alwaysAsk}
            isSelected={settings.alwaysAsk}
            isDisabled={!settings.unattendedPasswordSet}
            onChange={(alwaysAsk) => void updateSettings({ alwaysAsk })}
          />
        </SettingRow>
      </SettingSection>

      <SettingSection title={t.settings.defaultPermissions}>
        <SettingRow label={t.incoming.view} description={t.incoming.viewHint}>
          <SwitchControl label={t.incoming.view} isSelected isDisabled onChange={() => {}} />
        </SettingRow>
        <SettingRow label={t.incoming.control}>
          <SwitchControl
            label={t.incoming.control}
            isSelected={perms.controlInput}
            onChange={(controlInput) => setPerm({ controlInput })}
          />
        </SettingRow>
        <SettingRow label={t.incoming.clipboard}>
          <SwitchControl
            label={t.incoming.clipboard}
            isSelected={perms.clipboard}
            onChange={(clipboard) => setPerm({ clipboard })}
          />
        </SettingRow>
        <SettingRow label={t.incoming.files} description={t.incoming.filesHint}>
          <SwitchControl
            label={t.incoming.files}
            isSelected={perms.fileTransfer}
            onChange={(fileTransfer) => setPerm({ fileTransfer })}
          />
        </SettingRow>
      </SettingSection>
    </div>
  );
}

// ---------------------------------------------------------------- Network

export function NetworkSettings({ settings }: { settings: Settings }) {
  const t = useT();
  const local = useApp((s) => s.localInfo);
  const [server, setServer] = useState(settings.server);
  const [saving, setSaving] = useState(false);
  const value = server.trim();
  const invalid = value.length > 0 && !SERVER_RE.test(value);
  const changed = value !== settings.server;

  const onSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!value || invalid || !changed) return;
    setSaving(true);
    const ok = await updateSettings({ server: value });
    setSaving(false);
    if (ok) setServer(value);
  };

  const status = local?.status ?? "connecting";

  return (
    <div className="flex flex-col gap-2">
      <SettingSection>
        <Form onSubmit={onSubmit} className="flex items-start gap-2 py-3">
          <TextField
            fullWidth
            value={server}
            onChange={setServer}
            isInvalid={invalid}
            isRequired
            validationBehavior="aria"
            className="flex-1"
          >
            <Label>{t.settings.server}</Label>
            <Input className="font-mono text-sm" spellCheck={false} autoComplete="off" />
            {invalid ? <FieldError>{t.settings.serverInvalid}</FieldError> : <Description>{t.settings.serverHint}</Description>}
          </TextField>
          <Button type="submit" variant="secondary" className="mt-6" isDisabled={!changed || invalid || !value} isPending={saving}>
            {t.common.apply}
          </Button>
        </Form>
        <SettingRow label={t.settings.serverStatus} description={local?.server}>
          <Chip size="sm" className="glass-flat gap-1.5 rounded-full px-2.5">
            <span aria-hidden="true" className={status === "online" ? "live-dot" : "quiet-dot"} />
            {t.network[status]}
          </Chip>
        </SettingRow>
      </SettingSection>
    </div>
  );
}

// ---------------------------------------------------------------- Display

export function DisplaySettings({ settings }: { settings: Settings }) {
  const t = useT();
  const options: { id: Quality; label: string; hint: string }[] = [
    { id: "speed", label: t.toolbar.qualitySpeed, hint: t.toolbar.qualitySpeedHint },
    { id: "balanced", label: t.toolbar.qualityBalanced, hint: t.toolbar.qualityBalancedHint },
    { id: "best", label: t.toolbar.qualityBest, hint: t.toolbar.qualityBestHint },
  ];
  return (
    <div className="py-3">
      <RadioGroup value={settings.quality} onChange={(quality) => void updateSettings({ quality: quality as Quality })}>
        <Label>{t.settings.defaultQuality}</Label>
        {options.map((o) => (
          <Radio key={o.id} value={o.id}>
            <Radio.Content>
              <Radio.Control>
                <Radio.Indicator />
              </Radio.Control>
              {o.label}
            </Radio.Content>
            <Description>{o.hint}</Description>
          </Radio>
        ))}
      </RadioGroup>
    </div>
  );
}

// ---------------------------------------------------------------- Permissions

// "Not granted" is a to-do for the user, so it reads amber, never alarm red.
const STATE_CHIP: Record<PermissionState, { color: "success" | "warning" | "default"; label: (t: Strings) => string }> = {
  granted: { color: "success", label: (t) => t.settings.granted },
  denied: { color: "warning", label: (t) => t.settings.denied },
  not_determined: { color: "warning", label: (t) => t.settings.notDetermined },
  not_applicable: { color: "default", label: (t) => t.settings.notApplicable },
};

function adminHint(t: Strings, { mode, always }: AdminStatus): string {
  if (mode === "on") return always ? t.admin.hintAlwaysOn : t.admin.hintOn;
  return mode === "available" ? t.admin.hintAvailable : t.admin.hintStandard;
}

export function PermissionsSettings() {
  const t = useT();
  const permissions = useApp((s) => s.osPermissions);
  const admin = useApp((s) => s.admin);
  // Linux with Wayland asks one question for the screen and the control together.
  const oneQuestion = isLinux() && !!permissions && permissions.screenRecording !== "not_applicable";
  const seeOnly = oneQuestion && permissions.screenRecording === "granted" && permissions.accessibility !== "granted";
  const rows: { kind: keyof OsPermissions; label: string; hint: string }[] = oneQuestion
    ? [{ kind: "screenRecording", label: t.settings.linuxSharing, hint: t.settings.linuxSharingHint }]
    : [
        { kind: "screenRecording", label: t.settings.screenRecording, hint: t.settings.screenRecordingHint },
        { kind: "accessibility", label: t.settings.accessibility, hint: t.settings.accessibilityHint },
      ];

  return (
    <div className="flex flex-col gap-2">
      <p className="py-2 text-sm text-pretty text-muted">{t.settings.osPermissionsIntro}</p>
      <SettingSection>
        {rows.map(({ kind, label, hint }) => {
          const state = permissions?.[kind] ?? "not_applicable";
          const chip = STATE_CHIP[state];
          return (
            <SettingRow key={kind} label={label} description={hint}>
              <Chip size="sm" variant="soft" color={seeOnly ? "warning" : chip.color}>
                {seeOnly ? t.settings.linuxSeeOnly : chip.label(t)}
              </Chip>
              {(oneQuestion || (state !== "granted" && state !== "not_applicable")) && (
                <Button size="sm" variant="secondary" onPress={() => void openPermissionSettings(kind)}>
                  {!oneQuestion ? t.settings.openSettings : state === "granted" ? t.settings.linuxChooseAgain : t.notices.linuxAllow}
                </Button>
              )}
            </SettingRow>
          );
        })}
        {/* Windows: administrator windows ignore input from a normal program (§5.8). */}
        {admin.mode !== "not_applicable" && (
          <SettingRow label={t.admin.label} description={adminHint(t, admin)}>
            <Chip size="sm" variant="soft" color={admin.mode === "on" ? "success" : "default"}>
              {admin.mode === "on" ? t.admin.on : t.admin.off}
            </Chip>
            {admin.mode === "available" && (
              <Button size="sm" variant="secondary" onPress={() => setAdminRestartOpen(true)}>
                {admin.canAlways ? t.admin.confirmAllow : t.admin.confirm}
              </Button>
            )}
          </SettingRow>
        )}
        {admin.mode === "on" && admin.canAlways && (
          <SettingRow label={t.admin.always} description={t.admin.alwaysHint}>
            <SwitchControl label={t.admin.always} isSelected={admin.always} onChange={(on) => void setAdminAlways(on)} />
          </SettingRow>
        )}
      </SettingSection>
      <Button size="sm" variant="ghost" className="w-fit" onPress={() => void refreshPermissions()}>
        {t.settings.refresh}
      </Button>
    </div>
  );
}

// ---------------------------------------------------------------- About

export function AboutSettings() {
  const t = useT();
  const local = useApp((s) => s.localInfo);
  const [copied, copy] = useCopy();

  return (
    <div className="flex flex-col gap-4 py-3">
      <div className="flex flex-col items-start gap-3">
        <img src={appIcon} alt="" width={64} height={64} draggable={false} className="size-16" />
        <BrandMark />
        <span className="text-sm text-muted">{t.settings.tagline}</span>
        {/* Closes Settings and opens the products page in the Home tab. */}
        <Button size="sm" variant="secondary" onPress={showProducts} className="rounded-full">
          {t.products.seeAllProducts}
        </Button>
      </div>
      <SettingSection>
        {/* "Version 0.1.4" with the updater's state and actions (features/updates). */}
        <UpdateRow fallbackVersion={local?.appVersion ?? null} />
        <SettingRow label={t.settings.deviceId}>
          {local?.id ? (
            <PeerAddress id={local.id} selectable className="text-sm text-muted" />
          ) : (
            <span className="text-sm text-muted">{t.home.idPending}</span>
          )}
        </SettingRow>
        <SettingRow label={t.settings.os}>
          <span className="text-sm text-muted select-text">{local?.os ?? t.settings.unavailable}</span>
        </SettingRow>
        <SettingRow
          label={t.settings.fingerprint}
          description={
            <>
              <span className="block font-mono text-xs break-all text-foreground select-text">
                {local?.fingerprint || t.settings.unavailable}
              </span>
              <span className="mt-1 block">{t.settings.fingerprintHint}</span>
            </>
          }
        >
          {local?.fingerprint && (
            <IconButton label={t.settings.copyFingerprint} size="sm" onPress={() => copy(local.fingerprint)}>
              {copied ? <Check className="size-4" /> : <Copy className="size-4" />}
            </IconButton>
          )}
        </SettingRow>
      </SettingSection>
      <SettingSection>
        {/* Report a Problem… (§5.7): the same dialog as the macOS Help menu's item. */}
        <SettingRow label={t.problems.rowLabel} description={t.problems.rowHint}>
          <Button size="sm" variant="secondary" onPress={() => setReportProblemOpen(true)}>
            {t.problems.open}
          </Button>
        </SettingRow>
      </SettingSection>
      <p className="border-t border-separator pt-3 text-xs text-muted select-text">{t.settings.ornamentCredit}</p>
    </div>
  );
}
