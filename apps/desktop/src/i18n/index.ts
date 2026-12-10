import { useSyncExternalStore } from "react";
import { DEFAULT_LANGUAGE, type Language, type SessionInfo } from "../lib/bridge/contract";
import { en, type Strings } from "./en";
import { km } from "./km";

export type { Language, Strings };

const CATALOGS: Record<Language, Strings> = { km, en };

/** Each language's name in its own script (the language picker shows both). */
export const LANGUAGE_NAMES: Record<Language, string> = { km: "ខ្មែរ", en: "English" };

/** Locale for Intl dates and relative times. Numbers in them stay Latin digits. */
const LOCALES: Record<Language, string> = { km: "km-KH", en: "en-US" };

/** Anything that isn't a known language (missing, older settings file) is Khmer. */
export function toLanguage(value: unknown): Language {
  return value === "km" || value === "en" ? value : DEFAULT_LANGUAGE;
}

// ---------------------------------------------------------------- active language

let current: Language = DEFAULT_LANGUAGE;
const listeners = new Set<() => void>();

function applyDocumentLanguage(language: Language) {
  if (typeof document !== "undefined") document.documentElement.lang = language;
}
applyDocumentLanguage(current);

/** Switch the UI language; every component using `useT()` re-renders. */
export function setLanguage(value: unknown) {
  const language = toLanguage(value);
  if (language === current) return;
  current = language;
  applyDocumentLanguage(language);
  for (const listener of listeners) listener();
}

export function getLanguage(): Language {
  return current;
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/**
 * Strings for non-React code (actions, toasts), read at call time. Components
 * must use `useT()` instead so they re-render when the language changes.
 */
export function getT(): Strings {
  return CATALOGS[current];
}

export function getLocale(language: Language = current): string {
  return LOCALES[language];
}

/** The active language; re-renders the caller when it changes. */
export function useLanguage(): Language {
  return useSyncExternalStore(subscribe, getLanguage, getLanguage);
}

/** The active strings; re-renders the caller when the language changes. */
export function useT(): Strings {
  return CATALOGS[useLanguage()];
}

// ---------------------------------------------------------------- session reasons

/**
 * The user-facing text for a session's reasonCode. Never shows `reason`
 * (English diagnostics) as the message; see `reasonDetail` for that.
 */
export function reasonText(
  t: Strings,
  info: Pick<SessionInfo, "reasonCode" | "attemptsLeft">,
  fallback: string = t.reasons.other,
): string {
  const code = info.reasonCode;
  if (code === null) return fallback;
  if (code === "wrong_password" && info.attemptsLeft !== null) return t.wrongPasswordLeft(info.attemptsLeft);
  return t.reasons[code] ?? t.reasons.other;
}

/** The English diagnostic text, worth showing (secondary) only for an unspecific code. */
export function reasonDetail(info: Pick<SessionInfo, "reason" | "reasonCode">): string | null {
  if (!info.reason) return null;
  return info.reasonCode === null || info.reasonCode === "other" ? info.reason : null;
}
