import { Description, Label, Radio, RadioGroup } from "@heroui/react";

import {
  BACKDROPS,
  launchPhoto,
  PHOTO_IDS,
  setBackdrop,
  THUMBS,
  useBackdrop,
  type Backdrop,
} from "../../lib/backdrop";
import { useT } from "../../i18n";

/** A picture: the photo, a few of them for "a new one each launch", or the plain colour for none. */
function Picture({ backdrop }: { backdrop: Backdrop }) {
  // The chosen one gets an outline in the accent colour, keyboard focus HeroUI's focus ring.
  const frame =
    "aspect-16/10 w-full overflow-hidden rounded-lg outline-2 outline-offset-2 outline-transparent group-data-[selected=true]:outline-accent group-data-[focus-visible=true]:outline-focus";
  if (backdrop === "none") return <div className={`${frame} bg-background inset-ring inset-ring-separator`} />;
  if (backdrop === "shuffle") {
    // This launch's photo first, then three others.
    const first = launchPhoto();
    const four = [first, ...PHOTO_IDS.filter((id) => id !== first)].slice(0, 4);
    return (
      <div className={`${frame} grid grid-cols-2 grid-rows-2 gap-0.5`}>
        {four.map((id) => (
          <img key={id} src={THUMBS[id]} alt="" draggable={false} className="size-full object-cover" />
        ))}
      </div>
    );
  }
  return <img src={THUMBS[backdrop]} alt="" draggable={false} className={`${frame} object-cover`} />;
}

/**
 * Settings › General › Background (owner, 2026-12-19, as in OneLab Control): the photo behind
 * KOOMPI Remote, on this computer only. HeroUI's RadioGroup, each choice a picture with its
 * name under it. The window behind Settings changes as you pick.
 */
export function BackdropPicker() {
  const t = useT();
  const s = t.settings;
  const choice = useBackdrop();
  const name = (b: Backdrop) => (b === "shuffle" ? s.photoShuffle : b === "none" ? s.photoNone : s.photos[b].place);
  return (
    <div className="py-3">
      <RadioGroup value={choice} onChange={(value) => setBackdrop(value as Backdrop)}>
        <Label>{s.background}</Label>
        <Description>{s.backgroundBody}</Description>
        <div className="mt-2 grid grid-cols-3 gap-x-3 gap-y-4">
          {BACKDROPS.map((b) => (
            <Radio key={b} value={b}>
              <Radio.Content className="group w-full flex-col items-stretch gap-2">
                <Picture backdrop={b} />
                <span className="flex min-w-0 items-center gap-2">
                  <Radio.Control>
                    <Radio.Indicator />
                  </Radio.Control>
                  <span className="truncate">{name(b)}</span>
                </span>
              </Radio.Content>
            </Radio>
          ))}
        </div>
      </RadioGroup>
    </div>
  );
}
