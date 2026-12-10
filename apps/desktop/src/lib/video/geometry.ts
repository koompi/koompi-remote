export type ScaleMode = "fit" | "actual";

export interface ContentBox {
  left: number;
  top: number;
  width: number;
  height: number;
}

/**
 * Where the remote frame is actually painted inside the canvas element.
 * In "fit" mode the canvas uses `object-fit: contain`, so the frame is
 * letterboxed inside the element box; in "actual" mode the element is sized
 * to the frame and there is no letterbox.
 */
export function contentBox(
  element: DOMRect,
  frameWidth: number,
  frameHeight: number,
  mode: ScaleMode,
): ContentBox {
  if (mode === "actual" || frameWidth <= 0 || frameHeight <= 0) {
    return { left: element.left, top: element.top, width: element.width, height: element.height };
  }
  const scale = Math.min(element.width / frameWidth, element.height / frameHeight);
  const width = frameWidth * scale;
  const height = frameHeight * scale;
  return {
    left: element.left + (element.width - width) / 2,
    top: element.top + (element.height - height) / 2,
    width,
    height,
  };
}

/** Client coordinates -> normalised 0..1 frame coordinates. */
export function toNormalized(clientX: number, clientY: number, box: ContentBox) {
  const x = box.width > 0 ? (clientX - box.left) / box.width : 0;
  const y = box.height > 0 ? (clientY - box.top) / box.height : 0;
  return { x, y, inside: x >= 0 && x <= 1 && y >= 0 && y <= 1 };
}

export function clamp01(value: number): number {
  return value < 0 ? 0 : value > 1 ? 1 : value;
}
