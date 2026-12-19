import { CircleInfo, Display, Gear, Globe, Keyboard, Shield, ShieldCheck } from "@gravity-ui/icons";
import { Modal, Spinner, Tabs } from "@heroui/react";
import type { ReactNode } from "react";
import { closeSettings, setSettingsTab } from "../../app/actions";
import { useApp, type SettingsTab } from "../../app/store";
import { useT, type Strings } from "../../i18n";
import {
  AboutSettings,
  DisplaySettings,
  GeneralSettings,
  NetworkSettings,
  PermissionsSettings,
  SecuritySettings,
} from "./SettingsPanels";
import { ShortcutsSettings } from "./ShortcutsSettings";

const TABS: { id: SettingsTab; label: (t: Strings) => string; icon: ReactNode }[] = [
  { id: "general", label: (t) => t.settings.general, icon: <Gear className="size-4" /> },
  { id: "security", label: (t) => t.settings.security, icon: <Shield className="size-4" /> },
  { id: "network", label: (t) => t.settings.network, icon: <Globe className="size-4" /> },
  { id: "display", label: (t) => t.settings.display, icon: <Display className="size-4" /> },
  { id: "permissions", label: (t) => t.settings.permissions, icon: <ShieldCheck className="size-4" /> },
  { id: "shortcuts", label: (t) => t.settings.shortcuts, icon: <Keyboard className="size-4" /> },
  { id: "about", label: (t) => t.settings.about, icon: <CircleInfo className="size-4" /> },
];

/** Settings: a large modal with vertical section tabs. */
export function SettingsModal() {
  const t = useT();
  const isOpen = useApp((s) => s.settingsOpen);
  const tab = useApp((s) => s.settingsTab);
  const settings = useApp((s) => s.settings);

  return (
    <Modal.Backdrop isOpen={isOpen} onOpenChange={(open) => !open && closeSettings()}>
      <Modal.Container size="lg" scroll="inside">
        <Modal.Dialog className="h-[min(36rem,calc(100vh-4rem))] sm:max-w-[760px]">
          <Modal.CloseTrigger />
          <Modal.Header>
            <Modal.Heading>{t.settings.title}</Modal.Heading>
          </Modal.Header>
          <Modal.Body className="min-h-0 flex-1 overflow-hidden p-0">
            {!settings ? (
              <div className="flex h-full items-center justify-center">
                <Spinner />
              </div>
            ) : (
              <Tabs
                orientation="vertical"
                selectedKey={tab}
                onSelectionChange={(key) => setSettingsTab(String(key) as SettingsTab)}
                className="h-full gap-4"
              >
                <Tabs.ListContainer className="kr-sidetabs h-fit shrink-0">
                  <Tabs.List aria-label={t.settings.tabsLabel} className="w-48 gap-0.5">
                    {TABS.map((item) => (
                      <Tabs.Tab key={item.id} id={item.id} className="h-9 justify-start gap-2.5 px-3">
                        {item.icon}
                        {item.label(t)}
                        <Tabs.Indicator />
                      </Tabs.Tab>
                    ))}
                  </Tabs.List>
                </Tabs.ListContainer>
                {TABS.map((item) => (
                  <Tabs.Panel key={item.id} id={item.id} className="ms-0 min-w-0 flex-1 overflow-y-auto p-0 pe-1">
                    {item.id === "general" && <GeneralSettings settings={settings} />}
                    {item.id === "security" && <SecuritySettings settings={settings} />}
                    {item.id === "network" && <NetworkSettings settings={settings} />}
                    {item.id === "display" && <DisplaySettings settings={settings} />}
                    {item.id === "permissions" && <PermissionsSettings />}
                    {item.id === "shortcuts" && <ShortcutsSettings />}
                    {item.id === "about" && <AboutSettings />}
                  </Tabs.Panel>
                ))}
              </Tabs>
            )}
          </Modal.Body>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}
