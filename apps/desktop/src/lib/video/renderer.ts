import { CODEC_JPEG_RECTS, PacketError, jpegSize, parsePacket, type VideoPacket } from "./packet";

export interface FrameInfo {
  seq: number;
  width: number;
  height: number;
  display: number;
  keyframe: boolean;
  cursorInFrame: boolean;
  cursorX: number;
  cursorY: number;
  capturedMs: number;
}

export interface RendererCallbacks {
  /**
   * The renderer needs a fresh keyframe (backlog dropped, corrupt data, size
   * change without keyframe, resumed after pause). The owner re-attaches the
   * video channel, which makes the host send a keyframe.
   */
  onResync(reason: string): void;
  /** The frame surface size changed (also fires for the first frame). */
  onSize?(width: number, height: number): void;
  /** A frame was drawn. */
  onFrame?(info: FrameInfo): void;
}

interface DecodeJob {
  packet: VideoPacket;
  decoded: Promise<DecodedRects>;
  stale: boolean;
}

/** Frames decoded but not yet drawn before we give up and ask for a keyframe. */
const MAX_BACKLOG = 6;
/** Minimum gap between two keyframe requests. */
const RESYNC_INTERVAL_MS = 500;

interface DecodedRects {
  /** One per packet rect; null where the rect was skipped. */
  bitmaps: (ImageBitmap | null)[];
  /** Rects whose JPEG header didn't match the rect size (never decoded). */
  skipped: number;
}

function closeDecoded(decoded: DecodedRects) {
  for (const bitmap of decoded.bitmaps) bitmap?.close();
}

async function decodeRects(packet: VideoPacket): Promise<DecodedRects> {
  let skipped = 0;
  const results = await Promise.allSettled(
    packet.rects.map((rect) => {
      // Check the JPEG's own size before decoding: a rect must not be able to
      // make us decode an image larger than the area it claims.
      const size = jpegSize(rect.data);
      if (!size || size.width !== rect.w || size.height !== rect.h) {
        skipped++;
        return Promise.resolve(null);
      }
      return createImageBitmap(new Blob([rect.data], { type: "image/jpeg" }));
    }),
  );
  const bitmaps: (ImageBitmap | null)[] = [];
  let failed = false;
  for (const result of results) {
    if (result.status === "fulfilled") bitmaps.push(result.value);
    else failed = true;
  }
  if (failed) {
    for (const bitmap of bitmaps) bitmap?.close();
    throw new Error("JPEG decode failed");
  }
  return { bitmaps, skipped };
}

/**
 * Decodes §5.3 JPEG-rect packets and paints them onto a canvas sized to the
 * remote frame. Rects of one packet decode in parallel; packets are drawn
 * strictly in arrival order. A keyframe makes all older pending work stale.
 */
export class VideoRenderer {
  private readonly ctx: CanvasRenderingContext2D;
  private queue: DecodeJob[] = [];
  private pumping = false;
  private awaitingKeyframe = true;
  private paused = false;
  private disposed = false;
  private width = 0;
  private height = 0;
  private lastResyncAt = -Infinity;
  private resyncTimer: ReturnType<typeof setTimeout> | undefined;
  private warnedCodec = false;
  private readonly canvas: HTMLCanvasElement;
  private readonly callbacks: RendererCallbacks;

  constructor(canvas: HTMLCanvasElement, callbacks: RendererCallbacks) {
    this.canvas = canvas;
    this.callbacks = callbacks;
    const ctx = canvas.getContext("2d", { alpha: false, desynchronized: true });
    if (!ctx) throw new Error("Canvas 2D context unavailable");
    this.ctx = ctx;
  }

  get frameSize(): { width: number; height: number } | null {
    return this.width > 0 ? { width: this.width, height: this.height } : null;
  }

  /** Feed one packet from the video channel. Never throws. */
  push(buffer: ArrayBuffer): void {
    if (this.disposed || this.paused) return;

    let packet: VideoPacket;
    try {
      packet = parsePacket(buffer);
    } catch (error) {
      if (error instanceof PacketError) console.warn(error.message);
      this.resync("corrupt packet");
      return;
    }

    if (packet.codec !== CODEC_JPEG_RECTS) {
      if (!this.warnedCodec) console.warn(`Unsupported video codec ${packet.codec}; packets ignored.`);
      this.warnedCodec = true;
      return;
    }

    if (packet.keyframe) {
      // Everything still decoding is superseded by this full frame.
      this.dropQueue();
      this.awaitingKeyframe = false;
    } else if (this.awaitingKeyframe) {
      return; // a delta is useless without the base image
    } else if (this.queue.length >= MAX_BACKLOG) {
      this.resync("decoder fell behind");
      return;
    }

    const job: DecodeJob = { packet, decoded: decodeRects(packet), stale: false };
    job.decoded.catch(() => {}); // observed in pump()
    this.queue.push(job);
    void this.pump();
  }

  /** Stop drawing (e.g. tab hidden). Resuming requests a keyframe. */
  setPaused(paused: boolean): void {
    if (this.paused === paused || this.disposed) return;
    this.paused = paused;
    if (paused) {
      this.dropQueue();
      this.awaitingKeyframe = true;
    } else {
      this.resync("resumed");
    }
  }

  dispose(): void {
    this.disposed = true;
    this.dropQueue();
    clearTimeout(this.resyncTimer);
  }

  private dropQueue(): void {
    for (const job of this.queue.splice(0)) {
      job.stale = true;
      job.decoded.then(closeDecoded, () => {});
    }
  }

  private resync(reason: string): void {
    this.dropQueue();
    this.awaitingKeyframe = true;
    if (this.disposed || this.paused) return;

    const now = performance.now();
    const wait = this.lastResyncAt + RESYNC_INTERVAL_MS - now;
    if (wait <= 0) {
      this.lastResyncAt = now;
      this.callbacks.onResync(reason);
      return;
    }
    if (this.resyncTimer !== undefined) return;
    this.resyncTimer = setTimeout(() => {
      this.resyncTimer = undefined;
      if (this.awaitingKeyframe && !this.disposed && !this.paused) {
        this.lastResyncAt = performance.now();
        this.callbacks.onResync(reason);
      }
    }, wait);
  }

  private async pump(): Promise<void> {
    if (this.pumping) return;
    this.pumping = true;
    try {
      while (this.queue.length > 0 && !this.disposed) {
        const job = this.queue[0];
        let decoded: DecodedRects;
        try {
          decoded = await job.decoded;
        } catch {
          if (!job.stale) this.resync("decode error");
          continue;
        }
        if (job.stale || this.disposed) {
          closeDecoded(decoded);
          continue;
        }
        this.queue.shift();
        this.draw(job.packet, decoded.bitmaps);
        // A rect whose JPEG lied about its size was left out: get a clean frame.
        if (decoded.skipped > 0) this.resync("JPEG size does not match its rect");
      }
    } finally {
      this.pumping = false;
    }
  }

  private draw(packet: VideoPacket, bitmaps: (ImageBitmap | null)[]): void {
    if (packet.width !== this.width || packet.height !== this.height) {
      // Resizing a canvas clears it.
      this.canvas.width = packet.width;
      this.canvas.height = packet.height;
      this.width = packet.width;
      this.height = packet.height;
      this.callbacks.onSize?.(packet.width, packet.height);
      if (!packet.keyframe) this.resync("frame size changed");
    }

    for (let i = 0; i < packet.rects.length; i++) {
      const rect = packet.rects[i];
      const bitmap = bitmaps[i];
      if (!bitmap) continue;
      this.ctx.drawImage(bitmap, rect.x, rect.y, rect.w, rect.h);
      bitmap.close();
    }

    this.callbacks.onFrame?.({
      seq: packet.seq,
      width: packet.width,
      height: packet.height,
      display: packet.display,
      keyframe: packet.keyframe,
      cursorInFrame: packet.cursorInFrame,
      cursorX: packet.cursorX,
      cursorY: packet.cursorY,
      capturedMs: packet.capturedMs,
    });
  }
}
