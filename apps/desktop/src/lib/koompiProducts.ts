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
import { koompiArt } from "./koompiArt";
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
 * by field, a bad entry is dropped, text is rendered as text, and links pass
 * isProductUrl (lib/productLinks.ts), which checks them again before they
 * open. Version 2 of the list (2026-12-18) may name a picture for a product:
 * only a path on the list's own server that KOOMPI's admin wrote, loaded by
 * lib/productPhotos.ts. Without one, software is drawn as the KOOMPI star on
 * its tile colours, like the Home strip; the rest get the page's own neutral
 * tile or none.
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
  /** Version 2: its 16:9 picture on KOOMPI's admin (a path on the list's server) and its size. */
  photo?: { path: string; width: number; height: number };
  /**
   * Not in the list: KOOMPI Remote's own art for this product
   * (lib/koompiArt.ts, Lab, Cloud and OS), shown when a version 1 list
   * (or the built-in copy) can't say which picture it has, and in place of
   * its picture while that loads or if it can't. A version 2 list without a
   * picture for it means none: its tile.
   */
  art?: string;
  /** At least one language; the other falls back to it. */
  text: Partial<Record<Language, ProductText>>;
}

export const KOOMPI_SITE = "https://koompi.com";

/** Version 2 lists (with pictures) since 2026-12-18; a new key, so the first launch asks at once. */
const CACHE_KEY = "kr.koompiProducts.v2";
/** Before 2026-12-18 (version 1, no pictures): still shown until the first version 2 list comes. */
const OLD_CACHE_KEY = "kr.koompiProducts.v1";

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
/** Version 2 adds each product's picture. */
const PRODUCT_KEYS_V2 = new Set([...PRODUCT_KEYS, "photo"]);
const PHOTO_KEYS = new Set(["url", "width", "height"]);
/** The admin's picture paths: the product's id and the picture's hash (a new picture, a new path). */
const PHOTO_PATH_RE = /^\/api\/public\/koompi-products\/photos\/([a-z0-9-]{1,32})-[0-9a-f]{16}\.(jpg|png)$/;
const PHOTO_SIDE_MAX = 4000;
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

function parsePhoto(value: unknown, id: string): Product["photo"] | null {
  if (!isRecord(value) || !onlyKeys(value, PHOTO_KEYS)) return null;
  const { url, width, height } = value;
  if (typeof url !== "string" || PHOTO_PATH_RE.exec(url)?.[1] !== id) return null;
  const side = (n: unknown): n is number =>
    typeof n === "number" && Number.isInteger(n) && n >= 1 && n <= PHOTO_SIDE_MAX;
  return side(width) && side(height) ? { path: url, width, height } : null;
}

/** One entry, or null to drop it. */
function parseProduct(value: unknown, version: 1 | 2): Product | null {
  if (!isRecord(value) || !onlyKeys(value, version === 2 ? PRODUCT_KEYS_V2 : PRODUCT_KEYS)) return null;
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
  if (value.photo !== undefined) {
    // A picture that breaks a rule is left out; the product still shows, with its tile.
    const photo = parsePhoto(value.photo, id);
    if (photo) product.photo = photo;
  }
  const art = koompiArt(id);
  if (art && (version === 1 || product.photo)) product.art = art;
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
 * A whole document, or null if it fails as a document (a version other than
 * 1 or 2, unknown keys, a malformed `updated`, no list, 0 or more than 24
 * entries) or no entry survives. Bad entries are dropped one at a time; a
 * repeated id keeps its first entry.
 */
export function parseKoompiProducts(value: unknown): Product[] | null {
  if (!isRecord(value) || !onlyKeys(value, TOP_KEYS)) return null;
  const version = value.schemaVersion;
  if (version !== 1 && version !== 2) return null;
  if (value.updated !== undefined && (typeof value.updated !== "string" || !DATE_RE.test(value.updated))) return null;
  const list = value.products;
  if (!Array.isArray(list) || list.length === 0 || list.length > MAX_PRODUCTS) return null;
  const products: Product[] = [];
  for (const entry of list) {
    const product = parseProduct(entry, version);
    if (product && !products.some((p) => p.id === product.id)) products.push(product);
  }
  return products.length > 0 ? products : null;
}

// ---------------------------------------------------------------- state

const builtInProducts = parseKoompiProducts(builtIn) ?? [];

const koompiProductsStore = createStore({
  products:
    parseKoompiProducts(readListCache(CACHE_KEY)?.list) ??
    parseKoompiProducts(readListCache(OLD_CACHE_KEY)?.list) ??
    builtInProducts,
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
