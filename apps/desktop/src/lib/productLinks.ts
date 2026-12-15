import { isKoompiUrl } from "./koompiLists";

const CLOUD_RE = /^https:\/\/koompi\.cloud(\/[^\s]*)?$/;

/**
 * Links on the KOOMPI products page. They come from the products list
 * (lib/koompiProducts.ts), built in or downloaded, which checks every link
 * with this rule, and each is checked again here before it opens: https on
 * koompi.com or one of its subdomains (the same rule as the Home strip), or
 * KOOMPI Cloud's own site, koompi.cloud itself (no subdomains); no port, no
 * user name, at most 2048 characters. The opener's scope allows only those
 * hosts (src-tauri/capabilities/default.json).
 */
export function isProductUrl(value: unknown): value is string {
  if (isKoompiUrl(value)) return true;
  if (typeof value !== "string" || value.length > 2048 || !CLOUD_RE.test(value)) return false;
  try {
    const url = new URL(value);
    return (
      url.protocol === "https:" &&
      url.hostname === "koompi.cloud" &&
      url.username === "" &&
      url.password === "" &&
      url.port === ""
    );
  } catch {
    return false;
  }
}

/** The host people will land on, shown on each card ("koompi.com"). */
export function productHost(value: string): string {
  try {
    return new URL(value).hostname;
  } catch {
    return "";
  }
}

/** Opens a product page in the user's browser, after checking the address again. */
export async function openProductPage(url: string) {
  if (!isProductUrl(url)) return;
  const { isTauri } = await import("./bridge");
  if (isTauri()) {
    try {
      const { openUrl } = await import("@tauri-apps/plugin-opener");
      await openUrl(url);
    } catch (error) {
      console.warn("open url failed", error);
    }
  } else {
    window.open(url, "_blank", "noopener,noreferrer");
  }
}
