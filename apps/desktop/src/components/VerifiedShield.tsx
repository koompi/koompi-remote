/**
 * The verified shield: a saffron shield with a navy check. Used only where
 * trust is real (registered on the server, a verified peer key). Saffron
 * never sits on a light ground, so the glyph rides in a small chip that is
 * Remote Navy in the light theme and clear on navy (lacquer.css .trust-chip).
 * `muted`: an outline in the text colour, while nothing is verified yet.
 */
export function VerifiedShield({ className = "size-3.5", muted = false }: { className?: string; muted?: boolean }) {
  const glyph = (
    <svg viewBox="0 0 12 14" className={`shrink-0 ${className}`} aria-hidden="true">
      <path
        d="M6 .8 11 2.6v3.9c0 3.1-2.1 5.6-5 6.8C3.1 12.1 1 9.6 1 6.5V2.6Z"
        fill={muted ? "none" : "var(--saffron)"}
        stroke={muted ? "currentColor" : "none"}
        strokeWidth="1.1"
      />
      <path
        d="m3.7 7 1.6 1.6 3-3.1"
        fill="none"
        stroke={muted ? "currentColor" : "var(--remote-navy)"}
        strokeWidth="1.4"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
  return (
    <span aria-hidden="true" className="trust-chip" data-muted={muted || undefined}>
      {glyph}
    </span>
  );
}
