import { tr } from "../../lib/i18n";
import { useCallback, useEffect, useRef, useState } from "react";
import type { AppTheme } from "../../lib/tauri";
import { BrandMark } from "./BrandMark";

interface SplashIntroProps {
  theme: AppTheme;
  /** True once initial library/settings/lock bootstrap has finished. */
  ready: boolean;
  onDone: () => void;
}

const MIN_VISIBLE_MS = 1150;
const REDUCED_VISIBLE_MS = 450;
const EXIT_DURATION_MS = 420;
const EARLY_SKIP_MS = 350;

/**
 * Calm, Quiet Ivory startup intro screen featuring the bare Yomiri emblem.
 * Waits for both the initial app bootstrap and a brief editorial reveal window,
 * then dissolves smoothly into the already-loaded workspace.
 */
export function SplashIntro({ theme, ready, onDone }: SplashIntroProps) {
  const [minElapsed, setMinElapsed] = useState(false);
  const [exiting, setExiting] = useState(false);
  const mountTsRef = useRef(Date.now());
  const doneCalledRef = useRef(false);

  const finishOnce = useCallback(() => {
    if (doneCalledRef.current) return;
    doneCalledRef.current = true;
    onDone();
  }, [onDone]);

  const triggerExit = useCallback(() => {
    setExiting((prev) => (prev ? prev : true));
  }, []);

  useEffect(() => {
    const reduced =
      typeof window !== "undefined" &&
      window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    const minMs = reduced ? REDUCED_VISIBLE_MS : MIN_VISIBLE_MS;
    const t = window.setTimeout(() => setMinElapsed(true), minMs);
    return () => window.clearTimeout(t);
  }, []);

  // Begin exit once both bootstrap is ready and minimum reveal duration has passed
  useEffect(() => {
    if (ready && minElapsed) {
      triggerExit();
    }
  }, [minElapsed, ready, triggerExit]);

  // Safety ceiling so splash can never hang even if an external call stalls
  useEffect(() => {
    const ceiling = window.setTimeout(() => triggerExit(), 4500);
    return () => window.clearTimeout(ceiling);
  }, [triggerExit]);

  // Unmount cleanly after the dissolve transition completes
  useEffect(() => {
    if (!exiting) return;
    const t = window.setTimeout(() => finishOnce(), EXIT_DURATION_MS);
    return () => window.clearTimeout(t);
  }, [exiting, finishOnce]);

  // Allow impatient users to dismiss cleanly by clicking or pressing a key once ready
  useEffect(() => {
    const onKey = () => {
      if (ready && Date.now() - mountTsRef.current >= EARLY_SKIP_MS) {
        triggerExit();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [ready, triggerExit]);

  const handleClick = () => {
    if (ready && Date.now() - mountTsRef.current >= EARLY_SKIP_MS) {
      triggerExit();
    }
  };

  return (
    <div
      role="status"
      aria-label={tr("Memuat Yomiri")}
      onClick={handleClick}
      className="hr-safe-top hr-safe-bottom hr-safe-x fixed inset-0 z-[120] flex flex-col items-center justify-center select-none"
      style={{
        backgroundColor: "var(--hr-bg)",
        color: "var(--hr-text)",
        opacity: exiting ? 0 : 1,
        transform: exiting ? "scale(1.015)" : "scale(1)",
        pointerEvents: exiting ? "none" : "auto",
        transition: `opacity ${EXIT_DURATION_MS}ms cubic-bezier(0.22, 1, 0.36, 1), transform ${EXIT_DURATION_MS}ms cubic-bezier(0.22, 1, 0.36, 1)`,
      }}
    >
      <div className="flex flex-col items-center">
        {/* Large Bare Brand Emblem (no container or background chrome) */}
        <BrandMark theme={theme} size={136} className="hr-splash-mark" />

        {/* Literary Wordmark */}
        <div
          className="hr-splash-wordmark mt-5 text-[34px] leading-none italic"
          style={{
            fontFamily:
              '"Iowan Old Style", "Palatino Linotype", Palatino, Georgia, serif',
            letterSpacing: "-0.02em",
            color: "var(--hr-text)",
          }}
        >
          Yomiri
        </div>

        {/* Calm Editorial Tagline */}
        <p
          className="hr-splash-tagline mt-2.5 text-[13px] tracking-[0.01em]"
          style={{ color: "var(--hr-text-muted)" }}
        >
          Your books. Your quiet place.
        </p>

        {/* Quiet Thin Progress Sweep */}
        <div
          className="hr-splash-bar-wrap mt-7 h-[2px] w-28 overflow-hidden rounded-full"
          style={{ backgroundColor: "var(--hr-border)" }}
        >
          <div
            className="hr-splash-bar-fill h-full rounded-full"
            style={{ backgroundColor: "var(--hr-text)" }}
          />
        </div>
      </div>
    </div>
  );
}
