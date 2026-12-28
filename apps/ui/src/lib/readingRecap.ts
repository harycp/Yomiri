import type { ReadingStatsSummary } from "./tauri";

export type Period = "week" | "month" | "year";

// The input already represents the reader's local day. UTC arithmetic avoids
// shifting a boundary by an hour when a daylight-saving transition intervenes.
export function calendarRange(today: string, period: Period, offset: number) {
  const date = new Date(today + "T00:00:00Z");
  const year = date.getUTCFullYear();
  const month = date.getUTCMonth();
  const weekStart = date.getUTCDate() - ((date.getUTCDay() + 6) % 7);
  function boundary(n: number) {
    const t =
      period === "year"
        ? Date.UTC(year + n, 0, 1)
        : period === "month"
          ? Date.UTC(year, month + n, 1)
          : Date.UTC(year, month, weekStart + n * 7);
    return new Date(t);
  }
  const start = boundary(offset);
  const end =
    offset === 0 ? date : new Date(boundary(offset + 1).getTime() - 86400000);
  return {
    start: start.toISOString().slice(0, 10),
    end: end.toISOString().slice(0, 10),
    days: 1 + (end.getTime() - start.getTime()) / 86400000,
  };
}

export function earnedMilestones(
  stats: Pick<
    ReadingStatsSummary,
    "books_finished" | "longest_streak_days" | "total_seconds"
  >,
) {
  const earned: ("finish" | "streak" | "time")[] = [];
  if (stats.books_finished > 0) earned.push("finish");
  if (stats.longest_streak_days >= 3) earned.push("streak");
  if (stats.total_seconds >= 3600) earned.push("time");
  return earned;
}
