---
version: 1
slug: "apps-desktop-src"
primary_target: "apps/desktop/src"
related_targets: []
---

# Surface brief: KOOMPI Remote desktop app shell

Scope: the whole desktop UI in `apps/desktop/src` (Home, session tab and dock, host banner,
incoming dialog, password and warning states, Settings, address book, toasts). Mode: **Operate**.

Audience and job: families, school IT staff, support teams and remote workers, many
non-technical and Khmer-speaking; give help (read out my ID) or help someone (enter an ID,
connect), then work on the remote screen with safety always visible.

Owner answers (2026-12-10): first screen = my ID and Connect as two equal halves, devices below;
session dock one click: End session, Chat, Screen & quality, Keyboard & clipboard; must not feel
slow on KOOMPI laptops, must not make Khmer hard to read, must not hide safety info.
Mobbin references: Apple Home (glass tiles, active state turns solid); call apps (one centred
floating bottom bar with labelled icons, End set apart in red).

## Direction contract

THESIS: KOOMPI Remote as Khmer lacquerware in KOOMPI's own colours: a flat Remote Navy body under
clear-coat glass, with a single Saffron accent spent only on trust (your ID, live connections, verified
keys). It refuses the category default: a light utility window with a sidebar, an address bar and red
accents everywhere.

OWN-WORLD: Follows KOOMPI brand guidelines 1.0 (owner-supplied, 2026-12-10). Flat Remote Navy #0B1F45
ground under the faint full-window Kbach lattice (owner decision 2026-12-10: Kbach stays, under the brand's pattern rules: tone on tone, one flat colour, static, never behind text; dark Paper ~4% on Remote Navy, light Stone ~35% on Canvas, kept faint at the owner's request; all text sits on surfaces, so the lattice shows only in gutters). No gradients anywhere. Clear-coat glass panels as a
tone shift; opaque KOOMPI Navy #0E2A52 where transparency is reduced or on Linux. Session surround
Night #08101C. Text Paper #FBFBF9, muted Paper 66 %, Mist #7A8391 for captions only. Saffron #F2A93B,
flat, at most ~5 % of a layout, only on ID numerals, verified shield, live-tile inlay hairline,
host-banner rim and live tab dot; never on light grounds. Primary = Remote ivory
#FBF7EE pill with Remote Navy text, 44 px. Focus ring Signal Cyan #38A7C8. Status (software only):
#12805C online, #B4590A warning, #C81E3A danger (End, alarms); dark-mode text tints derived in the same
hue. Lexend for Latin, Kantumruy Pro for Khmer (line-height 1.8+); IDs in Lexend with its proportional digits (Lexend has no tabular figures and the brand allows one typeface per script). Radii: tags 6, panels
16, buttons pills; shadows only on floating things. Light theme: Canvas #F4F4F1 ground, Paper surfaces,
Ink #0B1626 / Slate #465161 text, Remote Navy primary; Saffron only on navy-filled elements (host
banner card, shield chip). Logo: title bar = mark + REMOTE wordmark drawn in the KOOMPI lettering (navy: plain star at the official
KOOMPI logo proportions; light: app icon tile 32 px) (owner decision; Magnific
lettering traced to vector, never a font); Settings › About shows the official KOOMPI logo + divider + REMOTE (white on dark, Charcoal on light, 24 px minimum); app icon = ivory star on Remote Navy tile with a Saffron
pointer in the star's centre opening. Colour lives only inside plates (thumbnails, remote screen).

STORY: On opening, anyone sees they can get help (read out the saffron ID) or help someone (type an
ID, Connect), and that saved computers are one click away. In a session they work on the remote
screen while one slim glass dock, in its own band below the screen, holds Screen, Keyboard, Chat and, set
apart, End. Whenever someone is on their computer, a saffron-rimmed banner says who, what they may
do, and how to stop it.

FIRST VIEWPORT: Glass title strip (48px): star mark + REMOTE wordmark, tabs (only once a session exists), online status with saffron
shield, settings; on macOS the native traffic lights sit inside the strip. Below, compact notices when
needed (offline first, then permissions), then one Connect surface in two equal columns split by an
inset neutral hairline: left "Get help" with the ID at ~64px in Saffron,
copy (muted ••• ••• ••• until an ID exists), unattended-access list row; right "Help someone" with the ID field, Use password, and the ivory
Connect pill (primary action). Below, "Your devices" (Recent / Address book, "+" Add device in the header): online tiles solid with
a straight saffron inlay hairline and a labelled status, offline tiles translucent and dimmer,
restyled in place; a boxless empty state. More from KOOMPI editorial cards (16:9 art, name, tagline) under devices, which Home scrolls to, from the first launch. No Home
dock (owner feedback on the real first run, Apple-informed). Session:
remote canvas on Night, fitted above the dock's band so nothing covers it; glass dock bottom centre: Screen, Keyboard,
Chat, a separator and gap, then End in red.

FORM: Lacquer & Gold Leaf, position 5 of the ordered grounded list; seed:e6d1028774540420.
Signature move: a single Saffron inlay marks trust and liveness and nothing else. Raises kept:
destructive action isolated by space (console); bilateral symmetry on Home (labanotation);
colour only inside plates (lexicon); state restyles a tile in place (split-flap).

FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance

## Unresolved
- Glass: the brand kit lists glassmorphism under imagery to avoid; the owner asked for a glass desktop look. Pending the owner's call; glass stays meanwhile.
- Khmer strings for "Get help" / "Help someone" need native review.
