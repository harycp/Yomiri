import { displayAuthor, countLabel, tr } from "../../lib/i18n";
import { useEffect, useMemo, useState } from "react";
import {
  Activity,
  Award,
  BarChart3,
  BookCheck,
  Clock,
  Flame,
  Highlighter,
  Target,
} from "lucide-react";
import {
  formatDurationCompact,
  formatLocalYmd,
} from "../../lib/readingTracker";
import {
  type Book,
  type ReadingStatsSummary,
  getReadingStats,
} from "../../lib/tauri";

interface StatsDashboardProps {
  books: Book[];
  dailyGoalMinutes: number;
  onOpenBook: (bookId: string) => void;
}

const RANGE_PRESETS = [
  { days: 7, label: "7 Hari" },
  { days: 30, label: "30 Hari" },
  { days: 90, label: "3 Bulan" },
  { days: 180, label: "6 Bulan" },
  { days: 365, label: "1 Tahun" },
] as const;

const HEATMAP_COLORS = [
  "var(--hr-bg)",
  "color-mix(in srgb, var(--hr-text) 20%, transparent)",
  "color-mix(in srgb, var(--hr-text) 42%, transparent)",
  "color-mix(in srgb, var(--hr-text) 68%, transparent)",
  "var(--hr-text)",
];

function formatGranularityId(raw: string): string {
  switch (raw.toLowerCase()) {
    case "daily":
      return tr("Harian");
    case "weekly":
      return tr("Mingguan");
    case "monthly":
      return tr("Bulanan");
    default:
      return raw;
  }
}

function offsetLocalYmd(daysDelta: number): string {
  const d = new Date();
  d.setDate(d.getDate() + daysDelta);
  return formatLocalYmd(d);
}

export function StatsDashboard({
  books,
  dailyGoalMinutes,
  onOpenBook,
}: StatsDashboardProps) {
  const [rangeMode, setRangeMode] = useState<"preset" | "custom">("preset");
  const [rangeDays, setRangeDays] = useState<number>(30);
  const [customStart, setCustomStart] = useState<string>(() =>
    offsetLocalYmd(-14),
  );
  const [customEnd, setCustomEnd] = useState<string>(() => formatLocalYmd());
  const [chartType, setChartType] = useState<"bar" | "area">("bar");
  const [bookId, setBookId] = useState<string>("");
  const [stats, setStats] = useState<ReadingStatsSummary | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    const startArg = rangeMode === "custom" ? customStart : null;
    const endArg = rangeMode === "custom" ? customEnd : null;
    void getReadingStats(
      formatLocalYmd(),
      rangeDays,
      bookId || null,
      startArg,
      endArg,
    )
      .then((res) => {
        if (!cancelled) {
          setStats(res);
          setLoading(false);
        }
      })
      .catch(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [rangeMode, rangeDays, customStart, customEnd, bookId]);

  const maxChartSecs = useMemo(() => {
    if (!stats || stats.chart_points.length === 0) return 60;
    return Math.max(60, ...stats.chart_points.map((p) => p.duration_seconds));
  }, [stats]);

  const goalPct = useMemo(() => {
    if (!stats || dailyGoalMinutes <= 0) return 0;
    return Math.min(
      100,
      Math.round((stats.today_seconds / (dailyGoalMinutes * 60)) * 100),
    );
  }, [stats, dailyGoalMinutes]);

  // Group 364 heatmap days into 52 vertical week columns (7 rows each)
  const heatmapWeeks = useMemo(() => {
    if (!stats) return [];
    const weeks: ReadingStatsSummary["heatmap"][] = [];
    for (let i = 0; i < stats.heatmap.length; i += 7) {
      weeks.push(stats.heatmap.slice(i, i + 7));
    }
    return weeks;
  }, [stats]);

  // Precompute Area chart coordinates & SVG path
  const areaGeometry = useMemo(() => {
    if (!stats || stats.chart_points.length === 0) return null;
    const n = stats.chart_points.length;
    const leftX = 36;
    const rightX = 746;
    const baseY = 158;
    const chartH = 138;
    const pts = stats.chart_points.map((pt, i) => {
      const x =
        n === 1
          ? (leftX + rightX) / 2
          : leftX + (i / (n - 1)) * (rightX - leftX);
      const y = baseY - (pt.duration_seconds / maxChartSecs) * chartH;
      return { x, y, pt };
    });
    const linePath = pts
      .map(
        (p, idx) =>
          `${idx === 0 ? "M" : "L"} ${p.x.toFixed(1)} ${p.y.toFixed(1)}`,
      )
      .join(" ");
    const areaPath = `${linePath} L ${pts[pts.length - 1].x.toFixed(1)} ${baseY} L ${pts[0].x.toFixed(1)} ${baseY} Z`;
    return { pts, linePath, areaPath };
  }, [stats, maxChartSecs]);

  return (
    <div className="mx-auto max-w-5xl space-y-5 pb-10">
      {/* Header & Clean Filter Bar */}
      <div className="space-y-3.5">
        <div className="flex flex-wrap items-end justify-between gap-3">
          <div>
            <h1 className="text-[20px] font-semibold md:text-xl">
              {tr("Statistik Baca")}
            </h1>
            <p
              className="mt-1 hidden text-sm md:block"
              style={{ color: "var(--hr-text-muted)" }}
            >
              {tr("Pantau ritme, target harian, dan perjalanan membaca Anda.")}
            </p>
          </div>

          <select
            value={bookId}
            onChange={(e) => setBookId(e.target.value)}
            aria-label={tr("Filter buku")}
            className="hr-select h-10 w-full min-w-0 rounded-full px-3.5 text-xs sm:max-w-56"
          >
            <option value="">{tr("Semua Buku ({0})", books.length)}</option>
            {books.map((b) => (
              <option key={b.id} value={b.id}>
                {b.title}
              </option>
            ))}
          </select>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2.5">
          <div
            className="hr-segment hr-stats-range flex-wrap"
            style={{ backgroundColor: "var(--hr-surface)" }}
          >
            {RANGE_PRESETS.map((p) => {
              const active = rangeMode === "preset" && rangeDays === p.days;
              return (
                <button
                  key={p.days}
                  type="button"
                  onClick={() => {
                    setRangeMode("preset");
                    setRangeDays(p.days);
                  }}
                  className="hr-segment-btn whitespace-nowrap"
                  data-active={active}
                >
                  {tr(p.label)}
                </button>
              );
            })}
            <button
              type="button"
              onClick={() => setRangeMode("custom")}
              className="hr-segment-btn whitespace-nowrap"
              data-active={rangeMode === "custom"}
            >
              {tr("Pilih Tanggal")}
            </button>
          </div>

          {rangeMode === "custom" && (
            <div className="flex flex-wrap items-center gap-2 text-xs">
              <input
                type="date"
                value={customStart}
                max={customEnd}
                onChange={(e) => setCustomStart(e.target.value)}
                className="hr-input h-8 px-3 text-xs tabular-nums"
              />
              <span style={{ color: "var(--hr-text-faint)" }}>–</span>
              <input
                type="date"
                value={customEnd}
                min={customStart}
                onChange={(e) => setCustomEnd(e.target.value)}
                className="hr-input h-8 px-3 text-xs tabular-nums"
              />
            </div>
          )}
        </div>
      </div>

      {loading || !stats ? (
        <div
          className="py-16 text-center text-sm"
          style={{ color: "var(--hr-text-muted)" }}
        >
          {tr("Memuat statistik membaca…")}
        </div>
      ) : (
        <>
          {/* 5 Balanced Summary Cards */}
          <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
            <div className="hr-card rounded-2xl p-4">
              <div
                className="flex items-center justify-between text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                <span>{tr("Target Hari Ini")}</span>
                <Target
                  className="h-4 w-4"
                  style={{ color: "var(--hr-text-muted)" }}
                />
              </div>
              <div className="mt-2.5 text-xl font-semibold tabular-nums">
                {formatDurationCompact(stats.today_seconds)}
              </div>
              <div className="mt-2 flex items-center gap-2">
                <div
                  className="h-1.5 flex-1 overflow-hidden rounded-full"
                  style={{ backgroundColor: "var(--hr-bg)" }}
                >
                  <div
                    className="h-full rounded-full transition-all"
                    style={{
                      width: `${goalPct}%`,
                      backgroundColor:
                        goalPct >= 100 ? "var(--hr-green)" : "var(--hr-text)",
                    }}
                  />
                </div>
                <span
                  className="text-[11px] font-medium tabular-nums"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {goalPct}%
                </span>
              </div>
              <div
                className="mt-1 text-[10.5px] tabular-nums"
                style={{ color: "var(--hr-text-faint)" }}
              >
                {tr("Target")} {dailyGoalMinutes} {tr("mnt/hari")}
              </div>
            </div>

            <div className="hr-card rounded-2xl p-4">
              <div
                className="flex items-center justify-between text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                <span>{tr("Total Waktu Baca")}</span>
                <Clock
                  className="h-4 w-4"
                  style={{ color: "var(--hr-green)" }}
                />
              </div>
              <div className="mt-2.5 text-xl font-semibold tabular-nums">
                {formatDurationCompact(stats.total_seconds)}
              </div>
              <div
                className="mt-1.5 text-[11px] tabular-nums"
                style={{ color: "var(--hr-text-faint)" }}
              >
                {tr("Rata-rata")}{" "}
                {formatDurationCompact(stats.daily_average_seconds)}
                {tr("/hari aktif")}
              </div>
            </div>

            <div className="hr-card rounded-2xl p-4">
              <div
                className="flex items-center justify-between text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                <span>{tr("Buku Selesai")}</span>
                <BookCheck
                  className="h-4 w-4"
                  style={{ color: "var(--hr-amber)" }}
                />
              </div>
              <div className="mt-2.5 text-xl font-semibold tabular-nums">
                {stats.books_finished}
                <span
                  className="ml-1 text-xs font-normal"
                  style={{ color: "var(--hr-text-faint)" }}
                >
                  / {stats.books_total}
                </span>
              </div>
              <div
                className="mt-1.5 text-[11px] tabular-nums"
                style={{ color: "var(--hr-text-faint)" }}
              >
                {stats.books_in_progress} {tr("sedang dibaca")}
              </div>
            </div>

            <div className="hr-card rounded-2xl p-4">
              <div
                className="flex items-center justify-between text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                <span>{tr("Hari Beruntun")}</span>
                <Flame className="h-4 w-4" style={{ color: "var(--hr-red)" }} />
              </div>
              <div className="mt-2.5 text-xl font-semibold tabular-nums">
                {countLabel("hari", stats.current_streak_days)}
              </div>
              <div
                className="mt-1.5 text-[11px] tabular-nums"
                style={{ color: "var(--hr-text-faint)" }}
              >
                {tr("Rekor terpanjang:")}{" "}
                {countLabel("hari", stats.longest_streak_days)}
              </div>
            </div>

            <div className="hr-card rounded-2xl p-4">
              <div
                className="flex items-center justify-between text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                <span>{tr("Catatan & Sorotan")}</span>
                <Highlighter
                  className="h-4 w-4"
                  style={{ color: "var(--hr-purple)" }}
                />
              </div>
              <div className="mt-2.5 text-xl font-semibold tabular-nums">
                {stats.total_notes + stats.total_highlights}
              </div>
              <div
                className="mt-1.5 text-[11px] tabular-nums"
                style={{ color: "var(--hr-text-faint)" }}
              >
                {countLabel("catatan", stats.total_notes)} •{" "}
                {countLabel("penanda", stats.total_bookmarks)}
              </div>
            </div>
          </div>

          {/* Reading Trend Chart */}
          <div className="hr-card rounded-2xl p-5">
            <div className="mb-4 flex flex-wrap items-center justify-between gap-2 text-xs">
              <div className="flex flex-wrap items-center gap-3">
                <div>
                  <span className="text-sm font-semibold">
                    {tr("Durasi Membaca")}
                  </span>
                  <span
                    className="ml-2 text-xs"
                    style={{ color: "var(--hr-text-faint)" }}
                  >
                    {formatGranularityId(stats.bucket_granularity)}
                  </span>
                </div>
                <div className="hr-segment">
                  <button
                    type="button"
                    onClick={() => setChartType("bar")}
                    className="hr-segment-btn"
                    data-active={chartType === "bar"}
                  >
                    <BarChart3 className="h-3.5 w-3.5" />
                    <span>{tr("Batang")}</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => setChartType("area")}
                    className="hr-segment-btn"
                    data-active={chartType === "area"}
                  >
                    <Activity className="h-3.5 w-3.5" />
                    <span>{tr("Garis")}</span>
                  </button>
                </div>
              </div>
              <span
                className="text-xs tabular-nums"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {tr("7 hari terakhir:")}{" "}
                <strong>
                  {formatDurationCompact(stats.last_7_days_seconds)}
                </strong>
              </span>
            </div>

            {stats.chart_points.length === 0 ? (
              <div
                className="hr-card-inset rounded-xl py-10 text-center text-xs"
                style={{ color: "var(--hr-text-faint)" }}
              >
                {tr("Belum ada sesi membaca pada rentang waktu ini.")}
              </div>
            ) : (
              <div className="w-full overflow-x-auto">
                <svg
                  viewBox="0 0 760 190"
                  className="h-48 w-full min-w-[520px]"
                  role="img"
                  aria-label={tr("Grafik durasi membaca")}
                >
                  <defs>
                    <linearGradient id="hrAreaGrad" x1="0" y1="0" x2="0" y2="1">
                      <stop
                        offset="0%"
                        stopColor="var(--hr-text)"
                        stopOpacity="0.28"
                      />
                      <stop
                        offset="100%"
                        stopColor="var(--hr-text)"
                        stopOpacity="0.02"
                      />
                    </linearGradient>
                  </defs>

                  {[0.25, 0.5, 0.75, 1].map((f) => {
                    const y = 158 - f * 138;
                    return (
                      <line
                        key={f}
                        x1={30}
                        y1={y}
                        x2={748}
                        y2={y}
                        stroke="var(--hr-border-subtle)"
                        strokeDasharray="3 3"
                      />
                    );
                  })}

                  {chartType === "bar"
                    ? stats.chart_points.map((pt, i) => {
                        const n = stats.chart_points.length;
                        const slotW = (748 - 34) / Math.max(n, 1);
                        const barW = Math.max(4, Math.min(28, slotW * 0.65));
                        const x = 34 + i * slotW + (slotW - barW) / 2;
                        const h = Math.max(
                          pt.duration_seconds > 0 ? 3 : 0,
                          (pt.duration_seconds / maxChartSecs) * 138,
                        );
                        const y = 158 - h;
                        const showLabel =
                          n <= 12 ||
                          i === 0 ||
                          i === n - 1 ||
                          i % Math.ceil(n / 8) === 0;
                        return (
                          <g key={`${pt.start_ymd}-${i}`}>
                            <rect
                              x={x}
                              y={y}
                              width={barW}
                              height={h}
                              rx={4}
                              fill="var(--hr-text)"
                              opacity={pt.duration_seconds > 0 ? 0.78 : 0.16}
                            >
                              <title>
                                {pt.label}:{" "}
                                {formatDurationCompact(pt.duration_seconds)}
                              </title>
                            </rect>
                            {showLabel && (
                              <text
                                x={x + barW / 2}
                                y={176}
                                textAnchor="middle"
                                fontSize="9.5"
                                fill="var(--hr-text-faint)"
                              >
                                {pt.label}
                              </text>
                            )}
                          </g>
                        );
                      })
                    : areaGeometry && (
                        <>
                          <path
                            d={areaGeometry.areaPath}
                            fill="url(#hrAreaGrad)"
                          />
                          <path
                            d={areaGeometry.linePath}
                            fill="none"
                            stroke="var(--hr-text)"
                            strokeWidth="2"
                            strokeLinejoin="round"
                            strokeLinecap="round"
                          />
                          {areaGeometry.pts.map(({ x, y, pt }, i) => {
                            const n = areaGeometry.pts.length;
                            const showLabel =
                              n <= 12 ||
                              i === 0 ||
                              i === n - 1 ||
                              i % Math.ceil(n / 8) === 0;
                            return (
                              <g key={`${pt.start_ymd}-${i}`}>
                                <circle
                                  cx={x}
                                  cy={y}
                                  r={pt.duration_seconds > 0 ? 3.5 : 2}
                                  fill="var(--hr-text)"
                                  opacity={
                                    pt.duration_seconds > 0 ? 0.92 : 0.28
                                  }
                                >
                                  <title>
                                    {pt.label}:{" "}
                                    {formatDurationCompact(pt.duration_seconds)}
                                  </title>
                                </circle>
                                {showLabel && (
                                  <text
                                    x={x}
                                    y={176}
                                    textAnchor="middle"
                                    fontSize="9.5"
                                    fill="var(--hr-text-faint)"
                                  >
                                    {pt.label}
                                  </text>
                                )}
                              </g>
                            );
                          })}
                        </>
                      )}
                </svg>
              </div>
            )}
          </div>

          {/* 52-Week Activity Calendar + Subtle Intensity Legend */}
          <div className="hr-card rounded-2xl p-5">
            <div className="mb-3.5 flex flex-wrap items-center justify-between gap-2">
              <span className="text-sm font-semibold">
                {tr("Kalender Membaca (1 Tahun Terakhir)")}
              </span>
              <span
                className="text-xs tabular-nums"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {countLabel("hari aktif", stats.active_days)}
              </span>
            </div>

            <div className="flex gap-1 overflow-x-auto pb-1">
              {heatmapWeeks.map((week, wi) => (
                <div key={wi} className="flex flex-col gap-1">
                  {week.map((day) => {
                    const booksSuffix =
                      day.books_read && day.books_read.length > 0
                        ? tr("\nBuku: {0}", day.books_read.join(", "))
                        : "";
                    return (
                      <div
                        key={day.date_ymd}
                        title={`${day.date_ymd}: ${formatDurationCompact(day.duration_seconds)}${booksSuffix}`}
                        className="h-2.5 w-2.5 rounded-[3px]"
                        style={{
                          backgroundColor:
                            HEATMAP_COLORS[Math.min(4, Math.max(0, day.level))],
                        }}
                      />
                    );
                  })}
                </div>
              ))}
            </div>

            <div
              className="mt-2.5 flex items-center justify-end gap-1.5 text-[10.5px]"
              style={{ color: "var(--hr-text-faint)" }}
            >
              <span>{tr("Sedikit")}</span>
              {HEATMAP_COLORS.map((color, idx) => (
                <span
                  key={idx}
                  className="h-2.5 w-2.5 rounded-[3px]"
                  style={{ backgroundColor: color }}
                />
              ))}
              <span>{tr("Banyak")}</span>
            </div>
          </div>

          {/* Top Books Leaderboard */}
          <div className="hr-card rounded-2xl p-5">
            <div className="mb-3.5 flex items-center gap-2 text-sm font-semibold">
              <Award className="h-4 w-4" style={{ color: "var(--hr-amber)" }} />
              <span>{tr("Buku Paling Lama Dibaca")}</span>
            </div>

            {stats.top_books.length === 0 ? (
              <div
                className="hr-card-inset rounded-xl p-4 text-xs"
                style={{ color: "var(--hr-text-faint)" }}
              >
                {tr(
                  "Mulai membaca buku untuk melihat peringkat waktu baca Anda.",
                )}
              </div>
            ) : (
              <div className="space-y-1.5">
                {stats.top_books.map((item, idx) => (
                  <button
                    key={item.book_id}
                    type="button"
                    onClick={() => onOpenBook(item.book_id)}
                    className="hr-card-inset flex w-full items-center justify-between gap-3 rounded-xl px-3.5 py-2.5 text-left text-xs transition-colors hover:bg-[var(--hr-hover)]"
                  >
                    <div className="flex min-w-0 flex-1 items-center gap-3">
                      <span
                        className="w-6 shrink-0 text-center text-xs font-semibold tabular-nums"
                        style={{ color: "var(--hr-text-muted)" }}
                      >
                        #{idx + 1}
                      </span>
                      <div className="min-w-0 flex-1">
                        <div className="truncate text-[13px] font-medium">
                          {item.title}
                        </div>
                        <div className="mt-1 flex items-center gap-2.5">
                          <span
                            className="truncate text-[11px]"
                            style={{ color: "var(--hr-text-faint)" }}
                          >
                            {displayAuthor(item.author)}
                          </span>
                          <div
                            className="hidden h-1 w-20 overflow-hidden rounded-full sm:block"
                            style={{ backgroundColor: "var(--hr-surface)" }}
                          >
                            <div
                              className="h-full rounded-full"
                              style={{
                                width: `${Math.min(100, Math.max(0, item.percentage))}%`,
                                backgroundColor: "var(--hr-text-muted)",
                              }}
                            />
                          </div>
                          <span
                            className="shrink-0 text-[11px] tabular-nums"
                            style={{ color: "var(--hr-text-faint)" }}
                          >
                            {item.percentage.toFixed(0)}%
                          </span>
                        </div>
                      </div>
                    </div>
                    <span
                      className="shrink-0 text-xs font-medium tabular-nums"
                      style={{ color: "var(--hr-text-muted)" }}
                    >
                      {formatDurationCompact(item.total_seconds)}
                    </span>
                  </button>
                ))}
              </div>
            )}
          </div>
        </>
      )}
    </div>
  );
}
