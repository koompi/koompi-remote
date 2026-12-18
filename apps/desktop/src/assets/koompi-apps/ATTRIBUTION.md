# KOOMPI app card art

Editorial illustrations for the "More from KOOMPI" cards on Home, and the stand-ins for Lab, Cloud
and OS pictures on the products page (`lib/koompiArt.ts`, `koompiArt`). KOOMPI's admin (onelab,
`apps/api/src/product_photos/`) starts those three products with copies of them.

- `lab.webp`: a Cambodian school computer lab, a student's hand up. OneLab Control.
- `cloud.webp`: a developer at dusk beside a small server rack, a pagoda roof outside. KOOMPI Cloud.
- `os.webp`: a student at a laptop on a shaded balcony. KOOMPI OS.

Generated for KOOMPI with Magnific One and the KOOMPI brand kit on 2026-12-11, then cropped to
960×540 and encoded as WebP (quality 78). The generator drew no logos or letters. Afterwards, so
every laptop reads as KOOMPI hardware like the one in `cloud.webp`:

- the laptops in `lab.webp` (blue lids) and `os.webp` (navy body) were repainted charcoal at the
  drawing's own lightness, keeping its ink texture; screens were left alone;
- the KOOMPI star was added to the lids we can see (the three front laptops in `lab.webp`, the
  laptop in `cloud.webp`) from the official `assets/brand/koompi-star.svg`: rendered, warped to
  each lid's perspective and tinted a little lighter than the lid, like a debossed mark. It is
  never redrawn;
- `os.webp` shows the screen side of its laptop: its chin was made taller, as on KOOMPI laptops,
  and carries the KOOMPI wordmark cut from the official `assets/brand/koompi-logo-white.png`,
  warped to the screen's perspective in a light grey. The wordmark is never retyped.

Like the other KOOMPI brand assets, they are not covered by the code's MIT/Apache-2.0 licence.
