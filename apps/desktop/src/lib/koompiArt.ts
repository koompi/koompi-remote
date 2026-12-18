import cloudArt from "../assets/koompi-apps/cloud.webp";
import labArt from "../assets/koompi-apps/lab.webp";
import osArt from "../assets/koompi-apps/os.webp";

/**
 * KOOMPI Remote's own card art: 16:9 editorial illustrations bundled with
 * the app (960×540 WebP, assets/koompi-apps/), keyed by product id. Never
 * downloaded. More from KOOMPI on Home always shows it (lib/koompiApps.ts);
 * the products page shows it for these products when the list can't say
 * which picture they have, or theirs can't be loaded (lib/koompiProducts.ts).
 */
const ART: Record<string, string> = { lab: labArt, cloud: cloudArt, os: osArt };

export function koompiArt(id: string): string | undefined {
  return Object.hasOwn(ART, id) ? ART[id] : undefined;
}
