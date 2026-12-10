import { ArrowUpRight, ChevronLeft, ChevronRight } from "@gravity-ui/icons";
import { Button, Card, Chip, ScrollShadow, toast } from "@heroui/react";
import { useEffect, useMemo, useRef, type FocusEvent } from "react";
import { useLanguage, useT } from "../../i18n";
import {
  openKoompiApp,
  refreshKoompiApps,
  setKoompiAppsShown,
  shownApps,
  useKoompiApps,
  useKoompiAppsShown,
  type ShownKoompiApp,
} from "../../lib/koompiApps";
import { useCarousel } from "./carousel";
import { useHomeReady } from "./notices";

const SLIDE = ".home-strip__slide";

/**
 * "More from KOOMPI": the lowest-priority thing on Home, under the devices
 * panel and built like it: a Home surface with a header row (title; Hide
 * and, when the cards overflow, the arrows) over a shelf of product cards,
 * tone-on-tone like device tiles. plateFit.ts picks its form from the room
 * left once the first row of tiles is whole (data-mode: full, compact or
 * hidden), so it never costs the tiles. Product tiles are the only place
 * other product accents appear: the KOOMPI star in the entry's colours,
 * never Saffron.
 *
 * Shown whenever the user hasn't hidden it and plateFit finds room, offline
 * and during setup included (owner, 2026-12-10: the built-in list needs no
 * server). Only the once-a-day online refresh waits until Home is ready
 * (online with an address, no permission asks), so setup sends no request.
 */
export function KoompiAppsStrip() {
  const language = useLanguage();
  const shown = useKoompiAppsShown();
  const all = useKoompiApps();
  const ready = useHomeReady();
  const apps = useMemo(() => shownApps(all, language), [all, language]);

  useEffect(() => {
    if (shown && ready) refreshKoompiApps();
  }, [shown, ready]);

  if (!shown || apps.length === 0) return null;
  return <KoompiShelf apps={apps} />;
}

/**
 * The shelf is a CSS scroll-snap track (HeroUI ScrollShadow, so an edge
 * fades only where there is more), so trackpad swipes work natively; the
 * arrows page through it, the dots show and pick the page, and a card that
 * takes focus is scrolled into view. Arrows and dots exist only while the
 * cards overflow. No autoplay: Home is a work screen.
 */
function KoompiShelf({ apps }: { apps: ShownKoompiApp[] }) {
  const t = useT();
  const trackRef = useRef<HTMLDivElement>(null);
  const { state, next, previous, goTo, reveal } = useCarousel(trackRef, SLIDE, apps.length);

  const onCardFocus = (event: FocusEvent<Element>) => {
    const slide = event.target.closest(SLIDE);
    if (slide) reveal(slide);
  };

  const hide = () => {
    setKoompiAppsShown(false);
    toast(t.koompiApps.hidden);
  };

  return (
    <section aria-labelledby="koompi-apps-title" className="home-strip home-surface glass kr-rise min-w-0 rounded-2xl">
      <div className="home-strip__header">
        <h2 id="koompi-apps-title" className="home-strip__title home-title me-auto">
          {t.koompiApps.title}
        </h2>
        <Button size="sm" variant="ghost" onPress={hide} className="home-strip__hide rounded-full text-muted">
          {t.koompiApps.hide}
        </Button>
        {state.overflowing && (
          <>
            <Button
              isIconOnly
              size="sm"
              variant="secondary"
              aria-label={t.koompiApps.previous}
              isDisabled={state.atStart}
              onPress={previous}
              className="home-strip__arrow size-9 shrink-0 rounded-full"
            >
              <ChevronLeft className="size-4" />
            </Button>
            <Button
              isIconOnly
              size="sm"
              variant="secondary"
              aria-label={t.koompiApps.next}
              isDisabled={state.atEnd}
              onPress={next}
              className="home-strip__arrow size-9 shrink-0 rounded-full"
            >
              <ChevronRight className="size-4" />
            </Button>
          </>
        )}
      </div>

      <ScrollShadow ref={trackRef} orientation="horizontal" hideScrollBar size={32} className="home-strip__track">
        <ul className="home-strip__list" aria-labelledby="koompi-apps-title">
          {apps.map((app) => (
            <li key={app.id} className="home-strip__slide">
              <ProductCard app={app} onFocus={onCardFocus} />
            </li>
          ))}
        </ul>
      </ScrollShadow>

      {state.overflowing && (
        <div role="group" aria-label={t.koompiApps.pages} className="home-strip__dots">
          {Array.from({ length: state.pages }, (_, index) => (
            <Button
              key={index}
              isIconOnly
              size="sm"
              variant="ghost"
              aria-label={t.koompiApps.page(index + 1, state.pages)}
              aria-current={index === state.page ? "true" : undefined}
              onPress={() => goTo(index)}
              className="home-strip__dot"
            >
              <span aria-hidden="true" />
            </Button>
          ))}
        </div>
      )}
    </section>
  );
}

/**
 * One product, one HeroUI Card. The whole card is a single link-button: a
 * transparent HeroUI Button laid over it carries the name, tagline and
 * "opens in your browser" as its label; the card shows its hover tone and
 * the focus ring. "Open ↗" at the foot is the visible cue only.
 */
function ProductCard({ app, onFocus }: { app: ShownKoompiApp; onFocus: (event: FocusEvent<Element>) => void }) {
  const t = useT();
  const planned = app.status === "planned";
  return (
    <Card className="koompi-card">
      <div className="koompi-card__body">
        <span aria-hidden="true" className="product-tile koompi-card__tile" style={{ backgroundColor: app.accent, color: app.star }} />
        <div className="min-w-0 flex-1">
          <div className="flex min-w-0 items-center gap-2">
            <Card.Title lang="en" className="koompi-card__name truncate">
              {app.name}
            </Card.Title>
            {planned && (
              <Chip size="sm" className="glass-flat h-5 shrink-0 px-1.5 text-[11px]">
                {t.koompiApps.planned}
              </Chip>
            )}
          </div>
          <Card.Description lang={app.taglineLang} className="koompi-card__tagline">
            {app.tagline}
          </Card.Description>
        </div>
      </div>
      <Card.Footer aria-hidden="true" className="koompi-card__foot">
        {t.koompiApps.open}
        <ArrowUpRight className="size-3.5" />
      </Card.Footer>
      <Button
        variant="ghost"
        aria-label={t.koompiApps.itemLabel(app.name, app.tagline.replace(/[.។!?]+$/u, ""), planned)}
        onPress={() => void openKoompiApp(app.url)}
        onFocus={onFocus}
        className="koompi-card__hit"
      />
    </Card>
  );
}
