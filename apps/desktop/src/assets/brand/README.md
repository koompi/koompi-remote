# KOOMPI brand assets for KOOMPI Remote

Source: KOOMPI brand guidelines 1.0 (December 2026). These are KOOMPI's own marks.

- `koompi-logo-charcoal.png`: official full logo, Charcoal #343434, for light grounds. 798×207, star height = image height.
- `koompi-logo-white.png`: official full logo, white, for Remote Navy, Night and photos.
- `koompi-star.svg`: the official star vector (currentColor). Never redraw or edit the paths.
- `koompi-remote-icon.svg`: the KOOMPI Remote app icon: the white KOOMPI star on an orange tile
  (#D1450E, shaded #D75B2B to #B83D0C top to bottom; radius 22%, star 56.25% of the tile, the space
  KOOMPI's official icon has; owner decision 2026-12-24, 85% before), the same at every size. Every KOOMPI app has this icon; only the tile's colour and the name change (owner
  decision 2026-12-16; OneLab Control is KOOMPI blue). White on #D1450E is 4.6:1, the 4.5:1 the KOOMPI
  apps list asks for. `koompi-remote-icon-macos.svg` is the same on Apple's icon grid. Both icons and
  the two full logos are written by `scripts/brand.py`, the native icons in `src-tauri/icons/` by
  `scripts/brand-icons.sh`. Until 2026-12-16 the icon was an ivory star on Remote Navy with a Saffron
  pointer in its centre.

Rules (from the guidelines): logo always one flat colour, Charcoal on light, white on dark; full logo at
least 24 px high, star alone at least 16 px; clear space = wordmark letter height (0.53 × star height) on
every side; never stretch, rotate, recolour, add effects, or retype the wordmark in a font. Product name
lockup: logo, a thin divider, then the REMOTE wordmark (below) in the logo's colour at the wordmark letter
height. The app icon is the same at every size.

## KOOMPI Remote full logo (owner decision, 2026-12-10)

`[app icon] REMOTE`: the app icon followed by the word REMOTE in the KOOMPI wordmark's lettering style
(geometric, heavy monoline capitals, circular O, slightly rounded ends).
- `remote-wordmark.svg`: the REMOTE lettering alone, `currentColor`, viewBox tight to the cap height.
- `koompi-remote-logo-charcoal.svg` / `koompi-remote-logo-white.svg`: full lockups for light / dark grounds:
  app icon tile + REMOTE; tile height = 1, cap 0.5, gap 0.3, centred. Charcoal #343434 word on light
  grounds, Paper #FBFBF9 on dark. Never recolour the icon or star.
- Navy grounds: until 2026-12-16 the tile was navy and vanished on navy, so dark grounds had the plain star
  with its pointer instead (owner feedback 2026-12-10). The orange tile reads on navy, so both grounds
  now use the tile.
- Provenance: lettering generated with Magnific (Magnific One, KOOMPI brand kit, the official KOOMPI logo
  and the app icon as references; creation "REMOTE" option 1 of 4), traced to vector with potrace; the
  icon in the lockups is the official-geometry `koompi-remote-icon.svg`, not the AI-drawn one.
- In the app: title bar = the app icon tile at 32 px, then REMOTE at 16 px cap, in both themes;
  Settings › About shows the full lockup and the official KOOMPI logo, so the master brand still
  appears in the app.
