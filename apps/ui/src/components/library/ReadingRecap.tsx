import { useEffect, useState } from "react";
import { ChevronLeft, ChevronRight, Images } from "lucide-react";
import { appLocale, countLabel, tr } from "../../lib/i18n";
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
  const date = display(start) + " – " + display(end);
  const hasData =
    stats &&
    (stats.total_seconds ||
      stats.books_finished ||
      stats.total_notes ||
      stats.total_highlights ||
      stats.total_bookmarks);
  return (
    <section className="hr-card space-y-3 rounded-2xl p-4 text-sm">
      {card && <QuoteCardModal onClose={() => setCard(null)} recap={card} />}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="min-w-0 truncate font-semibold">
          {bookId ? featured?.title : tr("Semua Buku")}
        </h2>
        <div className="hr-segment">
          {(["week", "month", "year"] as const).map((p) => (
            <button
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
      </div>
      <div className="flex items-center justify-between gap-1 text-center tabular-nums">
        <button
          className="hr-icon-btn"
          aria-label={tr("Periode sebelumnya")}
          disabled={start < "1901-01-01"}
          onClick={() => setOffset((n) => n - 1)}
        >
          <ChevronLeft size={16} />
        </button>
        <span>{date}</span>
        <button
          className="hr-icon-btn"
          aria-label={tr("Periode berikutnya")}
          disabled={!offset}
          onClick={() => setOffset((n) => n + 1)}
        >
          <ChevronRight size={16} />
        </button>
      </div>
      <div
        className="flex flex-wrap items-center justify-between gap-3"
        aria-live="polite"
      >
        {stats === undefined ? (
          tr("Memuat…")
        ) : stats === null ? (
          <button className="hr-btn" onClick={() => refresh((n) => n + 1)}>
            {tr("Data belum bisa dimuat.")} {tr("Muat Ulang")}
          </button>
        ) : !hasData ? (
          tr("Belum ada aktivitas untuk direkap pada periode ini.")
        ) : (
          <>
            <p className="text-[var(--hr-text-muted)]">
              {duration(stats.total_seconds)} ·{" "}
              {countLabel("hari aktif", stats.active_days)} ·{" "}
              {countLabel("pencapaian", earnedMilestones(stats).length)}
            </p>
            <button
              className="hr-btn-primary"
              onClick={() =>
                setCard({
                  heading: titles[period],
                  period: date,
                  slides: recapSlides(stats),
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
              {tr("Buat kartu")}
            </button>
          </>
        )}
      </div>
    </section>
  );
}
