# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

Everyone who needs to reach or help another computer, confirmed by the owner (2026-12-10):

- **Schools & IT staff**: teachers and IT staff supporting classroom and lab computers.
- **Customer support**: support teams (e.g. KOOMPI support) connecting to customers' or staff
  computers to fix problems.
- **Family & friends**: everyday people helping a relative or friend with their computer.
- **Remote work**: people reaching their own office or home computer from elsewhere.

Many users are non-technical and Khmer-speaking; many sessions start with one person reading a
9-digit ID to another over the phone or chat.

## Product Purpose

KOOMPI Remote lets one computer see and (with permission) control another over the internet:
the person needing help shares an ID, the helper connects, the host accepts or an unattended
password admits them. Success: a first-time user gives or gets help within a minute, always
knows who is connected and what they can do, and can stop it instantly.

## Positioning

- **Khmer-first, from Cambodia**: Khmer is the default language, not a translation; Kbach Khmer
  heritage is part of the identity; local support.
- **Private & secure**: end-to-end encrypted sessions (Noise), verified device keys with
  impersonation warnings, IDs bound to their device, and organisations can run their own server.
- **Simple for anyone**: no training needed to give or get help.
- **Free / open**: free to use and part of the KOOMPI ecosystem.
- Inspired by AnyDesk's workflow, but must **not look or feel like AnyDesk**.

## Operating Context

- Ships as a Tauri v2 desktop app (web UI in the system webview) on **KOOMPI OS / Linux,
  Windows and macOS, all first-class**. Linux uses WebKitGTK, which is slow with heavy
  `backdrop-filter`; effects must degrade gracefully there and on modest KOOMPI laptops.
- Typical window 1180×760, minimum 900×600, often fullscreen during a session.
- Two roles in one app: **viewer** (connects out, sees the remote screen in a tab) and **host**
  (receives requests, sees an accept prompt and an "X is connected" banner with permission
  toggles and End session).
- Main surfaces: Home (this device's ID + unattended access, connect box, Recent / Address
  book), session tab (remote canvas + toolbar, password prompt, failure/identity warnings),
  incoming-request dialog, host banner, Settings, toasts.

## Capabilities and Constraints

- Features as built (M1): relay sessions, JPEG tile video, mouse/keyboard control, text
  clipboard, chat, accept prompt + unattended password, address book, recent sessions with
  thumbnails, quality and display selection, key pinning and fingerprints, password lockout
  notices. Not yet: file transfer, audio, direct LAN/P2P.
- UI stack is fixed: React 19 + Vite + **HeroUI v3 components first** (Tailwind v4 only where
  HeroUI has no component) + @gravity-ui/icons. The bridge contract
  (`apps/desktop/src/lib/bridge/contract.ts`) is the source of truth for data and events.
- Rust sends reason codes, never user-facing prose; all UI text lives in `src/i18n/{km,en}.ts`.
- Peer IDs always use Latin digits grouped `123 456 789`.
- Undecided: public default server location (VPS on hold), longer IDs (M2).

## Brand Commitments

- **KOOMPI brand guidelines 1.0 are binding** (owner-supplied 2026-12-10;
  https://claude.ai/artifact/PrrAWLpftRAb9SDvQEh97C; Magnific brand kit "KOOMPI"). KOOMPI is a
  branded house; never a retyped wordmark. App icon = the white KOOMPI star on an orange #D1450E
  tile (the star 56.25 % of it, as KOOMPI's official icon; owner, 2026-12-24), the icon every KOOMPI app shares in its own colour (owner, 2026-12-16). KOOMPI Remote full logo (owner decisions 2026-12-10): app icon +
  "REMOTE" drawn in the KOOMPI wordmark's own lettering (generated with Magnific from the official logo,
  traced to vector; never typed in a font). Title bar = the app icon tile 32 px, then REMOTE at 16 px cap, in both themes; Settings ›
  About shows the official KOOMPI logo + divider + REMOTE, so the master brand appears in the app. Official files and rules: `apps/desktop/src/assets/brand/`.
- Colour: Remote Navy + ivory for the app's own surfaces; orange #D1450E is the product's colour in the KOOMPI
  family (app icon, KOOMPI apps list); Saffron #F2A93B as the single trust accent (≤5 %,
  on navy only); brand neutrals, status colours for software only; no gradients.
- Type: Lexend for Latin, Kantumruy Pro for Khmer; Khmer line-height ≥ 1.8, no letter-spacing or
  uppercase on Khmer; one typeface per script.
- Kbach Khmer lattice background kept by owner decision, under the brand's pattern rules (tone on
  tone, one flat colour, never behind text, never behind the remote screen), from the collection by
  Suon May Sophanith, credited in Settings › About.
- Owner-requested direction (binding): professional and premium; **glassmorphism**; native
  desktop-app feel informed by Apple's Human Interface Guidelines; unique rather than
  AnyDesk-like; a floating bottom action bar where it helps; easy UI and UX for everyone.

## Evidence on Hand

- Real assets: Kbach SVGs `apps/desktop/src/assets/kbach/` (03, 12; 06 unused); official KOOMPI
  logo files and the KOOMPI Remote icon in `apps/desktop/src/assets/brand/`; Lexend and Kantumruy
  Pro fonts (bundled).
- No customers, testimonials, usage numbers or press exist yet; do not fabricate any.

## Product Principles

1. **Help within a minute.** This device's ID and the Connect action are always the obvious
   first step; nothing on Home competes with them.
2. **Trust is visible.** Who is connected, what they may do, and how to stop it are always on
   screen; security warnings are unmistakable and never decorative.
3. **Khmer first, not translated.** Khmer text, line-height and length are the primary layout
   case; English must also fit.
4. **The remote screen is the work.** During a session the chrome recedes and stays out of the
   picture.
5. **Fast on modest hardware.** Visual richness never costs responsiveness on KOOMPI laptops.

## Accessibility & Inclusion

- WCAG 2.2 AA contrast for text and controls in both themes, including on glass surfaces.
- Full keyboard operation; visible focus.
- Honour `prefers-reduced-motion` and `prefers-reduced-transparency` (solid fallbacks for glass).
- Non-technical users: plain words, no jargon in primary flows, generous hit targets.
