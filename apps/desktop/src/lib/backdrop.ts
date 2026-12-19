import { useSyncExternalStore } from "react";

import angkorWat from "../assets/cambodia/angkor-wat.webp";
import banteaySrei from "../assets/cambodia/banteay-srei.webp";
import bayon from "../assets/cambodia/bayon.webp";
import royalPalace from "../assets/cambodia/royal-palace.webp";
import sugarPalms from "../assets/cambodia/sugar-palms.webp";
import taProhm from "../assets/cambodia/ta-prohm.webp";
import angkorWatThumb from "../assets/cambodia/thumbs/angkor-wat.webp";
import banteaySreiThumb from "../assets/cambodia/thumbs/banteay-srei.webp";
import bayonThumb from "../assets/cambodia/thumbs/bayon.webp";
import royalPalaceThumb from "../assets/cambodia/thumbs/royal-palace.webp";
import sugarPalmsThumb from "../assets/cambodia/thumbs/sugar-palms.webp";
import taProhmThumb from "../assets/cambodia/thumbs/ta-prohm.webp";
import tonleSapThumb from "../assets/cambodia/thumbs/tonle-sap.webp";
import tonleSap from "../assets/cambodia/tonle-sap.webp";

/**
 * Photos of Cambodia behind the window, washed out (owner, 2026-12-19: Remote takes its look
 * from OneLab Control). The same seven photos as OneLab Control, from Pexels, free under the
 * Pexels licence (sources in assets/cambodia/README.md), cropped to 16:10 at 1920 × 1200 and
 * bundled, so they show offline too. Small copies (384 × 240) for the picker in Settings.
 * Always shown inside the app, under its wash and its panels: never offered on their own to
 * save or set as a wallpaper (the licence forbids that). A session's Night stage covers it, so
 * it never sits behind a remote screen (components/CambodiaBackdrop.tsx).
 */
const PHOTOS = {
  angkorWat,
  bayon,
  taProhm,
  banteaySrei,
  royalPalace,
  tonleSap,
  sugarPalms,
} as const;
export type PhotoId = keyof typeof PHOTOS;
export const PHOTOS_BY_ID = PHOTOS;
export const PHOTO_IDS = Object.keys(PHOTOS) as PhotoId[];
export const THUMBS: Record<PhotoId, string> = {
  angkorWat: angkorWatThumb,
  bayon: bayonThumb,
  taProhm: taProhmThumb,
  banteaySrei: banteaySreiThumb,
  royalPalace: royalPalaceThumb,
  tonleSap: tonleSapThumb,
  sugarPalms: sugarPalmsThumb,
};

/**
 * Each photo's colour, as in OneLab Control: the hue the wash and the glass take on, and how
 * much of it. Only those layers: buttons, selection and status colours stay Remote's orange,
 * red, green and amber (theme.css).
 */
export const TINTS: Record<PhotoId, { hue: number; chroma: number }> = {
  angkorWat: { hue: 12, chroma: 0.022 }, // the pink sunset sky
  banteaySrei: { hue: 42, chroma: 0.03 }, // pink sandstone
  bayon: { hue: 250, chroma: 0.02 }, // the evening sky
  royalPalace: { hue: 80, chroma: 0.03 }, // the gold roofs
  taProhm: { hue: 125, chroma: 0.022 }, // moss and leaves
  tonleSap: { hue: 235, chroma: 0.025 }, // the lake and sky
  sugarPalms: { hue: 110, chroma: 0.03 }, // the ripening rice
};

/** What Settings › General › Background holds: a photo, a new one each launch, or none. */
export type Backdrop = PhotoId | "shuffle" | "none";
export const BACKDROPS: readonly Backdrop[] = ["shuffle", ...PHOTO_IDS, "none"];

/** Per computer, like the window's place: kept in the webview's storage, not in settings.json. */
const CHOICE = "kr.backdrop";
const LAST = "kr.backdrop.last";

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null; // Storage off: the defaults.
  }
}

function write(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Not kept; it still applies until the app closes.
  }
}

const listeners = new Set<() => void>();
let choice: Backdrop = toBackdrop(read(CHOICE));

/** Anything unknown (missing, or a photo a later version added): a new photo each launch. */
function toBackdrop(value: string | null): Backdrop {
  return (BACKDROPS as readonly string[]).includes(value ?? "") ? (value as Backdrop) : "shuffle";
}

export function setBackdrop(next: Backdrop) {
  choice = next;
  write(CHOICE, next);
  for (const listener of listeners) listener();
}

/** The choice in Settings, the same in every component that reads it. */
export function useBackdrop(): Backdrop {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => choice,
  );
}

/** A different photo from last time, so each launch shows something new. */
let chosen: PhotoId | undefined;
export function launchPhoto(): PhotoId {
  if (chosen) return chosen;
  const last = read(LAST);
  const choices = PHOTO_IDS.filter((id) => id !== last);
  chosen = choices[Math.floor(Math.random() * choices.length)] ?? PHOTO_IDS[0]!;
  write(LAST, chosen);
  return chosen;
}
