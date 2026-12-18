import type { Language } from "./bridge/contract";

/**
 * What KOOMPI's online lists share: More from KOOMPI on Home
 * (lib/koompiApps.ts, docs/koompi-apps.schema.json) and the KOOMPI products
 * page (lib/koompiProducts.ts, docs/koompi-products.schema.json). Both are
 * kept on KOOMPI's admin (the onelab repository, docs/products-list.md) and
 * built into the app; each list module checks its own entries field by field
 * with the rules below.
 *
 * Everything that comes from the network is untrusted. The download is a
 * plain GET to an https address on koompi.com (VITE_*_URL, checked with
 * isKoompiUrl), with no cookies, referrer or identifiers, no redirects, a 5 s
 * limit and a 64 KB cap, at most once a day per list. The last copy that
 * validated is kept in localStorage and validated again when it is read.
 */

const REFRESH_MS = 24 * 60 * 60 * 1000;
const TIMEOUT_MS = 5000;
const MAX_BYTES = 64 * 1024;

// ---------------------------------------------------------------- validation

export const MIN_CONTRAST = 4.5;
export const ID_RE = /^[a-z0-9-]{1,32}$/;
/** KOOMPI or OneLab (the school lab family: OneLab Control, owner 2026-12-12) and a plain word. */
export const NAME_RE = /^(KOOMPI|OneLab) [A-Za-z0-9 ]{1,32}$/;
export const HEX_RE = /^#[0-9A-Fa-f]{6}$/;
export const DATE_RE = /^\d{4}-\d{2}-\d{2}$/;
const URL_RE = /^https:\/\/([a-z0-9-]+\.)*koompi\.com(\/[^\s]*)?$/;
export const LANGUAGES: Language[] = ["km", "en"];

/** Control characters and bidi overrides have no place in a line of list text. */
export function hasUnsafeText(value: string) {
  for (const char of value) {
    const code = char.codePointAt(0) ?? 0;
    if (code < 0x20 || (code >= 0x7f && code <= 0x9f)) return true;
    if ((code >= 0x202a && code <= 0x202e) || (code >= 0x2066 && code <= 0x2069)) return true;
  }
  return false;
}

/** Length in characters (code points), as JSON Schema counts it. */
export const textLength = (value: string) => [...value].length;

export const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

export const onlyKeys = (value: Record<string, unknown>, allowed: Set<string>) =>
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

/** WCAG contrast ratio of two #RRGGBB colours. */
export function contrast(a: string, b: string) {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

// ---------------------------------------------------------------- cache

interface Cache {
  /** Last download attempt, successful or not (at most one a day). */
  checkedAt: number;
  /** Last list that validated, as downloaded (re-validated on read). */
  list: unknown;
}

/** The cached download under `key`, if any. */
export function readListCache(key: string): Cache | null {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return null;
    const value: unknown = JSON.parse(raw);
    if (!isRecord(value) || typeof value.checkedAt !== "number") return null;
    return { checkedAt: value.checkedAt, list: value.list ?? null };
  } catch {
    return null;
  }
}

function writeListCache(key: string, cache: Cache) {
  try {
    localStorage.setItem(key, JSON.stringify(cache));
  } catch {
    // Storage full or blocked: the next launch simply checks again.
  }
}

// ---------------------------------------------------------------- download

/** A configured list URL (VITE_*_URL), if it is one we may ask; otherwise nothing is requested. */
export function listUrl(value: string | undefined): string | null {
  const url = value?.trim();
  return url && isKoompiUrl(url) ? url : null;
}

/** The body, if it is at most `max` bytes (declared or read); null if bigger. */
export async function readBytes(response: Response, max: number): Promise<Uint8Array<ArrayBuffer> | null> {
  const declared = Number(response.headers.get("content-length"));
  if (declared > max || !response.body) return null;
  const reader = response.body.getReader();
  const chunks: Uint8Array[] = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.byteLength;
    if (size > max) {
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
  return bytes;
}

async function readCapped(response: Response): Promise<string | null> {
  const bytes = await readBytes(response, MAX_BYTES);
  return bytes && new TextDecoder("utf-8", { fatal: true }).decode(bytes);
}

/** Lists already checked in this run (by cache key). */
const started = new Set<string>();

/**
 * Checks `url` for a fresh copy of the list cached under `cacheKey`, once per
 * launch and at most once a day, in the background. A plain GET with no
 * cookies, referrer or identifiers; given up after 5 s; no retries. `accept`
 * validates the parsed JSON and shows it, returning false if it doesn't
 * validate; only a list it accepts is cached. Offline, blocked, too slow,
 * too big or not JSON: what is on screen stays.
 */
export function refreshList(cacheKey: string, url: string | null, accept: (json: unknown) => boolean) {
  if (started.has(cacheKey)) return;
  started.add(cacheKey);
  if (!url) return;
  const cache = readListCache(cacheKey);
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
      if (accept(json)) list = json;
    } catch {
      // Offline, blocked, too slow or not JSON: keep what is on screen.
    } finally {
      window.clearTimeout(timer);
      writeListCache(cacheKey, { checkedAt: now, list });
    }
  })();
}
