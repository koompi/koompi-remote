import { getLocale, getT } from "../i18n";
import { formatPeerId } from "./bridge/contract";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

// Dates and relative times follow the UI language (km-KH / en-US) through
// Intl, always with Latin digits like peer IDs and every other number in the
// app. Some Chromium builds (WebView2 included) ship without Khmer locale data:
// then the catalog's own `time` strings are used instead of English.
const relativeFormats = new Map<string, Intl.RelativeTimeFormat | null>();
const dateFormats = new Map<string, Intl.DateTimeFormat | null>();

function supported(locale: string) {
  try {
    return (
      Intl.RelativeTimeFormat.supportedLocalesOf(locale).length > 0 &&
      Intl.DateTimeFormat.supportedLocalesOf(locale).length > 0
    );
  } catch {
    return false;
  }
}

function relativeFormat(locale: string) {
  if (!relativeFormats.has(locale)) {
    relativeFormats.set(
      locale,
      supported(locale)
        ? new Intl.RelativeTimeFormat(`${locale}-u-nu-latn`, {
            numeric: "auto",
            // English abbreviates ("22 min. ago"); Khmer's forms are already short.
            style: locale.startsWith("en") ? "short" : "long",
          })
        : null,
    );
  }
  return relativeFormats.get(locale) ?? null;
}

function dateFormat(locale: string) {
  if (!dateFormats.has(locale)) {
    dateFormats.set(
      locale,
      supported(locale)
        ? new Intl.DateTimeFormat(`${locale}-u-nu-latn`, { day: "numeric", month: "short", year: "numeric" })
        : null,
    );
  }
  return dateFormats.get(locale) ?? null;
}

const timeFormats = new Map<string, Intl.DateTimeFormat>();

/** "yesterday" -> "Yesterday" (a no-op for Khmer). */
function capitalise(text: string, locale: string) {
  return text.charAt(0).toLocaleUpperCase(locale) + text.slice(1);
}

/**
 * "Just now", "5 min. ago", "Yesterday", "3 days ago", then a date — in the
 * active UI language, short enough for a tile's meta row. Callers re-render on language change because they use `useT()`.
 */
export function relativeTime(ms: number, now = Date.now()): string {
  const t = getT();
  const locale = getLocale();
  const diff = Math.max(0, now - ms);
  if (diff < MINUTE) return t.common.justNow;

  const minutes = Math.floor(diff / MINUTE);
  const hours = Math.floor(diff / HOUR);
  const days = Math.floor(diff / DAY);
  const format = relativeFormat(locale);
  if (days < 7) {
    if (format) {
      const [value, unit] = hours < 1 ? [minutes, "minute" as const] : days < 1 ? [hours, "hour" as const] : [days, "day" as const];
      return capitalise(format.format(-value, unit), locale);
    }
    if (hours < 1) return t.time.minutesAgo(minutes);
    if (days < 1) return t.time.hoursAgo(hours);
    return days === 1 ? t.time.yesterday : t.time.daysAgo(days);
  }

  const date = new Date(ms);
  return (
    dateFormat(locale)?.format(date) ?? t.time.date(date.getDate(), t.time.months[date.getMonth()], date.getFullYear())
  );
}

/** "3:05 PM" — CLDR uses the same h:mm AM/PM pattern for km and en. */
export function clockTime(ms: number): string {
  const locale = supported(getLocale()) ? getLocale() : "en-US";
  let format = timeFormats.get(locale);
  if (!format) {
    format = new Intl.DateTimeFormat(`${locale}-u-nu-latn`, { hour: "numeric", minute: "2-digit" });
    timeFormats.set(locale, format);
  }
  return format.format(ms);
}

export function formatRate(kbps: number): string {
  if (kbps >= 1000) return `${(kbps / 1000).toFixed(kbps >= 10_000 ? 0 : 1)} Mbps`;
  return `${Math.round(kbps)} kbps`;
}

const SIZE_UNITS = ["KB", "MB", "GB", "TB"];

/**
 * A file size for people: "512 B", "840 KB", "2.4 MB", "1.2 GB". Steps of 1024,
 * as Windows File Explorer counts them; Latin digits and Latin unit names in
 * every language (like fps and kbps). One decimal below 100 from MB up.
 */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 1024) return `${Math.max(0, Math.round(bytes || 0))} B`;
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < SIZE_UNITS.length - 1) {
    value /= 1024;
    unit++;
  }
  const digits = unit === 0 || value >= 100 ? 0 : 1;
  // 1023.6 KB would round to "1024 KB": show the next unit instead.
  if (Number(value.toFixed(digits)) >= 1024 && unit < SIZE_UNITS.length - 1) return `1 ${SIZE_UNITS[unit + 1]}`;
  return `${value.toFixed(digits).replace(/\.0$/, "")} ${SIZE_UNITS[unit]}`;
}

/**
 * A file name shortened in the middle, keeping its extension, for places that
 * can't truncate with CSS (toast titles): "Ministry of Educ…version).xlsx".
 */
export function shortFileName(name: string, max = 40): string {
  if (name.length <= max) return name;
  const dot = name.lastIndexOf(".");
  const ext = dot > 0 && name.length - dot <= 8 ? name.slice(dot) : "";
  const room = max - ext.length - 1;
  const head = Math.ceil(room * 0.65);
  const stem = name.slice(0, name.length - ext.length);
  return `${stem.slice(0, head).trimEnd()}…${stem.slice(stem.length - (room - head)).trimStart()}${ext}`;
}

/** Live-format a partially typed address as "123 456 789". */
export function formatAddressInput(value: string): string {
  const digits = value.replace(/\D/g, "").slice(0, 9);
  return digits.replace(/(\d{3})(?=\d)/g, "$1 ");
}

export function initials(name: string): string {
  const words = name.replace(/[^\p{L}\p{N}\s]/gu, " ").trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return "?";
  if (words.length === 1) return words[0].slice(0, 2).toUpperCase();
  return (words[0][0] + words[1][0]).toUpperCase();
}

/**
 * A peer address for display: "123 456 789" joined with no-break spaces, so
 * it never wraps mid-number inside prose, tabs or toasts. Use this for every
 * address shown to the user (inputs keep plain spaces).
 */
export function displayPeerId(id: string): string {
  return formatPeerId(id).replace(/ /g, "\u00a0");
}
