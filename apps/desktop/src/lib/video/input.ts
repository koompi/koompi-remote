import type { InputEvent, MouseButton } from "../bridge/contract";
import { clamp01, contentBox, toNormalized, type ScaleMode } from "./geometry";

export interface InputGeometry {
  frameWidth: number;
  frameHeight: number;
  mode: ScaleMode;
}

export interface InputCaptureOptions {
  /** Current frame size + scale mode; null until the first frame arrives. */
  getGeometry(): InputGeometry | null;
  /** False for view-only sessions: nothing is captured. */
  isEnabled(): boolean;
  /** Receives one batch per animation frame. */
  send(events: InputEvent[]): void;
  /** Local pointer entered / left the remote picture. */
  onPointerInside?(inside: boolean): void;
  /**
   * Escape held down (no modifiers) for RELEASE_HOLD_MS: hand the keyboard
   * back to the app. A short press still reaches the remote machine.
   */
  onKeyboardRelease?(): void;
}

/** How long Escape must be held to leave the remote screen. */
export const RELEASE_HOLD_MS = 1000;

const BUTTONS: Record<number, MouseButton> = {
  0: "left",
  1: "middle",
  2: "right",
  3: "back",
  4: "forward",
};

const LINE_HEIGHT_PX = 16;
const MODIFIERS = new Set([
  "ShiftLeft",
  "ShiftRight",
  "ControlLeft",
  "ControlRight",
  "AltLeft",
  "AltRight",
  "MetaLeft",
  "MetaRight",
  "CapsLock",
]);

/**
 * Captures pointer + keyboard on the remote canvas and turns them into
 * contract InputEvents with coordinates normalised to the remote display
 * (letterboxing accounted for). Events are coalesced and flushed once per
 * animation frame as a single `send_input` batch.
 */
export class InputCapture {
  private queue: InputEvent[] = [];
  private frame = 0;
  private readonly keysDown = new Set<string>();
  private readonly buttonsDown = new Set<MouseButton>();
  private pointerInside = false;
  private escapeTimer: number | undefined;
  private readonly element: HTMLElement;
  private readonly options: InputCaptureOptions;

  constructor(element: HTMLElement, options: InputCaptureOptions) {
    this.element = element;
    this.options = options;
  }

  attach(): () => void {
    const el = this.element;
    const listeners: Array<[EventTarget, string, EventListener, AddEventListenerOptions?]> = [
      [el, "pointermove", this.onPointerMove as EventListener],
      [el, "pointerdown", this.onPointerDown as EventListener],
      [el, "pointerup", this.onPointerUp as EventListener],
      [el, "pointercancel", this.onPointerUp as EventListener],
      [el, "pointerleave", this.onPointerLeave as EventListener],
      [el, "wheel", this.onWheel as EventListener, { passive: false }],
      [el, "contextmenu", this.onContextMenu],
      [el, "keydown", this.onKeyDown as EventListener],
      [el, "keyup", this.onKeyUp as EventListener],
      [el, "blur", this.onBlur],
      [window, "blur", this.onWindowBlur],
      [document, "visibilitychange", this.onVisibilityChange],
    ];
    for (const [target, type, handler, opts] of listeners) target.addEventListener(type, handler, opts);
    return () => {
      for (const [target, type, handler, opts] of listeners) target.removeEventListener(type, handler, opts);
      cancelAnimationFrame(this.frame);
      this.frame = 0;
      this.cancelEscape();
      if (this.hasPressed()) this.releaseAll();
    };
  }

  /** Release every key and button on the remote side and flush immediately. */
  releaseAll(): void {
    this.keysDown.clear();
    this.buttonsDown.clear();
    this.queue.push({ type: "releaseAll" });
    this.flush();
  }

  // ---------------------------------------------------------------- pointer

  private map(event: PointerEvent | WheelEvent) {
    const geometry = this.options.getGeometry();
    if (!geometry) return null;
    const box = contentBox(
      this.element.getBoundingClientRect(),
      geometry.frameWidth,
      geometry.frameHeight,
      geometry.mode,
    );
    return toNormalized(event.clientX, event.clientY, box);
  }

  private setInside(inside: boolean) {
    if (inside === this.pointerInside) return;
    this.pointerInside = inside;
    this.options.onPointerInside?.(inside);
  }

  private onPointerMove = (event: PointerEvent) => {
    const point = this.map(event);
    if (!point) return;
    this.setInside(point.inside);
    if (!this.options.isEnabled()) return;
    const captured = this.buttonsDown.size > 0;
    if (!point.inside && !captured) return;
    this.enqueue({ type: "mouseMove", x: clamp01(point.x), y: clamp01(point.y) });
  };

  private onPointerDown = (event: PointerEvent) => {
    this.element.focus({ preventScroll: true });
    if (!this.options.isEnabled()) return;
    const button = BUTTONS[event.button];
    const point = this.map(event);
    if (!button || !point || !point.inside) return;
    event.preventDefault();
    try {
      this.element.setPointerCapture(event.pointerId);
    } catch {
      // pointer may already be gone
    }
    const x = clamp01(point.x);
    const y = clamp01(point.y);
    this.buttonsDown.add(button);
    this.enqueue({ type: "mouseMove", x, y });
    this.enqueue({ type: "mouseButton", button, down: true, x, y });
  };

  private onPointerUp = (event: PointerEvent) => {
    const button = BUTTONS[event.button];
    if (!button || !this.buttonsDown.has(button)) return;
    this.buttonsDown.delete(button);
    const point = this.map(event);
    const x = clamp01(point?.x ?? 0);
    const y = clamp01(point?.y ?? 0);
    this.enqueue({ type: "mouseButton", button, down: false, x, y });
  };

  private onPointerLeave = () => {
    if (this.buttonsDown.size === 0) this.setInside(false);
  };

  private onWheel = (event: WheelEvent) => {
    event.preventDefault();
    if (!this.options.isEnabled()) return;
    const scale =
      event.deltaMode === WheelEvent.DOM_DELTA_LINE
        ? LINE_HEIGHT_PX
        : event.deltaMode === WheelEvent.DOM_DELTA_PAGE
          ? this.element.clientHeight
          : 1;
    const dx = event.deltaX * scale;
    const dy = event.deltaY * scale;
    if (dx === 0 && dy === 0) return;
    this.enqueue({ type: "wheel", dx, dy });
  };

  private onContextMenu = (event: Event) => event.preventDefault();

  // ---------------------------------------------------------------- keyboard

  private onKeyDown = (event: KeyboardEvent) => {
    if (!this.options.isEnabled()) return;
    // Everything goes to the remote machine while the canvas has focus.
    event.preventDefault();
    event.stopPropagation();
    if (event.isComposing || !event.code) return;
    if (this.isReleaseKey(event)) {
      // Held back until key up (a tap) or the hold time (a release), like the
      // browser's own "hold Esc to exit" for keyboard lock.
      if (this.escapeTimer === undefined && !event.repeat) {
        this.escapeTimer = window.setTimeout(() => {
          this.escapeTimer = undefined;
          if (this.hasPressed()) this.releaseAll();
          this.options.onKeyboardRelease?.();
        }, RELEASE_HOLD_MS);
      }
      return;
    }
    this.keysDown.add(event.code);
    this.enqueue({ type: "key", code: event.code, down: true });
  };

  /** Bare Escape, when the app wants a way out. With a modifier (Ctrl Shift Esc) it is an ordinary key. */
  private isReleaseKey(event: KeyboardEvent) {
    return (
      event.code === "Escape" &&
      this.options.onKeyboardRelease !== undefined &&
      !event.ctrlKey &&
      !event.altKey &&
      !event.metaKey &&
      !event.shiftKey
    );
  }

  private cancelEscape() {
    window.clearTimeout(this.escapeTimer);
    this.escapeTimer = undefined;
  }

  private onKeyUp = (event: KeyboardEvent) => {
    if (!this.options.isEnabled()) return;
    event.preventDefault();
    event.stopPropagation();
    if (!event.code) return;
    if (event.code === "Escape" && this.escapeTimer !== undefined) {
      // A tap: send the whole press now.
      this.cancelEscape();
      this.enqueue({ type: "key", code: "Escape", down: true });
      this.enqueue({ type: "key", code: "Escape", down: false });
      return;
    }
    this.keysDown.delete(event.code);
    this.enqueue({ type: "key", code: event.code, down: false });

    // macOS swallows keyup of other keys while Cmd is held: release them now
    // so the remote side never sees a stuck key after e.g. Cmd+C.
    if (event.code === "MetaLeft" || event.code === "MetaRight") {
      for (const code of [...this.keysDown]) {
        if (MODIFIERS.has(code)) continue;
        this.keysDown.delete(code);
        this.enqueue({ type: "key", code, down: false });
      }
    }
  };

  // ---------------------------------------------------------------- focus

  private hasPressed() {
    return this.keysDown.size > 0 || this.buttonsDown.size > 0;
  }

  private onBlur = () => {
    this.cancelEscape();
    // Focus left the remote screen: never leave keys held down remotely.
    if (this.options.isEnabled() || this.hasPressed()) this.releaseAll();
  };

  private onWindowBlur = () => {
    if (this.hasPressed()) this.releaseAll();
  };

  private onVisibilityChange = () => {
    if (document.visibilityState === "hidden" && this.hasPressed()) this.releaseAll();
  };

  // ---------------------------------------------------------------- batching

  private enqueue(event: InputEvent) {
    const last = this.queue[this.queue.length - 1];
    if (event.type === "mouseMove" && last?.type === "mouseMove") {
      this.queue[this.queue.length - 1] = event;
    } else if (event.type === "wheel" && last?.type === "wheel") {
      this.queue[this.queue.length - 1] = { type: "wheel", dx: last.dx + event.dx, dy: last.dy + event.dy };
    } else {
      this.queue.push(event);
    }
    if (this.frame === 0) this.frame = requestAnimationFrame(() => this.flush());
  }

  private flush() {
    cancelAnimationFrame(this.frame);
    this.frame = 0;
    if (this.queue.length === 0) return;
    const batch = this.queue;
    this.queue = [];
    this.options.send(batch);
  }
}

/** Key combination as a down/up sequence, e.g. ["ControlLeft","AltLeft","Delete"]. */
export function keyCombo(codes: string[]): InputEvent[] {
  const down = codes.map((code): InputEvent => ({ type: "key", code, down: true }));
  const up = [...codes].reverse().map((code): InputEvent => ({ type: "key", code, down: false }));
  return [...down, ...up];
}
