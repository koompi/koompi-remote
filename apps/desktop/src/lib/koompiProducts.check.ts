import builtIn from "../data/koompi-products.json";
import { parseKoompiProducts, shownProducts, type Product } from "./koompiProducts";
import { isProductUrl } from "./productLinks";
import { photoType, productPhotoUrl } from "./productPhotos";

/**
 * Self-check of the products list validator (`pnpm check:lists`, which runs
 * scripts/check-lists.mjs). Not part of the app: nothing imports it, so it
 * is never bundled; `tsc -b` still type-checks it. Returns the failures.
 */
export function checkKoompiProducts(): string[] {
  const failures: string[] = [];
  const expect = (ok: boolean, what: string) => {
    if (!ok) failures.push(what);
  };

  const good = () => ({
    id: "lab",
    group: "software",
    name: "KOOMPI Lab",
    url: "https://koompi.com/koompi/lab",
    tile: { accent: "#1F4BF0", star: "#FFFFFF" },
    fromUsd: 470,
    text: {
      en: { description: "A teacher console.", facts: ["Free for up to 5 PCs"] },
      km: { description: "កម្មវិធីសម្រាប់គ្រូ។", facts: ["ឥតគិតថ្លៃ"] },
    },
  });
  const doc = (...products: unknown[]) => ({ schemaVersion: 1, updated: "2026-12-11", products });
  /** The entry, changed by `edit`, survives (or not) on its own. */
  const entry = (what: string, survives: boolean, edit: (p: Record<string, unknown>) => void) => {
    const p: Record<string, unknown> = good();
    edit(p);
    expect((parseKoompiProducts(doc(p)) !== null) === survives, `${what}: ${survives ? "kept" : "dropped"}`);
  };
  const withText = (lang: "en" | "km", value: unknown) => (p: Record<string, unknown>) => {
    p.text = { ...(p.text as object), [lang]: value };
  };

  // The built-in copy: every product survives, in order, as written.
  const products = parseKoompiProducts(builtIn);
  const ids = products?.map((p) => p.id).join(",");
  expect(ids === "lab,os,cloud,onelab,ministation,miniv2,monitor", `built-in ids in order (got ${ids})`);
  const byId = new Map(products?.map((p) => [p.id, p]));
  expect(byId.get("cloud")?.url === "https://koompi.cloud", "built-in KOOMPI Cloud links to koompi.cloud");
  expect(byId.get("lab")?.tile?.accent === "#1F4BF0", "built-in Lab tile");
  expect(byId.get("onelab")?.fromUsd === 470 && byId.get("monitor")?.fromUsd === 199, "built-in prices");
  // Version 1 can't say which picture a product has: Lab, Cloud and OS show KOOMPI Remote's own art.
  const withArt = products?.filter((p) => p.art !== undefined).map((p) => p.id).join(",");
  expect(withArt === "lab,os,cloud", `built-in art for Lab, OS and Cloud (got ${withArt})`);
  expect(products?.every((p) => p.text.en && p.text.km) ?? false, "built-in has both languages");
  expect(byId.get("cloud")?.text.km?.facts.length === 0, "built-in empty facts stay empty");

  // Whole document.
  expect(parseKoompiProducts(doc(good())) !== null, "a good document");
  expect(parseKoompiProducts({ schemaVersion: 1, products: [good()] }) !== null, "updated is optional");
  expect(parseKoompiProducts({ ...doc(good()), schemaVersion: 2 }) !== null, "schemaVersion 2 passes");
  expect(parseKoompiProducts({ ...doc(good()), schemaVersion: 3 }) === null, "schemaVersion 3 fails");
  expect(parseKoompiProducts({ ...doc(good()), schemaVersion: "1" }) === null, 'schemaVersion "1" fails');
  expect(parseKoompiProducts({ ...doc(good()), extra: true }) === null, "an unknown top-level key fails");
  expect(parseKoompiProducts({ ...doc(good()), updated: "2026-12-11T00:00:00Z" }) === null, "a bad updated fails");
  expect(parseKoompiProducts({ schemaVersion: 1 }) === null, "no products fails");
  expect(parseKoompiProducts({ schemaVersion: 1, products: {} }) === null, "products not an array fails");
  expect(parseKoompiProducts(doc()) === null, "0 products fails");
  const many = Array.from({ length: 25 }, (_, i) => ({ ...good(), id: `p${i}` }));
  expect(parseKoompiProducts(doc(...many)) === null, "25 products fails");
  expect(parseKoompiProducts(doc(...many.slice(0, 24)))?.length === 24, "24 products pass");
  expect(parseKoompiProducts(doc({ ...good(), id: "BAD" })) === null, "no product left fails");
  for (const value of [null, [], "x", 1]) expect(parseKoompiProducts(value) === null, `${JSON.stringify(value)} fails`);

  // Bad entries are dropped one at a time; a repeated id keeps the first.
  const mixed = parseKoompiProducts(doc({ ...good(), id: "BAD" }, good(), { ...good(), name: "KOOMPI Second" }));
  expect(mixed?.length === 1 && mixed[0].name === "KOOMPI Lab", "drops the bad one, keeps the first of a repeated id");
  const later = parseKoompiProducts(doc({ ...good(), name: "Lab" }, { ...good(), name: "KOOMPI Later" }));
  expect(later?.[0]?.name === "KOOMPI Later", "a dropped entry does not claim its id");

  // Fields.
  entry("an unknown key", false, (p) => (p.icon = "x.png"));
  entry("an uppercase id", false, (p) => (p.id = "Lab"));
  entry("a OneLab name", true, (p) => (p.name = "OneLab Control"));
  entry("a name without KOOMPI or OneLab", false, (p) => (p.name = "Lab Control"));
  entry("a 33-character id", false, (p) => (p.id = "a".repeat(33)));
  entry("an unknown group", false, (p) => (p.group = "phones"));
  entry("a name without KOOMPI", false, (p) => (p.name = "Lab"));
  entry("a name with punctuation", false, (p) => (p.name = "KOOMPI Lab!"));
  entry("a missing url", false, (p) => delete p.url);
  entry("an http url", false, (p) => (p.url = "http://koompi.com/lab"));
  entry("another host", false, (p) => (p.url = "https://koompi.org/"));
  entry("a look-alike host", false, (p) => (p.url = "https://koompi.com.evil.example/"));
  entry("a url with a port", false, (p) => (p.url = "https://koompi.com:8443/"));
  entry("a url with a user name", false, (p) => (p.url = "https://me@koompi.com/"));
  entry("a koompi.cloud subdomain", false, (p) => (p.url = "https://x.koompi.cloud/"));
  entry("koompi.cloud with a port", false, (p) => (p.url = "https://koompi.cloud:443/"));
  entry("a koompi.com subdomain", true, (p) => (p.url = "https://shop.koompi.com/x?y=1#z"));
  entry("koompi.cloud", true, (p) => (p.url = "https://koompi.cloud/pricing"));
  entry("a 2048-character url", true, (p) => (p.url = `https://koompi.com/${"a".repeat(2048 - 19)}`));
  entry("a 2049-character url", false, (p) => (p.url = `https://koompi.com/${"a".repeat(2049 - 19)}`));
  entry("no tile", true, (p) => delete p.tile);
  entry("a tile on a computer", true, (p) => (p.group = "computers"));
  entry("a low-contrast tile", false, (p) => (p.tile = { accent: "#FFFFFF", star: "#EEEEEE" }));
  entry("a tile without star", false, (p) => (p.tile = { accent: "#1F4BF0" }));
  entry("a tile with an extra key", false, (p) => (p.tile = { accent: "#1F4BF0", star: "#FFFFFF", glow: "#000000" }));
  entry("a short hex colour", false, (p) => (p.tile = { accent: "#14F", star: "#FFF" }));
  entry("a null tile", false, (p) => (p.tile = null));
  entry("no price", true, (p) => delete p.fromUsd);
  entry("price 1", true, (p) => (p.fromUsd = 1));
  entry("price 100000", true, (p) => (p.fromUsd = 100000));
  entry("price 0", false, (p) => (p.fromUsd = 0));
  entry("price 100001", false, (p) => (p.fromUsd = 100001));
  entry("a fractional price", false, (p) => (p.fromUsd = 4.5));
  entry("a price in a string", false, (p) => (p.fromUsd = "470"));
  entry("no text", false, (p) => delete p.text);
  entry("text in English only", true, (p) => (p.text = { en: good().text.en }));
  entry("text in Khmer only", true, (p) => (p.text = { km: good().text.km }));
  entry("text in neither language", false, (p) => (p.text = {}));
  entry("text in another language", false, withText("fr" as "en", good().text.en));
  entry("a language without facts", false, withText("en", { description: "Hello." }));
  entry("a language with an extra key", false, withText("en", { description: "Hello.", facts: [], title: "x" }));
  entry("a bad language beside a good one", false, withText("km", { description: "", facts: [] }));
  entry("no facts", true, withText("en", { description: "Hello.", facts: [] }));
  entry("4 facts", true, withText("en", { description: "Hello.", facts: ["a", "b", "c", "d"] }));
  entry("5 facts", false, withText("en", { description: "Hello.", facts: ["a", "b", "c", "d", "e"] }));
  entry("a 40-character fact", true, withText("en", { description: "Hello.", facts: ["f".repeat(40)] }));
  entry("a 41-character fact", false, withText("en", { description: "Hello.", facts: ["f".repeat(41)] }));
  entry("an empty fact", false, withText("en", { description: "Hello.", facts: [""] }));
  entry("a blank fact", false, withText("en", { description: "Hello.", facts: ["   "] }));
  entry("a fact that is not text", false, withText("en", { description: "Hello.", facts: [5] }));
  entry("a 300-character description", true, withText("km", { description: "ក".repeat(300), facts: [] }));
  entry("a 301-character description", false, withText("km", { description: "ក".repeat(301), facts: [] }));
  // Lengths count code points: 300 emoji are 600 UTF-16 units.
  entry("300 astral characters", true, withText("en", { description: "😀".repeat(300), facts: [] }));
  entry("301 astral characters", false, withText("en", { description: "😀".repeat(301), facts: [] }));
  entry("an empty description", false, withText("en", { description: "", facts: [] }));
  for (const [name, char] of [
    ["a line break", "\n"],
    ["a tab", "\t"],
    ["DEL", "\u007F"],
    ["a C1 control", "\u0085"],
    ["a bidi override", "\u202E"],
    ["a bidi embedding", "\u202A"],
    ["a bidi isolate", "\u2067"],
    ["U+FEFF", "\uFEFF"],
  ]) {
    entry(`${name} in a description`, false, withText("en", { description: `Hello${char}there.`, facts: [] }));
    entry(`${name} in a fact`, false, withText("en", { description: "Hello.", facts: [`a${char}b`] }));
  }

  // Trimmed; a missing language falls back to the other one.
  const trimmed = parseKoompiProducts(doc({ ...good(), text: { en: { description: "  Hi.  ", facts: [" a "] } } }));
  expect(trimmed?.[0].text.en?.description === "Hi." && trimmed[0].text.en.facts[0] === "a", "text is trimmed");
  const shown = shownProducts(trimmed as Product[], "km")[0];
  expect(shown?.textLang === "en" && shown.description === "Hi.", "Khmer falls back to English");
  const both = shownProducts(parseKoompiProducts(doc(good())) as Product[], "km")[0];
  expect(both?.textLang === "km" && both.description === "កម្មវិធីសម្រាប់គ្រូ។", "Khmer shown in Khmer");
  expect(parseKoompiProducts(doc({ ...good(), tile: { accent: "#1f4bf0", star: "#ffffff" } }))?.[0].tile?.accent === "#1F4BF0", "colours upper-cased");

  // Pictures (version 2): only the admin's own path for this product, with its size.
  const photo = { url: "/api/public/koompi-products/photos/lab-0123456789abcdef.jpg", width: 800, height: 600 };
  const v2 = (p: unknown) => parseKoompiProducts({ schemaVersion: 2, products: [p] })?.[0];
  expect(
    v2({ ...good(), photo })?.photo?.path === photo.url && v2({ ...good(), photo })?.photo?.width === 800,
    "a picture in version 2",
  );
  // Version 2 says: with a picture, Lab keeps its own art for while it loads; without one, a tile.
  expect(v2({ ...good(), photo })?.art !== undefined, "own art stands in for a picture");
  expect(v2(good())?.art === undefined, "no picture in version 2: no art");
  expect(parseKoompiProducts(doc({ ...good(), photo })) === null, "a picture in version 1 drops the product");
  for (const [what, bad] of [
    ["another product's", { ...photo, url: "/api/public/koompi-products/photos/os-0123456789abcdef.jpg" }],
    ["another server's", { ...photo, url: "https://example.com/lab-0123456789abcdef.jpg" }],
    ["a protocol-relative", { ...photo, url: "//example.com/api/public/koompi-products/photos/lab-0123456789abcdef.jpg" }],
    ["an SVG", { ...photo, url: "/api/public/koompi-products/photos/lab-0123456789abcdef.svg" }],
    ["a short hash", { ...photo, url: "/api/public/koompi-products/photos/lab-01234567.jpg" }],
    ["a climbing", { ...photo, url: "/api/public/koompi-products/photos/../../koompi-apps.json" }],
    ["a zero-wide", { ...photo, width: 0 }],
    ["a fractional", { ...photo, height: 1.5 }],
    ["an extra key in a", { ...photo, alt: "x" }],
    ["a text", "lab.jpg"],
  ] as const) {
    const kept = v2({ ...good(), photo: bad });
    expect(kept !== undefined && kept.photo === undefined, `${what} picture is left out, the product kept`);
  }
  const list = "https://dash.lab.koompi.com/api/public/koompi-products-v2.json";
  expect(
    productPhotoUrl(photo.url, list) ===
      "https://dash.lab.koompi.com/api/public/koompi-products/photos/lab-0123456789abcdef.jpg",
    "a picture comes from the list's own server",
  );
  expect(productPhotoUrl("//example.com/x.jpg", list) === null, "never from another server");
  expect(productPhotoUrl(photo.url, undefined) === null, "no list address: no picture asked for");
  expect(productPhotoUrl(photo.url, "https://example.com/list.json") === null, "only from koompi.com");
  const jpeg = new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 1, 2]);
  const png = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0]);
  expect(photoType("a.jpg", jpeg) === "image/jpeg" && photoType("a.png", png) === "image/png", "JPEG and PNG pass");
  expect(photoType("a.png", jpeg) === null && photoType("a.jpg", png) === null, "only the type its path says");
  expect(photoType("a.jpg", new TextEncoder().encode("<svg/>")) === null, "not an image");

  // The final check before opening.
  expect(isProductUrl("https://koompi.com") && isProductUrl("https://koompi.cloud"), "isProductUrl: both hosts");
  expect(!isProductUrl("https://KOOMPI.com/") && !isProductUrl(" https://koompi.com/"), "isProductUrl: exact form only");
  expect(!isProductUrl(42) && !isProductUrl("javascript:alert(1)"), "isProductUrl: not a link");

  return failures;
}
