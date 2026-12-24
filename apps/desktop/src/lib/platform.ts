/**
 * Sets `<html data-platform="linux|macos|windows">`. lacquer.css turns every
 * glass surface opaque on Linux, where WebKitGTK is slow with backdrop-filter.
 *
 * Called once at startup from navigator.platform (WebKitGTK can present a
 * macOS user agent, but its platform string says Linux), then again with
 * LocalInfo.os, which is authoritative.
 */
export type Platform = "linux" | "macos" | "windows";

export function detectPlatform(hint: string): Platform | null {
  const s = hint.toLowerCase();
  if (/mac|darwin/.test(s)) return "macos";
  if (/win/.test(s)) return "windows";
  if (/linux|koompi|ubuntu|debian|fedora|arch|x11|wayland/.test(s)) return "linux";
  return null;
}

export function applyPlatform(...hints: string[]) {
  for (const hint of hints) {
    const platform = detectPlatform(hint);
    if (platform) {
      document.documentElement.dataset.platform = platform;
      return;
    }
  }
}

/** Whether this computer runs Linux, as last set by `applyPlatform`. */
export function isLinux(): boolean {
  return document.documentElement.dataset.platform === "linux";
}

/**
 * Sets `<html data-shell="tauri">` inside the desktop app (absent in the
 * browser mock). With data-platform="macos" it gives the title strip room for
 * the native window buttons drawn over it (overlay title bar).
 */
export function applyShell(inTauri: boolean) {
  if (inTauri) document.documentElement.dataset.shell = "tauri";
}
