import { FLOWER, FRAME } from "./ornaments";

/*
 * Decorative Kbach Khmer backdrop for Home (and the address book / settings
 * shown over it): a diamond lattice over the whole area. Solid flowers (FRAME
 * turned 45°) sit in the middle of each cell, faint outline flowers (FLOWER)
 * on the cell corners, one flat colour on the flat window ground
 * (styles/kbach.css).
 *
 * Cheap to paint: two static layers whose CSS masks are a single lattice cell,
 * tiled by the renderer. No per-flower DOM nodes, no animation, no blur.
 * Colours, opacity and cell size are CSS variables, so the same markup serves
 * both themes and every window size.
 */

/** One lattice cell, in mask units (the cell is drawn at --kbach-pitch). */
const CELL = 100;
/** Solid and outline flower widths, as a fraction of the cell. */
const SOLID_WIDTH = 0.66 * CELL;
const OUTLINE_WIDTH = 0.94 * CELL;
/** About 1 px at the default window size; scales a little with the cell. */
const OUTLINE_STROKE = 1.1;

const SOLID_SCALE = SOLID_WIDTH / (FRAME.width * Math.SQRT2);
const OUTLINE_SCALE = OUTLINE_WIDTH / FLOWER.width;

/** Outline flowers on the cell corners (each shows a quarter; neighbours complete it). */
const CORNERS = [
  [0, 0],
  [CELL, 0],
  [0, CELL],
  [CELL, CELL],
] as const;

function svgUrl(body: string): string {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${CELL} ${CELL}">${body}</svg>`;
  return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
}

const paths = (list: string[]) => list.map((d) => `<path d="${d}"/>`).join("");

/** Mask for the solid flowers: one per cell, centred, turned 45°. */
const SOLID_MASK = svgUrl(
  `<g transform="translate(${CELL / 2} ${CELL / 2}) rotate(45) scale(${SOLID_SCALE}) translate(${-FRAME.cx} ${-FRAME.cy})">${paths(FRAME.paths)}</g>`,
);

/** Mask for the outline flowers: stroke only, on the four cell corners. */
const OUTLINE_MASK = svgUrl(
  `<defs><g id="f">${paths(FLOWER.paths)}</g></defs>` +
    `<g fill="none" stroke="#000" stroke-width="${OUTLINE_STROKE / OUTLINE_SCALE}">` +
    CORNERS.map(
      ([x, y]) =>
        `<use href="#f" transform="translate(${x} ${y}) scale(${OUTLINE_SCALE}) translate(${-FLOWER.cx} ${-FLOWER.cy})"/>`,
    ).join("") +
    `</g>`,
);

/**
 * Fills its positioned parent, behind the content (`-z-10`; the parent should
 * be `isolate`). Purely decorative: hidden from assistive tech, never takes
 * pointer events.
 */
export function KbachBackdrop() {
  return (
    <div aria-hidden="true" className="kbach-backdrop pointer-events-none absolute inset-0 -z-10 overflow-hidden">
      <div className="kbach-layer kbach-layer--outline" style={{ WebkitMaskImage: OUTLINE_MASK, maskImage: OUTLINE_MASK }} />
      <div className="kbach-layer kbach-layer--solid" style={{ WebkitMaskImage: SOLID_MASK, maskImage: SOLID_MASK }} />
    </div>
  );
}
