/*
 * Kbach Khmer ornaments by Suon May Sophanith (see assets/kbach/ATTRIBUTION.md).
 *
 * The SVG files stay unmodified: we only read their path data and apply
 * colour, stroke and placement at render time (KbachBackdrop). Every file is a
 * plain list of <path d="…"> in a 0 0 1080 1080 viewBox, with no fills, no
 * transforms and no scripts.
 */
import flowerSvg from "../../assets/kbach/kbach-khmer-03.svg?raw";
import frameSvg from "../../assets/kbach/kbach-khmer-12.svg?raw";

function pathData(svg: string): string[] {
  return [...svg.matchAll(/\sd="([^"]+)"/g)].map((match) => match[1]);
}

/** Geometry of one ornament in its 1080-unit viewBox (measured from the artwork). */
export interface Ornament {
  paths: string[];
  /** Centre of the drawn shape (not of the viewBox). */
  cx: number;
  cy: number;
  /** Drawn width. */
  width: number;
}

/** 03: diamond flower with a round centre. Drawn as the faint outline tile. */
export const FLOWER: Ornament = { paths: pathData(flowerSvg), cx: 540, cy: 581, width: 640 };

/** 12: four petals framing a circle. Turned 45° it is the solid lattice tile. */
export const FRAME: Ornament = { paths: pathData(frameSvg), cx: 550, cy: 587, width: 555 };
