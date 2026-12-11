import { openUrl } from "@tauri-apps/plugin-opener";
import cloudArt from "../assets/koompi-apps/cloud.webp";
import labArt from "../assets/koompi-apps/lab.webp";
import osArt from "../assets/koompi-apps/os.webp";
import builtIn from "../data/koompi-apps.json";
import type { Language } from "./bridge/contract";
import { isTauri } from "./bridge";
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
const HIDDEN_KEY = "kr.koompiApps.hidden";
const REFRESH_MS = 24 * 60 * 60 * 1000;
const TIMEOUT_MS = 5000;
const MAX_BYTES = 64 * 1024;

// ---------------------------------------------------------------- validation

const MAX_APPS = 12;
const MIN_CONTRAST = 4.5;
const TAGLINE_MAX = 90;
const ID_RE = /^[a-z0-9-]{1,32}$/;
const NAME_RE = /^KOOMPI [A-Za-z0-9 ]{1,32}$/;
const HEX_RE = /^#[0-9A-Fa-f]{6}$/;
const DATE_RE = /^\d{4}-\d{2}-\d{2}$/;
const URL_RE = /^https:\/\/([a-z0-9-]+\.)*koompi\.com(\/[^\s]*)?$/;
/** Control characters and bidi overrides have no place in a one-line tagline. */
function hasUnsafeText(value: string) {
  for (const char of value) {
    const code = char.codePointAt(0) ?? 0;
    if (code < 0x20 || (code >= 0x7f && code <= 0x9f)) return true;
    if ((code >= 0x202a && code <= 0x202e) || (code >= 0x2066 && code <= 0x2069)) return true;
  }
  return false;
}
const TOP_KEYS = new Set(["schemaVersion", "updated", "apps"]);
const APP_KEYS = new Set(["id", "name", "accent", "star", "tagline", "url", "status"]);
const LANGUAGES: Language[] = ["km", "en"];

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const onlyKeys = (value: Record<string, unknown>, allowed: Set<string>) =>
  Object.keys(value).every((key) => allowed.has(key));

/** https on koompi.com or one of its subdomains, nothing else (no port, no credentials). */
export function isKoompiUrl(value: unknown): value is string {
  if (typeof value !== "string" || value.length > 2048 || !URL_RE.test(value)) return false;
  try {
    const url = new URL(value);
    return (
      url.protocol === "https:" &&
      url.username === "" &&
      url.password === "" &&
      url.port === "" &&
      (url.hostname === "koompi.com" || url.hostname.endsWith(".koompi.com"))
    );
  } catch {
    return false;
  }
}

function luminance(hex: string) {
  const n = Number.parseInt(hex.slice(1), 16);
  const [r, g, b] = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((v) => {
    const c = v / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string) {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

function validTagline(value: unknown): value is string {
  if (typeof value !== "string" || hasUnsafeText(value) || value.trim() === "") return false;
  const length = [...value].length;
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

interface Cache {
  /** Last download attempt, successful or not (at most one a day). */
  checkedAt: number;
  /** Last list that validated, as downloaded (re-validated on read). */
  list: unknown;
}

function readCache(): Cache | null {
  try {
    const raw = localStorage.getItem(CACHE_KEY);
    if (!raw) return null;
    const value: unknown = JSON.parse(raw);
    if (!isRecord(value) || typeof value.checkedAt !== "number") return null;
    return { checkedAt: value.checkedAt, list: value.list ?? null };
  } catch {
    return null;
  }
}

function writeCache(cache: Cache) {
  try {
    localStorage.setItem(CACHE_KEY, JSON.stringify(cache));
  } catch {
    // Storage full or blocked: the next launch simply checks again.
  }
}

function readHidden() {
  try {
    return localStorage.getItem(HIDDEN_KEY) === "1";
  } catch {
    return false;
  }
}

const builtInApps = parseKoompiApps(builtIn) ?? [];

const koompiAppsStore = createStore({
  apps: parseKoompiApps(readCache()?.list) ?? builtInApps,
  hidden: readHidden(),
});

/** Shown on Home (Settings › General turns it back on after "Hide"). */
// Dev server only (`pnpm dev`): `?koompiApps=overflow` swaps in a fixture of
// six products, three of them placeholders, to exercise the carousel. The
// branch, and with it the fixture, is dropped from production builds.
if (import.meta.env.DEV && new URLSearchParams(location.search).get("koompiApps") === "overflow") {
  void import("./koompiApps.fixture.dev.json").then(({ default: fixture }) => {
    const apps = parseKoompiApps(fixture);
    if (apps) koompiAppsStore.set({ apps });
  });
}

export function useKoompiAppsShown(): boolean {
  return !useStore(koompiAppsStore, (s) => s.hidden);
}

export function setKoompiAppsShown(shown: boolean) {
  try {
    if (shown) localStorage.removeItem(HIDDEN_KEY);
    else localStorage.setItem(HIDDEN_KEY, "1");
  } catch {
    // Not persisted; still applies for this run.
  }
  koompiAppsStore.set({ hidden: !shown });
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

/** The configured list URL, if it is one we may ask; otherwise nothing is requested. */
function listUrl(): string | null {
  const url = import.meta.env.VITE_KOOMPI_APPS_URL?.trim();
  return url && isKoompiUrl(url) ? url : null;
}

async function readCapped(response: Response): Promise<string | null> {
  const declared = Number(response.headers.get("content-length"));
  if (declared > MAX_BYTES || !response.body) return null;
  const reader = response.body.getReader();
  const chunks: Uint8Array[] = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.byteLength;
    if (size > MAX_BYTES) {
      void reader.cancel();
      return null;
    }
    chunks.push(value);
  }
  const bytes = new Uint8Array(size);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
}

let started = false;

/**
 * Checks for a fresh list once per launch and at most once a day, in the
 * background. A plain GET with no cookies, referrer or identifiers; given up
 * after 5 s; no retries. The list on screen changes only if the download
 * validates.
 */
export function refreshKoompiApps() {
  if (started) return;
  started = true;
  const url = listUrl();
  if (!url) return;
  const cache = readCache();
  const now = Date.now();
  if (cache && Math.abs(now - cache.checkedAt) < REFRESH_MS) return;

  const controller = new AbortController();
  const timer = window.setTimeout(() => controller.abort(), TIMEOUT_MS);
  void (async () => {
    let list: unknown = cache?.list ?? null;
    try {
      const response = await fetch(url, {
        method: "GET",
        credentials: "omit",
        referrerPolicy: "no-referrer",
        redirect: "error",
        headers: { Accept: "application/json" },
        signal: controller.signal,
      });
      const text = response.ok ? await readCapped(response) : null;
      const json: unknown = text === null ? null : JSON.parse(text);
      const apps = parseKoompiApps(json);
      if (apps) {
        list = json;
        koompiAppsStore.set({ apps });
      }
    } catch {
      // Offline, blocked, too slow or not JSON: keep what is on screen.
    } finally {
      window.clearTimeout(timer);
      writeCache({ checkedAt: now, list });
    }
  })();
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
