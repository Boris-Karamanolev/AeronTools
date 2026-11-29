import { useEffect, useRef, useState, type ReactNode } from "react";

// Rate limit, not a staleness guard: the least time between two onChange calls while dragging,
// so a fast backend isn't written to on every pointer event.
const THROTTLE_MS = 25;

interface MacSliderProps {
  value: number;
  min?: number;
  max?: number;
  step?: number;
  disabled?: boolean;
  /** Return the write's promise and the knob holds the user's value until it settles. */
  onChange: (value: number) => void | Promise<unknown>;
  /** Rendered after the track with the value the knob shows, which runs ahead of `value` during a drag. */
  after?: (shown: number) => ReactNode;
  ariaLabel?: string;
}

/**
 * Native macOS-style thin capsule slider (4px track, accent fill, crisp 14px white knob).
 *
 * Uses cached track geometry + direct DOM/GPU updates on pointer move so dragging glides
 * pixel-smoothly at 60–120Hz with zero layout reflow. The slider owns the value it shows:
 * `value` is taken up only when the user isn't editing.
 */
export function MacSlider({
  value,
  min = 0,
  max = 1,
  step = 0.01,
  disabled = false,
  onChange,
  after,
  ariaLabel,
}: MacSliderProps) {
  const clamp = (raw: number) => Math.min(max, Math.max(min, raw));
  const quantize = (raw: number) => {
    const clamped = clamp(raw);
    if (step <= 0) return clamped;
    const steps = Math.round((clamped - min) / step);
    return Number((min + steps * step).toFixed(4));
  };
  const toRatio = (v: number) =>
    max > min ? Math.min(1, Math.max(0, (v - min) / (max - min))) : 0;

  const [visualRatio, setVisualRatio] = useState(() => toRatio(value));
  const [shown, setShown] = useState(() => quantize(value));
  const draggingRef = useRef(false);
  /** The newest write still on its way, and a count of the times one settled. */
  const pendingRef = useRef<Promise<unknown> | null>(null);
  const [settled, setSettled] = useState(0);
  const trackRef = useRef<HTMLDivElement | null>(null);
  const fillRef = useRef<HTMLDivElement | null>(null);
  const thumbRef = useRef<HTMLDivElement | null>(null);
  const trackRectRef = useRef<{ left: number; width: number } | null>(null);

  const lastEmitTimeRef = useRef(0);
  const lastEmittedValRef = useRef<number>(quantize(value));
  const pendingTimerRef = useRef<number | null>(null);
  const latestValRef = useRef<number>(quantize(value));

  const applyVisualRatio = (ratio: number) => {
    const clampedRatio = Math.min(1, Math.max(0, ratio));
    if (fillRef.current) {
      fillRef.current.style.transform = `scaleX(${clampedRatio})`;
    }
    if (thumbRef.current) {
      thumbRef.current.style.left = `${clampedRatio * 100}%`;
    }
  };

  // Guard: the user's value stays through a drag and until the newest write it caused settles, so an
  // echo of an older value can't move the knob back. Then `value` is taken up again.
  useEffect(() => {
    if (draggingRef.current || pendingRef.current) return;
    const q = quantize(value);
    const ratio = toRatio(value);
    latestValRef.current = q;
    lastEmittedValRef.current = q;
    setVisualRatio(ratio);
    applyVisualRatio(ratio);
    setShown(q);
  }, [value, min, max, step, settled]);

  useEffect(() => {
    return () => {
      if (pendingTimerRef.current !== null) {
        window.clearTimeout(pendingTimerRef.current);
      }
    };
  }, []);

  const emit = (next: number) => {
    lastEmitTimeRef.current = performance.now();
    lastEmittedValRef.current = next;
    const sent = onChange(next);
    if (!sent) return;
    pendingRef.current = sent;
    const settle = () => {
      if (pendingRef.current !== sent) return;
      pendingRef.current = null;
      setSettled((n) => n + 1);
    };
    sent.then(settle, settle);
  };

  const emitThrottled = (next: number, flush = false) => {
    latestValRef.current = next;
    const now = performance.now();
    if (flush) {
      if (pendingTimerRef.current !== null) {
        window.clearTimeout(pendingTimerRef.current);
        pendingTimerRef.current = null;
      }
      // A release or a click ends on the value the drag just sent; the device needn't get it twice.
      if (next !== lastEmittedValRef.current) emit(next);
      return;
    }
    if (next === lastEmittedValRef.current) return;
    const elapsed = now - lastEmitTimeRef.current;
    if (elapsed >= THROTTLE_MS) {
      emit(next);
    } else if (pendingTimerRef.current === null) {
      pendingTimerRef.current = window.setTimeout(() => {
        pendingTimerRef.current = null;
        if (latestValRef.current !== lastEmittedValRef.current) {
          emit(latestValRef.current);
        }
      }, THROTTLE_MS - elapsed);
    }
  };

  const ratioFromClientX = (clientX: number) => {
    const rect =
      trackRectRef.current ??
      (() => {
        const el = trackRef.current;
        if (!el) return null;
        const r = el.getBoundingClientRect();
        return { left: r.left, width: Math.max(1, r.width) };
      })();
    if (!rect) return visualRatio;
    return Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
  };

  const handlePointerPosition = (clientX: number, flush: boolean) => {
    const ratio = ratioFromClientX(clientX);
    const quantized = quantize(min + ratio * (max - min));
    // Smooth continuous thumb motion during drag; snap cleanly to quantized step on release
    const renderRatio = flush ? toRatio(quantized) : ratio;
    applyVisualRatio(renderRatio);
    if (flush) {
      setVisualRatio(renderRatio);
    }
    setShown(quantized);
    emitThrottled(quantized, flush);
  };

  return (
    <>
      <div
        ref={trackRef}
        role="slider"
        tabIndex={disabled ? -1 : 0}
        aria-label={ariaLabel}
        aria-valuemin={min}
        aria-valuemax={max}
        aria-valuenow={shown}
        aria-disabled={disabled}
        onPointerDown={(e) => {
          if (disabled) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          const r = e.currentTarget.getBoundingClientRect();
          trackRectRef.current = { left: r.left, width: Math.max(1, r.width) };
          draggingRef.current = true;
          handlePointerPosition(e.clientX, false);
        }}
        onPointerMove={(e) => {
          if (!draggingRef.current || disabled) return;
          handlePointerPosition(e.clientX, false);
        }}
        onPointerUp={(e) => {
          if (!draggingRef.current) return;
          draggingRef.current = false;
          handlePointerPosition(e.clientX, true);
          trackRectRef.current = null;
        }}
        onPointerCancel={() => {
          if (!draggingRef.current) return;
          draggingRef.current = false;
          trackRectRef.current = null;
          const ratio = toRatio(latestValRef.current);
          setVisualRatio(ratio);
          applyVisualRatio(ratio);
          emitThrottled(latestValRef.current, true);
        }}
        onKeyDown={(e) => {
          if (disabled) return;
          const delta = (max - min) * 0.05;
          if (e.key === "ArrowRight" || e.key === "ArrowUp") {
            e.preventDefault();
            const next = quantize(latestValRef.current + Math.max(step, delta));
            const ratio = toRatio(next);
            setVisualRatio(ratio);
            applyVisualRatio(ratio);
            setShown(next);
            emitThrottled(next, true);
          } else if (e.key === "ArrowLeft" || e.key === "ArrowDown") {
            e.preventDefault();
            const next = quantize(latestValRef.current - Math.max(step, delta));
            const ratio = toRatio(next);
            setVisualRatio(ratio);
            applyVisualRatio(ratio);
            setShown(next);
            emitThrottled(next, true);
          }
        }}
        className={`relative flex h-5 flex-1 touch-none select-none items-center ${
          disabled ? "cursor-default opacity-40" : "cursor-pointer"
        }`}
      >
        {/* Background track */}
        <div className="relative h-[4px] w-full overflow-hidden rounded-full bg-white/[0.14]">
          <div
            ref={fillRef}
            className="h-full w-full origin-left rounded-full will-change-transform"
            style={{
              transform: `scaleX(${visualRatio})`,
              backgroundColor: disabled ? "rgba(255,255,255,0.28)" : "#0a84ff",
            }}
          />
        </div>

        {/* macOS circular white thumb */}
        <div
          ref={thumbRef}
          className="pointer-events-none absolute top-1/2 h-[14px] w-[14px] -translate-x-1/2 -translate-y-1/2 rounded-full bg-[#f5f5f7] will-change-[left]"
          style={{
            left: `${visualRatio * 100}%`,
            boxShadow: "0 1px 3px rgba(0,0,0,0.5), 0 0 0 0.5px rgba(0,0,0,0.28)",
          }}
        />
      </div>
      {after?.(shown)}
    </>
  );
}
