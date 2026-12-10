/** Shortest a thumbnail plate gets; below this the panel scrolls instead. */
const PLATE_MIN_PX = 32;
/** A screen thumbnail's own shape, and the tallest a plate may grow (4:3). */
const NATURAL_RATIO = 9 / 16;
const MAX_RATIO = 3 / 4;
/** Room kept free under the last visible row, against rounding. */
const SLACK_PX = 2;
/**
 * "More from KOOMPI" only takes room the tiles can spare: its full form while
 * plates stay near 16:9, its one-line form while plates keep a usable height;
 * otherwise it hides. The first row of tiles always wins.
 */
const STRIP_FULL_MIN_RATIO = 0.85;
const STRIP_COMPACT_MIN_PX = 44;
const STRIP_MODES = ["full", "compact", "hidden"] as const;
type StripMode = (typeof STRIP_MODES)[number];

const px = (value: string) => parseFloat(value) || 0;
const isShown = (element: Element) => element.getClientRects().length > 0;

interface Plan {
  /** Plate height to use. */
  height: number;
  /** Plate height of a 16:9 thumbnail at the current width. */
  natural: number;
  /** The first row is whole at `height`. */
  firstRowWhole: boolean;
}

/**
 * Plate height for the devices panel from the room it actually has above
 * the dock band, with whatever sits above and below it now:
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
function plan(section: HTMLElement, page: HTMLElement, scroller: HTMLElement): Plan | null {
  const tile = section.querySelector<HTMLElement>(".tile[data-live]");
  const plate = tile?.querySelector<HTMLElement>(".tile__plate");
  const grid = tile?.closest("ul");
  const region = grid?.closest<HTMLElement>(".home-devices__scroll");
  if (!tile || !plate || !grid || !region) return null;

  const pageStyle = getComputedStyle(page);
  let others = 0;
  for (const child of page.children) {
    if (child === section || !isShown(child)) continue;
    const style = getComputedStyle(child);
    others += (child as HTMLElement).offsetHeight + px(style.marginTop) + px(style.marginBottom) + px(pageStyle.rowGap);
  }
  const room =
    scroller.clientHeight -
    px(pageStyle.paddingTop) -
    px(pageStyle.paddingBottom) -
    px(getComputedStyle(section).marginTop) -
    others;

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
  return { height, natural, firstRowWhole: fitFirst >= PLATE_MIN_PX };
}

/**
 * The page needs more height than the scroller has. Summed from its
 * children rather than read from scrollHeight, which leaves out the page's
 * bottom padding once its children overflow it.
 */
function pageOverflows(page: HTMLElement, scroller: HTMLElement) {
  const style = getComputedStyle(page);
  let total = px(style.paddingTop) + px(style.paddingBottom);
  let shown = 0;
  for (const child of page.children) {
    if (!isShown(child)) continue;
    const childStyle = getComputedStyle(child);
    total += (child as HTMLElement).offsetHeight + px(childStyle.marginTop) + px(childStyle.marginBottom);
    shown++;
  }
  total += Math.max(0, shown - 1) * px(style.rowGap);
  return total > scroller.clientHeight + 1;
}

function stripAccepts(mode: StripMode, result: Plan) {
  if (mode === "hidden") return true;
  if (!result.firstRowWhole) return false;
  return mode === "full"
    ? result.height >= result.natural * STRIP_FULL_MIN_RATIO
    : result.height >= STRIP_COMPACT_MIN_PX;
}

/** Fits the plates (as `--plate-h` on the panel) and picks the strip's form. */
function fit(section: HTMLElement, page: HTMLElement, scroller: HTMLElement) {
  const strip = page.querySelector<HTMLElement>(":scope > .home-strip");
  let result: Plan | null = null;

  if (strip) {
    // Try each form, largest first; each try is measured as laid out.
    for (const mode of STRIP_MODES) {
      strip.dataset.mode = mode;
      result = plan(section, page, scroller);
      if (!result) break;
      if (stripAccepts(mode, result)) {
        strip.dataset.fitMode = mode;
        break;
      }
    }
    if (!result) {
      // No tiles to protect (address book, no recent devices): keep the form
      // the tiles last allowed, so a tab switch doesn't reshape the strip
      // (the full form if they never had a say), and step down only while
      // the page would have to scroll.
      const start = STRIP_MODES.indexOf((strip.dataset.fitMode as StripMode | undefined) ?? "full");
      for (const mode of STRIP_MODES.slice(start)) {
        strip.dataset.mode = mode;
        if (!pageOverflows(page, scroller)) break;
      }
      return;
    }
  } else {
    result = plan(section, page, scroller);
    if (!result) return;
  }

  const value = `${Math.floor(result.height)}px`;
  if (section.style.getPropertyValue("--plate-h") !== value) section.style.setProperty("--plate-h", value);
}

/**
 * Ref callback for the devices panel: keeps its plates fitted, and the
 * strip under it in the right form, while the window, the halves above it
 * (an offline note, the language) or its own rows change. Returns its
 * cleanup (React 19 ref cleanup).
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
  // A tab switch, a row added or removed, or the strip coming and going.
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
