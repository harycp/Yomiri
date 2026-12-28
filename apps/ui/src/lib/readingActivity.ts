import type { ReadingActivity } from "./tauri";

export type ReadingMode = "paused" | "reading" | "automatic" | "listening" | "study";

export function formatLocalYmd(date: Date = new Date()): string {
  const y = date.getFullYear();
  const m = String(date.getMonth() + 1).padStart(2, "0");
  const d = String(date.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

// Some HTTP WebViews expose getRandomValues but lack the secure-context UUID helper.
function segmentId(): string {
  if (typeof crypto.randomUUID === "function") return crypto.randomUUID();
  const data = crypto.getRandomValues(new Uint8Array(16));
  data[6] = (data[6] & 15) | 64;
  data[8] = (data[8] & 63) | 128;
  const hex = Array.from(data, b => b.toString(16).padStart(2, "0")).join("");
  return [
    hex.slice(0, 8), hex.slice(8, 12), hex.slice(12, 16), hex.slice(16, 20), hex.slice(20),
  ].join("-");
}

// A timestamp gap from a suspended WebView is never evidence of reading.
export class ActivityClock {
  private lastTick: number;
  private lastInput: number;
  private lastPage: number;
  private bookId: string;
  private mode: ReadingMode = "paused";
  private segment: ReadingActivity | null = null;
  private dirty = new Map<string, ReadingActivity>();
  private position = 0;
  private layout = "";
  readingMs = 0;
  idleMs = 90_000;

  constructor(bookId: string, now: number) {
    this.bookId = bookId;
    this.lastTick = this.lastInput = this.lastPage = now;
  }

  input(now: number) {
    if (now - this.lastInput < 250) return;
    this.tick(now);
    this.lastInput = now;
  }

  pageTurn(now: number) {
    this.tick(now);
    const elapsed = now - this.lastPage;
    if (this.mode === "reading" && elapsed >= 10_000 && elapsed <= 240_000) {
      // Learn from deliberate page turns, ignoring quick flips and long absences.
      this.idleMs = Math.round(Math.min(300_000, Math.max(90_000,
        this.idleMs * 0.45 + elapsed * 1.8 * 0.55)));
    }
    this.lastPage = this.lastInput = now;
  }

  setMode(mode: ReadingMode, now: number) {
    if (mode === this.mode) return;
    this.tick(now);
    if (mode === "paused") this.segment = null;
    this.mode = mode;
    this.lastPage = this.lastInput = now;
  }

  setLayout(layout: string) {
    if (this.segment && layout !== this.layout) this.segment.layout = "";
    this.layout = layout;
  }

  setPosition(pct: number) {
    // Keep the time for rereads and navigation, but skip those segments in finish estimates.
    if (this.segment && (pct < this.position || pct - this.position > 5))
      this.segment.layout = "";
    if (Number.isFinite(pct)) this.position = Math.min(100, Math.max(0, pct));
    if (this.segment) this.segment.end_percentage = this.position;
  }

  tick(now: number) {
    let from = this.lastTick;
    this.lastTick = now;
    if (now === from || this.mode === "paused") return;
    if (now < from || now - from > 5000) {
      this.segment = null;
      this.lastPage = now;
      this.lastInput = now - this.idleMs;
      return;
    }
    const until = this.mode === "automatic" || this.mode === "listening"
      ? now : Math.min(now, this.lastInput + this.idleMs);
    while (from < until) {
      const date = new Date(from);
      const day = formatLocalYmd(date);
      const midnight = new Date(date.getFullYear(), date.getMonth(), date.getDate() + 1).getTime();
      const end = Math.min(until, midnight);
      if (this.segment?.date_ymd !== day) {
        this.segment = {
          ...(this.layout ? { layout: this.layout } : {}),
          id: segmentId(), book_id: this.bookId, date_ymd: day,
          started_at: date.toISOString(), updated_at: date.toISOString(),
          reading_ms: 0, listening_ms: 0, study_ms: 0,
          start_percentage: this.position, end_percentage: this.position,
        };
      }
      const segment = this.segment;
      const ms = end - from;
      if (this.mode === "study") segment.study_ms += ms;
      else if (this.mode === "listening") segment.listening_ms += ms;
      else {
        segment.reading_ms += ms;
        this.readingMs += ms;
      }
      segment.updated_at = new Date(end).toISOString();
      segment.end_percentage = this.position;
      this.dirty.set(segment.id, segment);
      from = end;
    }
    if (until < now) this.segment = null;
  }

  drain(): ReadingActivity[] {
    const snapshots = [...this.dirty.values()].map(row => ({ ...row }));
    this.dirty.clear();
    return snapshots;
  }
}

// A failed write remains queued under its original day and interval, even after a tab closes.
export function createActivityWriter(save: (row: ReadingActivity) => Promise<void>) {
  const pending = new Map<string, ReadingActivity>();
  let chain = Promise.resolve();
  return (rows: ReadingActivity[], strict = false) => {
    for (const row of rows) pending.set(row.id, row);
    chain = chain.then(async () => {
      for (const [id, row] of [...pending]) {
        try {
          await save(row);
          if (pending.get(id) === row) pending.delete(id);
        } catch {
          // A later cumulative snapshot supersedes an unacknowledged one.
        }
      }
    });
    return chain.then(() => {
      if (strict && pending.size) throw new Error("activity_pending");
    });
  };
}
