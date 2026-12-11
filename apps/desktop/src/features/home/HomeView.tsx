import { Plus } from "@gravity-ui/icons";
import { Tabs } from "@heroui/react";
import { editContact, setDevicesTab } from "../../app/actions";
import { useApp, type DevicesTab } from "../../app/store";
import { IconButton } from "../../components/IconButton";
import { useT } from "../../i18n";
import { trackScrollEdges } from "../../lib/scrollEdges";
import { AddressBook } from "../contacts/AddressBook";
import { ConnectCard } from "./ConnectCard";
import { HomeNotices } from "./HomeNotices";
import { KoompiAppsStrip } from "./KoompiAppsStrip";
import { trackPlateFit } from "./plateFit";
import { RecentGrid } from "./RecentGrid";
import { ThisDeviceCard } from "./ThisDeviceCard";

/**
 * Home, as few surfaces as it needs: any notices (offline, macOS
 * permissions); one connect surface, "Get help" (this device's address) and
 * "Help someone" (connect) split by a hairline; "Your devices", which also
 * holds Add device; and, under them, the More from KOOMPI cards. Settings is
 * the title strip's gear. Text never sits on the bare lattice: it shows only
 * in the gutters and margins between the surfaces.
 *
 * Connect and devices own the first screen. The devices panel takes the
 * room left there and no more: it is as tall as its content up to that
 * room, and its tiles or table scroll inside it, so its frame is always
 * whole. Plates are sized to that room (plateFit.ts), so the first row of
 * tiles always shows whole. With nothing in it the panel fills the room and
 * centres its empty state. More from KOOMPI follows below, so Home scrolls
 * to it (owner, 2026-12-11); on a tall window it shows without scrolling.
 *
 * Plain overflow (no ScrollShadow): a mask on the scroller would stop the
 * glass panels from blurring the lattice behind the window.
 */
export function HomeView() {
  return (
    <div className="flex h-full flex-col">
      {/* Outside the Home container, so the rhythm below follows the room
          that is left once a notice is showing. */}
      <div className="home-banner-row mx-auto w-full max-w-[1360px] shrink-0">
        <HomeNotices />
      </div>
      <div className="home-root relative flex min-h-0 flex-1 flex-col">
        <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
          <div className="home-page mx-auto flex w-full max-w-[1360px] flex-auto flex-col gap-4">
            <div id="home-halves" className="home-connect home-surface glass kr-rise grid grid-cols-2 rounded-2xl">
              <ThisDeviceCard />
              <ConnectCard />
            </div>
            <DevicesSection />
            <KoompiAppsStrip />
          </div>
        </div>
      </div>
    </div>
  );
}

function DevicesSection() {
  const t = useT();
  const tab = useApp((s) => s.devicesTab);
  const recentCount = useApp((s) => s.recent.length);
  const contactCount = useApp((s) => s.contacts.length);

  return (
    <section
      ref={trackPlateFit}
      aria-labelledby="devices-title"
      className="home-devices home-surface glass kr-rise flex min-w-0 flex-col rounded-2xl"
    >
      <Tabs
        selectedKey={tab}
        onSelectionChange={(key) => setDevicesTab(String(key) as DevicesTab)}
        className="min-h-0 flex-1 gap-0"
      >
        <div className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-2">
          <h2 id="devices-title" className="home-title me-auto pe-3">
            {t.home.yourDevices}
          </h2>
          <Tabs.ListContainer className="kr-segment">
            <Tabs.List aria-label={t.home.yourDevices}>
              <Tabs.Tab id="recent" className="w-auto gap-2 px-4 whitespace-nowrap">
                {t.home.recent}
                <span className="tabular text-xs">{recentCount}</span>
                <Tabs.Indicator />
              </Tabs.Tab>
              <Tabs.Tab id="contacts" className="w-auto gap-2 px-4 whitespace-nowrap">
                {t.home.addressBook}
                <span className="tabular text-xs">{contactCount}</span>
                <Tabs.Indicator />
              </Tabs.Tab>
            </Tabs.List>
          </Tabs.ListContainer>
          <IconButton label={t.contacts.add} variant="secondary" className="size-9 shrink-0 rounded-full" onPress={() => editContact()}>
            <Plus className="size-4" />
          </IconButton>
        </div>
        <Tabs.Panel id="recent" ref={trackScrollEdges} className="home-devices__scroll">
          <RecentGrid />
        </Tabs.Panel>
        <Tabs.Panel id="contacts" ref={trackScrollEdges} className="home-devices__scroll">
          <AddressBook />
        </Tabs.Panel>
      </Tabs>
    </section>
  );
}
