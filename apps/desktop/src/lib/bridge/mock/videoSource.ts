import type { DisplayInfo, InputEvent, Quality } from "../contract";
import { CODEC_JPEG_RECTS, encodePacket, type PacketRect } from "../../video/packet";

export const MOCK_DISPLAYS: DisplayInfo[] = [
  { index: 0, name: "Built-in Retina Display", width: 1600, height: 1000, scale: 2, primary: true },
  { index: 1, name: "DELL P2419H", width: 1920, height: 1080, scale: 1, primary: false },
];

/** Mirrors the §4.3 presets (scaled down so the browser can encode in real time). */
const PRESETS: Record<Quality, { maxWidth: number; jpeg: number; fps: number }> = {
  speed: { maxWidth: 1280, jpeg: 0.5, fps: 24 },
  balanced: { maxWidth: 1920, jpeg: 0.7, fps: 20 },
  best: { maxWidth: Number.POSITIVE_INFINITY, jpeg: 0.85, fps: 15 },
};

const KEY_TILE = 512;
const ALIGN = 8;

interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

const KEY_CHARS: Record<string, [string, string]> = {
  Space: [" ", " "],
  Minus: ["-", "_"],
  Equal: ["=", "+"],
  Comma: [",", "<"],
  Period: [".", ">"],
  Slash: ["/", "?"],
  Semicolon: [";", ":"],
  Quote: ["'", '"'],
  BracketLeft: ["[", "{"],
  BracketRight: ["]", "}"],
  Backslash: ["\\", "|"],
  Backquote: ["`", "~"],
  Tab: ["  ", "  "],
};

function sleep(ms: number) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function intersects(a: Rect, b: Rect) {
  return a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
}

function union(a: Rect, b: Rect): Rect {
  const x = Math.min(a.x, b.x);
  const y = Math.min(a.y, b.y);
  return { x, y, w: Math.max(a.x + a.w, b.x + b.w) - x, h: Math.max(a.y + a.h, b.y + b.h) - y };
}

/**
 * An animated "remote desktop" rendered to an OffscreenCanvas and streamed as
 * real §5.3 packets: JPEG-encoded dirty rects, keyframes split into tiles.
 * It reacts to input so the whole viewer pipeline can be checked visually.
 */
export class SyntheticStream {
  private readonly canvas: OffscreenCanvas;
  private readonly ctx: OffscreenCanvasRenderingContext2D;
  private sink: ((packet: ArrayBuffer) => void) | null = null;
  private displayIndex = 0;
  private quality: Quality;
  private width = 0;
  private height = 0;
  private needKeyframe = true;
  private stopped = false;
  private seq = 0;

  private frameNo = 0;
  private ball = { x: 0.2, y: 0.5, vx: 0.0047, vy: 0.011 };
  private pointer: { x: number; y: number } | null = null;
  private readonly buttons = new Set<string>();
  private shift = false;
  private typed = "";
  private lastKey = "—";
  private scroll = 0;
  private clipboardSync = true;
  private clipboardText = "";
  private ripples: Array<{ x: number; y: number; t: number }> = [];
  private previousDynamic: Rect[] = [];
  private panelDirty = true;

  private framesSent = 0;
  private bytesSent = 0;
  private readonly peerName: string;

  constructor(peerName: string, quality: Quality) {
    this.peerName = peerName;
    this.quality = quality;
    this.canvas = new OffscreenCanvas(16, 16);
    const ctx = this.canvas.getContext("2d", { alpha: false });
    if (!ctx) throw new Error("OffscreenCanvas 2D unavailable");
    this.ctx = ctx;
    this.applySize();
    void this.loop();
  }

  get activeDisplay() {
    return this.displayIndex;
  }

  setSink(sink: ((packet: ArrayBuffer) => void) | null) {
    this.sink = sink;
    this.needKeyframe = true;
  }

  setDisplay(index: number) {
    if (!MOCK_DISPLAYS[index]) throw new Error(`No display ${index}`);
    this.displayIndex = index;
    this.applySize();
  }

  setQuality(quality: Quality) {
    this.quality = quality;
    this.applySize();
  }

  setClipboardSync(enabled: boolean) {
    this.clipboardSync = enabled;
    this.panelDirty = true;
  }

  receiveClipboard(text: string) {
    this.clipboardText = text;
    this.panelDirty = true;
  }

  stop() {
    this.stopped = true;
    this.sink = null;
  }

  takeStats() {
    const stats = { frames: this.framesSent, bytes: this.bytesSent };
    this.framesSent = 0;
    this.bytesSent = 0;
    return stats;
  }

  input(events: InputEvent[]) {
    for (const event of events) {
      switch (event.type) {
        case "mouseMove":
          this.pointer = { x: event.x, y: event.y };
          break;
        case "mouseButton":
          this.pointer = { x: event.x, y: event.y };
          if (event.down) {
            this.buttons.add(event.button);
            this.ripples.push({ x: event.x, y: event.y, t: performance.now() });
          } else {
            this.buttons.delete(event.button);
          }
          break;
        case "wheel":
          this.scroll += event.dy;
          break;
        case "key":
          if (event.code.startsWith("Shift")) this.shift = event.down;
          if (event.down) this.applyKey(event.code);
          this.lastKey = `${event.code} ${event.down ? "down" : "up"}`;
          break;
        case "text":
          this.typed += event.text;
          break;
        case "releaseAll":
          this.buttons.clear();
          this.shift = false;
          this.lastKey = "release all";
          break;
      }
    }
    this.panelDirty = true;
  }

  async thumbnail(): Promise<string | null> {
    if (this.width === 0) return null;
    if (this.frameNo === 0) this.drawScene(); // nothing streamed yet
    const width = 320;
    const height = Math.round((width * this.height) / this.width);
    const small = new OffscreenCanvas(width, height);
    small.getContext("2d")?.drawImage(this.canvas, 0, 0, width, height);
    const blob = await small.convertToBlob({ type: "image/jpeg", quality: 0.6 });
    return new Promise((resolve) => {
      const reader = new FileReader();
      reader.onload = () => resolve(typeof reader.result === "string" ? reader.result : null);
      reader.onerror = () => resolve(null);
      reader.readAsDataURL(blob);
    });
  }

  // ------------------------------------------------------------------ internals

  private applyKey(code: string) {
    if (code === "Backspace") {
      this.typed = this.typed.slice(0, -1);
    } else if (code === "Enter") {
      this.typed += " ⏎ ";
    } else if (code.startsWith("Key")) {
      const letter = code.slice(3);
      this.typed += this.shift ? letter : letter.toLowerCase();
    } else if (code.startsWith("Digit")) {
      this.typed += code.slice(5);
    } else if (KEY_CHARS[code]) {
      this.typed += KEY_CHARS[code][this.shift ? 1 : 0];
    }
    if (this.typed.length > 120) this.typed = this.typed.slice(-120);
  }

  private applySize() {
    const display = MOCK_DISPLAYS[this.displayIndex];
    const preset = PRESETS[this.quality];
    const scale = Math.min(1, preset.maxWidth / display.width);
    this.width = Math.round(display.width * scale);
    this.height = Math.round(display.height * scale);
    this.canvas.width = this.width;
    this.canvas.height = this.height;
    this.needKeyframe = true;
    this.panelDirty = true;
  }

  private async loop() {
    while (!this.stopped) {
      const started = performance.now();
      if (this.sink) {
        try {
          await this.produceFrame();
        } catch (error) {
          console.warn("[mock video] frame failed", error);
        }
      }
      const interval = 1000 / PRESETS[this.quality].fps;
      await sleep(Math.max(4, interval - (performance.now() - started)));
    }
  }

  private async produceFrame() {
    const sink = this.sink;
    if (!sink) return;
    const keyframe = this.needKeyframe;
    this.needKeyframe = false;
    // Snapshot geometry: setDisplay/setQuality may resize while tiles encode.
    const { width, height, displayIndex } = this;

    const capturedMs = Date.now();
    const dynamic = this.drawScene();
    const dirty = keyframe ? this.keyTiles() : this.mergeRects([...this.previousDynamic, ...dynamic]);
    this.previousDynamic = dynamic;
    if (dirty.length === 0) return;

    const preset = PRESETS[this.quality];
    const rects = await Promise.all(dirty.map((rect) => this.encodeRect(rect, preset.jpeg)));
    if (this.stopped || this.sink !== sink) return;
    if (width !== this.width || height !== this.height) {
      this.needKeyframe = true; // resized mid-encode: drop this frame
      return;
    }

    const cursor = this.pointer
      ? { x: Math.round(this.pointer.x * width), y: Math.round(this.pointer.y * height) }
      : { x: -1, y: -1 };
    const packet = encodePacket({
      codec: CODEC_JPEG_RECTS,
      keyframe,
      cursorInFrame: false,
      seq: this.seq++,
      width,
      height,
      display: displayIndex,
      cursorX: cursor.x,
      cursorY: cursor.y,
      capturedMs,
      rects,
    });
    this.framesSent++;
    this.bytesSent += packet.byteLength;
    sink(packet);
  }

  private async encodeRect(rect: Rect, quality: number): Promise<PacketRect> {
    const tile = new OffscreenCanvas(rect.w, rect.h);
    tile.getContext("2d")?.drawImage(this.canvas, rect.x, rect.y, rect.w, rect.h, 0, 0, rect.w, rect.h);
    const blob = await tile.convertToBlob({ type: "image/jpeg", quality });
    return { ...rect, data: new Uint8Array(await blob.arrayBuffer()) };
  }

  private keyTiles(): Rect[] {
    const tiles: Rect[] = [];
    for (let y = 0; y < this.height; y += KEY_TILE) {
      for (let x = 0; x < this.width; x += KEY_TILE) {
        tiles.push({ x, y, w: Math.min(KEY_TILE, this.width - x), h: Math.min(KEY_TILE, this.height - y) });
      }
    }
    return tiles;
  }

  private clampAlign(rect: Rect): Rect | null {
    const x0 = Math.max(0, Math.floor(rect.x / ALIGN) * ALIGN);
    const y0 = Math.max(0, Math.floor(rect.y / ALIGN) * ALIGN);
    const x1 = Math.min(this.width, Math.ceil((rect.x + rect.w) / ALIGN) * ALIGN);
    const y1 = Math.min(this.height, Math.ceil((rect.y + rect.h) / ALIGN) * ALIGN);
    if (x1 <= x0 || y1 <= y0) return null;
    return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
  }

  private mergeRects(input: Rect[]): Rect[] {
    let rects = input.map((r) => this.clampAlign(r)).filter((r): r is Rect => r !== null);
    let merged = true;
    while (merged) {
      merged = false;
      const out: Rect[] = [];
      for (const rect of rects) {
        const hit = out.findIndex((other) => intersects(rect, other));
        if (hit >= 0) {
          out[hit] = union(out[hit], rect);
          merged = true;
        } else {
          out.push(rect);
        }
      }
      rects = out;
    }
    return rects;
  }

  /** Redraws the whole scene; returns the rects of elements that change every frame. */
  private drawScene(): Rect[] {
    const { ctx, width: W, height: H } = this;
    const u = W / 1600;
    const display = MOCK_DISPLAYS[this.displayIndex];
    const dynamic: Rect[] = [];
    this.frameNo++;

    // Desktop + grid
    ctx.fillStyle = this.displayIndex === 0 ? "#1d3446" : "#2f2a40";
    ctx.fillRect(0, 0, W, H);
    ctx.strokeStyle = "rgba(255,255,255,0.05)";
    ctx.lineWidth = 1;
    ctx.beginPath();
    for (let x = 0; x <= W; x += Math.round(64 * u)) {
      ctx.moveTo(x + 0.5, 0);
      ctx.lineTo(x + 0.5, H);
    }
    for (let y = 0; y <= H; y += Math.round(64 * u)) {
      ctx.moveTo(0, y + 0.5);
      ctx.lineTo(W, y + 0.5);
    }
    ctx.stroke();

    // Menu bar with clock
    const barH = 28 * u;
    ctx.fillStyle = "rgba(10,14,20,0.82)";
    ctx.fillRect(0, 0, W, barH);
    ctx.fillStyle = "#e9eef3";
    ctx.font = `600 ${13 * u}px system-ui, sans-serif`;
    ctx.textBaseline = "middle";
    ctx.fillText("KOOMPI OS", 16 * u, barH / 2);
    ctx.font = `${13 * u}px system-ui, sans-serif`;
    ctx.fillText("File    Edit    View    Window    Help", 110 * u, barH / 2);
    const now = new Date();
    const clock = now.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" });
    ctx.textAlign = "right";
    ctx.fillText(clock, W - 16 * u, barH / 2);
    ctx.textAlign = "left";
    dynamic.push({ x: W - 180 * u, y: 0, w: 180 * u, h: barH });

    // Test-pattern window
    const win = { x: 60 * u, y: 70 * u, w: 760 * u, h: 470 * u };
    this.drawWindow(win, `Test pattern — ${this.peerName}`);
    const bars = ["#c0c0c0", "#c0c000", "#00c0c0", "#00c000", "#c000c0", "#c00000", "#0000c0"];
    const barsTop = win.y + 36 * u;
    const barW = (win.w - 40 * u) / bars.length;
    bars.forEach((color, i) => {
      ctx.fillStyle = color;
      ctx.fillRect(win.x + 20 * u + i * barW, barsTop, Math.ceil(barW), 170 * u);
    });
    // grey ramp shows JPEG banding at each quality preset
    const rampTop = barsTop + 182 * u;
    const steps = 32;
    const stepW = (win.w - 40 * u) / steps;
    for (let i = 0; i < steps; i++) {
      const v = Math.round((i / (steps - 1)) * 255);
      ctx.fillStyle = `rgb(${v},${v},${v})`;
      ctx.fillRect(win.x + 20 * u + i * stepW, rampTop, Math.ceil(stepW), 36 * u);
    }
    ctx.fillStyle = "#1f2933";
    ctx.font = `600 ${16 * u}px system-ui, sans-serif`;
    ctx.fillText(`${display.name}  ·  ${W}×${H}  ·  ${this.quality}`, win.x + 20 * u, rampTop + 64 * u);
    const lineRect = { x: win.x + 20 * u, y: rampTop + 84 * u, w: win.w - 40 * u, h: 40 * u };
    ctx.fillStyle = "#f6f8fa";
    ctx.fillRect(lineRect.x, lineRect.y, lineRect.w, lineRect.h);
    ctx.fillStyle = "#334155";
    ctx.font = `${15 * u}px ui-monospace, Menlo, monospace`;
    const ms = String(now.getMilliseconds()).padStart(3, "0");
    ctx.fillText(`frame ${this.frameNo}   ${clock}.${ms}   seq ${this.seq}`, lineRect.x + 8 * u, lineRect.y + lineRect.h / 2);
    dynamic.push(lineRect);

    // Input panel
    const panel = { x: 860 * u, y: 70 * u, w: 680 * u, h: 470 * u };
    this.drawWindow(panel, "Input received");
    const px = this.pointer;
    const lines = [
      `Pointer   ${px ? `${px.x.toFixed(3)}, ${px.y.toFixed(3)}  (${Math.round(px.x * W)}, ${Math.round(px.y * H)} px)` : "—"}`,
      `Buttons   ${this.buttons.size ? [...this.buttons].join(", ") : "none"}`,
      `Scroll    ${Math.round(this.scroll)} px`,
      `Last key  ${this.lastKey}`,
      `Typed     ${this.typed.slice(-44)}${this.frameNo % 20 < 10 ? "▏" : " "}`,
      `Clipboard ${this.clipboardSync ? "sync on" : "sync off"}${this.clipboardText ? ` · “${this.clipboardText.slice(0, 26)}”` : ""}`,
    ];
    ctx.fillStyle = "#1f2933";
    ctx.font = `${16 * u}px ui-monospace, Menlo, monospace`;
    lines.forEach((line, i) => ctx.fillText(line, panel.x + 24 * u, panel.y + 70 * u + i * 44 * u));
    const panelBody = { x: panel.x, y: panel.y + 32 * u, w: panel.w, h: panel.h - 32 * u };
    if (this.panelDirty || this.frameNo % 10 === 0) dynamic.push(panelBody);
    this.panelDirty = false;

    // Bouncing ball in the lower area
    const areaTop = 580 * u;
    const radius = 26 * u;
    const ball = this.ball;
    ball.x += ball.vx;
    ball.y += ball.vy;
    if (ball.x < 0 || ball.x > 1) ball.vx *= -1;
    if (ball.y < 0 || ball.y > 1) ball.vy *= -1;
    ball.x = Math.min(1, Math.max(0, ball.x));
    ball.y = Math.min(1, Math.max(0, ball.y));
    const bx = radius + ball.x * (W - 2 * radius);
    const by = areaTop + radius + ball.y * (H - areaTop - 2 * radius - 8 * u);
    ctx.fillStyle = "#38bdf8";
    ctx.beginPath();
    ctx.arc(bx, by, radius, 0, Math.PI * 2);
    ctx.fill();
    dynamic.push({ x: bx - radius - 2, y: by - radius - 2, w: 2 * radius + 4, h: 2 * radius + 4 });

    // Click ripples
    const t = performance.now();
    this.ripples = this.ripples.filter((r) => t - r.t < 500);
    for (const ripple of this.ripples) {
      const p = (t - ripple.t) / 500;
      const rx = ripple.x * W;
      const ry = ripple.y * H;
      const rr = (8 + 30 * p) * u;
      ctx.strokeStyle = `rgba(250,204,21,${1 - p})`;
      ctx.lineWidth = 3 * u;
      ctx.beginPath();
      ctx.arc(rx, ry, rr, 0, Math.PI * 2);
      ctx.stroke();
      const max = 42 * u;
      dynamic.push({ x: rx - max, y: ry - max, w: 2 * max, h: 2 * max });
    }

    // Remote cursor
    if (px) {
      const cx = px.x * W;
      const cy = px.y * H;
      const s = 1.1 * u;
      ctx.beginPath();
      ctx.moveTo(cx, cy);
      ctx.lineTo(cx, cy + 22 * s);
      ctx.lineTo(cx + 6 * s, cy + 17 * s);
      ctx.lineTo(cx + 10 * s, cy + 26 * s);
      ctx.lineTo(cx + 14 * s, cy + 24 * s);
      ctx.lineTo(cx + 10 * s, cy + 15 * s);
      ctx.lineTo(cx + 17 * s, cy + 15 * s);
      ctx.closePath();
      ctx.fillStyle = "#ffffff";
      ctx.strokeStyle = "#0b0f14";
      ctx.lineWidth = 1.5 * u;
      ctx.fill();
      ctx.stroke();
      dynamic.push({ x: cx - 4, y: cy - 4, w: 26 * s + 8, h: 30 * s + 8 });
    }

    return dynamic;
  }

  private drawWindow(rect: Rect, title: string) {
    const { ctx } = this;
    const u = this.width / 1600;
    ctx.fillStyle = "rgba(0,0,0,0.28)";
    ctx.fillRect(rect.x + 4 * u, rect.y + 6 * u, rect.w, rect.h);
    ctx.fillStyle = "#ffffff";
    ctx.fillRect(rect.x, rect.y, rect.w, rect.h);
    ctx.fillStyle = "#e7ebef";
    ctx.fillRect(rect.x, rect.y, rect.w, 32 * u);
    ["#ef4444", "#f59e0b", "#22c55e"].forEach((color, i) => {
      ctx.fillStyle = color;
      ctx.beginPath();
      ctx.arc(rect.x + (18 + i * 18) * u, rect.y + 16 * u, 5.5 * u, 0, Math.PI * 2);
      ctx.fill();
    });
    ctx.fillStyle = "#334155";
    ctx.font = `600 ${13 * u}px system-ui, sans-serif`;
    ctx.textBaseline = "middle";
    ctx.textAlign = "center";
    ctx.fillText(title, rect.x + rect.w / 2, rect.y + 16 * u);
    ctx.textAlign = "left";
  }
}
