import builtIn from "./koompi-apps.json";

/**
 * The KOOMPI products page (features/products/ProductsView.tsx): what KOOMPI
 * makes, in three groups. Facts come from koompi.com's own data
 * (client/src/data/apps.ts, catalog.ts and the OneLab, Lab and OS pages,
 * December 2026); keep them in step when the site changes. The text lives
 * in i18n (`products.items`), so it ships in Khmer and English.
 *
 * Everything here is built in: no request, no remote images. Each link is a
 * fixed https address on koompi.com or koompi.cloud, the only hosts the
 * opener may open (src-tauri/capabilities/default.json), and it is checked
 * again before it opens (lib/productLinks.ts). Software is drawn as the
 * KOOMPI star on the product's accent from koompi-apps.json, like the Home
 * strip; hardware and OneLab have no product colour, so they get a neutral
 * tile with an outline icon (brand guide: product tiles are for software).
 */

export type ProductId = "lab" | "os" | "cloud" | "onelab" | "ministation" | "miniv2" | "monitor";
export type ProductGroup = "software" | "schools" | "computers";

export interface Product {
  id: ProductId;
  group: ProductGroup;
  /** Brand names stay in Latin script in both languages. */
  name: string;
  url: string;
  /** Software only: the star tile's colours, from the shared apps list. */
  tile?: { accent: string; star: string };
  /** Starting price in US dollars, as koompi.com listed it in December 2026 (i18n `pricesNote`). */
  fromUsd?: number;
}

function tile(id: string): Product["tile"] {
  const app = builtIn.apps.find((entry) => entry.id === id);
  return app ? { accent: app.accent, star: app.star } : undefined;
}

export const PRODUCTS: Product[] = [
  { id: "lab", group: "software", name: "KOOMPI Lab", url: "https://koompi.com/koompi/lab", tile: tile("lab") },
  { id: "os", group: "software", name: "KOOMPI OS", url: "https://koompi.com/koompi/os", tile: tile("os") },
  { id: "cloud", group: "software", name: "KOOMPI Cloud", url: "https://koompi.cloud", tile: tile("cloud") },
  { id: "onelab", group: "schools", name: "KOOMPI OneLab", url: "https://koompi.com/koompi/onelab", fromUsd: 470 },
  {
    id: "ministation",
    group: "computers",
    name: "KOOMPI Ministation",
    url: "https://koompi.com/koompi/ministation/overview",
    fromUsd: 470,
  },
  { id: "miniv2", group: "computers", name: "KOOMPI Mini v2", url: "https://koompi.com/koompi/miniv2/overview", fromUsd: 380 },
  { id: "monitor", group: "computers", name: "KOOMPI Monitor", url: "https://koompi.com/koompi/monitor", fromUsd: 199 },
];

export const KOOMPI_SITE = "https://koompi.com";
