import { useEffect } from "react";

import { launchPhoto, PHOTOS_BY_ID, TINTS, useBackdrop, type PhotoId } from "../lib/backdrop";
import { KbachBackdrop } from "./kbach/KbachBackdrop";

/** The photo shown now (`null`: none), following Settings as it changes. */
function usePhoto(): PhotoId | null {
  const backdrop = useBackdrop();
  if (backdrop === "none") return null;
  return backdrop === "shuffle" ? launchPhoto() : backdrop;
}

/**
 * The photo's colour on the window (`data-photo-tint`, `--tint-hue` and `--tint-chroma` on
 * <html>, read by styles/photo.css), taken away for no photo, which gives HeroUI's own neutral
 * colours back.
 */
function useTint(id: PhotoId | null) {
  useEffect(() => {
    const root = document.documentElement;
    if (id === null) {
      delete root.dataset.photoTint;
      root.style.removeProperty("--tint-hue");
      root.style.removeProperty("--tint-chroma");
      return;
    }
    root.dataset.photoTint = id;
    root.style.setProperty("--tint-hue", String(TINTS[id].hue));
    root.style.setProperty("--tint-chroma", String(TINTS[id].chroma));
  }, [id]);
}

/**
 * Fills its positioned parent, behind the content (`-z-10`; the parent should be `isolate`):
 * the photo under a heavy wash of the window's own colour (near white, or near black in Dark,
 * tinted with the photo's colour), as behind OneLab Control's app, so the panels and the glass
 * strip read on it. No photo: the Kbach lattice on the plain background, as before.
 */
export function CambodiaBackdrop() {
  const id = usePhoto();
  useTint(id);
  if (id === null) return <KbachBackdrop />;
  return (
    <div aria-hidden="true" className="kr-photo pointer-events-none absolute inset-0 -z-10 overflow-hidden">
      <img key={id} src={PHOTOS_BY_ID[id]} alt="" draggable={false} decoding="async" className="kr-photo__img" />
      <div className="kr-photo__wash" />
    </div>
  );
}
