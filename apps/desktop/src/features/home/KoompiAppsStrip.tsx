import { ArrowUpRight, ChevronLeft, ChevronRight } from "@gravity-ui/icons";
import { Button, Card, Chip, ScrollShadow, toast } from "@heroui/react";
import { useEffect, useMemo, useRef, type FocusEvent } from "react";
import { showProducts } from "../../app/actions";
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
 * "More from KOOMPI": a shelf of editorial cards under the devices panel,
 * like a storefront row (owner, 2026-12-11): each product is a large 16:9
 * illustration with its name and tagline under it. Home scrolls to it:
 * connect and devices keep the first screen (plateFit.ts leaves the strip
 * out of their room), so on a short window it waits below the fold and on
 * a tall one it shows at once.
 *
 * The header row carries the title, See all (the KOOMPI products page) and
 * Hide. Product accents appear only on product tiles (the KOOMPI star in the
 * entry's colours, never Saffron), which stand in for art an entry doesn't
 * ship with.
 *
 * Shown whenever the user hasn't hidden it, offline and during setup
 * included (owner, 2026-12-10: the built-in list needs no server). Only the
 * once-a-day online refresh waits until Home is ready (online with an
 * address, no permission asks), so setup sends no request.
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
 * fades only where there is more), so trackpad swipes work natively. While
 * the cards overflow, round arrows float over the art at each end that has
 * more, centred on the pictures; a card that takes focus is scrolled into
 * view, so the keyboard needs no arrows. No autoplay: Home is a work screen.
 */
function KoompiShelf({ apps }: { apps: ShownKoompiApp[] }) {
  const t = useT();
  const shelfRef = useRef<HTMLDivElement>(null);
  const trackRef = useRef<HTMLDivElement>(null);
  const previousRef = useRef<HTMLButtonElement>(null);
  const nextRef = useRef<HTMLButtonElement>(null);
  const focusedArrow = useRef<"previous" | "next" | null>(null);
  const { state, next, previous, reveal } = useCarousel(trackRef, SLIDE, apps.length);
  const showPrevious = state.overflowing && !state.atStart;
  const showNext = state.overflowing && !state.atEnd;

  // The arrows sit on the art's centre line, wherever the cards' width puts it.
  useEffect(() => {
    const shelf = shelfRef.current;
    const art = shelf?.querySelector<HTMLElement>(".koompi-card__art");
    if (!shelf || !art) return undefined;
    const observer = new ResizeObserver(() => shelf.style.setProperty("--art-h", `${art.offsetHeight}px`));
    observer.observe(art);
    return () => observer.disconnect();
  }, [apps.length]);

  // An arrow goes away at its end of the shelf; if it had focus, the other
  // one takes it rather than letting focus fall back to the page.
  useEffect(() => {
    if (!showNext && focusedArrow.current === "next") previousRef.current?.focus();
    if (!showPrevious && focusedArrow.current === "previous") nextRef.current?.focus();
  }, [showNext, showPrevious]);

  const onCardFocus = (event: FocusEvent<Element>) => {
    const slide = event.target.closest(SLIDE);
    if (slide) reveal(slide);
  };

  const hide = () => {
    setKoompiAppsShown(false);
    toast(t.koompiApps.hidden);
  };

  const arrowFocus = (which: "previous" | "next") => ({
    onFocus: () => {
      focusedArrow.current = which;
    },
    onBlur: () => {
      focusedArrow.current = null;
    },
  });

  return (
    <section aria-labelledby="koompi-apps-title" className="home-strip home-surface glass kr-rise min-w-0 rounded-2xl">
      <div className="home-strip__header">
        <h2 id="koompi-apps-title" className="home-strip__title home-title me-auto">
          {t.koompiApps.title}
        </h2>
        <Button
          size="sm"
          variant="ghost"
          aria-label={t.products.seeAllLabel}
          onPress={showProducts}
          className="home-strip__all rounded-full"
        >
          {t.products.seeAll}
        </Button>
        <Button size="sm" variant="ghost" onPress={hide} className="home-strip__hide rounded-full text-muted">
          {t.koompiApps.hide}
        </Button>
      </div>

      <div ref={shelfRef} className="home-strip__shelf">
        <ScrollShadow ref={trackRef} orientation="horizontal" hideScrollBar size={40} className="home-strip__track">
          <ul className="home-strip__list" aria-labelledby="koompi-apps-title">
            {apps.map((app) => (
              <li key={app.id} className="home-strip__slide">
                <ProductCard app={app} onFocus={onCardFocus} />
              </li>
            ))}
          </ul>
        </ScrollShadow>
        {showPrevious && (
          <Button
            ref={previousRef}
            isIconOnly
            variant="secondary"
            aria-label={t.koompiApps.previous}
            onPress={previous}
            {...arrowFocus("previous")}
            className="home-strip__arrow home-strip__arrow--previous"
          >
            <ChevronLeft className="size-5" />
          </Button>
        )}
        {showNext && (
          <Button
            ref={nextRef}
            isIconOnly
            variant="secondary"
            aria-label={t.koompiApps.next}
            onPress={next}
            {...arrowFocus("next")}
            className="home-strip__arrow home-strip__arrow--next"
          >
            <ChevronRight className="size-5" />
          </Button>
        )}
      </div>
    </section>
  );
}

/**
 * One product, one HeroUI Card: the art, then the name (with the ↗ that
 * says it opens the browser) and two lines of tagline. The whole card is a
 * single link-button: a transparent HeroUI Button laid over it carries the
 * name, tagline and "opens in your browser" as its label; the card shows the
 * hover (the art leans in) and the focus ring.
 */
function ProductCard({ app, onFocus }: { app: ShownKoompiApp; onFocus: (event: FocusEvent<Element>) => void }) {
  const t = useT();
  const planned = app.status === "planned";
  return (
    <Card className="koompi-card">
      <div aria-hidden="true" className="koompi-card__art">
        {app.art ? (
          <img src={app.art} alt="" width={960} height={540} decoding="async" draggable={false} />
        ) : (
          <span className="product-tile koompi-card__tile" style={{ backgroundColor: app.accent, color: app.star }} />
        )}
      </div>
      <div className="koompi-card__text">
        <div className="flex min-w-0 items-center gap-2">
          <Card.Title lang="en" className="koompi-card__name truncate">
            {app.name}
          </Card.Title>
          {planned && (
            <Chip size="sm" className="glass-flat h-5 shrink-0 px-1.5 text-[11px]">
              {t.koompiApps.planned}
            </Chip>
          )}
          <ArrowUpRight aria-hidden="true" className="koompi-card__out ms-auto size-4 shrink-0" />
        </div>
        <Card.Description lang={app.taglineLang} className="koompi-card__tagline">
          {app.tagline}
        </Card.Description>
      </div>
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
