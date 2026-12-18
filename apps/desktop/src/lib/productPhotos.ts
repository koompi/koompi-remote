import { useEffect, useState } from "react";
import { isKoompiUrl, listUrl, readBytes } from "./koompiLists";

/**
 * Products' pictures (version 2 of the products list, 2026-12-18): the
 * KOOMPI products page shows a product's picture in place of its tile. The
 * list names a picture by a path the admin wrote (lib/koompiProducts.ts
 * checks it); the picture is fetched from the products list's own server
 * (VITE_KOOMPI_PRODUCTS_URL, https on koompi.com), never from anywhere else.
 *
 * Untrusted, like the list: a plain GET with no cookies, referrer or
 * identifiers, no redirects, 5 s, at most 256 KB (the admin writes none
 * bigger), and only a JPEG or PNG whose bytes match its path. It is shown
 * from memory as a blob: URL (the window's CSP allows no other pictures:
 * img-src 'self' blob: data:; connect-src allows koompi.com). A picture's
 * path holds its hash, so the admin serves it as immutable and the web
 * view's own cache keeps it between launches. Offline or a bad answer: the
 * tile shows, and the next visit to the page tries again.
 */

const TIMEOUT_MS = 5000;
const MAX_PHOTO_BYTES = 256 * 1024;
const PNG = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
const JPEG = [0xff, 0xd8, 0xff];

/** Pictures asked for in this run, by address: a blob: URL, or null. */
const loading = new Map<string, Promise<string | null>>();

/** `path` on the products list's own server, if the app downloads the list at all. */
export function productPhotoUrl(path: string, list = import.meta.env.VITE_KOOMPI_PRODUCTS_URL): string | null {
  const base = listUrl(list);
  if (!base) return null;
  try {
    const url = new URL(path, base);
    return url.origin === new URL(base).origin && isKoompiUrl(url.href) ? url.href : null;
  } catch {
    return null;
  }
}

/** The picture's type, if `bytes` are the JPEG or PNG its address says. */
export function photoType(address: string, bytes: Uint8Array): "image/jpeg" | "image/png" | null {
  const starts = (magic: number[]) => magic.every((byte, i) => bytes[i] === byte);
  if (address.endsWith(".jpg") && starts(JPEG)) return "image/jpeg";
  if (address.endsWith(".png") && starts(PNG)) return "image/png";
  return null;
}

async function fetchPhoto(url: string): Promise<string | null> {
  const controller = new AbortController();
  const timer = window.setTimeout(() => controller.abort(), TIMEOUT_MS);
  try {
    const response = await fetch(url, {
      method: "GET",
      credentials: "omit",
      referrerPolicy: "no-referrer",
      redirect: "error",
      headers: { Accept: "image/jpeg, image/png" },
      signal: controller.signal,
    });
    const bytes = response.ok ? await readBytes(response, MAX_PHOTO_BYTES) : null;
    const type = bytes && photoType(url, bytes);
    return bytes && type ? URL.createObjectURL(new Blob([bytes], { type })) : null;
  } catch {
    return null;
  } finally {
    window.clearTimeout(timer);
  }
}

/** The picture at `path`, once per run (a failed one is asked again next time). */
function loadPhoto(path: string): Promise<string | null> {
  const url = productPhotoUrl(path);
  if (!url) return Promise.resolve(null);
  let photo = loading.get(url);
  if (!photo) {
    photo = fetchPhoto(url);
    loading.set(url, photo);
    void photo.then((shown) => {
      if (!shown) loading.delete(url);
    });
  }
  return photo;
}

/**
 * A product's picture (`path` from the list, or none): a blob: URL to show,
 * `undefined` while it loads, `null` when there is none to show.
 */
export function useProductPhoto(path: string | undefined): string | null | undefined {
  const [shown, setShown] = useState<{ path: string; url: string | null } | null>(null);
  useEffect(() => {
    if (!path) return;
    let open = true;
    void loadPhoto(path).then((url) => {
      if (open) setShown({ path, url });
    });
    return () => {
      open = false;
    };
  }, [path]);
  if (!path) return null;
  return shown?.path === path ? shown.url : undefined;
}
