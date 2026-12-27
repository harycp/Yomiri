/**
 * Accurate Active Reading Session Tracker & EWMA Reading Speed / ETA Calculator.
 *
 * Engineering guarantees:
 * - Flushes active reading heartbeats every 20 seconds via `recordReadingHeartbeat`.
 * - Pauses automatically when window loses focus (`blur`), tab hides (`visibilitychange`),
 *   or user is idle for > 90 seconds (idle timer bypassed while Auto-Scroll or RSVP is active!).
 * - Automatically splits heartbeats cleanly across local midnight boundaries (`YYYY-MM-DD`).
 * - Computes an EWMA-smoothed reading ETA (`minutes left in chapter` / `book`).
 */

import { tr } from "./i18n";
import { recordReadingHeartbeat } from "./tauri";

export function formatLocalYmd(date: Date = new Date()): string {
  const y = date.getFullYear();
  const m = String(date.getMonth() + 1).padStart(2, "0");
  const d = String(date.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

export function formatDurationCompact(totalSeconds: number): string {
  const secs = Math.max(0, Math.floor(totalSeconds));
  if (secs < 60) return tr("{0}d", secs);
  const mins = Math.floor(secs / 60);
  if (mins < 60) return tr("{0} mnt", mins);
  const hrs = Math.floor(mins / 60);
  const remMins = mins % 60;
  return remMins > 0 ? tr("{0}j {1}m", hrs, remMins) : tr("{0} jam", hrs);
}

export function formatEtaMinutes(minutes: number | null): string {
  if (minutes === null || !Number.isFinite(minutes) || minutes <= 0) {
    return "";
  }
  if (minutes < 1) return tr("< 1 mnt tersisa");
  if (minutes < 60) return tr("~{0} mnt tersisa", Math.round(minutes));
  const hrs = Math.floor(minutes / 60);
  const mins = Math.round(minutes % 60);
  return mins > 0
    ? tr("~{0}j {1}m tersisa", hrs, mins)
    : tr("~{0} jam tersisa", hrs);
}

export class ActiveReadingTracker {
  private bookId: string;
  private idleTimeoutMs: number;
  private flushIntervalMs: number;
  private keepAlive = false;
  private lastActivityMs = Date.now();
  private lastTickMs = Date.now();
  private currentYmd = formatLocalYmd();
  private pendingSeconds = 0;
  private sessionSeconds = 0;
  private isWindowActive = true;
  private timerId: number | null = null;
  private onSessionTick?: (sessionSeconds: number) => void;

  // EWMA tracking for progress velocity (% per second)
  private ewmaPctPerSec: number | null = null;
  private lastProgressPct: number | null = null;
  private lastProgressActiveSecs = 0;

  constructor(
    bookId: string,
    opts?: {
      idleTimeoutMs?: number;
      flushIntervalMs?: number;
      onSessionTick?: (sessionSeconds: number) => void;
    },
  ) {
    this.bookId = bookId;
    this.idleTimeoutMs = opts?.idleTimeoutMs ?? 90_000;
    this.flushIntervalMs = opts?.flushIntervalMs ?? 20_000;
    this.onSessionTick = opts?.onSessionTick;
  }

  setKeepAlive(active: boolean): void {
    this.keepAlive = active;
    if (active) {
      this.lastActivityMs = Date.now();
    }
  }

  recordActivity = (): void => {
    this.lastActivityMs = Date.now();
  };

  updateProgressPct(pct: number): number | null {
    if (this.lastProgressPct === null) {
      this.lastProgressPct = pct;
      this.lastProgressActiveSecs = this.sessionSeconds;
      return null;
    }

    const deltaPct = pct - this.lastProgressPct;
    const deltaSecs = this.sessionSeconds - this.lastProgressActiveSecs;

    if (deltaPct > 0.05 && deltaPct < 25 && deltaSecs >= 5) {
      const sampleVel = deltaPct / deltaSecs;
      const alpha = 0.25;
      this.ewmaPctPerSec =
        this.ewmaPctPerSec === null
          ? sampleVel
          : alpha * sampleVel + (1 - alpha) * this.ewmaPctPerSec;
      this.lastProgressPct = pct;
      this.lastProgressActiveSecs = this.sessionSeconds;
    } else if (deltaPct < 0 || deltaPct >= 25) {
      // User jumped via TOC/scrubber: reset baseline without corrupting EWMA
      this.lastProgressPct = pct;
      this.lastProgressActiveSecs = this.sessionSeconds;
    }

    if (this.ewmaPctPerSec && this.ewmaPctPerSec > 0 && pct < 99.8) {
      const remainingPct = Math.max(0, 100 - pct);
      return remainingPct / this.ewmaPctPerSec / 60;
    }
    return null;
  }

  private handleVisibility = (): void => {
    this.isWindowActive =
      document.visibilityState === "visible" && document.hasFocus();
    if (!this.isWindowActive) {
      void this.flush();
    } else {
      this.lastTickMs = Date.now();
      this.lastActivityMs = Date.now();
    }
  };

  private handleFocus = (): void => {
    this.isWindowActive = document.visibilityState === "visible";
    this.lastTickMs = Date.now();
    this.lastActivityMs = Date.now();
  };

  private handleBlur = (): void => {
    this.isWindowActive = false;
    void this.flush();
  };

  start(): void {
    this.isWindowActive =
      document.visibilityState === "visible" && document.hasFocus();
    this.lastTickMs = Date.now();
    this.lastActivityMs = Date.now();
    this.currentYmd = formatLocalYmd();

    window.addEventListener("pointermove", this.recordActivity, {
      passive: true,
    });
    window.addEventListener("pointerdown", this.recordActivity, {
      passive: true,
    });
    window.addEventListener("wheel", this.recordActivity, { passive: true });
    window.addEventListener("keydown", this.recordActivity, { passive: true });
    window.addEventListener("focus", this.handleFocus);
    window.addEventListener("blur", this.handleBlur);
    document.addEventListener("visibilitychange", this.handleVisibility);

    let msSinceFlush = 0;
    this.timerId = window.setInterval(() => {
      const now = Date.now();
      const dtMs = Math.min(5000, Math.max(0, now - this.lastTickMs));
      this.lastTickMs = now;

      const today = formatLocalYmd(new Date(now));
      if (today !== this.currentYmd) {
        // Midnight boundary crossed: flush previous day's accumulated seconds first
        void this.flush(this.currentYmd);
        this.currentYmd = today;
      }

      const isIdle =
        !this.keepAlive && now - this.lastActivityMs > this.idleTimeoutMs;
      if (this.isWindowActive && !isIdle) {
        const dtSec = dtMs / 1000;
        this.pendingSeconds += dtSec;
        this.sessionSeconds += dtSec;
        this.onSessionTick?.(Math.floor(this.sessionSeconds));
      }

      msSinceFlush += 1000;
      if (msSinceFlush >= this.flushIntervalMs) {
        msSinceFlush = 0;
        void this.flush();
      }
    }, 1000);
  }

  async flush(explicitYmd?: string): Promise<void> {
    const wholeSeconds = Math.floor(this.pendingSeconds);
    if (wholeSeconds <= 0) return;
    this.pendingSeconds -= wholeSeconds;
    const ymd = explicitYmd ?? this.currentYmd;
    try {
      await recordReadingHeartbeat(this.bookId, ymd, wholeSeconds, "desktop");
    } catch {
      // Non-fatal: restore seconds on transient error
      this.pendingSeconds += wholeSeconds;
    }
  }

  stop(): void {
    if (this.timerId !== null) {
      window.clearInterval(this.timerId);
      this.timerId = null;
    }
    window.removeEventListener("pointermove", this.recordActivity);
    window.removeEventListener("pointerdown", this.recordActivity);
    window.removeEventListener("wheel", this.recordActivity);
    window.removeEventListener("keydown", this.recordActivity);
    window.removeEventListener("focus", this.handleFocus);
    window.removeEventListener("blur", this.handleBlur);
    document.removeEventListener("visibilitychange", this.handleVisibility);
    void this.flush();
  }
}
