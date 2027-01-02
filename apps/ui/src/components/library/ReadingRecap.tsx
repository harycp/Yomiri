import { useEffect, useState } from "react";
import { ChevronLeft, ChevronRight, Images } from "lucide-react";
import { appLocale, tr } from "../../lib/i18n";
import {
  type Book,
  type BookJourney,
  type ReadingStatsSummary,
  buildYomiriUrl,
  getReadingStats,
} from "../../lib/tauri";
import {
  type Period,
  calendarRange,
  earnedMilestones,
} from "../../lib/readingRecap";
import { formatDurationCompact as duration } from "../../lib/readingTracker";
import type { ReadingRecap, RecapSlide } from "../../lib/quoteCard";
import { useYomiriStore } from "../../store/useYomiriStore";
import "./readingRecap.css";
import { QuoteCardModal } from "./QuoteCardModal";

function feature(book: Book, origin: string | undefined, subtitle: string) {
  return {
    title: book.title,
    subtitle,
    coverUrl:
      book.cover_hash && origin
        ? buildYomiriUrl(origin, "cover/" + book.id + "?v=" + book.cover_hash)
        : undefined,
  };
}

export function FinishCard({ book, data }: { book: Book; data: BookJourney }) {
  const [open, setOpen] = useState(false);
  const origin = useYomiriStore((s) => s.appInfo?.protocol_origin);
  if (!data.finished) return null;
  return (
    <>
      <button className="hr-pill-btn" onClick={() => setOpen(true)}>
        <Images size={15} />
        {tr("Kartu tamat")}
      </button>
      {open && (
        <QuoteCardModal
          onClose={() => setOpen(false)}
          recap={{
            heading: tr("Perjalanan baca"),
            period: tr("Riwayat lengkap"),
            featured: feature(book, origin, ""),
            slides: [
              {
                milestone: true,
                label: tr("Buku selesai dibaca"),
                value: "1",
                details: [
                  [tr("Waktu baca"), duration(data.total_seconds)],
                  [tr("Sorotan"), String(data.highlights)],
                  [tr("Catatan"), String(data.notes)],
                ],
              },
            ],
          }}
        />
      )}
    </>
  );
}

function recapSlides(stats: ReadingStatsSummary): ReadingRecap["slides"] {
  const slides: ReadingRecap["slides"] = [
    {
      label: tr("Waktu baca"),
      value: duration(stats.total_seconds),
      bars: stats.chart_points.map((p) => p.duration_seconds),
      details: [
        [tr("Hari aktif"), String(stats.active_days)],
        [tr("Buku dibaca"), String(stats.books_total)],
        [tr("Buku tamat"), String(stats.books_finished)],
      ],
    },
  ];
  if (stats.total_notes + stats.total_highlights + stats.total_bookmarks > 0) {
    slides.push({
      label: tr("Jejak bacaan"),
      value: tr("Anotasi"),
      details: [
        [tr("Sorotan"), String(stats.total_highlights)],
        [tr("Catatan"), String(stats.total_notes)],
        [tr("Penanda"), String(stats.total_bookmarks)],
      ],
    });
  }
  for (const earned of earnedMilestones(stats)) {
    const medal: RecapSlide =
      earned === "streak"
        ? {
            label: tr("Hari beruntun"),
            value: String(stats.longest_streak_days),
            details: [
              [tr("Hari aktif"), String(stats.active_days)],
              [tr("Per hari aktif"), duration(stats.daily_average_seconds)],
            ],
          }
        : earned === "finish"
          ? {
              label: tr("Buku tamat"),
              value: String(stats.books_finished),
              details: [
                [tr("Waktu baca"), duration(stats.total_seconds)],
                [tr("Hari aktif"), String(stats.active_days)],
              ],
            }
          : {
              label: tr("Jam membaca"),
              value: String(Math.floor(stats.total_seconds / 3600)),
              details: [
                [tr("Waktu baca"), duration(stats.total_seconds)],
                [tr("Per hari aktif"), duration(stats.daily_average_seconds)],
              ],
            };
    slides.push({ ...medal, milestone: true });
  }
  return slides;
}

function display(day: string) {
  return new Date(day + "T12:00:00").toLocaleDateString(appLocale, {
    dateStyle: "medium",
  });
}

export function RecapPanel({
  today,
  books,
  bookId,
}: {
  today: string;
  books: Book[];
  bookId: string;
}) {
  const [period, setPeriod] = useState<Period>("month");
  const [offset, setOffset] = useState(0);
  const [card, setCard] = useState<ReadingRecap | null>(null);
  const [retry, refresh] = useState(0);
  const [result, setResult] = useState<{
    key: string;
    stats: ReadingStatsSummary | null;
  }>();
  const origin = useYomiriStore((s) => s.appInfo?.protocol_origin);
  const { start, end, days } = calendarRange(today, period, offset);
  const key = [bookId, start, end, retry].join("/");
  useEffect(() => {
    let active = true;
    getReadingStats(today, days, bookId || null, start, end)
      .then((stats) => {
        if (active) setResult({ key, stats });
      })
      .catch(() => {
        if (active) setResult({ key, stats: null });
      });
    return () => {
      active = false;
    };
  }, [bookId, start, end, days, key, today]);
  const stats = result?.key === key ? result.stats : undefined;
  const labels = {
    week: tr("Mingguan"),
    month: tr("Bulanan"),
    year: tr("Tahunan"),
  };
  const titles = {
    week: tr("Rekap mingguan"),
    month: tr("Rekap bulanan"),
    year: tr("Rekap tahunan"),
  };
  const featured = books.find(
    (b) => b.id === (bookId || stats?.top_books[0]?.book_id),
  );
  const date =
    start === end ? display(start) : display(start) + " – " + display(end);
  const hasData =
    stats &&
    (stats.total_seconds ||
      stats.books_finished ||
      stats.total_notes ||
      stats.total_highlights ||
      stats.total_bookmarks);
  const slides = stats && hasData ? recapSlides(stats) : null;
  return (
    <>
      {card && <QuoteCardModal onClose={() => setCard(null)} recap={card} />}
      <section
        id="hr-recap"
        aria-label={tr("Rekap baca")}
        className="hr-recap hr-card"
      >
        <header>
          <h2 className="min-w-0 break-words text-base font-semibold">
            {bookId ? featured?.title : tr("Semua Buku")}
          </h2>
          <div
            className="hr-segment-full"
            role="group"
            aria-label={tr("Periode rekap")}
          >
            {(["week", "month", "year"] as const).map((p) => (
              <button
                type="button"
                key={p}
                className="hr-segment-btn"
                data-active={period === p}
                aria-pressed={period === p}
                onClick={() => {
                  setPeriod(p);
                  setOffset(0);
                }}
              >
                {labels[p]}
              </button>
            ))}
          </div>
        </header>
        <div className="hr-recap-period">
          <button
            type="button"
            className="hr-icon-btn"
            aria-label={tr("Periode sebelumnya")}
            disabled={start < "1901-01-01"}
            onClick={() => setOffset((n) => n - 1)}
          >
            <ChevronLeft size={18} />
          </button>
          <div
            className="text-center font-medium tabular-nums"
            aria-live="polite"
            aria-atomic="true"
          >
            <time dateTime={start}>{display(start)}</time>
            {start !== end && (
              <>
                {" "}
                – <time dateTime={end}>{display(end)}</time>
              </>
            )}
          </div>
          <button
            type="button"
            className="hr-icon-btn"
            aria-label={tr("Periode berikutnya")}
            disabled={!offset}
            onClick={() => setOffset((n) => Math.min(n + 1, 0))}
          >
            <ChevronRight size={18} />
          </button>
        </div>
        <div aria-busy={stats === undefined} className="hr-recap-summary">
          {stats && slides ? (
            <dl aria-live="polite" aria-atomic="true">
              {[
                [tr("Waktu baca"), duration(stats.total_seconds)],
                [tr("Hari aktif"), stats.active_days],
                [tr("Buku dibaca"), stats.books_total],
                [tr("Pencapaian"), earnedMilestones(stats).length],
              ].map(([label, value]) => (
                <div key={label}>
                  <dt>{label}</dt>
                  <dd className="tabular-nums">{value}</dd>
                </div>
              ))}
            </dl>
          ) : stats === null ? (
            <div
              role="alert"
              className="flex flex-wrap items-center justify-center gap-3"
            >
              {tr("Data belum bisa dimuat.")}
              <button
                className="hr-pill-btn"
                onClick={() => refresh((n) => n + 1)}
              >
                {tr("Muat Ulang")}
              </button>
            </div>
          ) : (
            <p role="status" className="text-center">
              {stats === undefined
                ? tr("Memuat…")
                : tr("Belum ada aktivitas untuk direkap pada periode ini.")}
            </p>
          )}
        </div>
        {(!!offset || slides) && (
          <footer>
            {offset !== 0 && (
              <button
                type="button"
                className="hr-btn-ghost"
                onClick={() => setOffset(0)}
              >
                {tr("Kembali ke periode ini")}
              </button>
            )}
            {slides && (
              <button
                type="button"
                aria-haspopup="dialog"
                className="hr-btn-primary"
                onClick={() =>
                  setCard({
                    heading: titles[period],
                    period: date,
                    slides,
                    featured: featured
                      ? feature(
                          featured,
                          origin,
                          bookId ? "" : tr("Paling lama dibaca"),
                        )
                      : undefined,
                  })
                }
              >
                <Images size={16} />
                {tr("Pratinjau kartu")}
                <span className="tabular-nums">· {slides.length}</span>
              </button>
            )}
          </footer>
        )}
      </section>
    </>
  );
}
