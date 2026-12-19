import { Gear, House } from "@gravity-ui/icons";
import { Badge, Tabs } from "@heroui/react";
import { useEffect } from "react";
import { BrandMark } from "../components/BrandMark";
import { IconButton } from "../components/IconButton";
import { CambodiaBackdrop } from "../components/CambodiaBackdrop";
import { useAppShortcuts } from "../hooks/useAppShortcuts";
import { HomeView } from "../features/home/HomeView";
import { ProductsView } from "../features/products/ProductsView";
import { HostChatDrawers, HostSessionBanner } from "../features/incoming/HostSessionBanner";
import { SessionView } from "../features/session/SessionView";
import { useT } from "../i18n";
import { openSettings, selectTab } from "./actions";
import { useAppMenu } from "./appMenu";
import { DevMenu } from "./DevMenu";
import { useNotificationLabels } from "./files";
import { NetworkChip } from "./NetworkChip";
import { SessionTab } from "./SessionTab";
import { HOME_TAB, useApp } from "./store";
import { useUpdateReady } from "./updates";

/** Inactive panels stay mounted (sessions keep their state) but are hidden. */
const PANEL_CLASS = "relative mt-0 min-h-0 flex-1 p-0 data-[inert=true]:hidden";

/**
 * App frame: a photo of Cambodia (or the Kbach lattice) behind the whole window, a glass title strip
 * with the session tabs (once a session is open), network status and
 * settings; the host "connected"
 * banner (always shown while someone is on this device, full screen too);
 * then the active panel. Session panels paint their own near-black stage.
 */
export function AppFrame() {
  const t = useT();
  const tabs = useApp((s) => s.tabs);
  const activeTab = useApp((s) => s.activeTab);
  const homePage = useApp((s) => s.homePage);
  const fullscreen = useApp((s) => s.fullscreen);
  const updateReady = useUpdateReady();
  useAppShortcuts();
  useAppMenu();
  useNotificationLabels();

  // Keep the selected tab visible when the strip overflows.
  useEffect(() => {
    document
      .querySelector(`header [role="tab"][data-key="${CSS.escape(activeTab)}"]`)
      ?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [activeTab, tabs.length]);

  return (
    <div className="relative isolate h-full">
      <CambodiaBackdrop />
      <Tabs
        selectedKey={activeTab}
        onSelectionChange={(key) => selectTab(String(key))}
        className="h-full gap-0"
      >
        {/* The strip and its empty areas drag the window (Tauri; ignored in a
            browser). Controls inside stay clickable: Tauri never drags from a
            button, tab or other interactive element. */}
        <header
          data-tauri-drag-region
          className={
            fullscreen
              ? "hidden"
              : "kr-titlebar glass-strip relative z-20 flex h-12 shrink-0 items-center gap-5 ps-5 pe-3"
          }
        >
          <div data-tauri-drag-region="deep" className="flex shrink-0">
            <BrandMark variant="app" />
          </div>
          <div data-tauri-drag-region className="min-w-0 flex-1">
            {/* With no session open there is nothing to switch between: the
                list (Home and its tab) appears with the first session. */}
            <Tabs.ListContainer
              data-tauri-drag-region
              className={`kr-titletabs w-fit max-w-full${tabs.length === 0 ? " hidden" : ""}`}
            >
              {/* Tabs size to their label and shrink (down to min-w-28) before the strip scrolls. */}
              <Tabs.List data-tauri-drag-region aria-label={t.app.sessionsLabel} className="w-full min-w-0 gap-1">
                <Tabs.Tab id={HOME_TAB} className="w-auto shrink-0 gap-2 px-3.5 text-[13px]">
                  <House className="size-3.5 shrink-0" aria-hidden="true" />
                  {t.app.home}
                  <Tabs.Indicator />
                </Tabs.Tab>
                {tabs.map((sessionId) => (
                  <SessionTab key={sessionId} sessionId={sessionId} />
                ))}
              </Tabs.List>
            </Tabs.ListContainer>
          </div>
          <div data-tauri-drag-region className="flex shrink-0 items-center gap-2">
            <DevMenu />
            <NetworkChip />
            {/* A downloaded update waiting for a restart: a small dot in the
                accent (the unread badges' colour, orange; never red),
                named in the button's label. */}
            <Badge.Anchor>
              <IconButton
                label={updateReady ? t.updates.settingsLabel : t.app.settings}
                shortcut=","
                className="text-muted hover:text-foreground"
                onPress={() => openSettings()}
              >
                <Gear className="size-4.5" />
              </IconButton>
              {updateReady && <Badge color="accent" size="sm" aria-hidden="true" className="kr-gear-dot" />}
            </Badge.Anchor>
          </div>
        </header>

        <HostSessionBanner />

        <Tabs.Panel id={HOME_TAB} shouldForceMount className={PANEL_CLASS}>
          {/* Home stays mounted under the products page, so a half-typed
              address and the devices tab survive a visit there. */}
          <div hidden={homePage !== "home"} className="h-full">
            <HomeView />
          </div>
          {homePage === "products" && <ProductsView />}
        </Tabs.Panel>
        {tabs.map((sessionId) => (
          <Tabs.Panel key={sessionId} id={sessionId} shouldForceMount className={PANEL_CLASS}>
            <SessionView sessionId={sessionId} isActive={activeTab === sessionId} />
          </Tabs.Panel>
        ))}
      </Tabs>
      {/* Outside Tabs on purpose (see HostChatDrawers). */}
      <HostChatDrawers />
    </div>
  );
}
