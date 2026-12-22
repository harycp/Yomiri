import { useLayoutEffect, useRef } from "react";

export interface PaperTurnSnapshot {
  id: number;
  direction: "next" | "prev";
  isDouble: boolean;
  isRtl: boolean;
  viewportWidth: number;
  viewportHeight: number;
  colWidth: number;
  colGap: number;
  fromScrollLeft: number;
  toScrollLeft: number;
  paperBg: string;
  paperFg: string;
  isDark: boolean;
  /** Pre-cloned article HTML subtree (exact copy, zero live DOM mutation). */
  clonedProseHtml: string;
  proseStyle: React.CSSProperties;
  proseClassName: string;
  /** Starting progress (0 for click/key/wheel, or live drag fraction 0..1). */
  initialProgress?: number;
  /** When true, animation holds at `controlledProgressRef` until released. */
  dragging?: boolean;
  /** Cancels back to 0 (spring-back) instead of finishing to 1. */
  cancelBack?: boolean;
  durationMs?: number;
  onComplete: (completed: boolean) => void;
}

interface PaperTurnOverlayProps {
  snapshot: PaperTurnSnapshot;
  /** Live progress ref (0..1) mutated at 60fps during pointer drag. */
  dragProgressRef: React.MutableRefObject<number>;
}

function easeOutCubic(t: number): number {
  const x = Math.max(0, Math.min(1, t));
  return 1 - (1 - x) ** 3;
}

function easeInOutQuad(t: number): number {
  const x = Math.max(0, Math.min(1, t));
  return x < 0.5 ? 2 * x * x : 1 - (-2 * x + 2) ** 2 / 2;
}

interface ClonedPageSliceProps {
  snapshot: PaperTurnSnapshot;
  scrollLeft: number;
  sliceLeft: number;
  sliceWidth: number;
  mirrored?: boolean;
  opacity?: number;
}

function ClonedPageSlice({
  snapshot,
  scrollLeft,
  sliceLeft,
  sliceWidth,
  mirrored = false,
  opacity = 1,
}: ClonedPageSliceProps) {
  return (
    <div
      style={{
        position: "absolute",
        top: 0,
        left: 0,
        width: `${sliceWidth}px`,
        height: `${snapshot.viewportHeight}px`,
        overflow: "hidden",
        opacity,
        transform: mirrored ? "scaleX(-1)" : undefined,
        pointerEvents: "none",
      }}
    >
      <div
        style={{
          position: "absolute",
          top: 0,
          left: `${-(sliceLeft + scrollLeft)}px`,
          width: `${snapshot.viewportWidth}px`,
          height: `${snapshot.viewportHeight}px`,
          columnWidth: `${snapshot.colWidth}px`,
          columnGap: `${snapshot.colGap}px`,
          columnFill: "auto",
          direction: snapshot.isRtl ? "rtl" : "ltr",
        }}
      >
        <article
          className={snapshot.proseClassName}
          style={snapshot.proseStyle}
          dangerouslySetInnerHTML={{ __html: snapshot.clonedProseHtml }}
        />
      </div>
    </div>
  );
}

/**
 * Zero-DOM-mutation layered paper-turn animation overlay.
 *
 * - Single page mode: cylindrical rolling paper peel with moving fold crease,
 *   mirrored translucent ink bleed-through on the underside flap, specular paper ridge,
 *   and dynamic cast shadow over the freshly revealed page underneath.
 * - Double spread mode: true 3D hardcover spine flip (`perspective(2200px) rotateY(...)`)
 *   with cloned front & back faces, dynamic curvature sheen, and sweeping gutter shadows.
 *
 * All frame updates mutate DOM refs directly inside `requestAnimationFrame` for 60–120fps fluidity.
 */
export function PaperTurnOverlay({
  snapshot,
  dragProgressRef,
}: PaperTurnOverlayProps) {
  const {
    direction,
    isDouble,
    viewportWidth: W,
    viewportHeight: H,
    paperBg,
    isDark,
    fromScrollLeft,
    toScrollLeft,
    initialProgress = 0,
    dragging = false,
    cancelBack = false,
    durationMs,
    onComplete,
  } = snapshot;

  // Refs for single-page cylindrical peel
  const frontClipRef = useRef<HTMLDivElement | null>(null);
  const frontShadeRef = useRef<HTMLDivElement | null>(null);
  const flapRef = useRef<HTMLDivElement | null>(null);
  const flapHighlightRef = useRef<HTMLDivElement | null>(null);
  const castShadowRef = useRef<HTMLDivElement | null>(null);
  const innerShadowRef = useRef<HTMLDivElement | null>(null);

  // Refs for double-spread 3D spine flip
  const leafRef = useRef<HTMLDivElement | null>(null);
  const frontFaceShadeRef = useRef<HTMLDivElement | null>(null);
  const backFaceShadeRef = useRef<HTMLDivElement | null>(null);
  const rightUnderShadowRef = useRef<HTMLDivElement | null>(null);
  const leftUnderShadowRef = useRef<HTMLDivElement | null>(null);

  const doneCalledRef = useRef(false);

  const effectiveForward = snapshot.isRtl
    ? direction === "prev"
    : direction === "next";

  const backTint = isDark
    ? `color-mix(in srgb, ${paperBg} 88%, #34343a)`
    : `color-mix(in srgb, ${paperBg} 93%, #c9bfa9)`;
  const shadowColor = isDark ? "rgba(0, 0, 0, 0.62)" : "rgba(38, 30, 20, 0.28)";
  const softShadowColor = isDark
    ? "rgba(0, 0, 0, 0.36)"
    : "rgba(38, 30, 20, 0.14)";
  const sheenColor = isDark
    ? "rgba(255, 255, 255, 0.08)"
    : "rgba(255, 255, 255, 0.56)";

  useLayoutEffect(() => {
    doneCalledRef.current = false;

    const applyProgress = (rawP: number) => {
      const p = Math.max(0, Math.min(1, rawP));
      const sinP = Math.sin(p * Math.PI);

      if (isDouble) {
        const leaf = leafRef.current;
        if (leaf) {
          const deg = effectiveForward ? -180 * p : 180 * p;
          leaf.style.transform = `rotateY(${deg.toFixed(2)}deg)`;
        }
        if (frontFaceShadeRef.current) {
          const shade = p < 0.5 ? sinP * 0.48 : 0.48;
          frontFaceShadeRef.current.style.opacity = shade.toFixed(3);
        }
        if (backFaceShadeRef.current) {
          const shade = p >= 0.5 ? sinP * 0.42 : 0.42;
          backFaceShadeRef.current.style.opacity = shade.toFixed(3);
        }
        if (rightUnderShadowRef.current) {
          const op = effectiveForward
            ? Math.max(0, Math.sin(Math.min(1, p * 1.15) * Math.PI) * 0.9)
            : p > 0.45
              ? Math.sin(((p - 0.45) / 0.55) * Math.PI) * 0.85
              : 0;
          rightUnderShadowRef.current.style.opacity = op.toFixed(3);
        }
        if (leftUnderShadowRef.current) {
          const op = !effectiveForward
            ? Math.max(0, Math.sin(Math.min(1, p * 1.15) * Math.PI) * 0.9)
            : p > 0.45
              ? Math.sin(((p - 0.45) / 0.55) * Math.PI) * 0.85
              : 0;
          leftUnderShadowRef.current.style.opacity = op.toFixed(3);
        }
        return;
      }

      // Single-page cylindrical peel geometry
      if (effectiveForward) {
        const foldX = W * (1 - p);
        const flapW = Math.min(foldX, W * (sinP * 0.44 + (1 - p) * 0.06 * Math.min(1, p * 6)));
        const skewDeg = -sinP * 1.5;

        if (frontClipRef.current) {
          frontClipRef.current.style.width = `${Math.max(0, foldX).toFixed(1)}px`;
        }
        if (frontShadeRef.current) {
          frontShadeRef.current.style.left = `${Math.max(0, foldX - 42).toFixed(1)}px`;
          frontShadeRef.current.style.opacity = Math.min(1, sinP * 1.15).toFixed(3);
        }
        if (flapRef.current) {
          flapRef.current.style.left = `${Math.max(0, foldX - flapW).toFixed(1)}px`;
          flapRef.current.style.width = `${Math.max(0, flapW).toFixed(1)}px`;
          flapRef.current.style.transform = `skewY(${skewDeg.toFixed(2)}deg)`;
          flapRef.current.style.opacity = p > 0.005 && p < 0.998 ? "1" : "0";
        }
        if (flapHighlightRef.current) {
          flapHighlightRef.current.style.opacity = Math.min(1, sinP * 1.2).toFixed(3);
        }
        if (castShadowRef.current) {
          const shadowW = Math.min(W - foldX, Math.max(24, W * (0.08 + sinP * 0.22)));
          castShadowRef.current.style.left = `${Math.max(0, foldX).toFixed(1)}px`;
          castShadowRef.current.style.width = `${Math.max(0, shadowW).toFixed(1)}px`;
          castShadowRef.current.style.opacity = Math.min(1, sinP * 1.25).toFixed(3);
        }
        if (innerShadowRef.current) {
          const leftEdge = Math.max(0, foldX - flapW);
          const innerW = Math.min(leftEdge, 34);
          innerShadowRef.current.style.left = `${Math.max(0, leftEdge - innerW).toFixed(1)}px`;
          innerShadowRef.current.style.width = `${Math.max(0, innerW).toFixed(1)}px`;
          innerShadowRef.current.style.opacity = Math.min(1, sinP * 1.05).toFixed(3);
        }
      } else {
        // Backward peel: previous page sweeps in from left edge (0 -> W)
        const foldX = W * p;
        const flapW = Math.min(W - foldX, W * (sinP * 0.44 + p * 0.06 * Math.min(1, (1 - p) * 6)));
        const skewDeg = sinP * 1.5;

        if (frontClipRef.current) {
          frontClipRef.current.style.width = `${Math.max(0, foldX).toFixed(1)}px`;
        }
        if (frontShadeRef.current) {
          frontShadeRef.current.style.left = `${Math.max(0, foldX - 42).toFixed(1)}px`;
          frontShadeRef.current.style.opacity = Math.min(1, sinP * 1.1).toFixed(3);
        }
        if (flapRef.current) {
          flapRef.current.style.left = `${Math.max(0, foldX).toFixed(1)}px`;
          flapRef.current.style.width = `${Math.max(0, flapW).toFixed(1)}px`;
          flapRef.current.style.transform = `skewY(${skewDeg.toFixed(2)}deg)`;
          flapRef.current.style.opacity = p > 0.005 && p < 0.998 ? "1" : "0";
        }
        if (flapHighlightRef.current) {
          flapHighlightRef.current.style.opacity = Math.min(1, sinP * 1.2).toFixed(3);
        }
        if (castShadowRef.current) {
          const shadowStart = foldX + flapW;
          const shadowW = Math.min(W - shadowStart, Math.max(24, W * (0.08 + sinP * 0.22)));
          castShadowRef.current.style.left = `${Math.max(0, shadowStart).toFixed(1)}px`;
          castShadowRef.current.style.width = `${Math.max(0, shadowW).toFixed(1)}px`;
          castShadowRef.current.style.opacity = Math.min(1, sinP * 1.25).toFixed(3);
        }
        if (innerShadowRef.current) {
          innerShadowRef.current.style.opacity = "0";
        }
      }
    };

    if (dragging) {
      let raf = 0;
      const tick = () => {
        applyProgress(dragProgressRef.current);
        raf = requestAnimationFrame(tick);
      };
      applyProgress(dragProgressRef.current);
      raf = requestAnimationFrame(tick);
      return () => cancelAnimationFrame(raf);
    }

    const from = initialProgress;
    const target = cancelBack ? 0 : 1;
    const remaining = Math.abs(target - from);
    const totalMs =
      durationMs ?? Math.max(180, Math.round((isDouble ? 540 : 440) * Math.max(0.45, remaining)));
    const startTs = performance.now();
    let raf = 0;

    const frame = (now: number) => {
      const t = Math.min(1, (now - startTs) / totalMs);
      const eased = initialProgress > 0.02 ? easeOutCubic(t) : easeInOutQuad(t);
      const cur = from + (target - from) * eased;
      applyProgress(cur);
      if (t < 1) {
        raf = requestAnimationFrame(frame);
      } else if (!doneCalledRef.current) {
        doneCalledRef.current = true;
        onComplete(!cancelBack);
      }
    };

    applyProgress(from);
    raf = requestAnimationFrame(frame);
    return () => cancelAnimationFrame(raf);
  }, [
    W,
    cancelBack,
    dragProgressRef,
    dragging,
    durationMs,
    effectiveForward,
    initialProgress,
    isDouble,
    onComplete,
  ]);

  if (isDouble) {
    const halfW = W / 2;
    return (
      <div
        className="pointer-events-none absolute inset-0 z-20 overflow-hidden"
        style={{ perspective: "2200px", transformStyle: "preserve-3d" }}
      >
        {/* Hold static half on departing side so spine flip reveals cleanly */}
        <div
          style={{
            position: "absolute",
            top: 0,
            left: effectiveForward ? 0 : `${halfW}px`,
            width: `${halfW}px`,
            height: `${H}px`,
            backgroundColor: paperBg,
            overflow: "hidden",
            zIndex: 1,
          }}
        >
          <ClonedPageSlice
            snapshot={snapshot}
            scrollLeft={fromScrollLeft}
            sliceLeft={effectiveForward ? 0 : halfW}
            sliceWidth={halfW}
          />
          <div
            ref={effectiveForward ? leftUnderShadowRef : rightUnderShadowRef}
            style={{
              position: "absolute",
              inset: 0,
              opacity: 0,
              background: effectiveForward
                ? `linear-gradient(to left, ${shadowColor} 0%, ${softShadowColor} 38%, transparent 80%)`
                : `linear-gradient(to right, ${shadowColor} 0%, ${softShadowColor} 38%, transparent 80%)`,
            }}
          />
        </div>

        {/* Cast shadow across live incoming half underneath */}
        <div
          ref={effectiveForward ? rightUnderShadowRef : leftUnderShadowRef}
          style={{
            position: "absolute",
            top: 0,
            left: effectiveForward ? `${halfW}px` : 0,
            width: `${halfW}px`,
            height: `${H}px`,
            opacity: 0,
            zIndex: 2,
            background: effectiveForward
              ? `linear-gradient(to right, ${shadowColor} 0%, ${softShadowColor} 34%, transparent 78%)`
              : `linear-gradient(to left, ${shadowColor} 0%, ${softShadowColor} 34%, transparent 78%)`,
          }}
        />

        {/* Double-sided 3D flipping leaf pivoting from center spine */}
        <div
          ref={leafRef}
          style={{
            position: "absolute",
            top: 0,
            left: effectiveForward ? `${halfW}px` : 0,
            width: `${halfW}px`,
            height: `${H}px`,
            transformOrigin: effectiveForward ? "left center" : "right center",
            transformStyle: "preserve-3d",
            willChange: "transform",
            zIndex: 4,
          }}
        >
          {/* Front face: departing outer page */}
          <div
            style={{
              position: "absolute",
              inset: 0,
              backgroundColor: paperBg,
              overflow: "hidden",
              backfaceVisibility: "hidden",
              WebkitBackfaceVisibility: "hidden",
              boxShadow: effectiveForward
                ? `inset 18px 0 28px -20px ${shadowColor}`
                : `inset -18px 0 28px -20px ${shadowColor}`,
            }}
          >
            <ClonedPageSlice
              snapshot={snapshot}
              scrollLeft={fromScrollLeft}
              sliceLeft={effectiveForward ? halfW : 0}
              sliceWidth={halfW}
            />
            <div
              ref={frontFaceShadeRef}
              style={{
                position: "absolute",
                inset: 0,
                opacity: 0,
                background: effectiveForward
                  ? `linear-gradient(to left, ${shadowColor} 0%, rgba(0,0,0,0.08) 55%, ${sheenColor} 88%, transparent 100%)`
                  : `linear-gradient(to right, ${shadowColor} 0%, rgba(0,0,0,0.08) 55%, ${sheenColor} 88%, transparent 100%)`,
              }}
            />
          </div>

          {/* Back face: incoming opposite page */}
          <div
            style={{
              position: "absolute",
              inset: 0,
              backgroundColor: paperBg,
              overflow: "hidden",
              transform: "rotateY(180deg)",
              backfaceVisibility: "hidden",
              WebkitBackfaceVisibility: "hidden",
              boxShadow: effectiveForward
                ? `inset -18px 0 28px -20px ${shadowColor}`
                : `inset 18px 0 28px -20px ${shadowColor}`,
            }}
          >
            <ClonedPageSlice
              snapshot={snapshot}
              scrollLeft={toScrollLeft}
              sliceLeft={effectiveForward ? 0 : halfW}
              sliceWidth={halfW}
            />
            <div
              ref={backFaceShadeRef}
              style={{
                position: "absolute",
                inset: 0,
                opacity: 0,
                background: effectiveForward
                  ? `linear-gradient(to right, ${shadowColor} 0%, rgba(0,0,0,0.06) 52%, ${sheenColor} 88%, transparent 100%)`
                  : `linear-gradient(to left, ${shadowColor} 0%, rgba(0,0,0,0.06) 52%, ${sheenColor} 88%, transparent 100%)`,
              }}
            />
          </div>
        </div>
      </div>
    );
  }

  // Single-page rolling cylindrical curl
  const topSliceScroll = effectiveForward ? fromScrollLeft : toScrollLeft;
  const bleedSliceScroll = effectiveForward ? fromScrollLeft : toScrollLeft;

  return (
    <div className="pointer-events-none absolute inset-0 z-20 overflow-hidden">
      {/* Moving shadow cast onto the lower exposed page */}
      <div
        ref={castShadowRef}
        style={{
          position: "absolute",
          top: 0,
          bottom: 0,
          left: `${W}px`,
          width: "64px",
          opacity: 0,
          background: `linear-gradient(to right, ${shadowColor} 0%, ${softShadowColor} 36%, transparent 100%)`,
        }}
      />

      {/* Shadow cast by the curled flap onto the departing page (forward turn) */}
      <div
        ref={innerShadowRef}
        style={{
          position: "absolute",
          top: 0,
          bottom: 0,
          left: `${W}px`,
          width: "32px",
          opacity: 0,
          background: `linear-gradient(to left, ${softShadowColor} 0%, transparent 100%)`,
        }}
      />

      {/* Clipped front sheet (departing page for forward, incoming page for backward) */}
      <div
        ref={frontClipRef}
        style={{
          position: "absolute",
          top: 0,
          left: 0,
          width: effectiveForward ? `${W}px` : "0px",
          height: `${H}px`,
          backgroundColor: paperBg,
          overflow: "hidden",
        }}
      >
        <ClonedPageSlice
          snapshot={snapshot}
          scrollLeft={topSliceScroll}
          sliceLeft={0}
          sliceWidth={W}
        />
        <div
          ref={frontShadeRef}
          style={{
            position: "absolute",
            top: 0,
            bottom: 0,
            width: "42px",
            opacity: 0,
            background: `linear-gradient(to left, ${softShadowColor} 0%, transparent 100%)`,
          }}
        />
      </div>

      {/* Curled underside paper flap with mirrored subtle ink bleed-through + specular ridge */}
      <div
        ref={flapRef}
        style={{
          position: "absolute",
          top: "-6px",
          bottom: "-6px",
          left: `${W}px`,
          width: "0px",
          opacity: 0,
          overflow: "hidden",
          backgroundColor: backTint,
          transformOrigin: effectiveForward ? "right center" : "left center",
          boxShadow: effectiveForward
            ? `-10px 0 24px ${softShadowColor}, 2px 0 6px ${shadowColor}`
            : `10px 0 24px ${softShadowColor}, -2px 0 6px ${shadowColor}`,
          willChange: "left, width, transform, opacity",
        }}
      >
        <div
          style={{
            position: "absolute",
            inset: "6px 0",
            overflow: "hidden",
          }}
        >
          <ClonedPageSlice
            snapshot={snapshot}
            scrollLeft={bleedSliceScroll}
            sliceLeft={0}
            sliceWidth={W}
            mirrored
            opacity={isDark ? 0.08 : 0.11}
          />
        </div>
        <div
          ref={flapHighlightRef}
          style={{
            position: "absolute",
            inset: 0,
            opacity: 0,
            background: effectiveForward
              ? `linear-gradient(to left, ${shadowColor} 0%, ${sheenColor} 18%, transparent 56%, ${softShadowColor} 92%, ${shadowColor} 100%)`
              : `linear-gradient(to right, ${shadowColor} 0%, ${sheenColor} 18%, transparent 56%, ${softShadowColor} 92%, ${shadowColor} 100%)`,
          }}
        />
      </div>
    </div>
  );
}
