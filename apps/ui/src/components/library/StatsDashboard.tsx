import { appLocale, countLabel, tr } from "../../lib/i18n";
import { useEffect, useMemo, useRef, useState } from "react";
import { Activity, BarChart3, ChevronDown, ChevronRight } from "lucide-react";
import { useYomiriStore, readingProgress } from "../../store/useYomiriStore";
import { RecapPanel } from "./ReadingRecap";
import { ReadingGoalsPanel } from "./ReadingGoalsPanel";
import { JourneyCover } from "./JourneyCover";
import { ReadingJourney, localDate } from "./ReadingJourney";
import { flushReadingActivity } from "../../lib/readingTracker";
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
  "color-mix(in srgb, var(--hr-text) 35%, transparent)",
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
  const [recap, setRecap] = useState(false);
  const [bookId, setBookId] = useState<string>("");
  const [stats, setStats] = useState<ReadingStatsSummary | null>(null);
  const journeyId = useYomiriStore((s) => s.journeyBookId);
  const showJourney = useYomiriStore((s) => s.showJourney);
  const journey = books.find((b) => b.id === journeyId);
  const [today, setToday] = useState(() => formatLocalYmd());
  const [ready, setReady] = useState(false);
  const [retry, refresh] = useState(0);
  const [failed, fail] = useState(false);
  const [selected, select] = useState("");
  const top = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (journeyId && !journey) showJourney(null);
  }, [journey, journeyId, showJourney]);
  const custom = rangeMode === "custom";
  const invalid =
    custom &&
    (!customStart ||
      !customEnd ||
      customStart > customEnd ||
      customEnd > today ||
      (Date.parse(customEnd) - Date.parse(customStart)) / 86400000 >= 1095);
  useEffect(() => {
    let live = true;
    void Promise.allSettled([
      flushReadingActivity(),
      readingProgress.flushAll(),
    ]).then(() => {
      if (live) setReady(true);
    });
    const tick = window.setInterval(() => setToday(formatLocalYmd()), 30000);
    return () => {
      live = false;
      clearInterval(tick);
    };
  }, []);
  useEffect(() => {
    top.current?.parentElement?.scrollTo(0, 0);
  }, [journeyId]);
  useEffect(() => {
    if (!ready || invalid || journey) return;
    let live = true;
    setStats(null);
    fail(false);
    select("");
    getReadingStats(
      today,
      rangeDays,
      bookId || null,
      custom ? customStart : null,
      custom ? customEnd : null,
    )
      .then((res) => {
        if (live) setStats(res);
      })
      .catch(() => {
        if (live) fail(true);
      });
    return () => {
      live = false;
    };
  }, [
    ready,
    journey,
    invalid,
    custom,
    rangeDays,
    customStart,
    customEnd,
    bookId,
    today,
    retry,
  ]);

  const maxChartSecs = useMemo(() => {
    if (!stats || stats.chart_points.length === 0) return 60;
    return Math.max(60, ...stats.chart_points.map((p) => p.duration_seconds));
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

  if (journey && ready)
    return (
      <div ref={top}>
        <ReadingJourney
          key={journey.id}
          book={journey}
          today={today}
          open={() => onOpenBook(journey.id)}
          back={() => showJourney(null)}
        />
      </div>
    );
  const idle = books.find((b) => b.id === stats?.idle_book_id);
  const delta = stats ? stats.total_seconds - stats.previous_seconds : 0;
  return (
    <div ref={top} className="mx-auto max-w-5xl space-y-5 pb-10">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h1 className="text-xl font-semibold">{tr("Statistik Baca")}</h1>
        <button
          className="hr-pill-btn hr-recap-toggle"
          aria-controls={ready && recap ? "hr-recap" : undefined}
          data-active={recap}
          aria-expanded={recap}
          onClick={() => setRecap(!recap)}
        >
          {tr("Rekap baca")}
          <ChevronDown size={15} className={recap ? "rotate-180" : ""} />
        </button>
      </div>
      {ready && recap && (
        <RecapPanel today={today} books={books} bookId={bookId} />
      )}
      {ready && <ReadingGoalsPanel daily={dailyGoalMinutes} today={today} />}
      <div className="space-y-3.5">
        <div className="flex flex-wrap items-center justify-between gap-3">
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
          {bookId && (
            <button className="hr-pill-btn" onClick={() => showJourney(bookId)}>
              {tr("Buka perjalanan baca")}
              <ChevronRight size={15} />
            </button>
          )}
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2.5">
          <div
            className="hr-segment hr-segment-full hr-stats-range flex-wrap"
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
                aria-label={tr("Dari tanggal")}
                value={customStart}
                max={customEnd}
                onChange={(e) => setCustomStart(e.target.value)}
                className="hr-input h-8 px-3 text-xs tabular-nums"
              />
              <span style={{ color: "var(--hr-text-faint)" }}>–</span>
              <input
                type="date"
                aria-label={tr("Sampai tanggal")}
                max={today}
                value={customEnd}
                min={customStart}
                onChange={(e) => setCustomEnd(e.target.value)}
                className="hr-input h-8 px-3 text-xs tabular-nums"
              />
            </div>
          )}
        </div>
      </div>

      {stats && !invalid && stats.heatmap.length > 0 && (
        <p className="text-xs tabular-nums text-[var(--hr-text-muted)]">
          {localDate(stats.heatmap[0].date_ymd)} –{" "}
          {localDate(stats.heatmap[stats.heatmap.length - 1].date_ymd)}
        </p>
      )}
      {invalid ? (
        <p role="alert">
          {tr(
            "Pilih rentang hingga 1.095 hari yang berakhir paling lambat hari ini.",
          )}
        </p>
      ) : failed ? (
        <button className="hr-btn" onClick={() => refresh(retry + 1)}>
          {tr("Data belum bisa dimuat.")} {tr("Muat Ulang")}
        </button>
      ) : !stats ? (
        <p role="status">{tr("Memuat statistik membaca…")}</p>
      ) : (
        <>
          <dl className="grid grid-cols-2 gap-3 md:grid-cols-3 xl:grid-cols-5">
            {[
              [
                tr("Total Waktu Baca"),
                formatDurationCompact(stats.total_seconds),
                formatDurationCompact(stats.daily_average_seconds) +
                  tr("/hari aktif"),
              ],
              [
                tr("Sesi baca"),
                stats.session_count,
                tr("Rata-rata per sesi") +
                  " · " +
                  (stats.session_count
                    ? formatDurationCompact(stats.session_average_seconds)
                    : "—"),
              ],
              [
                tr("Hari Beruntun"),
                countLabel("hari", stats.current_streak_days),
                tr("Rekor periode ini") + " · " + stats.longest_streak_days,
              ],
              [
                tr("Buku Selesai"),
                stats.books_finished,
                stats.books_in_progress + " " + tr("sedang dibaca"),
              ],
              [
                tr("Sorotan"),
                stats.total_highlights,
                countLabel("catatan", stats.total_notes) +
                  " · " +
                  countLabel("penanda", stats.total_bookmarks),
              ],
            ].map(([label, v, sub], i) => (
              <div
                key={label}
                className={
                  "hr-card rounded-2xl p-4 tabular-nums " +
                  (i === 4 ? "col-span-2 md:col-span-1" : "")
                }
              >
                <dt className="text-xs text-[var(--hr-text-muted)]">{label}</dt>
                <dd className="my-1 text-xl font-semibold">{v}</dd>
                <dd className="text-xs text-[var(--hr-text-muted)]">{sub}</dd>
              </div>
            ))}
          </dl>
          <div className="grid gap-4 lg:grid-cols-2">
            <section className="hr-card space-y-2 rounded-2xl p-4 text-sm">
              <h2 className="font-semibold">{tr("Pola membaca")}</h2>
              <p
                title={tr(
                  "Waktu baca pada periode sebelumnya yang sama panjang",
                )}
              >
                {tr("Periode sebelumnya")} ·{" "}
                {formatDurationCompact(stats.previous_seconds)}{" "}
                {stats.previous_seconds > 0 && (
                  <strong className="tabular-nums">
                    ({delta > 0 ? "+" : ""}
                    {Math.round((delta / stats.previous_seconds) * 100)}%)
                  </strong>
                )}
              </p>
              {stats.peak_hour !== null && (
                <p>
                  {tr(
                    "Anda paling lama membaca saat mulai sekitar pukul {0}.",
                    String(stats.peak_hour).padStart(2, "0") + ":00",
                  )}
                </p>
              )}
              {stats.peak_weekday !== null && (
                <p>
                  {tr(
                    "Hari paling aktif adalah {0}.",
                    new Date(
                      2026,
                      0,
                      5 + stats.peak_weekday,
                    ).toLocaleDateString(appLocale, { weekday: "long" }),
                  )}
                </p>
              )}
              {stats.peak_hour === null && stats.peak_weekday === null && (
                <p>
                  {tr(
                    "Pola akan muncul setelah ada cukup sesi di beberapa hari.",
                  )}
                </p>
              )}
              {idle && (!custom || customEnd === today) && (
                <button
                  className="text-left underline underline-offset-4"
                  onClick={() => showJourney(idle.id)}
                >
                  {tr(
                    "{0} belum dibaca lagi selama {1} hari.",
                    idle.title,
                    stats.idle_days,
                  )}
                </button>
              )}
              <p className="text-xs text-[var(--hr-text-muted)]">
                {tr(
                  "Durasi lama tetap dihitung. Rata-rata sesi dan jam mulai memakai sesi yang tercatat lengkap.",
                )}
              </p>
            </section>
            <section className="hr-card space-y-3 rounded-2xl p-4 text-sm">
              <h2 className="font-semibold">{tr("Waktu per format")}</h2>
              {Object.entries(stats.formats).map(([fmt, value]) => (
                <div key={fmt} className="flex items-center gap-2 tabular-nums">
                  <span className="w-14">{fmt.toUpperCase()}</span>
                  <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-[var(--hr-selected)]">
                    <div
                      className="h-full rounded-full bg-[var(--hr-accent)]"
                      style={{
                        width: (value / stats.total_seconds) * 100 + "%",
                      }}
                    />
                  </div>
                  {formatDurationCompact(value)}
                </div>
              ))}
              <div className="flex flex-wrap gap-3 text-xs text-[var(--hr-text-muted)]">
                <span>
                  {tr("Mendengarkan")} ·{" "}
                  {formatDurationCompact(stats.listening_seconds)}
                </span>
                <span>
                  {tr("Belajar")} · {formatDurationCompact(stats.study_seconds)}
                </span>
              </div>
            </section>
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
                {tr("Buku yang dibaca")} <strong>{stats.books_total}</strong>
              </span>
            </div>

            {stats.total_seconds === 0 ? (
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

          <ReadingCalendar stats={stats} selected={selected} select={select} />
          <section className="hr-card space-y-3 rounded-2xl p-4 text-sm">
            <h2 className="font-semibold">{tr("Buku Paling Lama Dibaca")}</h2>
            {stats.top_books.map((item) => {
              const book = books.find((b) => b.id === item.book_id);
              return (
                <div key={item.book_id} className="flex items-center gap-2">
                  <button
                    className="flex min-w-0 flex-1 items-center gap-3 text-left"
                    onClick={() => showJourney(item.book_id)}
                    disabled={!book}
                  >
                    {book && (
                      <div className="w-10 shrink-0">
                        <JourneyCover book={book} />
                      </div>
                    )}
                    <div className="min-w-0 flex-1">
                      <p className="truncate font-medium">{item.title}</p>
                      <p className="my-1 truncate text-xs text-[var(--hr-text-muted)]">
                        {formatDurationCompact(item.total_seconds)} ·{" "}
                        {tr("Perjalanan baca")}
                      </p>
                      <div className="h-1 rounded-full bg-[var(--hr-selected)]">
                        <div
                          className="h-full rounded-full bg-[var(--hr-accent)]"
                          style={{
                            width:
                              (item.total_seconds /
                                stats.top_books[0].total_seconds) *
                                100 +
                              "%",
                          }}
                        />
                      </div>
                    </div>
                    <ChevronRight size={15} />
                  </button>
                  <button
                    className="hr-pill-btn"
                    onClick={() => onOpenBook(item.book_id)}
                  >
                    {tr("Buka")}
                  </button>
                </div>
              );
            })}
            {!stats.top_books.length && (
              <p>
                {tr(
                  "Mulai membaca buku untuk melihat peringkat waktu baca Anda.",
                )}
              </p>
            )}
          </section>
        </>
      )}
    </div>
  );
}

export function ReadingCalendar({
  stats,
  selected,
  select,
}: {
  stats: Pick<ReadingStatsSummary, "heatmap" | "active_days">;
  selected: string;
  select: (day: string) => void;
}) {
  const days = stats.heatmap;
  const locale = appLocale;
  // A rolling week fits one row. Longer ranges align to Monday, with
  // weeks running across the panel once a month view would exceed six rows.
  const offset =
    days.length > 7
      ? (new Date(days[0].date_ymd + "T12:00:00").getDay() + 6) % 7
      : 0;
  const weekly = offset + days.length > 42;
  const columns = Math.min(days.length, 7);
  const labels = useMemo(() => {
    const weekday = new Intl.DateTimeFormat(locale, { weekday: "short" });
    const month = new Intl.DateTimeFormat(locale, { month: "short" });
    const formatter = new Intl.DateTimeFormat(locale, { dateStyle: "medium" });
    return {
      weekdays: Array.from({ length: columns }, (_, i) => {
        const date = new Date(days[0].date_ymd + "T12:00:00");
        date.setDate(date.getDate() - offset + i);
        return weekday.format(date);
      }),
      days: days.map((d, i) => {
        const date = new Date(d.date_ymd + "T12:00:00");
        return {
          title:
            formatter.format(date) +
            " · " +
            formatDurationCompact(d.duration_seconds),
          month: i === 0 || date.getDate() === 1 ? month.format(date) : "",
        };
      }),
    };
  }, [days, columns, offset, locale]);
  const current =
    days.find((d) => d.date_ymd === selected) ??
    [...days].reverse().find((d) => d.duration_seconds > 0) ??
    days[days.length - 1];
  const scroll = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = scroll.current;
    if (el && weekly) el.scrollLeft = el.scrollWidth;
  }, [days, weekly]);
  if (!current) return null;
  return (
    <section className="hr-card min-w-0 space-y-4 rounded-2xl p-4 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-sm font-semibold">{tr("Kalender membaca")}</h2>
        <span className="tabular-nums text-[var(--hr-text-muted)]">
          {countLabel("hari aktif", stats.active_days)}
        </span>
      </div>
      <div
        ref={scroll}
        className={weekly ? "hr-calendar hr-calendar-weeks" : "hr-calendar"}
        style={
          weekly
            ? undefined
            : { gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))` }
        }
      >
        {labels.weekdays.map((label) => (
          <span
            key={label}
            className="hr-calendar-weekday flex items-center justify-center font-medium text-[var(--hr-text-muted)]"
          >
            {label}
          </span>
        ))}
        {Array.from({ length: offset }, (_, i) => (
          <span key={i} aria-hidden="true" />
        ))}
        {days.map((d, index) => (
          <button
            type="button"
            key={d.date_ymd}
            aria-pressed={current === d}
            title={labels.days[index].title}
            aria-label={labels.days[index].title}
            onClick={() => select(d.date_ymd)}
            className="rounded-lg text-base tabular-nums aria-pressed:font-semibold"
            style={{
              background: HEATMAP_COLORS[d.level],
              color: d.level >= 3 ? "var(--hr-accent-fg)" : "var(--hr-text)",
            }}
          >
            {Number(d.date_ymd.slice(-2))}
            {labels.days[index].month && (
              <span className="text-[11px] font-medium">
                {labels.days[index].month}
              </span>
            )}
          </button>
        ))}
      </div>
      <div className="flex flex-wrap items-start justify-between gap-3 border-t border-[var(--hr-border)] pt-4">
        <div className="min-w-0 flex-[1_1_16rem]" aria-live="polite">
          <strong className="font-semibold tabular-nums">
            {localDate(current.date_ymd)} ·{" "}
            {formatDurationCompact(current.duration_seconds)}
          </strong>
          <p className="mt-1 break-words text-[var(--hr-text-muted)]">
            {current.books_read.join(" · ") ||
              tr("Tidak ada aktivitas membaca pada tanggal ini.")}
          </p>
        </div>
        <div className="flex items-center gap-1.5 text-[var(--hr-text-muted)]">
          {tr("Sedikit")}
          {HEATMAP_COLORS.map((c) => (
            <span
              className="size-3 rounded-sm"
              key={c}
              style={{ background: c }}
            />
          ))}
          {tr("Banyak")}
        </div>
      </div>
    </section>
  );
}
