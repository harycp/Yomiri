import {
  useLayoutEffect,
  useRef,
  type PointerEvent,
  type MouseEvent,
} from "react";

type Direction = 1 | -1;
import type { Motion } from "./readerProfiles";

interface SwipeOptions {
  enabled: boolean;
  pageKey: string;
  rtl?: boolean;
  motion?: Motion;
  canStep: (delta: Direction) => boolean;
  step: (delta: Direction) => void;
  // Continuous chapters can render both sides of a turn from the live columns.
  startCurl?: (delta: Direction, progress: number) => boolean;
  updateCurl?: (progress: number) => void;
  settleCurl?: (commit: boolean, progress: number) => void;
}

interface Drag {
  id: number;
  x: number;
  y: number;
  time: number;
  width: number;
  sign: number;
  progress: number;
  delta?: Direction;
  curl?: boolean;
}

export function usePageSwipe({
  enabled,
  pageKey,
  rtl = false,
  motion = "curl",
  canStep,
  step,
  startCurl,
  updateCurl,
  settleCurl,
}: SwipeOptions) {
  const drag = useRef<Drag | null>(null);
  const suppressClick = useRef(0);
  const animation = useRef(0);
  const surface = useRef<HTMLElement | null>(null);

  function reset() {
    const el = surface.current;
    if (el) {
      delete el.dataset.turn;
      el.style.removeProperty("--hr-fold");
      el.style.removeProperty("--hr-fold-width");
      el.style.removeProperty("--hr-fold-top");
      el.style.removeProperty("transform");
      el.style.removeProperty("opacity");
    }
    surface.current = null;
    animation.current = 0;
  }
  const latestSettle = useRef(settleCurl);
  latestSettle.current = settleCurl;
  useLayoutEffect(() => {
    function abort() {
      const d = drag.current;
      if (d || animation.current)
        suppressClick.current = performance.now() + 360;
      drag.current = null;
      cancelAnimationFrame(animation.current);
      reset();
      if (d?.curl) latestSettle.current?.(false, d.progress);
    }
    const selection = () => {
      if (window.getSelection()?.isCollapsed === false) abort();
    };
    const hide = () => {
      if (document.hidden) abort();
    };
    if (enabled) {
      document.addEventListener("selectionchange", selection);
      document.addEventListener("visibilitychange", hide);
      window.addEventListener("blur", abort);
    }
    return () => {
      document.removeEventListener("selectionchange", selection);
      document.removeEventListener("visibilitychange", hide);
      window.removeEventListener("blur", abort);
      drag.current = null;
      cancelAnimationFrame(animation.current);
      reset();
    };
  }, [enabled, pageKey, motion, rtl]);

  // Fixed pages and chapter boundaries have no adjacent DOM column. Reveal a
  // sheet of paper over the live surface, leaving canvases and selections intact.
  function paint(d: Drag, p: number) {
    const el = surface.current;
    if (!el || motion === "none") return;
    if (motion === "fade") {
      el.style.opacity = String(1 - p);
      return;
    }
    if (motion === "push") {
      el.style.transform =
        "translate3d(" +
        d.sign * p * 100 +
        "%,0,0) scale(" +
        (1 - 0.08 * p) +
        ")";
      return;
    }
    if (motion === "slide") {
      el.style.transform = "translate3d(" + d.sign * p * 100 + "%,0,0)";
      return;
    }
    el.dataset.turn = d.sign < 0 ? "left" : "right";
    el.style.setProperty("--hr-fold", p * 100 + "%");
    el.style.setProperty(
      "--hr-fold-width",
      Math.sin(p * Math.PI) * Math.min(95, d.width * 0.22) + "px",
    );
  }

  function finish(cancel: boolean) {
    const d = drag.current;
    drag.current = null;
    if (!d?.delta) return;
    suppressClick.current = performance.now() + 360;
    const { delta, progress } = d;
    const distance = progress * d.width;
    const speed = distance / Math.max(1, performance.now() - d.time);
    const commit =
      !cancel && (progress >= 0.22 || (distance >= 32 && speed > 0.45));
    if (d.curl) {
      settleCurl?.(commit, progress);
      return;
    }
    if (motion === "none") {
      reset();
      if (commit) step(delta);
      return;
    }
    const start = performance.now();
    const end = commit ? 1 : 0;
    const ms = 100 + Math.abs(end - progress) * 155;
    const frame = (now: number) => {
      const t = Math.max(0, Math.min(1, (now - start) / ms));
      paint(d, progress + (end - progress) * (1 - (1 - t) ** 3));
      if (t < 1) animation.current = requestAnimationFrame(frame);
      else {
        if (commit) {
          step(delta);
          surface.current?.scrollTo(0, 0);
        }
        reset();
      }
    };
    animation.current = requestAnimationFrame(frame);
  }

  function onPointerDown(e: PointerEvent<HTMLElement>) {
    if (!e.isPrimary) {
      finish(true);
      suppressClick.current = performance.now() + 360;
      return;
    }
    if (
      !enabled ||
      animation.current ||
      e.button !== 0 ||
      e.pointerType === "pen"
    )
      return;
    suppressClick.current = 0;
    if (
      (e.target as Element).closest(
        "a,button,input,textarea,select,summary,dialog,[contenteditable=true],[role=button],.hr-pdf-table",
      )
    )
      return;
    const host = e.currentTarget;
    const rect = host.getBoundingClientRect();
    const rel = (e.clientX - rect.left) / rect.width;
    const mouse = e.pointerType === "mouse";
    if (
      mouse &&
      (!startCurl || motion !== "curl" || (rel > 0.16 && rel < 0.84))
    )
      return;
    if (
      window.getSelection()?.isCollapsed === false ||
      (window.visualViewport?.scale ?? 1) > 1.01
    )
      return;
    drag.current = {
      id: e.pointerId,
      x: e.clientX,
      y: e.clientY,
      time: performance.now(),
      width: Math.max(rect.width, 1),
      sign: mouse ? (rel < 0.5 ? 1 : -1) : 0,
      progress: 0,
    };
  }
  function onPointerMove(e: PointerEvent<HTMLElement>) {
    const d = drag.current;
    if (!d || e.pointerId !== d.id) return;
    const dx = e.clientX - d.x,
      dy = e.clientY - d.y;
    if (!d.delta) {
      if (Math.max(Math.abs(dx), Math.abs(dy)) < 9) return;
      suppressClick.current = performance.now() + 360;
      if (
        Math.abs(dx) < Math.abs(dy) * 1.25 ||
        (d.sign && dx * d.sign < 0) ||
        window.getSelection()?.isCollapsed === false ||
        (e.pointerType === "touch" && performance.now() - d.time > 450)
      ) {
        drag.current = null;
        return;
      }
      d.sign = Math.sign(dx);
      const delta = dx * (rtl ? -1 : 1) < 0 ? 1 : -1;
      if (!canStep(delta)) {
        drag.current = null;
        return;
      }
      d.delta = delta;
      try {
        e.currentTarget.setPointerCapture(e.pointerId);
      } catch {
        /* already released */
      }
      d.progress = Math.min(1, Math.abs(dx) / d.width);
      d.curl = motion === "curl" && startCurl?.(delta, d.progress);
      if (!d.curl) {
        surface.current = e.currentTarget;
        surface.current.style.setProperty(
          "--hr-fold-top",
          surface.current.scrollTop + "px",
        );
      }
    }
    d.progress = Math.min(1, Math.max(0, (dx * d.sign) / d.width));
    if (d.curl) updateCurl?.(d.progress);
    else paint(d, d.progress);
  }
  function cancel(e: PointerEvent<HTMLElement>) {
    if (e.pointerId === drag.current?.id) finish(true);
  }
  return {
    "data-page-swipe": enabled || undefined,
    onPointerDown,
    onPointerMove,
    onPointerUp(e: PointerEvent<HTMLElement>) {
      if (e.pointerId !== drag.current?.id) return;
      if (
        window.getSelection()?.isCollapsed === false ||
        document.hidden ||
        (window.visualViewport?.scale ?? 1) > 1.01
      ) {
        finish(true);
        return;
      }
      onPointerMove(e);
      finish(false);
    },
    onPointerCancel: cancel,
    onLostPointerCapture(e: PointerEvent<HTMLElement>) {
      // Android transfers implicit capture from a child to the reader.
      if (e.target === e.currentTarget) cancel(e);
    },
    onClickCapture(e: MouseEvent<HTMLElement>) {
      if (performance.now() < suppressClick.current) {
        e.preventDefault();
        e.stopPropagation();
      }
    },
  };
}
