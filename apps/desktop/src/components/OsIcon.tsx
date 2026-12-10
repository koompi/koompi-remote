import { Display, LogoApple, LogoLinux, LogoWindows } from "@gravity-ui/icons";

/** Best-effort OS glyph from a free-form OS string ("macOS 15", "Windows 11", …). */
export function OsIcon({ os, className = "size-4" }: { os: string | null | undefined; className?: string }) {
  const value = os?.toLowerCase() ?? "";
  if (value.includes("mac")) return <LogoApple className={className} aria-hidden="true" />;
  if (value.includes("windows")) return <LogoWindows className={className} aria-hidden="true" />;
  if (/linux|ubuntu|debian|fedora|koompi|arch/.test(value)) return <LogoLinux className={className} aria-hidden="true" />;
  return <Display className={className} aria-hidden="true" />;
}
