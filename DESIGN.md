---
name: KOOMPI Remote
description: A sibling of OneLab Control: HeroUI's neutral greys, Remote's orange for action and trust, and a washed photo of Cambodia behind the window.
colors:
  remote-orange: "#D1450E"
  remote-orange-lift: "#F47249"
  accent-hover: "#C23600"
  background-light: "#F5F5F5"
  surface-light: "#FFFFFF"
  surface-secondary-light: "#EFEFF0"
  surface-tertiary-light: "#EAEAEB"
  foreground-light: "#18181B"
  muted-light: "#575760"
  background-dark: "#060607"
  surface-dark: "#18181B"
  surface-secondary-dark: "#232325"
  surface-tertiary-dark: "#262728"
  foreground-dark: "#FCFCFC"
  muted-dark: "#9F9FA9"
  night: "#0D0D0F"
  mist: "#7F7F87"
  success: "#12805C"
  warning: "#B4590A"
  danger: "#C81E3A"
  danger-hover: "#B30F30"
  success-on-dark: "#47A781"
  warning-on-dark: "#DC7E3D"
  danger-on-dark: "#FF5F69"
  charcoal: "#343434"
  white: "#FFFFFF"
  stage-foreground: "#E8E8E8"
typography:
  display-id:
    fontFamily: "Lexend Variable, Lexend, Kantumruy Pro Variable, Kantumruy Pro, Noto Sans Khmer, system-ui, sans-serif"
    fontSize: "clamp(2.25rem, calc((100cqi - 3.5rem) / 5.9), 4rem)"
    fontWeight: 500
    lineHeight: 1
    letterSpacing: "0em"
  id-field:
    fontFamily: "Lexend Variable, Lexend, Kantumruy Pro Variable, Kantumruy Pro, system-ui, sans-serif"
    fontSize: "1.75rem"
    fontWeight: 500
    letterSpacing: "0.02em"
  title:
    fontFamily: "Lexend Variable, Lexend, Kantumruy Pro Variable, Kantumruy Pro, system-ui, sans-serif"
    fontSize: "1.125rem"
    fontWeight: 500
    lineHeight: 1.5
  body:
    fontFamily: "Lexend Variable, Lexend, Kantumruy Pro Variable, Kantumruy Pro, Noto Sans Khmer, Khmer OS System, Khmer Sangam MN, system-ui, sans-serif"
    fontSize: "14px"
    fontWeight: 400
    lineHeight: 1.43
  body-km:
    fontFamily: "Kantumruy Pro Variable, Kantumruy Pro, Noto Sans Khmer, Khmer OS System, sans-serif"
    fontSize: "14px"
    fontWeight: 400
    lineHeight: 1.8
  label:
    fontFamily: "Lexend Variable, Lexend, Kantumruy Pro Variable, Kantumruy Pro, system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 500
  caption:
    fontFamily: "Lexend Variable, Lexend, Kantumruy Pro Variable, Kantumruy Pro, system-ui, sans-serif"
    fontSize: "12px"
    fontWeight: 400
rounded:
  tag: "6px"
  plate: "8px"
  tab: "10px"
  field: "12px"
  panel: "16px"
  pill: "9999px"
  app-icon-32: "7px"
spacing:
  hairline: "1px"
  xs: "4px"
  sm: "8px"
  md: "12px"
  lg: "16px"
  panel: "20px"
  page: "24px"
  panel-roomy: "32px"
  page-wide: "40px"
  dock-gap: "6px"
  dock-height: "40px"
  titlebar-height: "48px"
components:
  button-primary:
    backgroundColor: "{colors.remote-orange}"
    textColor: "{colors.white}"
    rounded: "{rounded.pill}"
    height: "44px"
    typography: "{typography.label}"
  button-primary-hover:
    backgroundColor: "{colors.accent-hover}"
  button-primary-disabled:
    textColor: "{colors.muted-dark}"
    rounded: "{rounded.pill}"
    height: "44px"
  button-dock:
    textColor: "{colors.foreground-dark}"
    rounded: "{rounded.pill}"
    height: "32px"
    padding: "0 14px 0 12px"
    typography: "{typography.label}"
  button-end:
    backgroundColor: "{colors.danger}"
    textColor: "{colors.white}"
    rounded: "{rounded.pill}"
    height: "40px"
    padding: "0 20px 0 16px"
  button-end-hover:
    backgroundColor: "{colors.danger-hover}"
  panel-glass:
    backgroundColor: "{colors.surface-dark}"
    textColor: "{colors.foreground-dark}"
    rounded: "{rounded.panel}"
    padding: "20px"
  panel-home-light:
    backgroundColor: "{colors.surface-light}"
    textColor: "{colors.foreground-light}"
    rounded: "{rounded.panel}"
    padding: "20px"
  notice:
    rounded: "{rounded.panel}"
    padding: "6px 12px 6px 16px"
    typography: "{typography.body}"
  tile-live:
    backgroundColor: "{colors.surface-secondary-dark}"
    textColor: "{colors.foreground-dark}"
    rounded: "{rounded.panel}"
  tile-quiet:
    textColor: "{colors.muted-dark}"
    rounded: "{rounded.panel}"
  input-id:
    textColor: "{colors.foreground-dark}"
    rounded: "{rounded.panel}"
    height: "64px"
    padding: "0 0 0 24px"
    typography: "{typography.id-field}"
  segment-selected:
    backgroundColor: "{colors.remote-orange}"
    textColor: "{colors.white}"
    rounded: "{rounded.pill}"
  tag:
    rounded: "{rounded.tag}"
  stage:
    backgroundColor: "{colors.night}"
    textColor: "{colors.stage-foreground}"
---

# Design System: KOOMPI Remote

## Overview

**Creative North Star: "Lacquer & Gold Leaf"**

KOOMPI Remote is OneLab Control's sibling (owner, 2026-12-19: its design should take after OneLab Control's). Behind the window is a photo of Cambodia, the same seven as OneLab Control's, under a heavy wash of the window's own colour that takes on the photo's hue; with no photo, the faint Kbach lattice on HeroUI's plain grey. The neutrals are HeroUI's own, light and dark, as in OneLab Control, and the working surfaces sit on the photo as solid panels in light and clear-coat glass in dark: a tone shift under a blur, never a sheen. One accent, Remote's orange (the app icon's tile), carries the primary action, selection and trust: this device's ID, live connections, verified keys, the host-session banner rim. The two apps are told apart by their colour, as their icons are (OneLab Control is KOOMPI blue). Colour proper lives inside plates (device thumbnails and the remote screen), which sit on Night so the remote desktop's own colours read true.

Until 2026-12-19 the look was "Lacquer & Gold Leaf" (the North Star above): flat Remote Navy with a Saffron trust accent and ivory pills. The layout, shapes, type, glass rules and components below are unchanged from it; only the colours and the backdrop changed (the owner chose to keep Remote's own layout rather than OneLab Control's sidebar).

The system is code-led and built for Operate mode on a desktop window from 900×600 to full HD and up. On a smaller screen (a 1366×768 laptop at 125% leaves about 1090×545 points) the window opens shrunk to fit above the taskbar, so the dock is never hidden; the session view, dialogs and host banner hold at that size and Home scrolls. Home is bilaterally symmetric and holds as few surfaces as it needs: compact notices when something needs attention, one connect surface with two equal columns ("Get help" with the orange ID, "Help someone" with the ID field and the Connect pill) split by an inset hairline, the devices panel below, and under them a "More from KOOMPI" row of editorial cards that Home scrolls to. Home has no dock: Settings is the title strip's gear and Add device is the "+" in the devices header. A session is a remote screen on Night with one floating glass dock: Screen & quality, Keyboard & clipboard, Files, Chat, then End, isolated by space and the only red. Density follows the room Home actually has (container queries on window height), and the thumbnail plates are fitted so the first row of tiles stays whole wherever the layout allows.

Provenance: the direction was rolled with `impeccable concept-seed --scope direction --mode operate` (DIRECTION CONCEPT SEED key 6b874ae3f8f60f97f8fc90372f725173, SEED REFERENCE seed:e6d1028774540420, ASSIGNED INDEX 5, Khmer lacquerware and gold leaf; `--check-seed` reports SEED KNOWN); the owner picked the assigned card. The owner then made the KOOMPI brand guidelines 1.0 binding, which re-coloured the world: gold leaf became Saffron, the ground became flat Remote Navy, gradients went away. On 2026-12-19 the owner re-coloured it again to sit beside OneLab Control: HeroUI's neutrals, Remote's orange in place of Saffron and the navy and ivory pills, and OneLab Control's photos of Cambodia behind the window. Interaction patterns were informed by Apple references found through Mobbin research (Apple Home tiles that restyle in place, call-app floating bottom bars with End set apart, macOS overlay title bars, Settings sidebars).

**Key Characteristics:**
- A photo of Cambodia behind the window under an 85% wash in the window's colour, tinted with the photo's hue (Settings › General › Background: a new one each launch, a chosen one, or none); Night behind the remote screen; no gradients anywhere.
- HeroUI's neutral greys in both themes; one accent, Remote's orange (#D1450E), for the primary action, selection and trust.
- Clear-coat glass on small top-level surfaces, opaque on Linux and when transparency is reduced.
- Kbach lattice behind the window when there is no photo, tone on tone, static, visible only in gutters.
- Lexend for Latin, Kantumruy Pro for Khmer at line-height 1.8; one typeface per script.
- Pills for buttons, 16px panels and tiles, 6px tags; shadows only on things that float.
- State restyles an element in place (a tile turns solid when its device is online).
- In light, Home surfaces are solid white on the washed photo (or grey), told apart by tone and spacing, with no border, shadow or blur at rest, like OneLab Control's content cards.

## Colors

HeroUI's neutral greys with one warm accent, Remote's orange, as OneLab Control is HeroUI's greys with KOOMPI blue. Status hues are reserved for software state. Values are in `apps/desktop/src/styles/theme.css`; what the theme does not set is HeroUI's own default.

### Primary
- **Remote Orange** (#D1450E, the app icon's tile): the primary action (Connect, white text 4.6:1, hover #C23600), the selected segment and Settings section, switches and radios, and trust: this device's ID numerals, the verified shield (orange with a white check), the 2px live inlay on online tiles, the host-banner rim and the live dot on a session tab. The same orange in both themes.
- **Orange on dark** (#F47249): the same hue lifted for trust text on dark grounds (the ID numerals: 6.2:1 on the dark surface, 7.1:1 on the dark background). On white the ID is the orange itself (4.6:1, at display size).

### Neutral
- **HeroUI's greys**, light: background #F5F5F5, surfaces white, #EFEFF0 and #EAEAEB, text #18181B. Dark: background #060607, surface #18181B (also the glass tint at 70% under blur, docks at 88%, and the opaque fallback), #232325 and #262728, text #FCFCFC. Borders, separators, fields, focus ring (the accent) and the modal scrim are HeroUI's.
- **Grey text**: #575760 in light, a step darker than HeroUI's #71717A, as OneLab Control uses over its photos: quiet tiles and the segmented control sit on grey tones where HeroUI's fell to 4.1–4.4:1; this keeps every line at 4.5:1 or more. Dark keeps HeroUI's #9F9FA9. Both take the photo's hue at low chroma.
- **Night** (#0D0D0F): the session stage, and thumbnail plates in dark; neutral, so the remote desktop's own colours read true.
- **Mist** (#7F7F87): decorative captions only; never body text.
- **Charcoal** (#343434): the official logo on light grounds, and the REMOTE wordmark beside it in the About lockup.
- **The photo's tint:** with a photo, the wash and the glass take on its hue at low chroma (Angkor Wat 12°, Banteay Srei 42°, Bayon 250°, Royal Palace 80°, Ta Prohm 125°, Tonle Sap 235°, Sugar palms 110°; the same as OneLab Control), at HeroUI's own lightness so text keeps its contrast. Buttons, selection, trust and status never take it.
- Lines inside a Home surface (the centre hairline, the rule above the unattended row, a tile's rim on a white panel) are a soft hairline: the text colour at 6% in light, white at 10% in dark.

### Product accents
- "More from KOOMPI" draws each product as the official KOOMPI star on a tile in that product's own brand accent, with a star colour the data must hold at 4.5:1 or better. These accents are content, not system tokens, and appear nowhere else in the chrome except the same tiles on the KOOMPI products page.

### Status
- **Success** (#12805C), **Warning** (#B4590A), **Danger** (#C81E3A) are fills, dots and icons. On dark grounds, text and the small glyphs beside it use lifted tints in the same hue: #47A781, #DC7E3D, #FF5F69 (all at least 4.8:1). Status titles stay in the main text colour; the hue goes on the icon.

### Named Rules
**The One Orange Rule.** Orange is the action, the selection and trust. Nothing decorative is orange, and the photo's tint never touches it.

**The Red Means Stop Rule.** Danger red is for hanging up and identity problems only. A mistyped field is a nudge and shows amber; the invalid ring is remapped from danger to warning.

**The Colour In Plates Rule.** Chroma lives inside plates (thumbnails, the remote screen, and the card art and product tiles in "More from KOOMPI", which are plates of another product's world). The chrome around them stays HeroUI's greys, the orange and status.

## Typography

**Latin Font:** Lexend Variable (bundled, OFL)
**Khmer Font:** Kantumruy Pro Variable (bundled, OFL), falling back to Noto Sans Khmer, Khmer OS System, Khmer Sangam MN
**Label/Mono Font:** none by design; IDs and numbers are Lexend

**Character:** Lexend's open, even letterforms carry the brand's plain friendliness; Kantumruy Pro gives Khmer the same weight and rhythm. Weights are 400 for text, 500 for headings and labels, 600 for small emphasis. Both faces are bundled so they work offline under `font-src 'self'`.

### Hierarchy
- **Display ID** (500, clamp 36px to 64px by the half's width, line-height 1): this device's address on Home, in the trust colour, never wrapping; 40px on a short Home.
- **ID Field** (500, 28px, letter-spacing 0.02em; 22px on a short Home): the remote ID input in "Help someone".
- **Title** (500, 18px, at every Home size): the section titles "Get help", "Help someone" and "Your devices", one clear step above the 14px body; tile names are 16px 500.
- **Body** (400, 14px): the window's base size; helper lines, notice text and the unattended row.
- **Label** (500, 13px): tabs, dock buttons, tile meta.
- **Caption** (400, 12px): counts, stats, field labels in popovers.

### Named Rules
**The Khmer Line Rule.** Under `lang="km"` every size runs at line-height 1.8, including HeroUI parts with fixed line boxes (chips, toast and alert titles, card titles). Fixed-height controls still fit: 14px at 1.8 is 25.2px inside a 32px control.

**The No Tracking On Khmer Rule.** Khmer never gets letter-spacing or uppercase; both break the script. The rule is unlayered so it beats utility classes. Latin uses neither as a labelling device either.

**The Khmer Floor Rule.** Khmer body text never drops below 14px: tile meta, 13px in English, runs at 14px under `lang="km"`.

**The One Face Per Script Rule.** Numerals are Lexend too. Lexend has no tabular figures, so IDs read by their three-digit groups rather than by column alignment; the `tabular` utility marks numeric runs and only takes effect in a fallback face.

## Layout

The window is a vertical stack: a 48px glass title strip (the brand mark and REMOTE wordmark, the tab list, network status, settings), the host-session banner when someone is on this device, then the active panel. The tab list (Home plus one tab per session) is hidden until a session exists. On macOS the strip is an overlay title bar: the native traffic lights sit at x 18, y 26 (centred on the 48px strip) and the strip starts 82px in; Windows and Linux keep native decorations; in full screen the strip is hidden.

Notices sit in their own row above Home, aligned with the page (16px top, 12px when the window is 808px tall or less; 24px sides, 40px wide), and the row goes when there is none. Home itself is a size container (`kr-home`) below them, so its rhythm follows the room left after the strip, any notices and any banner. Every Home surface shares one inner padding, and surfaces stack 16px apart:
- **Default**: page padding 24px; surfaces padded 20px. Up to 760px of Home height (the 1180×760 default window) the top tightens to 12px.
- **Wide (≥1100px)**: 40px page sides, 24px surface padding.
- **Tall and wide (≥1100×812)**: 32px top and surface padding.
- **Very tall (≥1100×960, full HD)**: 48px top, 40px bottom and surface padding, 24px between surfaces; pages cap at 1520px above 1680px wide, otherwise 1360px.
- **Short (≤660px, the 900×600 minimum)**: 12px top and bottom, 12px between surfaces, surfaces padded 12px by 20px, the ID at 40px, the ID field 44px, segment tabs 28px.
- **Very short (≤440px, the 900×600 minimum under two notices)**: 8px top and bottom; the helper lines under the column titles leave the layout (kept for screen readers; the notices say the same) and so does the device name (also in Settings).

The connect surface is one surface in two equal columns with no gap, the hairline centred between them and inset to the surface's block padding. The devices grid runs 2, 3, then 4 columns (at 860px and 1140px) with 16px gaps, 24px when wide. The devices panel takes the room left and no more (never below 11rem); its tiles or table scroll inside it, with a flat rule at whichever edge has more content. Thumbnail plates are fitted to that room (`plateFit.ts`): they grow up to 4:3 when everything fits, stay 16:9 when the first row fits, and shrink (to a 32px floor) so the first row's names, status and addresses show at rest. With nothing in it the panel fills the room and centres its empty state.

"More from KOOMPI" sits under the devices panel as a storefront row (owner, 2026-12-11, after the App Store's editorial rows): a Home surface with a header (title, See all) over a shelf of editorial cards, each a 16:9 illustration with the product name and a two-line tagline under it. Home scrolls to it (owner's choice): connect and devices keep the first screen exactly as before, and the strip follows them, below the fold on most windows and in view on tall ones. Where the first screen ends inside the strip, it ends above it, just under its whole header row (a cue to scroll), or at least 32px into the art; never through the header or on a sliver of art (`plateFit.ts` lifts the strip by trimming the plates at most 24px, or lowers it by letting the panel grow, whichever moves less). The track is CSS scroll-snap, so trackpad swipes are native; while cards overflow, a 40px round arrow floats on the art's centre line at each end that has more (dock fill under the blur, float shadow), and the next card peeks; no autoplay, no page dots. It keeps the same spacing as every other surface (owner, 2026-12-10): the page gap above it, the shared surface padding and an 18px title in a 36px header row; cards stretch to the surface's inner edges while they fit (300px each once they overflow), 20px apart. It shows from the first launch, offline and during setup included, because the built-in list needs no server (owner, 2026-12-10); only its once-a-day online refresh waits until Home is ready (online, an address shown, no permission notice). It can't be hidden: KOOMPI promotes its products here (owner, 2026-12-12), so there is no Hide and no Settings switch.

### Named Rules
**The Mirrored Halves Rule.** Getting help and giving help are equal: two columns of equal width and weight in one surface, never a primary/secondary pair.

**The First Row Wins Rule.** Spare room goes to the devices panel's first row before anything optional: plates shrink to keep names, status and addresses whole, and "More from KOOMPI" waits below the fold rather than take their room (the plates give up at most 24px, only so its header can show whole at the fold).

**The Reserved Band Rule.** The session dock sits in a band of its own under the remote screen, and the remote screen is fitted above that band, so the dock never covers any of it: a Windows taskbar or macOS Dock on the remote computer stays clickable (owner, 2026-12-11). Toasts stack just above the band while a session shows. Home has no dock.

## Elevation & Depth

Depth is tonal first. Surfaces are flat at rest and get a 1px edge (the text colour at 8%, fields at 14% to 16%) instead of a shadow. Home's surfaces in light go further: solid white on the washed photo (or grey) with no edge at all (the 1px border stays, transparent, so both themes share one geometry). Glass separates raised surfaces from the photo (or the lattice) by a tone shift and a blur (14px, saturate 1.2), never by sheen or glow. Only things that float cast a shadow: docks, popovers, dialogs, toasts and the host banner.

### Shadow Vocabulary
- **Surface edge** (`box-shadow: 0 0 0 1px` text colour at 8%): cards and panels at rest.
- **Overlay** (`0 0 0 1px` text colour at 10%, HeroUI's own overlay shadow): popovers and dialogs.
- **Float** (`0 20px 48px -24px` black at 70% in dark; `0 16px 40px -20px` the text colour at 35% in light): docks and the host banner.

### Named Rules
**The Floating Things Rule.** A shadow means the element floats above the page. Nothing that sits in the flow casts one.

**The Solid At Rest Rule.** In the light theme a Home surface (notices, the connect surface, the devices panel) is plain white on the washed photo or the grey: no border, shadow or blur at rest. Tone and spacing separate it; lines inside it are the text colour at 6%.

**The Small Glass Rule.** Only small top-level surfaces blur (the title strip, the Home surfaces in dark, the session dock, the host banner). Parts that sit on glass use the glass tint without their own blur, so blur never stacks, and blur is never animated. On Linux (`html[data-platform="linux"]`, WebKitGTK) and under `prefers-reduced-transparency`, every glass surface becomes opaque (HeroUI's dark surface, white in light, tinted with the photo's hue).

## Shapes

Three radii carry the form language: pills for every button, segmented control and dock; 16px for cards, panels, tiles, popovers, dialogs, toasts and the large ID field; 6px for tags, chips and the trust chip. Between them, plates inside tiles are 8px, title-strip and Settings tabs 10px, ordinary fields and list-style rows 12px. The 32px app icon keeps its own 7px corner.

The live inlay is a straight 2px band inside the top rim of an online tile, stopping 16px from each side where the corners begin to curve. Lines are hairlines (1px) throughout; there are no hard offset shadows and no thick borders.

## Components

### Buttons
Calm, round and labelled; the eye finds the one orange pill.
- **Shape:** full pill (9999px).
- **Primary:** Remote's orange with white text in both themes (4.6:1); 44px tall, 16px 500 with a trailing arrow (Connect). Hover shifts the tone a step.
- **Primary, disabled** (Connect while offline): the same pill in the address field's own tone and edge, with its label and arrow muted, at full opacity, so it reads "not ready yet" and sits with the field; never a washed-out primary.
- **Dock buttons:** ghost pills 32px tall, icon plus a short 13px label (Screen, Keyboard, Files, Chat; the full name stays the accessible name and the popover's title), never icon-only; the button whose popover is open wears the default tint.
- **End / danger:** the danger fill with white text (5.7:1), 32px in the session dock, 36px in the host banner. It is the only red in a dock.
- **Secondary / ghost:** HeroUI secondary and ghost variants in the theme's tones; compact inline actions are 36px.
- **Icon buttons:** round secondary buttons (the copy-ID button is 40px; Add device, the "+" in the devices header, is 36px).

### Chips and Tags
- **Style:** 6px radius tags; small state chips on glass ("View only", the unattended state) use the glass tint without blur, 24px tall pills.
- **State:** a selected filter tag is a solid accent pill.

### Device Tiles (signature)
Apple Home-style tiles that restyle in place.
- **Live** (online): solid (HeroUI's secondary surface in dark, white in light), the orange 2px inlay along the top, the name in 16px 500, a success dot with the word for the state.
- **Quiet** (offline or unknown): translucent (clear in dark, HeroUI's tertiary grey at 50% in light), plate dimmed to 55% to 62% and desaturated, the name muted at 400, a hollow ring beside the state word. Hovering a quiet tile lifts its plate to 85%.
- **Plate:** 8px corners, Night (dark) or HeroUI's tertiary grey (light), thumbnail or OS glyph (its label in the full text colour, since a quiet tile dims the whole plate); transitions run 160ms on the lacquer ease.
- **One target:** the whole tile connects, not only the plate (the plate's button stretches a layer over the tile; only the ⋮ menu sits above it). Hover lifts the tile 4% toward the text colour, pressing 8%; tone only, no scale. Keyboard focus rings the whole tile. Right-click anywhere on a tile opens its actions menu at the pointer, the same menu as ⋮.

### Home Surfaces
- **Corner Style:** 16px.
- **Background:** dark, the glass tint (HeroUI's dark surface at 70%, tinted with the photo) under a 14px blur with a 1px rim at 10%, opaque fallback as above; light, plain white with no rim and no blur.
- **Shadow Strategy:** none at rest.
- **Internal Padding:** one padding for every surface, following the Home rhythm tiers (20, 24, 32, 40px; 12 by 20px when short).
- **Address hint:** the ID field's placeholder (`123 456 789`) is regular weight and a step lighter than muted text (the text colour at 60% on white, white at 50% on the dark field; both 4.5:1 or more), so it never reads as an address already typed in.
- **Connect surface:** "Get help" (title, helper line, the ID with its copy button, the device name, unattended access) and "Help someone" (title, helper line, the ID field, Use password, Connect) as two columns, split by the inset Home hairline. Before there is an address, muted dots (`••• ••• •••`, 45% of the muted colour) hold the ID's place, so nothing moves when it arrives.
- **Unattended access:** a list-style row at the foot of "Get help": the Home hairline above it, then a 44px ghost row (lock icon, name, state in the muted colour, chevron) whose text aligns with the column.

### Notices
Compact HeroUI alerts in a row above Home, at most two, most urgent first: the server can't be reached (Settings, Try again), then on macOS the screen permissions still missing (Later, Open System Settings), then an update ready to install (Updates, below), which waits its turn when two are showing. Each is a Home surface 56px or more tall: icon, one line of title, one short line of detail, small pill actions at the end. Problems are warning alerts: the title stays in the text colour and the warning hue is on the icon. News (an update) is a default alert, its icon in the text colour too. The row is a polite live region.

### Empty State
No box of its own: a 28px line icon, a 16px 500 title, one sentence in the muted colour and a quiet ghost Add device, centred in the room the devices panel gives it. It is a size container, so the icon, then the action, give way only when the room cannot hold them.

### More from KOOMPI
The lowest-priority thing on Home: a storefront row under the devices panel that Home scrolls to (layout under Home rhythm).
- **Data:** one JSON list shared by every KOOMPI app (schema `docs/koompi-apps.schema.json`, built-in copy `src/data/koompi-apps.json`, read by `lib/koompiApps.ts`); the app hides its own entry. An optional online copy on koompi.com replaces it only when it validates.
- **Safety:** everything from the network is untrusted: checked field by field (KOOMPI names, `#RRGGBB` colours, star on accent at 4.5:1 or better, https koompi.com links only, short taglines without control or bidi characters), rendered as text, no remote images. Links open in the default browser.
- **Cards:** one HeroUI Card per product with no frame of its own: the art (16px corners, a 10% hairline inside the edge so dark art keeps its corners on a dark surface and light art on white), then the name in Lexend 500 at 16px (like a device name, a clear step under the 18px section title) with a muted ↗ (it opens the browser), then the tagline at 14px in the muted colour, two lines at most. The whole card is one link-button; on hover the art leans in (scale 1.04 over 480ms) and the ↗ brightens; focus rings the whole card (2px at a 4px offset). No label above the name: the brand bans spaced-out uppercase, and Khmer has no capitals.
- **Card art:** editorial illustrations bundled with the app, by id (`assets/koompi-apps/`, 960×540 WebP, about 35 to 115 KB each), never downloaded. Cambodian scenes in daylight or lamplight, ink linework and flat colour with a paper grain, mostly paper neutrals and navy with the product accent as a small detail; no letters. Every laptop is KOOMPI hardware: charcoal, never a bright colour, with the KOOMPI star on the lids we can see (Lab's front laptops, Cloud's laptop), composited from the official star file in the lid's perspective and a little lighter than the lid, like a debossed mark; a laptop seen from the screen side (OS) has a deep chin with the KOOMPI wordmark from the official logo file in light grey, as on KOOMPI's own laptops. The star and wordmark are never redrawn, retyped or generated. Lab: a school computer lab, a student's hand up. Cloud: a developer at dusk beside a small server rack, a pagoda roof outside. OS: a student at a laptop on a shaded balcony. Made with Magnific One and the KOOMPI brand kit (2026-12-11); real classroom photographs can replace them later.
- **Product tiles:** the official KOOMPI star in the entry's star colour on its brand accent, drawn rather than downloaded. A card whose entry has no bundled art (one the online list added) shows its tile at 72px, centred on a plain tone plate.
- **See all** opens the KOOMPI Products page (below).
- **Visibility:** from the first launch (offline and setup included; only the online refresh waits for Home to be ready), below connect and devices; always shown, never hidden (owner, 2026-12-12).

### Docks (signature)
A call-app-style pill in its own band under the remote screen (6px above and below it), bottom centre, 40px tall, the glass colour at 88% under the blur (HeroUI's dark surface, or white in light, tinted with the photo), float shadow. There is one dock, in sessions; Home has none.
- **Session dock:** identity (name, verified shield, view-only chip, stats at 1440px and wider in a fixed 176px slot held from the start, because Lexend's digits are proportional and a slot sized to its text moved every button each second), a separator, Screen & quality, Keyboard & clipboard, Files (with a badge counting files waiting or moving), Chat (with an unread badge), then a wider gap and rule and End in red. Panels open as popovers above it and stop 56px below the window top.
- **No tucking** (owner, 2026-12-11): the dock used to float over the remote screen and slide down to a 16px lip, but it came back whenever the pointer neared the bottom edge, which is exactly where a Windows taskbar is, so reaching for the taskbar brought the dock over it. Now it simply stays in its band. Holding Escape for one second hands the keyboard back from the remote screen; a tap passes Escape through.

### Host Session Banner (signature)
Whenever someone is on this computer: a floating dark island (always dark themed, solid HeroUI dark surface in light) with an orange rim and float shadow, saying who, what they may do (the Control, Clipboard and Files switches), and offering Send files, Chat and End. Host sessions have no tab, so the banner's Chat button (with the unread count as a badge, like the dock's) and the new-message toast are where the person at this computer opens the chat drawer; the drawers mount outside the tabs (`HostChatDrawers`). When KOOMPI Remote is minimized or behind other windows, which is usual for the person being helped, a new message also shows as a system notification (the sender's device name over the message), and the taskbar button flashes or the Dock icon bounces; clicking the notification brings the window back with that chat open. The window never jumps forward by itself for a message.

### Files
Files go both ways, viewer to host ("send a file to PC1") and host to viewer, under one grant: the host's Files permission (docs/ARCHITECTURE.md §3.1). Rust moves the bytes and saves received files in Downloads, never opening them; the UI shows where each file is (`app/files.ts`, `features/session/FilesPanel.tsx`).
- **Dock button:** Files sits between Keyboard & clipboard and Chat, the same ghost pill with a folder icon and the short label. Its badge counts files waiting or moving in either direction, in the accent like Chat's unread count, and the accessible name carries the count ("Files (2 in progress)").
- **Panel:** one panel, the same in two places: the dock's popover (above the dock, capped 56px below the window top and scrolling over the flat edge band, like Keyboard & clipboard) and a popover under the host banner's Send files. 24rem wide. A header row holds the title and the panel's one primary pill, Send files… (the system's file picker, opened by Rust), with a single muted hint under it: the viewer's says files can also be dragged onto the remote screen, the host's says files sent to them go to Downloads. Then the files, newest first, one list-style row each: a 32px round tone chip with an upload or download arrow (the direction at a glance; a file glyph with a tiny arrow inside was too small to read), the name shortened in the middle so its extension always shows (the full name is the tooltip), and one muted line under it: Waiting · size; Sending or Receiving · 1.2 MB of 2.4 MB over a small accent progress bar; Sent · size; Saved to Downloads · size (or "as report (1).pdf"); or, after a small amber warning glyph, why it stopped. The user's own Cancel gets no glyph. Each row has at most one action, at its end: Cancel (a round ghost ✕ with a tooltip) while a file waits or moves, and Show in folder (a small secondary pill that selects the file in Finder or File Explorer, never opens it) once a received file is saved.
- **Empty:** no box of its own: a 24px line icon, "No files yet" and one sentence, centred under the header.
- **Not allowed:** for the viewer, Send files… is disabled and a compact warning alert (a raised hand) names who hasn't allowed files and where they turn it on ("Files at the top of their screen", the banner switch). For the host, the alert says Files are turned off and carries Turn on. Earlier files stay listed under it.
- **Sizes:** KB, MB and GB in steps of 1024, as Windows File Explorer counts them; Latin digits and Latin unit names in both languages, like fps and kbps.
- **Drop overlay:** files dragged from Finder or File Explorer onto a viewer session's remote screen (Tauri's native drag and drop; HTML drops carry no paths there) dim the screen under the modal scrim (Night at 62%, no blur: it is a large area), with a dashed hairline mat 12px inside it and, centred, a small card in the dock's fill with the float shadow: an upload icon on a tone chip, "Drop to send to {name}", then the count and that the files land in the other computer's Downloads. When files aren't allowed, or the session isn't connected, the mat goes solid and faint and the card says why in the panel's words; a drop then does nothing. A drop sends the files and opens the Files panel, which shows the progress. The overlay shows only while the pointer is over the remote screen, so the dock and the title strip never take a drop.
- **Host banner:** a Files switch (folder icon) beside Control and Clipboard, on the same permission path; turning it off stops the session's transfers. Then Send files, a secondary pill like Chat with the same busy badge, opens the panel under it. Clicking a "file received" system notification (Rust shows one while the window is in the background, in the UI's language) opens the same panel, or the dock's for a viewer.
- **Incoming request and Settings:** Transfer files in the request starts on when the viewer asked for it and the default permissions allow it; Settings › Security has it among the defaults. Its hint says the rest: both ways, saved in Downloads, never opened.
- **Toasts:** a received file that is saved gets "{name} saved to Downloads" with who sent it and Show in folder, under the success icon. A file that stops gets "{name} wasn't sent" or "wasn't received" with the translated reason, under the amber warning icon. The user's own sends toast only when they fail; their own Cancel never toasts, nor does the host's own Files switch. While a session's Files panel is on screen its files don't toast, and opening the panel closes the toasts it now repeats.

**The One Toast Per Batch Rule.** Ten files arriving or failing at once make one toast that counts them ("3 files saved to Downloads", with the reason when they share one), updated in place while it shows, never ten.

**The Nudge Not Alarm Rule.** A file that didn't make it is amber, never red: red stays with hanging up and identity problems.

### Updates
KOOMPI Remote updates itself (docs/ARCHITECTURE.md §5.5): Rust checks 10 s after start and every 6 hours, downloads a newer version in the background and verifies it. Nothing installs until the user restarts, and never during a session. The UI keeps the status in the store (`app/updates.ts`) and words every error code.
- **Home notice:** once the update is ready, a notice joins the row above Home, last in line. It shows a circled down arrow, "KOOMPI Remote 0.1.5 is ready" and "Restart KOOMPI Remote to start using it.", then Later and What's new (ghost) and Restart to update (secondary, like every notice action; Connect stays the one orange pill on Home). Later hides it until the app starts again or a newer version is ready.
- **During a session:** while any session (either way) is connected, Restart to update is disabled and the detail line says "Finish your session first." If Rust refuses anyway (`session_active`), the same line shows.
- **Restarting:** pressed, the notice becomes "Restarting to update…" with a spinner in place of the icon until the app closes; on Windows the setup's own progress window takes over. If the install fails after Rust accepted it, an amber notice says why, with Close.
- **Never interrupts:** no dialog and no toast, ever, and nothing over a session. An automatic check that can't reach the server says nothing anywhere.
- **Settings › About:** the first row is "Version 0.1.4", with the updater's state under it and its actions at the end. Before any check, a hint that it checks by itself and asks before installing. Check for updates is a secondary pill with a spinner while it checks. Then "You have the latest version" beside a success check, with "Last checked: 3:05 PM" (or Yesterday, or a date); "Downloading version 0.1.5…" over a small accent progress bar with "12.4 MB of 18.4 MB"; or "Version 0.1.5 is ready" with What's new and Restart to update. Here Restart is an orange pill, the panel's one primary action, and a secondary pill while it waits for a session to end, since a disabled primary would read washed out. A failed check shows why after a small amber warning glyph; offline only when the user asked for the check. The lines run at 14px in Khmer (the Khmer Floor Rule).
- **Gear dot:** while an update is ready, the title strip's Settings gear wears an 8px dot on its top-right shoulder, in the accent like the dock's unread badges (orange), ringed in the ground and static. The gear's name becomes "Settings (update ready)". The dot is not red (nothing is wrong). It shows on every page, sessions included, as the quiet reminder once Later has hidden the notice, and goes with the strip in full screen.
- **Errors** (`UpdateErrorCode`), all amber nudges: offline, "Couldn't check for updates. Check your internet connection."; session_active, "Finish your session first."; bad_signature, "The download couldn't be confirmed as KOOMPI's own, so it wasn't installed."; failed, "The update couldn't be finished." The last two add that KOOMPI Remote will try again later.

**The Ask Before Restart Rule.** An update is news, not an alarm: it waits on Home and in About until the user chooses to restart, and it never restarts the app, interrupts a session or covers the remote screen.

### Report a Problem
A dialog (`features/problems/ReportProblemDialog.tsx`, docs/ARCHITECTURE.md §5.7) that tells KOOMPI what went wrong, even from a computer with no internet. Ways in: *Report a problem…* in Settings › About (its own row, "Something not working?", with a secondary pill) on every system, and Help › Report a Problem… in the macOS menu bar. It opens over whatever is showing, Settings included.
- **Layout:** a medium modal that scrolls inside, with a speech-bubble icon in the accent-soft tile, "Report a problem" and one line saying everything sent can be read first. Then *What happened?* (a 5-row text area that grows by dragging, with the hint "What you were doing, and what happened instead." on the left and a "0 / 2000" counter on the right, red past the limit), *How can KOOMPI reach you?* (phone or Telegram, "Optional."), the *Include my Remote ID* checkbox (off; its line shows the ID, "731 554 208.", so the person knows what it adds) and *See what's sent* (a ghost disclosure, as in Privacy) holding the exact JSON in a sunken mono block. Under them, in 12px muted lines: where it goes and that a report written offline waits (up to 30 days), or in a development build that Send keeps it on this computer; and how many earlier reports are waiting. Cancel (tertiary) and Send (primary) close it.
- **Errors:** "Describe what happened." only after Send with an empty box; too long or too many lines shows at once in the field's error line. The admin refusing a report is a red toast, "Couldn't send the report", and the dialog stays open.
- **After Send:** a success toast, "Report sent" with "Thank you. KOOMPI has it.", or a plain one, "Report saved" with "It will be sent once this computer is online." Never a promise that someone will call back; there is no KOOMPI phone, email or Telegram anywhere in the app until the owner chooses one.

**The Read Before Send Rule.** Everything a report carries is in *See what's sent* before it leaves, the Remote ID only when ticked, and nothing the person didn't write in the dialog other than the app's version, system and the few details listed there.

### Brand Marks
- **Title strip:** the KOOMPI Remote full logo, the REMOTE wordmark at 16px cap height, at least 8px clear. The mark is the app icon tile at 32px, gap 10px, in both themes: the orange tile reads on the dark strip as well as on light grounds. REMOTE is drawn in the KOOMPI wordmark's lettering (geometric heavy monoline capitals, circular O), never typed in a font: `components/RemoteWordmark.tsx`, source `assets/brand/remote-wordmark.svg`, `currentColor` (the text colour: white in dark, near black in light).
- **Settings › About:** the official KOOMPI logo (white in dark, Charcoal in light, 24px tall), a thin divider, then the REMOTE wordmark at the KOOMPI letters' cap height (12px), under the 64px icon; both logo files stay in the DOM and the theme hides one.
- **App icon:** the white KOOMPI star on an orange tile (#D1450E), the star 56.25% of the tile as on KOOMPI's official icon (owner, 2026-12-24), the icon every KOOMPI app shares in its own colour (owner, 2026-12-16; OneLab Control is KOOMPI blue). Until then it was an ivory star on Remote Navy with a Saffron pointer in its centre.

### Photo of Cambodia
Behind the whole window (`components/CambodiaBackdrop.tsx`, `styles/photo.css`), as behind OneLab Control's app (owner, 2026-12-19): one of seven photos of Cambodia (Angkor Wat, Bayon, Ta Prohm, Banteay Srei, the Royal Palace, Tonle Sap, sugar palms), the same files as OneLab Control's, from Pexels (sources and licence terms in `assets/cambodia/README.md`). It fills the window under an 85% wash of the window's own colour, tinted with the photo's hue, so it is only a tint behind the panels and the glass strip. It fades in over 600ms (off under reduced motion), is static and contained, and the session's Night stage covers it, so it never sits behind a remote screen.
- **Settings › General › Background:** HeroUI's RadioGroup of pictures: New each launch (the default; a different photo from the last launch), each photo by name, or No photo (the Kbach lattice on HeroUI's grey). Per computer, kept in the webview's storage like the window's place, not in settings.json. The window behind Settings changes as you pick.
- **Contrast:** measured from rendered pixels on Home, first run and Settings, light and dark, English and Khmer, with no photo and several photos: every line 4.5:1 or more, except "No preview" on an offline device's dimmed plate in dark (3.8:1, from the quiet-tile dimming, unchanged).
- **Licence:** the photos are only ever shown inside the app, under its wash and panels; never offered on their own to save or set as a wallpaper.

### Kbach Lattice
When Background is No photo: a diamond lattice of Kbach flowers behind the whole window (solid flowers at cell centres, outline flowers at corners). Pitch follows the window's short side (55px to 125px). Dark: white at 4% (outlines about 2.4%) on HeroUI's dark background; light: a grey a step darker than the background (#DEDEDF) at 35% (lowered from 7% / 60% at the owner's request, so content leads). It is static, one flat colour, contained so it never repaints, and covered by the Night stage in sessions.

### KOOMPI Products
A page about what KOOMPI makes (`features/products/ProductsView.tsx`), shown in the Home tab in place of Home, so the title strip and tabs stay as they are. Ways in: See all in the "More from KOOMPI" header, View › KOOMPI Products in the macOS menu bar, and See KOOMPI products in Settings › About. Ways out: Back (‹ Home) at the top, Home ⌘1, ⌘[ (Back, as in Safari and Finder), ⌘L, and Add Device. Home stays mounted underneath, so a half-typed address and the devices tab survive the visit. Arriving, focus goes to the page title; leaving, back to See all.
- **Layout:** Home's rhythm and surfaces: the same page padding, one surface for the heading (Back, a 28px title, a one-line lead, "Visit koompi.com ↗") and one per group (Software; For schools; Computers), 16px apart, every word on a surface. Cards run three across down to the 900px window (240px minimum); OneLab, alone in its group, takes the whole row.
- **Cards:** one HeroUI Card per product, tone on tone like device tiles, each a single link-button that opens the product's page in the browser; its foot names the site it opens (koompi.com, koompi.cloud) or, for OneLab, "Get an estimate". Software has its star tile on the product accent, the same as More from KOOMPI; OneLab gets an outline icon on a neutral tile, since only software has a product colour; computers have no tile, and the price leads. Facts are small 6px-radius tags.
- **Content:** the products list, one JSON document with both languages (`lib/koompiProducts.ts`, ARCHITECTURE §6.3): the built-in copy (`data/koompi-products.json`) shows at once, and a copy that super admins edit on KOOMPI's admin replaces it when it validates (at most one download a day, once Home is ready); no remote images. A group with no products has no section. The built-in facts come from koompi.com's own data (December 2026): OneLab Control (renamed from KOOMPI Lab on 2026-12-12), KOOMPI OS and Cloud; KOOMPI OneLab; Ministation, Mini v2 and Monitor with starting prices in US dollars, which point to the website for today's price (no date, since the list can change). Nothing invented: no customers, figures or quotes. Links are https addresses on koompi.com, or koompi.cloud itself for KOOMPI Cloud; they are checked when the list is read and again before opening (`lib/productLinks.ts`), and the opener's scope allows only those hosts.

### Keyboard
Shortcuts people already know from Safari and System Settings (`hooks/useAppShortcuts.ts`), ⌘ on macOS and Ctrl elsewhere: ⌘, Settings; ⌘L the "Help someone" address field from anywhere; ⌘1 Home, ⌘2 to ⌘8 the session tabs in order, ⌘9 the last tab; ⌘[ Back, from the KOOMPI products page to Home. Tooltips show the shortcut beside the name (HeroUI `Kbd`), and the buttons carry `aria-keyshortcuts`.

On macOS the same commands also live in a native menu bar (`app/appMenu.ts`, `src-tauri/src/menu.rs`), in the app's language: KOOMPI Remote (About, Settings… ⌘,, Services, Hide, Quit), File (Connect to Address… ⌘L, Add Device…, Close Window ⇧⌘W), Edit (the system's), View (Home ⌘1, KOOMPI Products, Show Previous/Next Tab ⇧⌘[ ⇧⌘], Enter Full Screen), Session (the dock's buttons in the dock's order: Screen & Quality…, Keyboard & Clipboard…, Files…, Show Chat, then Release Keyboard, then End Session ⌘W, as Safari's Close Tab), Window and Help (Report a Problem…, the same dialog as Settings › About's *Report a problem…*). Menu items use macOS title case; the window keeps sentence case. Items that can't act on the selected tab are disabled, never hidden. Windows and Linux have no menu bar. While the remote screen has the keyboard every key goes to the remote computer and none of these run; holding Escape hands the keyboard back.

### Motion
One entrance (`kr-rise`): rise 4px and fade in over 160ms on `cubic-bezier(0.22, 1, 0.36, 1)`. State transitions run 160ms. Under `prefers-reduced-motion` the entrance and tile transitions are off.

## Do's and Don'ts

### Do:
- **Do** keep Remote's orange for the primary action, selection and trust (ID numerals, the verified shield, the live inlay, the host-banner rim, the live tab dot).
- **Do** make every primary action an orange pill with white text, 44px tall.
- **Do** set Khmer at line-height 1.8 at every size, with no letter-spacing or uppercase.
- **Do** keep all text on surfaces; the photo and the Kbach lattice show only in gutters.
- **Do** keep light-theme Home surfaces plain white at rest, with lines at 6% of the text colour inside them.
- **Do** keep optional content ("More from KOOMPI") below the first screen rather than let it cost the first row of device tiles.
- **Do** restyle a tile in place for state, and always pair a status dot or ring with the state in words.
- **Do** isolate End by space and a rule, and keep it the only red in a dock.
- **Do** give every glass surface its opaque fallback (HeroUI's dark surface, white in light) for Linux and reduced transparency.
- **Do** keep the logo as the official file in one flat colour (white in dark, Charcoal in light), 24px minimum, and the app icon at 32px minimum.

### Don't:
- **Don't** use gradients, sheens or glows anywhere.
- **Don't** tint the orange, the status colours or the remote screen with the photo's hue, or show a photo on its own (to save, or as a wallpaper).
- **Don't** use red for validation; mistyped input is amber.
- **Don't** cast shadows on anything that does not float.
- **Don't** blur large areas, the whole window, stacked glass, or animate a blur.
- **Don't** retype the KOOMPI wordmark, redraw the star, or recolour the logo.
- **Don't** animate the Kbach lattice, put a second colour in it, or let it sit behind text on an opaque surface.
- **Don't** add a second typeface per script for numbers.
- **Don't** put a dock on Home or wash out the primary pill to disable it; disabled Connect wears the field's tone.

## Provenance of shipping rasters

- `apps/desktop/src-tauri/icons/*` (app icons): rendered by `apps/desktop/scripts/brand-icons.sh` (Tauri CLI, ImageMagick, iconutil) from `apps/desktop/src/assets/brand/koompi-remote-icon.svg`, which `scripts/brand.py` draws from the official KOOMPI star vector geometry: a white star 85% of an orange #D1450E tile, 22% radius, the same geometry as OneLab Control's icon. The macOS `.icns` comes from `koompi-remote-icon-macos.svg` on Apple's grid (824px tile). No AI drawing.
- `apps/desktop/src/assets/brand/koompi-logo-charcoal.png` and `koompi-logo-white.png`: KOOMPI's official logo files, unmodified, from the KOOMPI brand guidelines 1.0.
- `apps/desktop/src/assets/brand/remote-wordmark.svg`, `koompi-remote-logo-{charcoal,white}.svg` and `components/RemoteWordmark.tsx` (vector): the REMOTE lettering was generated with Magnific (Magnific One, KOOMPI brand kit, with the official KOOMPI logo and the app icon as references; the first of four results), thresholded and traced to vector with potrace. The icon in the full-logo files is the official-geometry `koompi-remote-icon.svg`, not the AI-drawn one. Proportions (icon height = 1): REMOTE cap height 0.5, gap 0.3.
- `apps/desktop/src/assets/kbach/*.svg` (vector, recorded for completeness): the Kbach Khmer Icon SVG collection by Suon May Sophanith, credited in Settings › About. There is no formal licence; KOOMPI has the author's permission to ship them in KOOMPI Remote (owner, 2026-12-11). Not covered by the repository's MIT/Apache-2.0 licence.

## Open questions and known limits

- **Glass:** the owner asked for glass; the KOOMPI brand kit lists glassmorphism under imagery to avoid. Glass ships as recorded here pending the owner's call. Through the 70% glass tint the lattice is faintly visible, blurred, under panel text.
- **900×600 under two notices:** the first-run banner is gone; the two compact notices and the ≤440px tier (helper lines and device name leave the layout) fit Home at 900×600 without scrolling in the captured first run (empty device list, `first-run-offline-light-900.png`). The same window with saved devices under two notices is not captured.
- **Online presence** depends on optional backend data; M1 sends none, so tiles may all read quiet.
- **Khmer strings** marked `// REVIEW:` in `i18n/km.ts` need native review: the file was reviewed on 2026-12-11, and every file-transfer, update, usage-counts and problem-report string added since carries the mark. Restart to update is shorter in Khmer ("ចាប់ផ្ដើមឡើងវិញ", Restart); the title and detail line say it updates.
- **Settings hints in Khmer** are 12px (`text-xs`) like the English ones, under the Khmer Floor Rule's 14px; only the update lines in About are raised so far.
- **Files after a reload:** there is no command to list a session's transfers, so a reloaded window shows an empty list until the next `file-transfer` event.
- **Lexend lacks tabular figures**; numeric alignment relies on digit grouping.
