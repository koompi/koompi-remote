/**
 * The last error messages the UI showed, with when, for Report a Problem…
 * (docs/ARCHITECTURE.md §5.7). Memory only: never saved, gone when the app
 * quits, and sent only inside a report the person reads first. The text is
 * English where the UI has it (`en`), whatever language the UI shows, and
 * leaves out names of people, devices and files.
 */
import { en } from "../i18n/en";
import type { Strings } from "../i18n";
import type { ShownError } from "../lib/bridge";

/** About as many as a report's "Last errors" line holds. */
const MAX_SHOWN = 8;
/** The same message again within this long is the same burst: kept once. */
const SAME_BURST_MS = 10_000;

let shown: ShownError[] = [];

/**
 * Remember an error the UI shows. `text` is a phrase picked from the English
 * strings (so the record is English while the UI may be Khmer); `detail` is
 * the English message under it, if any (Rust's errors are English).
 */
export function rememberError(text: string | ((t: Strings) => string), detail?: string) {
  const title = (typeof text === "function" ? text(en) : text).replace(/\s+/g, " ").trim();
  const more = detail?.replace(/\s+/g, " ").trim();
  const line = more && more !== title ? `${title}: ${more}` : title;
  if (!line) return;
  const now = Date.now();
  const last = shown[shown.length - 1];
  if (last && last.text === line && now - last.atMs < SAME_BURST_MS) return;
  shown = [...shown, { atMs: now, text: line }].slice(-MAX_SHOWN);
}

/** The remembered errors, oldest first. */
export function shownErrors(): ShownError[] {
  return shown.map((error) => ({ ...error }));
}
