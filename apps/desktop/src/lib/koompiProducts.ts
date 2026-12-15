import builtIn from "../data/koompi-products.json";
import type { Language } from "./bridge/contract";
import {
  contrast,
  DATE_RE,
  HEX_RE,
  hasUnsafeText,
  ID_RE,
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
import { isProductUrl } from "./productLinks";
import { createStore, useStore } from "./store";

/**
 * The KOOMPI products page (features/products/ProductsView.tsx): what KOOMPI
 * makes, in three groups, from one JSON document with both languages
 * (docs/koompi-products.schema.json). The built-in copy
 * (data/koompi-products.json) shows at once; if VITE_KOOMPI_PRODUCTS_URL is
 * set, a fresh copy is downloaded at most once a day and replaces it only
 * when it validates (koompiLists.ts). Super admins edit the online copy on
 * KOOMPI's admin (the onelab repository, docs/products-list.md).
 *
 * Everything that comes from the network is untrusted: it is checked field
 * by field, a bad entry is dropped, text is rendered as text, and there are
 * no remote images (software is drawn as the KOOMPI star on its tile
 * colours, like the Home strip; the rest get the page's own neutral tile or
 * none). Links pass isProductUrl (lib/productLinks.ts), which checks them
 * again before they open.
 */

export type ProductGroup = "software" | "schools" | "computers";

/** The page's sections, in order. */
export const PRODUCT_GROUPS: readonly ProductGroup[] = ["software", "schools", "computers"];

export interface ProductText {
  description: string;
  /** Short tags, at most 4. */
  facts: string[];
}

export interface Product {
  id: string;
  group: ProductGroup;
  /** Brand names stay in Latin script in both languages. */
  name: string;
  url: string;
  /** Used for software only: the star tile's colours (star at least 4.5:1 on accent). */
  tile?: { accent: string; star: string };
  /** Starting price in US dollars. */
  fromUsd?: number;
  /** At least one language; the other falls back to it. */
  text: Partial<Record<Language, ProductText>>;
}

export const KOOMPI_SITE = "https://koompi.com";

const CACHE_KEY = "kr.koompiProducts.v1";

// ---------------------------------------------------------------- validation
// Shared rules (ids, names, colours, contrast, unsafe text) are in koompiLists.ts.

const MAX_PRODUCTS = 24;
const DESCRIPTION_MAX = 300;
const FACTS_MAX = 4;
const FACT_MAX = 40;
const PRICE_MAX = 100_000;
const GROUPS = new Set<unknown>(PRODUCT_GROUPS);
const TOP_KEYS = new Set(["schemaVersion", "updated", "products"]);
const PRODUCT_KEYS = new Set(["id", "group", "name", "url", "tile", "fromUsd", "text"]);
const TILE_KEYS = new Set(["accent", "star"]);
const TEXT_KEYS = new Set(["description", "facts"]);

/** One line of text, trimmed, 1 to `max` characters; null if it breaks a rule. */
function line(value: unknown, max: number): string | null {
  if (typeof value !== "string" || hasUnsafeText(value) || value.includes("\uFEFF")) return null;
  const text = value.trim();
  const length = textLength(text);
  return length >= 1 && length <= max ? text : null;
}

function parseText(value: unknown): ProductText | null {
  if (!isRecord(value) || !onlyKeys(value, TEXT_KEYS)) return null;
  const description = line(value.description, DESCRIPTION_MAX);
  if (description === null || !Array.isArray(value.facts) || value.facts.length > FACTS_MAX) return null;
  const facts: string[] = [];
  for (const entry of value.facts) {
    const fact = line(entry, FACT_MAX);
    if (fact === null) return null;
    facts.push(fact);
  }
  return { description, facts };
}

function parseTile(value: unknown): Product["tile"] | null {
  if (!isRecord(value) || !onlyKeys(value, TILE_KEYS)) return null;
  const { accent, star } = value;
  if (typeof accent !== "string" || !HEX_RE.test(accent)) return null;
  if (typeof star !== "string" || !HEX_RE.test(star)) return null;
  if (contrast(star, accent) < MIN_CONTRAST) return null;
  return { accent: accent.toUpperCase(), star: star.toUpperCase() };
}

/** One entry, or null to drop it. */
function parseProduct(value: unknown): Product | null {
  if (!isRecord(value) || !onlyKeys(value, PRODUCT_KEYS)) return null;
  const { id, group, name, url, fromUsd, text } = value;
  if (typeof id !== "string" || !ID_RE.test(id)) return null;
  if (!GROUPS.has(group)) return null;
  if (typeof name !== "string" || !NAME_RE.test(name)) return null;
  if (!isProductUrl(url)) return null;
  const product: Product = { id, group: group as ProductGroup, name, url, text: {} };
  if (value.tile !== undefined) {
    const tile = parseTile(value.tile);
    if (!tile) return null;
    product.tile = tile;
  }
  if (fromUsd !== undefined) {
    if (typeof fromUsd !== "number" || !Number.isInteger(fromUsd) || fromUsd < 1 || fromUsd > PRICE_MAX) return null;
    product.fromUsd = fromUsd;
  }
  if (!isRecord(text) || !onlyKeys(text, new Set(LANGUAGES))) return null;
  for (const language of LANGUAGES) {
    if (text[language] === undefined) continue;
    const parsed = parseText(text[language]);
    if (!parsed) return null;
    product.text[language] = parsed;
  }
  return Object.keys(product.text).length > 0 ? product : null;
}

/**
 * A whole document, or null if it fails as a document (wrong version,
 * unknown keys, a malformed `updated`, no list, 0 or more than 24 entries)
 * or no entry survives. Bad entries are dropped one at a time; a repeated id
 * keeps its first entry.
 */
export function parseKoompiProducts(value: unknown): Product[] | null {
  if (!isRecord(value) || !onlyKeys(value, TOP_KEYS) || value.schemaVersion !== 1) return null;
  if (value.updated !== undefined && (typeof value.updated !== "string" || !DATE_RE.test(value.updated))) return null;
  const list = value.products;
  if (!Array.isArray(list) || list.length === 0 || list.length > MAX_PRODUCTS) return null;
  const products: Product[] = [];
  for (const entry of list) {
    const product = parseProduct(entry);
    if (product && !products.some((p) => p.id === product.id)) products.push(product);
  }
  return products.length > 0 ? products : null;
}

// ---------------------------------------------------------------- state

const builtInProducts = parseKoompiProducts(builtIn) ?? [];

const koompiProductsStore = createStore({
  products: parseKoompiProducts(readListCache(CACHE_KEY)?.list) ?? builtInProducts,
});

export function useKoompiProducts(): Product[] {
  return useStore(koompiProductsStore, (s) => s.products);
}

export interface ShownProduct extends Omit<Product, "text">, ProductText {
  /** The text's own language: `language`, or the other one as a fallback. */
  textLang: Language;
}

/** Each product with its description and facts in `language` (or the other one). */
export function shownProducts(products: Product[], language: Language): ShownProduct[] {
  const other: Language = language === "km" ? "en" : "km";
  return products.map(({ text, ...product }) => {
    const textLang = text[language] !== undefined ? language : other;
    const { description, facts } = text[textLang] ?? { description: "", facts: [] };
    return { ...product, description, facts, textLang };
  });
}

// ---------------------------------------------------------------- download

/**
 * Checks for a fresh list once per launch and at most once a day, in the
 * background (koompiLists.ts). The page calls it once Home is ready, so
 * setup sends no request. The list on screen changes only if the download
 * validates.
 */
export function refreshKoompiProducts() {
  refreshList(CACHE_KEY, listUrl(import.meta.env.VITE_KOOMPI_PRODUCTS_URL), (json) => {
    const products = parseKoompiProducts(json);
    if (products) koompiProductsStore.set({ products });
    return products !== null;
  });
}
