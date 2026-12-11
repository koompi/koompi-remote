/** Shortest a thumbnail plate gets; below this the panel scrolls instead. */
const PLATE_MIN_PX = 32;
/** A screen thumbnail's own shape, and the tallest a plate may grow (4:3). */
const NATURAL_RATIO = 9 / 16;
const MAX_RATIO = 3 / 4;
/** Room kept free under the last visible row, against rounding. */
const SLACK_PX = 2;
/**
 * Where the first screen may end inside "More from KOOMPI": under its whole
 * header row (with this much air), or at least this far into the card art;
 * never through the header or a sliver of art. The plates give up at most
 * PEEK_TRIM_MAX_PX to get there; otherwise the panel grows instead.
 */
const PEEK_AIR_PX = 4;
const PEEK_ART_MIN_PX = 32;
const PEEK_TRIM_MAX_PX = 24;

const px = (value: string) => parseFloat(value) || 0;
const isShown = (element: Element) => element.getClientRects().length > 0;

interface Plan {
  /** Plate height to use. */
  height: number;
}

/**
 * The devices panel's room: the scroll area's height less the page's top
 * padding, the surfaces above it and, under it, the page gap (when "More
 * from KOOMPI" follows, so the strip starts exactly at the fold) or the
 * page's bottom padding. The strip itself is left out: Home scrolls to it
 * (owner, 2026-12-11), so connect and devices keep the first screen.
 */
function roomFor(section: HTMLElement, page: HTMLElement, scroller: HTMLElement): number {
  const pageStyle = getComputedStyle(page);
  let others = 0;
  let below = false;
  let passed = false;
  for (const child of page.children) {
    if (child === section) {
      passed = true;
      continue;
    }
    if (!isShown(child)) continue;
    if (passed) {
      below = true;
      continue;
    }
    const style = getComputedStyle(child);
    others += (child as HTMLElement).offsetHeight + px(style.marginTop) + px(style.marginBottom) + px(pageStyle.rowGap);
  }
  const tail = below ? px(pageStyle.rowGap) : px(pageStyle.paddingBottom);
  return scroller.clientHeight - px(pageStyle.paddingTop) - tail - px(getComputedStyle(section).marginTop) - others;
}

/**
 * Plate height for the devices panel from its room:
 *
 * - everything fits with room to spare: plates grow, up to 4:3, so the rows
 *   use the space instead of leaving a band of nothing;
 * - the first row fits at the thumbnail's own 16:9: plates stay 16:9 and
 *   later rows scroll inside the panel;
 * - otherwise plates shrink so the first row's names, status and addresses
 *   still show at rest.
 *
 * Null when the panel shows no tiles (address book, no recent devices).
 */
function plan(section: HTMLElement, room: number): Plan | null {
  const tile = section.querySelector<HTMLElement>(".tile[data-live]");
  const plate = tile?.querySelector<HTMLElement>(".tile__plate");
  const grid = tile?.closest("ul");
  const region = grid?.closest<HTMLElement>(".home-devices__scroll");
  if (!tile || !plate || !grid || !region) return null;

  const regionStyle = getComputedStyle(region);
  const panelChrome = section.offsetHeight - region.offsetHeight;
  const regionChrome =
    region.offsetHeight - region.clientHeight + px(regionStyle.paddingTop) + px(regionStyle.paddingBottom);
  const tileChrome = tile.offsetHeight - plate.offsetHeight;
  const gridStyle = getComputedStyle(grid);
  const columns = gridStyle.gridTemplateColumns.split(" ").length;
  const rows = Math.ceil(grid.children.length / columns);

  const space = room - panelChrome - regionChrome - SLACK_PX;
  const natural = plate.offsetWidth * NATURAL_RATIO;
  const fitAll = (space - (rows - 1) * px(gridStyle.rowGap)) / rows - tileChrome;
  const fitFirst = space - tileChrome;
  const height =
    fitAll >= natural
      ? Math.min(fitAll, plate.offsetWidth * MAX_RATIO)
      : fitFirst >= natural
        ? natural
        : Math.max(PLATE_MIN_PX, fitFirst);
  return { height };
}

/**
 * Caps the devices panel at its room (as `--devices-room`; CSS also makes an
 * empty panel fill it) and fits the plates to it (as `--plate-h`). Plates
 * are fitted to the room the panel will have, not the one it has now, so
 * the order of the writes doesn't matter.
 *
 * When the panel's content stops short of its room (plates at 4:3, one
 * row), More from KOOMPI rises into the first screen. The fold may then
 * fall above the strip, just under its header row (title, See all, Hide: a
 * cue to scroll), or well into the card art; never through the header or a
 * sliver of art. Whichever moves less wins: the plates give up a few pixels
 * (at most 24) to lift the strip, or the panel grows (as `--devices-fill`)
 * to lower it, at most until the strip starts at the fold. Measured from
 * scratch each time (no fill, full room), so neither feeds back.
 */
function fit(section: HTMLElement, page: HTMLElement, scroller: HTMLElement) {
  section.style.removeProperty("--devices-fill");
  const room = Math.floor(roomFor(section, page, scroller));
  const roomValue = `${Math.max(0, room)}px`;
  if (section.style.getPropertyValue("--devices-room") !== roomValue) section.style.setProperty("--devices-room", roomValue);

  const result = plan(section, room);
  if (result) {
    const value = `${Math.floor(result.height)}px`;
    if (section.style.getPropertyValue("--plate-h") !== value) section.style.setProperty("--plate-h", value);
  }

  const strip = page.querySelector<HTMLElement>(":scope > .home-strip");
  const header = strip?.querySelector<HTMLElement>(".home-strip__header");
  if (!strip || !header || !isShown(strip)) return;
  const viewTop = scroller.getBoundingClientRect().top - scroller.scrollTop;
  const stripTop = strip.getBoundingClientRect().top - viewTop;
  const fold = scroller.clientHeight;
  if (stripTop >= fold) return;
  const headerEnd = header.getBoundingClientRect().bottom - viewTop + PEEK_AIR_PX;
  const art = strip.querySelector<HTMLElement>(".koompi-card__art");
  const artTop = art ? art.getBoundingClientRect().top - viewTop : headerEnd;

  // Moves of the strip that land the fold somewhere allowed: up (> 0, the
  // plates give way) or down (< 0, the panel grows).
  const moves = [
    stripTop - fold, // all of it below the fold
    fold < headerEnd ? headerEnd - fold : fold > artTop ? artTop - fold : 0, // just the header
    Math.max(0, artTop + PEEK_ART_MIN_PX - fold), // the header and some art
  ].filter((move) => move <= 0 || (result !== null && move <= PEEK_TRIM_MAX_PX));
  const move = moves.reduce((best, m) => (Math.abs(m) < Math.abs(best) || (Math.abs(m) === Math.abs(best) && m < best) ? m : best));
  if (move === 0) return;

  const natural = section.offsetHeight;
  if (move > 0) {
    const trimmed = Math.floor(natural - move);
    section.style.setProperty("--devices-room", `${trimmed}px`);
    const again = plan(section, trimmed);
    if (again) section.style.setProperty("--plate-h", `${Math.floor(again.height)}px`);
  } else {
    section.style.setProperty("--devices-fill", `${Math.ceil(natural - move)}px`);
  }
}

/**
 * Ref callback for the devices panel: keeps it capped at its room and its
 * plates fitted while the window, the halves above it (an offline note, the
 * language) or its own rows change. Returns its cleanup (React 19 ref
 * cleanup).
 */
export function trackPlateFit(section: HTMLElement | null): (() => void) | undefined {
  const page = section?.parentElement;
  const scroller = page?.parentElement;
  if (!section || !page || !scroller) return undefined;

  const run = () => fit(section, page, scroller);
  // Resizes are applied on the next frame: fitting inside the observer
  // would resize what it observes.
  let frame = 0;
  const schedule = () => {
    if (!frame) {
      frame = requestAnimationFrame(() => {
        frame = 0;
        run();
      });
    }
  };
  const resize = new ResizeObserver(schedule);
  const watch = () => {
    resize.disconnect();
    resize.observe(scroller);
    for (const child of page.children) resize.observe(child);
    const grid = section.querySelector(".tile[data-live]")?.closest("ul");
    if (grid) resize.observe(grid);
  };
  watch();
  // A tab switch, a row added or removed, or the strip coming and going
  // (it moves the panel's bottom spacing from the page padding to the gap).
  const mutation = new MutationObserver(() => {
    watch();
    run();
  });
  mutation.observe(page, { childList: true });
  mutation.observe(section, { childList: true, subtree: true });
  run();
  return () => {
    cancelAnimationFrame(frame);
    resize.disconnect();
    mutation.disconnect();
  };
}
