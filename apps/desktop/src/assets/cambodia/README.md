# Photos of Cambodia (behind the window)

Shown one at a time, washed out, behind KOOMPI Remote's window (`components/CambodiaBackdrop.tsx`,
list and tints in `lib/backdrop.ts`), as behind OneLab Control (owner, 2026-12-19). The same
files as OneLab Control's (`products/koompi-lab/apps/console/src/assets/cambodia/`): keep the two
copies the same. Photos by real photographers on [Pexels](https://www.pexels.com),
downloaded 2026-12-19, free for commercial use without credit under the
[Pexels licence](https://www.pexels.com/license/). Cropped to 16:10 and resized to 1920 × 1200
WebP (quality 55) here; the originals stay on Pexels.

Each photo's page puts it in Cambodia. Only one shows a person: in the sugar palms, someone small
walking a bicycle, seen from the side. Pexels gives no licence document, so this table is the
record: if Pexels or a photographer ever asks, it says where each photo came from and when.

| File                | Subject                                       | Pexels page                                        | Photographer       | Original    |
| ------------------- | --------------------------------------------- | -------------------------------------------------- | ------------------ | ----------- |
| `angkor-wat.webp`   | Angkor Wat at sunset, Siem Reap               | [17980012](https://www.pexels.com/photo/17980012/) | BabijaPhoto JB     | 6718 × 4128 |
| `bayon.webp`        | Bayon temple under a blue cloudy sky          | [5278961](https://www.pexels.com/photo/5278961/)   | allPhoto Bangkok   | 6000 × 4000 |
| `ta-prohm.webp`     | Ta Prohm, tree roots over the gallery         | [8805449](https://www.pexels.com/photo/8805449/)   | Ákos Helgert       | 6000 × 4000 |
| `banteay-srei.webp` | Banteay Srei, towers in pink sandstone        | [36910262](https://www.pexels.com/photo/36910262/) | kakada (Siem Reap) | 5985 × 3995 |
| `royal-palace.webp` | The Throne Hall, Royal Palace, Phnom Penh     | [39026895](https://www.pexels.com/photo/39026895/) | Roger Madura       | 6000 × 4000 |
| `tonle-sap.webp`    | Stilt houses, Kampong Khleang, Tonle Sap lake | [19063416](https://www.pexels.com/photo/19063416/) | kelly              | 3997 × 2248 |
| `sugar-palms.webp`  | Rice field and sugar palms                    | [34809450](https://www.pexels.com/photo/34809450/) | Chorn Travit       | 3600 × 2400 |

In OneLab Control these replaced Freepik photos from KOOMPI's Magnific plan before any release:
Magnific allows stock photos in apps only as secondary elements, and a full-window background is
not one.

What the Pexels licence asks of us:

- Never offer a photo on its own: no "save this photo", no "set as desktop wallpaper". Shown
  under the app's wash and panels it is part of KOOMPI Remote; handed out alone it is not.
- No photo with an identifiable person shown in a bad light or seeming to endorse KOOMPI.
- No photo in a logo or trademark.

`thumbs/` holds 384 × 240 copies (WebP, quality 72, 9–22 KB) for the picker in Settings ›
General › Background.

To add one: a real photo of Cambodia whose page says where it was taken, free to use (Pexels or
KOOMPI's own), cropped to 16:10 at 1920 × 1200, WebP at quality 40–60 (under 500 KB), its
384 × 240 copy in `thumbs/`, a line here, imports and a tint (`TINTS`: a hue from the photo's own
colours) in `lib/backdrop.ts`, and its name in `settings.photos` in `i18n/en.ts` and `km.ts`. Add
it to OneLab Control too, so both apps offer the same photos. Then measure the text on it in both
appearances (DESIGN.md, Photo of Cambodia).
