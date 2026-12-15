import { openUrl } from "@tauri-apps/plugin-opener";
import cloudArt from "../assets/koompi-apps/cloud.webp";
import labArt from "../assets/koompi-apps/lab.webp";
import osArt from "../assets/koompi-apps/os.webp";
import builtIn from "../data/koompi-apps.json";
import type { Language } from "./bridge/contract";
import { isTauri } from "./bridge";
import {
  contrast,
  DATE_RE,
  HEX_RE,
  hasUnsafeText,
  ID_RE,
  isKoompiUrl,
  isRecord,
  LANGUAGES,
  listUrl,
  MIN_CONTRAST,
  NAME_RE,
  onlyKeys,
  readListCache,
  refreshList,
  textLength,
} from "./koompiLists";
import { createStore, useStore } from "./store";

/**
 * "More from KOOMPI": the KOOMPI software family, from a JSON list that every
 * KOOMPI app shares (docs/koompi-apps.schema.json). The built-in copy shows
 * at once; if VITE_KOOMPI_APPS_URL is set, a fresh copy is downloaded at
 * most once a day and replaces it only when it validates. Everything that
 * comes from the network is untrusted: it is checked field by field, text is
 * rendered as text, and there are no remote images (each app is drawn as the
 * KOOMPI star on its accent colour), except the card art below, which ships
 * inside the app.
 */

export interface KoompiApp {
  id: string;
  name: string;
  /** #RRGGBB tile colour. */
  accent: string;
  /** #RRGGBB star colour, at least 4.5:1 on `accent`. */
  star: string;
  /** At least one language; the other falls back to it. */
  tagline: Partial<Record<Language, string>>;
  url: string;
  status: "available" | "planned";
}

/** This app's own entry, hidden from its own list. */
const OWN_ID = "remote";
const CACHE_KEY = "kr.koompiApps.v1";

// ---------------------------------------------------------------- validation
// Shared rules (ids, names, colours, contrast, links, unsafe text) are in koompiLists.ts.

const MAX_APPS = 12;
const TAGLINE_MAX = 90;
const TOP_KEYS = new Set(["schemaVersion", "updated", "apps"]);
const APP_KEYS = new Set(["id", "name", "accent", "star", "tagline", "url", "status"]);

function validTagline(value: unknown): value is string {
  if (typeof value !== "string" || hasUnsafeText(value) || value.trim() === "") return false;
  const length = textLength(value);
  return length >= 1 && length <= TAGLINE_MAX;
}

/** One entry, or null to drop it. Missing `star` / `status` take the schema defaults. */
function parseApp(value: unknown): KoompiApp | null {
  if (!isRecord(value) || !onlyKeys(value, APP_KEYS)) return null;
  const { id, name, accent, url, tagline } = value;
  const star = "star" in value ? value.star : "#FFFFFF";
  const status = "status" in value ? value.status : "available";
  if (typeof id !== "string" || !ID_RE.test(id)) return null;
  if (typeof name !== "string" || !NAME_RE.test(name)) return null;
  if (typeof accent !== "string" || !HEX_RE.test(accent)) return null;
  if (typeof star !== "string" || !HEX_RE.test(star)) return null;
  if (contrast(star, accent) < MIN_CONTRAST) return null;
  if (!isKoompiUrl(url)) return null;
  if (status !== "available" && status !== "planned") return null;
  if (!isRecord(tagline) || !onlyKeys(tagline, new Set(LANGUAGES))) return null;
  const lines: Partial<Record<Language, string>> = {};
  for (const language of LANGUAGES) {
    const line = tagline[language];
    if (line === undefined) continue;
    if (!validTagline(line)) return null;
    lines[language] = line.trim();
  }
  if (Object.keys(lines).length === 0) return null;
  return { id, name, accent: accent.toUpperCase(), star: star.toUpperCase(), tagline: lines, url, status };
}

/**
 * A whole document, or null if it fails as a document (wrong version, unknown
 * keys, no list, more than 12 entries) or no entry survives. Bad entries are
 * dropped one at a time; a repeated id keeps its first entry.
 */
export function parseKoompiApps(value: unknown): KoompiApp[] | null {
  if (!isRecord(value) || !onlyKeys(value, TOP_KEYS) || value.schemaVersion !== 1) return null;
  if (value.updated !== undefined && (typeof value.updated !== "string" || !DATE_RE.test(value.updated))) return null;
  if (!Array.isArray(value.apps) || value.apps.length === 0 || value.apps.length > MAX_APPS) return null;
  const apps: KoompiApp[] = [];
  for (const entry of value.apps) {
    const app = parseApp(entry);
    if (app && !apps.some((a) => a.id === app.id)) apps.push(app);
  }
  return apps.length > 0 ? apps : null;
}

// ---------------------------------------------------------------- state

// Until 0.1.6 the strip could be hidden. It can't any more (owner, 2026-12-12:
// KOOMPI promotes its products there), so an old choice is cleared.
try {
  localStorage.removeItem("kr.koompiApps.hidden");
} catch {
  // Nothing kept to clear.
}

const builtInApps = parseKoompiApps(builtIn) ?? [];

const koompiAppsStore = createStore({
  apps: parseKoompiApps(readListCache(CACHE_KEY)?.list) ?? builtInApps,
});

// Dev server only (`pnpm dev`): `?koompiApps=overflow` swaps in a fixture of
// six products, three of them placeholders, to exercise the carousel. The
// branch, and with it the fixture, is dropped from production builds.
if (import.meta.env.DEV && new URLSearchParams(location.search).get("koompiApps") === "overflow") {
  void import("./koompiApps.fixture.dev.json").then(({ default: fixture }) => {
    const apps = parseKoompiApps(fixture);
    if (apps) koompiAppsStore.set({ apps });
  });
}

export interface ShownKoompiApp extends Omit<KoompiApp, "tagline"> {
  tagline: string;
  /** The tagline's own language: `language`, or the other one as a fallback. */
  taglineLang: Language;
  /** Bundled card art, if this app has one (koompiArt). */
  art: string | undefined;
}

/**
 * Card art: 16:9 editorial illustrations bundled with the app (960×540
 * WebP, assets/koompi-apps/), keyed by id. Never downloaded: an entry the
 * online list adds without art here gets its product tile instead.
 */
const ART: Record<string, string> = { lab: labArt, cloud: cloudArt, os: osArt };

export function koompiArt(id: string): string | undefined {
  return Object.hasOwn(ART, id) ? ART[id] : undefined;
}

/** The family minus this app, with each tagline in `language` (or the other one). */
export function shownApps(apps: KoompiApp[], language: Language): ShownKoompiApp[] {
  const other: Language = language === "km" ? "en" : "km";
  return apps
    .filter((app) => app.id !== OWN_ID)
    .map((app) => {
      const taglineLang = app.tagline[language] !== undefined ? language : other;
      return { ...app, tagline: app.tagline[taglineLang] ?? "", taglineLang, art: koompiArt(app.id) };
    });
}

export function useKoompiApps(): KoompiApp[] {
  return useStore(koompiAppsStore, (s) => s.apps);
}

// ---------------------------------------------------------------- download

/**
 * Checks for a fresh list once per launch and at most once a day, in the
 * background (koompiLists.ts: a plain GET with no cookies, referrer or
 * identifiers; given up after 5 s; no retries). The list on screen changes
 * only if the download validates.
 */
export function refreshKoompiApps() {
  refreshList(CACHE_KEY, listUrl(import.meta.env.VITE_KOOMPI_APPS_URL), (json) => {
    const apps = parseKoompiApps(json);
    if (apps) koompiAppsStore.set({ apps });
    return apps !== null;
  });
}

/** Opens a product page in the user's browser, after checking the address again. */
export async function openKoompiApp(url: string) {
  if (!isKoompiUrl(url)) return;
  if (isTauri()) {
    try {
      await openUrl(url);
    } catch (error) {
      console.warn("open url failed", error);
    }
  } else {
    window.open(url, "_blank", "noopener,noreferrer");
  }
}
