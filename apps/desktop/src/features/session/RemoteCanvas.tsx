import { useEffect, useId, useRef, useState } from "react";
import { sendInput } from "../../app/actions";
import { attachVideo } from "../../lib/bridge";
import type { ScaleMode } from "../../lib/video/geometry";
import { contentBox } from "../../lib/video/geometry";
import { InputCapture } from "../../lib/video/input";
import { VideoRenderer, type FrameInfo } from "../../lib/video/renderer";

interface RemoteCanvasProps {
  sessionId: string;
  /** Attach the video stream (session is connected). */
  streaming: boolean;
  /** This session's tab is the visible one. */
  isActive: boolean;
  scale: ScaleMode;
  /** Mouse + keyboard are forwarded (host granted control). */
  inputEnabled: boolean;
  /** Called once the first frame is on screen (and again after a reset). */
  onFirstFrame?: (hasFrame: boolean) => void;
  /** Escape was held: keyboard focus should leave the remote screen. */
  onKeyboardRelease: () => void;
  label: string;
  /** How to get the keyboard back (read out while input is forwarded). */
  releaseHint: string;
}

/**
 * The remote screen: decodes §5.3 packets onto a <canvas> sized to the remote
 * frame, scales it (fit / 1:1) and captures input on it.
 */
export function RemoteCanvas({
  sessionId,
  streaming,
  isActive,
  scale,
  inputEnabled,
  onFirstFrame,
  onKeyboardRelease,
  label,
  releaseHint,
}: RemoteCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const cursorRef = useRef<HTMLDivElement>(null);
  const rendererRef = useRef<VideoRenderer | null>(null);
  const [frame, setFrame] = useState<{ width: number; height: number } | null>(null);
  const [dpr, setDpr] = useState(() => window.devicePixelRatio || 1);
  const hintId = useId();

  // Latest props for the long-lived renderer / input callbacks.
  const live = useRef({ scale, inputEnabled, isActive, onFirstFrame, onKeyboardRelease, pointerInside: false });
  useEffect(() => {
    live.current = { ...live.current, scale, inputEnabled, isActive, onFirstFrame, onKeyboardRelease };
  });

  // ---- video: renderer + channel, alive while the session streams
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !streaming) return;

    let disposed = false;
    let detach: (() => void) | null = null;
    let generation = 0;
    let firstFrame = false;

    const attach = async () => {
      const mine = ++generation;
      detach?.();
      detach = null;
      try {
        const close = await attachVideo(sessionId, (packet) => renderer.push(packet));
        if (disposed || mine !== generation) close();
        else detach = close;
      } catch (error) {
        console.warn("attach_video failed", error);
      }
    };

    const renderer = new VideoRenderer(canvas, {
      onResync: (reason) => {
        console.debug(`[video ${sessionId}] resync: ${reason}`);
        void attach();
      },
      onSize: (width, height) => setFrame({ width, height }),
      onFrame: (info) => {
        if (!firstFrame) {
          firstFrame = true;
          live.current.onFirstFrame?.(true);
        }
        moveRemoteCursor(info);
      },
    });
    rendererRef.current = renderer;
    renderer.setPaused(!live.current.isActive || document.hidden);
    void attach();

    return () => {
      disposed = true;
      generation++;
      detach?.();
      renderer.dispose();
      rendererRef.current = null;
      live.current.onFirstFrame?.(false);
    };
    // moveRemoteCursor only touches refs.
  }, [sessionId, streaming]);

  // ---- pause decoding while the tab or window is hidden
  useEffect(() => {
    const update = () => rendererRef.current?.setPaused(!isActive || document.hidden);
    update();
    document.addEventListener("visibilitychange", update);
    return () => document.removeEventListener("visibilitychange", update);
  }, [isActive, streaming]);

  // ---- input capture
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const capture = new InputCapture(canvas, {
      getGeometry: () => {
        const size = rendererRef.current?.frameSize;
        return size ? { frameWidth: size.width, frameHeight: size.height, mode: live.current.scale } : null;
      },
      isEnabled: () => live.current.inputEnabled && live.current.isActive,
      send: (events) => sendInput(sessionId, events),
      onPointerInside: (inside) => {
        live.current.pointerInside = inside;
        if (cursorRef.current && inside) cursorRef.current.style.opacity = "0";
      },
      // Every key goes to the remote machine, Tab included; holding Escape is
      // the way back to the app, so the keyboard is never trapped here.
      onKeyboardRelease: () => live.current.onKeyboardRelease(),
    });
    // detach() also releases anything still held down remotely.
    return capture.attach();
  }, [sessionId]);

  // Focus the remote screen when its tab becomes active, so typing goes there.
  const hasFrame = frame !== null;
  useEffect(() => {
    if (isActive && streaming && inputEnabled && hasFrame) canvasRef.current?.focus({ preventScroll: true });
  }, [isActive, streaming, inputEnabled, hasFrame]);

  // Track devicePixelRatio (moving the window between displays) for 1:1 mode.
  useEffect(() => {
    const query = window.matchMedia(`(resolution: ${dpr}dppx)`);
    const onChange = () => setDpr(window.devicePixelRatio || 1);
    query.addEventListener("change", onChange);
    return () => query.removeEventListener("change", onChange);
  }, [dpr]);

  /** Remote cursor marker, only while the local pointer is not over the picture. */
  function moveRemoteCursor(info: FrameInfo) {
    const marker = cursorRef.current;
    const canvas = canvasRef.current;
    if (!marker || !canvas) return;
    if (info.cursorInFrame || info.cursorX < 0 || info.cursorY < 0 || live.current.pointerInside) {
      marker.style.opacity = "0";
      return;
    }
    const rect = canvas.getBoundingClientRect();
    const box = contentBox(rect, info.width, info.height, live.current.scale);
    const x = box.left - rect.left + (info.cursorX / info.width) * box.width;
    const y = box.top - rect.top + (info.cursorY / info.height) * box.height;
    marker.style.transform = `translate(${x}px, ${y}px)`;
    marker.style.opacity = "1";
  }

  const actual = scale === "actual" && frame;

  return (
    <div className={`absolute inset-0 ${actual ? "overflow-auto" : "overflow-hidden"}`}>
      <div className={actual ? "grid min-h-full min-w-full w-max place-items-center" : "size-full"}>
        <div className={actual ? "relative" : "relative size-full"}>
          <canvas
            ref={canvasRef}
            tabIndex={0}
            role="application"
            aria-label={label}
            aria-describedby={inputEnabled ? hintId : undefined}
            className={`block touch-none outline-none ${actual ? "" : "size-full object-contain"} ${
              hasFrame ? "" : "invisible"
            } ${inputEnabled ? "cursor-default" : "cursor-not-allowed"}`}
            style={actual ? { width: frame.width / dpr, height: frame.height / dpr } : undefined}
          />
          <span id={hintId} hidden>
            {releaseHint}
          </span>
          <div
            ref={cursorRef}
            aria-hidden="true"
            className="pointer-events-none absolute top-0 left-0 -ms-1.5 -mt-1.5 size-3 rounded-full border-2 border-stage-foreground bg-accent opacity-0 shadow transition-opacity"
          />
        </div>
      </div>
    </div>
  );
}
