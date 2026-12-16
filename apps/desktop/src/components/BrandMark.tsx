import appIcon from "../assets/brand/koompi-remote-icon.svg";
import logoCharcoal from "../assets/brand/koompi-logo-charcoal.png";
import logoWhite from "../assets/brand/koompi-logo-white.png";
import { useT } from "../i18n";
import { RemoteWordmark } from "./RemoteWordmark";

/**
 * The product name, drawn from brand artwork and never retyped or recoloured.
 *
 * - `lockup` (Settings › About): the official KOOMPI logo (24px tall, the
 *   brand minimum), a thin divider, then the REMOTE wordmark at the KOOMPI
 *   letters' own cap height (half the logo height), so both words read as
 *   one lettering. White logo
 *   on navy, Charcoal on light grounds; both files stay in the DOM and the
 *   theme hides one (lacquer.css .brand-logo), so switching theme never
 *   shifts the layout. Keep about 12px clear around it.
 * - `app` (title strip): the KOOMPI Remote full logo: the app icon at 32px
 *   (the floor for the full icon), gap 10px, then REMOTE at 16px cap. The
 *   orange tile reads on the navy strip and on light grounds alike, so both
 *   themes show the same mark. Keep at least 8px clear around it.
 *
 * Either way it reads as the full product name to assistive tech.
 */
export function BrandMark({ variant = "lockup" }: { variant?: "lockup" | "app" }) {
  const t = useT();

  if (variant === "app") {
    return (
      <div role="img" aria-label={t.app.name} className="brand-app flex shrink-0 items-center">
        <span className="app-icon-tile size-8 shrink-0">
          <img src={appIcon} alt="" width={32} height={32} draggable={false} className="size-8" />
        </span>
        <RemoteWordmark height={16} className="shrink-0 text-foreground" />
      </div>
    );
  }

  return (
    <div role="img" aria-label={t.app.name} className="flex shrink-0 items-center gap-3">
      {/* 24 × 798 / 207 = 92.5px, boxed to 93 so the divider lands on a whole pixel. */}
      <span className="flex h-6 w-[93px] shrink-0">
        <img src={logoWhite} alt="" width={798} height={207} draggable={false} className="brand-logo brand-logo--white h-6 w-auto" />
        <img src={logoCharcoal} alt="" width={798} height={207} draggable={false} className="brand-logo brand-logo--charcoal h-6 w-auto" />
      </span>
      <span aria-hidden="true" className="h-6 w-px shrink-0 bg-[var(--brand-divider)]" />
      <RemoteWordmark height={12} className="shrink-0 text-[var(--brand-ink)]" />
    </div>
  );
}
