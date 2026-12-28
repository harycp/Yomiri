/** Foreground reading time, activity transitions and smoothed reading estimates. */
import { tr } from "./i18n";
import { recordReadingActivity } from "./tauri";
import { ActivityClock, createActivityWriter, type ReadingMode } from "./readingActivity";
export { formatLocalYmd } from "./readingActivity";

export function formatDurationCompact(totalSeconds: number): string {
  const secs = Math.max(0, Math.floor(totalSeconds));
  if (secs < 60) return tr("{0} dtk", secs);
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

const active = new Set<ActiveReadingTracker>();
const writeActivity = createActivityWriter(recordReadingActivity);

export async function flushReadingActivity(strict = false) {
  await Promise.all([...active].map(tracker => tracker.flush()));
  await writeActivity([], strict);
}

export class ActiveReadingTracker {
  set layout(value: string) { this.clock.setLayout(value); }
  private clock: ActivityClock;
  private mode: ReadingMode = "paused";
  private visible = false;
  private timerId: number | null = null;
  private onSessionTick: (seconds: number) => void;
  private sessionSeconds = 0;
  private ewmaPctPerSec: number | null = null;
  private lastProgressPct: number | null = null;
  private lastProgressActiveSecs = 0;

  constructor(bookId: string, opts: { pace?: number | null; onSessionTick: (seconds: number) => void }) {
    this.ewmaPctPerSec = opts.pace ?? null;
    this.clock = new ActivityClock(bookId, Date.now());
    this.onSessionTick = opts.onSessionTick;
  }

  setMode(mode: ReadingMode) {
    this.mode = mode;
    this.clock.setMode(this.visible ? mode : "paused", Date.now());
  }

  pageTurn() {
    this.clock.pageTurn(Date.now());
  }

  private input = () => this.clock.input(Date.now());

  updateProgressPct(pct: number): number | null {
    this.clock.setPosition(pct);
    if (this.lastProgressPct === null) {
      this.lastProgressPct = pct;
      this.lastProgressActiveSecs = this.sessionSeconds;
      return this.ewmaPctPerSec && pct < 99.8
        ? (100 - pct) / this.ewmaPctPerSec / 60 : null;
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

  private visibility = () => {
    this.visible = document.visibilityState === "visible" && document.hasFocus();
    this.setMode(this.mode);
    if (!this.visible) void this.flush();
  };

  private hide = () => {
    this.visible = false;
    this.clock.setMode("paused", Date.now());
    void this.flush();
  };

  start() {
    this.visibility();
    active.add(this);
    for (const name of ["pointerdown", "wheel", "keydown", "touchmove"]) {
      window.addEventListener(name, this.input, { passive: true });
    }
    window.addEventListener("focus", this.visibility);
    window.addEventListener("pageshow", this.visibility);
    window.addEventListener("blur", this.hide);
    window.addEventListener("pagehide", this.hide);
    document.addEventListener("visibilitychange", this.visibility);
    let ticks = 0;
    this.timerId = window.setInterval(() => {
      this.clock.tick(Date.now());
      const seconds = Math.floor(this.clock.readingMs / 1000);
      if (this.sessionSeconds !== seconds) {
        this.sessionSeconds = seconds;
        this.onSessionTick(seconds);
      }
      if (++ticks % 20 === 0) void this.flush();
    }, 1000);
  }

  flush() {
    this.clock.tick(Date.now());
    return writeActivity(this.clock.drain());
  }

  stop() {
    active.delete(this);
    if (this.timerId !== null) window.clearInterval(this.timerId);
    for (const name of ["pointerdown", "wheel", "keydown", "touchmove"]) {
      window.removeEventListener(name, this.input);
    }
    window.removeEventListener("focus", this.visibility);
    window.removeEventListener("pageshow", this.visibility);
    window.removeEventListener("blur", this.hide);
    window.removeEventListener("pagehide", this.hide);
    document.removeEventListener("visibilitychange", this.visibility);
    this.hide();
  }
}
