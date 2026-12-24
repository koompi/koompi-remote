"""KOOMPI Remote brand files: KOOMPI's exact star, white, on an orange tile.

Every KOOMPI app has the same icon: the KOOMPI star on a rounded tile, with the space around it that
KOOMPI's official icon has. Only the tile's colour and the name next to it change (product owner, 2026-12-16): OneLab Control is KOOMPI blue,
KOOMPI Remote orange. The geometry is OneLab Control's (koompi-lab assets/brand/make.py): the star
is KOOMPI's own mark rebuilt on its 2040 grid, 576 px wide on the 1024 tile, radius 228. The orange
is #D1450E: white on it reaches 4.6:1, the 4.5:1 the KOOMPI apps list asks of every app's colours.
Until then the icon was an ivory star on Remote Navy with a Saffron pointer in its centre.

Writes, in src/assets/brand:
  koompi-remote-icon.svg           app icon, tile filling the canvas (Windows, Linux, web, in-app)
  koompi-remote-icon-macos.svg     macOS, on Apple's grid (an 824 px tile on 1024, radius about 185)
  koompi-remote-logo-charcoal.svg  full logo for light grounds: the icon, then REMOTE in Charcoal
  koompi-remote-logo-white.svg     full logo for dark grounds: the icon, then REMOTE in Paper

Run from apps/desktop:  python3 scripts/brand.py && scripts/brand-icons.sh
"""

import math
import re
from pathlib import Path

BRAND = Path(__file__).resolve().parents[1] / "src" / "assets" / "brand"

ORANGE = "#D1450E"  # KOOMPI Remote's colour (the KOOMPI apps list's accent)
CHARCOAL, PAPER = "#343434", "#FBFBF9"  # REMOTE on light and on dark grounds


def mix(colour, towards, amount):
    a = [int(colour[i : i + 2], 16) for i in (1, 3, 5)]
    b = [int(towards[i : i + 2], 16) for i in (1, 3, 5)]
    return "#%02X%02X%02X" % tuple(round(x + (y - x) * amount) for x, y in zip(a, b))


# The tile runs a little lighter to a little darker, top to bottom, as OneLab Control's does.
TOP, BOTTOM = mix(ORANGE, "#FFFFFF", 0.12), mix(ORANGE, "#000000", 0.12)

# ── The KOOMPI star on its 2040 grid (one quarter; mirrored three times) ──
E, RHO, R = 957, 272, 1478.5  # gap edge, inner corner radius, arc radius
PETAL = f"M{E} 0V{E - RHO}A{RHO} {RHO} 0 0 1 {E - RHO} {E}H0A{R} {R} 0 0 0 {E} 0Z"
MIRRORS = ["", "translate(2040 0) scale(-1 1)", "translate(0 2040) scale(1 -1)", "translate(2040 2040) scale(-1 -1)"]
# As KOOMPI's official icon: a 72 px star on a 128 px tile, 56.25 % (owner, 2026-12-24; 872, 85 %, before).
STAR_SIZE = 576
STAR_TRANSFORM = f"translate({512 - STAR_SIZE / 2:g} {512 - STAR_SIZE / 2:g}) scale({STAR_SIZE / 2040:.6f})"
TILE_RADIUS = 228


def star():
    return "".join(f'<path d="{PETAL}"' + (f' transform="{m}"' if m else "") + ' fill="#fff"/>' for m in MIRRORS)


def icon_body(margin, radius, gradient="bg"):
    """The tile and the star, on a 1024 canvas."""
    size = 1024 - 2 * margin
    m, r = margin, radius
    return f"""<defs><linearGradient id="{gradient}" x1="0" y1="0" x2="0" y2="1">
    <stop offset="0" stop-color="{TOP}"/><stop offset="1" stop-color="{BOTTOM}"/></linearGradient></defs>
  <path fill="url(#{gradient})" d="M{m + r} {m}H{1024 - m - r}A{r} {r} 0 0 1 {1024 - m} {m + r}V{1024 - m - r}A{r} {r} 0 0 1 {1024 - m - r} {1024 - m}H{m + r}A{r} {r} 0 0 1 {m} {1024 - m - r}V{m + r}A{r} {r} 0 0 1 {m + r} {m}Z"/>
  <g transform="translate({m} {m}) scale({size / 1024:.6f})"><g transform="{STAR_TRANSFORM}">{star()}</g></g>"""


def icon(margin, radius):
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <title>KOOMPI Remote</title>
  {icon_body(margin, radius)}
</svg>
"""


def lockup(word_colour):
    """The full logo: the icon (height 1), a gap of 0.3, then REMOTE at a cap height of 0.5,
    centred (owner decision 2026-12-10). The lettering is remote-wordmark.svg, unchanged."""
    source = (BRAND / "remote-wordmark.svg").read_text()
    vx, vy, vw, vh = (float(v) for v in re.search(r'viewBox="([^"]+)"', source).group(1).split())
    inner = source[source.index(">") + 1 : source.rindex("</svg>")].replace("currentColor", word_colour)
    height, gap, cap = 1000, 300, 500
    scale = cap / vh
    width = math.ceil(height + gap + vw * scale)
    word = f'<g transform="translate({height + gap} {(height - cap) / 2:g}) scale({scale:.6f}) translate({-vx:g} {-vy:g})">{inner}</g>'
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}">'
        f"<title>KOOMPI Remote</title>"
        f'<g transform="scale({height / 1024:.6f})">{icon_body(0, TILE_RADIUS)}</g>{word}</svg>\n'
    )


def main():
    (BRAND / "koompi-remote-icon.svg").write_text(icon(0, TILE_RADIUS))
    (BRAND / "koompi-remote-icon-macos.svg").write_text(icon(100, 185))
    (BRAND / "koompi-remote-logo-charcoal.svg").write_text(lockup(CHARCOAL))
    (BRAND / "koompi-remote-logo-white.svg").write_text(lockup(PAPER))
    print(f"wrote {BRAND}: icon {ORANGE} ({TOP} -> {BOTTOM}), macOS icon, two full logos")


if __name__ == "__main__":
    main()
