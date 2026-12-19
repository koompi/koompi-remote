import { Kbd } from "@heroui/react";
import { isMac, shortcutLabel } from "../../hooks/useAppShortcuts";
import { useT } from "../../i18n";
import { SettingRow, SettingSection } from "./SettingRow";

/** A key or chord, written as the app writes it elsewhere (the Settings button's tooltip). */
function Key({ children }: { children: string }) {
  return (
    <Kbd className="tabular">
      <Kbd.Content>{children}</Kbd.Content>
    </Kbd>
  );
}

/**
 * Settings ▸ Keyboard shortcuts: every shortcut the app has. ⌘ on macOS, Ctrl on
 * Windows and Linux, as `shortcutLabel` decides.
 *   * App-wide keys: hooks/useAppShortcuts.ts.
 *   * Previous and next tab, End Session: the macOS menu bar (src-tauri/src/menu.rs),
 *     so they are listed on macOS only.
 *   * Esc held to take the keyboard back from the remote screen: lib/video/input.ts.
 */
export function ShortcutsSettings() {
  const t = useT();
  const s = t.shortcuts;
  const mac = isMac();
  const [holdBefore = "", holdAfter = ""] = s.hold.split("{key}");
  const word = (text: string) => text.trim() && <span className="text-xs text-muted">{text.trim()}</span>;

  return (
    <div className="flex flex-col gap-2">
      <SettingSection title={s.inApp}>
        <SettingRow label={s.openSettings}>
          <Key>{shortcutLabel(",")}</Key>
        </SettingRow>
        <SettingRow label={s.typeAddress} description={s.typeAddressHint}>
          <Key>{shortcutLabel("L")}</Key>
        </SettingRow>
        <SettingRow label={s.home}>
          <Key>{shortcutLabel("1")}</Key>
        </SettingRow>
        <SettingRow label={s.sessionTab} description={s.sessionTabHint}>
          <Key>{shortcutLabel("2")}</Key>
          {word(s.through)}
          <Key>{shortcutLabel("8")}</Key>
        </SettingRow>
        <SettingRow label={s.lastTab}>
          <Key>{shortcutLabel("9")}</Key>
        </SettingRow>
        {mac && (
          <SettingRow label={s.previousTab}>
            <Key>{`⇧${shortcutLabel("[")}`}</Key>
          </SettingRow>
        )}
        {mac && (
          <SettingRow label={s.nextTab}>
            <Key>{`⇧${shortcutLabel("]")}`}</Key>
          </SettingRow>
        )}
        <SettingRow label={s.back} description={s.backHint}>
          <Key>{shortcutLabel("[")}</Key>
        </SettingRow>
      </SettingSection>
      <SettingSection title={s.inSession}>
        <SettingRow label={s.takeKeyboardBack} description={s.takeKeyboardBackHint}>
          {word(holdBefore)}
          <Key>Esc</Key>
          {word(holdAfter)}
        </SettingRow>
        {mac && (
          <SettingRow label={s.endSession} description={s.endSessionHint}>
            <Key>{shortcutLabel("W")}</Key>
          </SettingRow>
        )}
      </SettingSection>
    </div>
  );
}
