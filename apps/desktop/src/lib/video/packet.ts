/**
 * Video packet format — docs/ARCHITECTURE.md §5.3 (little-endian).
 *
 * offset size  field
 * 0      1     magic = 0x4B ('K')
 * 1      1     version = 1
 * 2      1     codec: 1 = JPEG rects, 2 = H.264 Annex-B (reserved)
 * 3      1     flags: bit0 = keyframe, bit1 = cursor already drawn into the pixels
 * 4      4     seq (u32)
 * 8      4     width  (full frame surface)
 * 12     4     height
 * 16     4     display index
 * 20     2     rectCount
 * 22     2     reserved (0)
 * 24     4     cursorX (i32, -1 = unknown)
 * 28     4     cursorY (i32, -1 = unknown)
 * 32     8     capturedMs (f64, ms since UNIX epoch)
 * 40     ...   rectCount × { x u32, y u32, w u32, h u32, len u32, data[len] }
 */

export const PACKET_MAGIC = 0x4b;
export const PACKET_VERSION = 1;
export const CODEC_JPEG_RECTS = 1;
export const CODEC_H264 = 2;
export const FLAG_KEYFRAME = 0b1;
/** Host cursor is part of the image (macOS ScreenCaptureKit): don't draw a marker. */
export const FLAG_CURSOR_IN_FRAME = 0b10;
export const HEADER_LEN = 40;
export const RECT_HEADER_LEN = 20;

/** Sanity cap: no real display is larger than this. */
export const MAX_DIMENSION = 16384;
/** Sanity cap on rects per packet (a full damage list is far smaller). */
export const MAX_RECTS = 256;

export interface PacketRect {
  x: number;
  y: number;
  w: number;
  h: number;
  /** Encoded image bytes (a view into the packet buffer when parsed). */
  data: Uint8Array<ArrayBuffer>;
}

export interface VideoPacket {
  codec: number;
  keyframe: boolean;
  cursorInFrame: boolean;
  seq: number;
  width: number;
  height: number;
  display: number;
  /** -1 when unknown */
  cursorX: number;
  cursorY: number;
  capturedMs: number;
  rects: PacketRect[];
}

export class PacketError extends Error {
  constructor(message: string) {
    super(`Invalid video packet: ${message}`);
    this.name = "PacketError";
  }
}

export function parsePacket(buffer: ArrayBuffer): VideoPacket {
  if (buffer.byteLength < HEADER_LEN) throw new PacketError("too short");
  const view = new DataView(buffer);
  if (view.getUint8(0) !== PACKET_MAGIC) throw new PacketError("bad magic");
  const version = view.getUint8(1);
  if (version !== PACKET_VERSION) throw new PacketError(`unsupported version ${version}`);

  const codec = view.getUint8(2);
  const flags = view.getUint8(3);
  const seq = view.getUint32(4, true);
  const width = view.getUint32(8, true);
  const height = view.getUint32(12, true);
  const display = view.getUint32(16, true);
  const rectCount = view.getUint16(20, true);
  const cursorX = view.getInt32(24, true);
  const cursorY = view.getInt32(28, true);
  const capturedMs = view.getFloat64(32, true);

  if (width === 0 || height === 0 || width > MAX_DIMENSION || height > MAX_DIMENSION) {
    throw new PacketError(`bad frame size ${width}x${height}`);
  }

  if (rectCount > MAX_RECTS) throw new PacketError(`too many rects (${rectCount})`);

  const rects: PacketRect[] = [];
  let offset = HEADER_LEN;
  for (let i = 0; i < rectCount; i++) {
    if (offset + RECT_HEADER_LEN > buffer.byteLength) throw new PacketError(`rect ${i} header truncated`);
    const x = view.getUint32(offset, true);
    const y = view.getUint32(offset + 4, true);
    const w = view.getUint32(offset + 8, true);
    const h = view.getUint32(offset + 12, true);
    const len = view.getUint32(offset + 16, true);
    offset += RECT_HEADER_LEN;
    if (offset + len > buffer.byteLength) throw new PacketError(`rect ${i} data truncated`);
    // Every rect must lie entirely inside the frame (subtraction: no u32 overflow).
    if (w === 0 || h === 0 || x >= width || y >= height || w > width - x || h > height - y) {
      throw new PacketError(`rect ${i} out of bounds`);
    }
    if (len === 0) throw new PacketError(`rect ${i} is empty`);
    rects.push({ x, y, w, h, data: new Uint8Array(buffer, offset, len) });
    offset += len;
  }

  return {
    codec,
    keyframe: (flags & FLAG_KEYFRAME) !== 0,
    cursorInFrame: (flags & FLAG_CURSOR_IN_FRAME) !== 0,
    seq,
    width,
    height,
    display,
    cursorX,
    cursorY,
    capturedMs,
    rects,
  };
}

/**
 * Width and height from a JPEG's SOF header, read without decoding, or null if
 * the data has no SOF before the image data. Used to refuse a rect whose image
 * is not the size its header claims (e.g. a tiny rect carrying a huge JPEG).
 */
export function jpegSize(data: Uint8Array): { width: number; height: number } | null {
  if (data.length < 4 || data[0] !== 0xff || data[1] !== 0xd8) return null;
  let i = 2;
  while (i + 4 <= data.length) {
    if (data[i] !== 0xff) return null;
    const marker = data[i + 1];
    if (marker === 0xff) {
      i += 1; // fill byte
      continue;
    }
    if (marker === 0x01 || (marker >= 0xd0 && marker <= 0xd8)) {
      i += 2; // markers without a length
      continue;
    }
    if (marker === 0xd9 || marker === 0xda) return null; // EOI / start of scan before any SOF
    const length = (data[i + 2] << 8) | data[i + 3];
    if (length < 2) return null;
    // SOF0..SOF15, except DHT (C4), JPG (C8) and DAC (CC).
    if (marker >= 0xc0 && marker <= 0xcf && marker !== 0xc4 && marker !== 0xc8 && marker !== 0xcc) {
      if (i + 9 > data.length) return null;
      return { height: (data[i + 5] << 8) | data[i + 6], width: (data[i + 7] << 8) | data[i + 8] };
    }
    i += 2 + length;
  }
  return null;
}

/** Builds a packet. Used by the mock backend so the real decoder path is exercised. */
export function encodePacket(packet: VideoPacket): ArrayBuffer {
  let size = HEADER_LEN;
  for (const rect of packet.rects) size += RECT_HEADER_LEN + rect.data.byteLength;

  const buffer = new ArrayBuffer(size);
  const view = new DataView(buffer);
  const bytes = new Uint8Array(buffer);

  view.setUint8(0, PACKET_MAGIC);
  view.setUint8(1, PACKET_VERSION);
  view.setUint8(2, packet.codec);
  view.setUint8(3, (packet.keyframe ? FLAG_KEYFRAME : 0) | (packet.cursorInFrame ? FLAG_CURSOR_IN_FRAME : 0));
  view.setUint32(4, packet.seq >>> 0, true);
  view.setUint32(8, packet.width, true);
  view.setUint32(12, packet.height, true);
  view.setUint32(16, packet.display, true);
  view.setUint16(20, packet.rects.length, true);
  view.setUint16(22, 0, true);
  view.setInt32(24, packet.cursorX, true);
  view.setInt32(28, packet.cursorY, true);
  view.setFloat64(32, packet.capturedMs, true);

  let offset = HEADER_LEN;
  for (const rect of packet.rects) {
    view.setUint32(offset, rect.x, true);
    view.setUint32(offset + 4, rect.y, true);
    view.setUint32(offset + 8, rect.w, true);
    view.setUint32(offset + 12, rect.h, true);
    view.setUint32(offset + 16, rect.data.byteLength, true);
    offset += RECT_HEADER_LEN;
    bytes.set(rect.data, offset);
    offset += rect.data.byteLength;
  }
  return buffer;
}
