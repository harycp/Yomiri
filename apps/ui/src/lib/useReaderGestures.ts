import { useEffect, useRef, useState } from "react";
import {
  brightnessFromDrag,
  twoFingerAction,
  wheelNavigation,
  type ReaderOptions,
  type TapAction,
} from "./readerProfiles";

export function useReaderEnvironment(options: ReaderOptions) {
  const [hour, setHour] = useState(() => new Date().getHours());
  const [reduced, setReduced] = useState(
    () => matchMedia("(prefers-reduced-motion: reduce)").matches,
  );
  useEffect(() => {
    const query = matchMedia("(prefers-reduced-motion: reduce)");
    const refresh = () => setReduced(query.matches);
    query.addEventListener("change", refresh);
    return () => query.removeEventListener("change", refresh);
  }, []);
  useEffect(() => {
    if (!options.schedule) return;
    const refresh = () => setHour(new Date().getHours());
    refresh();
    const timer = window.setInterval(refresh, 60000);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [options.schedule]);
  return { hour, reduced };
}

interface ReaderInput {
  options: ReaderOptions;
  key: string;
  enabled: boolean;
  rtl: boolean;
  paginated: boolean;
  size: number;
  brightness: number;
  apply: (patch: { brightness?: number; font_size_px?: number }) => void;
  chapter: (delta: number) => void;
  perform: (action: TapAction) => void;
}

function centerAndDistance(a: Touch, b: Touch) {
  return {
    cx: (a.clientX + b.clientX) / 2,
    cy: (a.clientY + b.clientY) / 2,
    distance: Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY),
  };
}

export function useReaderGestures(input: ReaderInput) {
  const host = useRef<HTMLDivElement>(null);
  const latest = useRef(input);
  latest.current = input;
  const tap = useRef<{
    timer: number;
    x: number;
    y: number;
    time: number;
  } | null>(null);
  const suppress = useRef(0);
  const { options, enabled, key } = input;
  const wheel = useRef(wheelNavigation());
  function cancelTap() {
    if (tap.current) window.clearTimeout(tap.current.timer);
    tap.current = null;
  }
  useEffect(() => {
    const el = host.current;
    if (!el || !enabled) return;
    let left: { x: number; y: number } | null = null;
    let brightness: number | undefined;
    let start: ReturnType<typeof centerAndDistance> | undefined;
    let end: typeof start;
    const protectedTarget = (e: Event) =>
      e.target instanceof Element &&
      !!e.target.closest(
        "button,input,select,textarea,a,summary,dialog,[role=button],.hr-pdf-table,[contenteditable=true]",
      );
    const blocked = () =>
      !latest.current.enabled ||
      document.hidden ||
      window.getSelection()?.isCollapsed === false ||
      (window.visualViewport?.scale ?? 1) > 1.01;
    function begin(e: TouchEvent) {
      if (!el || protectedTarget(e) || blocked() || e.touches.length > 2) {
        cancel();
        return;
      }
      if (e.touches.length > 1) cancelTap();
      const rect = el.getBoundingClientRect();
      if (e.touches.length === 1) {
        left =
          options.brightnessSwipe &&
          e.touches[0].clientX - rect.left < rect.width * 0.09
            ? { x: e.touches[0].clientX, y: e.touches[0].clientY }
            : null;
      } else if (
        e.touches.length === 2 &&
        (options.pinch || options.chapters)
      ) {
        left = null;
        brightness = undefined;
        start = centerAndDistance(e.touches[0], e.touches[1]);
        end = undefined;
      } else reset();
    }
    function move(e: TouchEvent) {
      if (blocked()) {
        cancel();
        return;
      }
      if (start && e.touches.length === 2) {
        if (e.cancelable) e.preventDefault();
        end = centerAndDistance(e.touches[0], e.touches[1]);
      } else if (left && e.touches.length === 1 && el) {
        const dx = e.touches[0].clientX - left.x,
          dy = e.touches[0].clientY - left.y;
        if (Math.abs(dx) >= 9 && Math.abs(dx) > Math.abs(dy) * 1.25) {
          left = null;
          brightness = undefined;
          return;
        }
        if (e.cancelable) e.preventDefault();
        brightness = brightnessFromDrag(
          dx,
          dy,
          el.clientHeight,
          latest.current.brightness,
        );
      }
    }
    function reset() {
      start = undefined;
      end = undefined;
      left = null;
      brightness = undefined;
    }
    function cancel() {
      cancelTap();
      reset();
    }
    function selectionChanged() {
      if (blocked()) cancel();
    }
    function finish() {
      if (blocked()) {
        cancel();
        return;
      }
      if (start) {
        const action =
          end && twoFingerAction(start, end, latest.current.size, options);
        if (action?.font) latest.current.apply({ font_size_px: action.font });
        else if (action?.chapter) latest.current.chapter(action.chapter);
        suppress.current = performance.now() + 400;
      } else if (brightness !== undefined) {
        cancelTap();
        latest.current.apply({ brightness });
        suppress.current = performance.now() + 400;
      }
      reset();
    }
    function mouse(e: MouseEvent) {
      if (
        !options.mouse ||
        protectedTarget(e) ||
        blocked() ||
        ![3, 4].includes(e.button)
      )
        return;
      e.preventDefault();
      cancelTap();
      if (e.type === "mousedown")
        latest.current.perform(e.button === 3 ? "previous" : "next");
    }
    function scroll(e: WheelEvent) {
      cancelTap();
      if (
        protectedTarget(e) ||
        blocked() ||
        e.ctrlKey ||
        e.metaKey ||
        e.altKey ||
        e.shiftKey ||
        e.defaultPrevented
      )
        return;
      const action = wheel.current(
        e.deltaX,
        e.deltaY,
        e.deltaMode,
        performance.now(),
        !!options.touchpad,
        latest.current.paginated,
        latest.current.rtl,
      );
      if (!action) return;
      if (e.cancelable) e.preventDefault();
      if (action !== "pending") latest.current.perform(action);
    }
    window.addEventListener("blur", cancel);
    document.addEventListener("visibilitychange", cancel);
    document.addEventListener("selectionchange", selectionChanged);
    el.addEventListener("pointercancel", cancelTap);
    el.addEventListener("pointermove", pointerMove);
    function pointerMove(e: PointerEvent) {
      if (
        e.buttons &&
        tap.current &&
        Math.hypot(e.clientX - tap.current.x, e.clientY - tap.current.y) > 12
      )
        cancelTap();
    }
    el.addEventListener("touchstart", begin, { passive: true });
    el.addEventListener("touchmove", move, { passive: false });
    el.addEventListener("touchend", finish);
    el.addEventListener("touchcancel", cancel);
    el.addEventListener("mousedown", mouse);
    el.addEventListener("mouseup", mouse);
    el.addEventListener("wheel", scroll, { passive: false });
    return () => {
      el.removeEventListener("touchstart", begin);
      el.removeEventListener("touchmove", move);
      el.removeEventListener("touchend", finish);
      el.removeEventListener("touchcancel", cancel);
      el.removeEventListener("mousedown", mouse);
      el.removeEventListener("mouseup", mouse);
      el.removeEventListener("wheel", scroll);
      window.removeEventListener("blur", cancel);
      document.removeEventListener("visibilitychange", cancel);
      document.removeEventListener("selectionchange", selectionChanged);
      el.removeEventListener("pointercancel", cancelTap);
      el.removeEventListener("pointermove", pointerMove);
      cancel();
    };
  }, [
    enabled,
    key,
    options.double,
    options.mouse,
    options.pinch,
    options.touchpad,
    options.chapters,
    options.brightnessSwipe,
  ]);
  function activate(action: TapAction, x: number, y: number) {
    if (
      !enabled ||
      performance.now() < suppress.current ||
      document.hidden ||
      window.getSelection()?.isCollapsed === false
    )
      return;
    if (!options.double || options.double === "off") {
      input.perform(action);
      return;
    }
    const prev = tap.current;
    if (prev) {
      clearTimeout(prev.timer);
      tap.current = null;
      if (
        performance.now() - prev.time < 300 &&
        Math.hypot(x - prev.x, y - prev.y) < 32
      ) {
        input.perform(options.double);
        return;
      }
    }
    const timer = window.setTimeout(() => {
      tap.current = null;
      if (
        latest.current.enabled &&
        latest.current.key === key &&
        !document.hidden &&
        window.getSelection()?.isCollapsed !== false
      )
        latest.current.perform(action);
    }, 300);
    tap.current = { x, y, time: performance.now(), timer };
  }
  return { host, activate, cancelTap };
}
