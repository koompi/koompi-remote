import { isKoompiUrl, openKoompiApp } from "./koompiApps";

/**
 * Links on the KOOMPI products page. They are built in (data/koompiProducts.ts),
 * but each is checked again before it opens: https on koompi.com or one of its
 * subdomains (the same rule as the Home strip), or KOOMPI Cloud's own site,
 * koompi.cloud itself (no subdomains). Nothing from the network ever gets here.
 */
export function isProductUrl(value: string): boolean {
  if (isKoompiUrl(value)) return true;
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

/** Opens a product page in the user's browser. */
export async function openProductPage(url: string) {
  if (!isProductUrl(url)) return;
  // openKoompiApp re-checks koompi.com; koompi.cloud goes straight to the opener.
  if (isKoompiUrl(url)) return openKoompiApp(url);
  return openExternal(url);
}

async function openExternal(url: string) {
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
