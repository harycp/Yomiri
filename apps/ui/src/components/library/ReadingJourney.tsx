import { useState, useEffect } from "react";
import { ArrowLeft } from "lucide-react";
import { appLocale, tr, displayAuthor } from "../../lib/i18n";
import { formatDurationCompact as duration } from "../../lib/readingTracker";
import {
  type Book,
  type BookJourney,
  type JourneyEntry,
  getBookJourney,
  setBookDeadline,
} from "../../lib/tauri";
import { FinishCard } from "./ReadingRecap";
import { JourneyCover } from "./JourneyCover";

export function localDate(day: string) {
  const d = new Date(day.length === 10 ? day + "T12:00:00" : day);
  return d.toLocaleString(appLocale, {
    dateStyle: "medium",
    timeStyle: day.length === 10 ? undefined : "short",
  });
}

function detail(row: JourneyEntry) {
  const labels: Record<string, string> = {
    daily: tr("Durasi harian"),
    note: tr("Catatan"),
    highlight: tr("Sorotan"),
    bookmark: tr("Penanda bacaan"),
    finish: tr("Selesai"),
    session: tr("Sesi"),
  };
  return [
    labels[row.kind],
    row.reading_seconds > 0 && duration(row.reading_seconds),
    row.listening_seconds > 0 &&
      tr("Mendengarkan") + " " + duration(row.listening_seconds),
    row.study_seconds > 0 && tr("Belajar") + " " + duration(row.study_seconds),
    row.end_percentage !== null &&
      (row.start_percentage === null
        ? ""
        : row.start_percentage.toFixed(1) + "% → ") +
        row.end_percentage.toFixed(1) +
        "%",
  ]
    .filter(Boolean)
    .join(" · ");
}

export function ReadingJourney({
  book,
  today,
  open,
  back,
}: {
  book: Book;
  today: string;
  open: () => void;
  back: () => void;
}) {
  const [data, setData] = useState<BookJourney | null>(null);
  const [offset, page] = useState(0);
  const [revision, refresh] = useState(0);
  const [failed, fail] = useState(false);
  const [saveFailed, setSaveFailed] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let live = true;
    fail(false);
    getBookJourney(book.id, today, offset)
      .then((result) => {
        if (live) setData(result);
      })
      .catch(() => {
        if (live) fail(true);
      });
    return () => {
      live = false;
    };
  }, [book.id, today, revision, offset]);
  async function save(due: string | null) {
    setBusy(true);
    setSaveFailed(false);
    try {
      await setBookDeadline(book.id, due);
      refresh((n) => n + 1);
    } catch {
      setSaveFailed(true);
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="mx-auto max-w-4xl space-y-5 pb-8 text-sm">
      <button className="hr-btn-ghost" onClick={back}>
        <ArrowLeft size={15} />
        {tr("Kembali ke statistik")}
      </button>
      <div className="flex items-center gap-5">
        <div className="w-20 shrink-0 sm:w-28">
          <JourneyCover book={book} />
        </div>
        <div className="min-w-0 space-y-2">
          <p className="text-xs text-[var(--hr-text-muted)]">
            {tr("Perjalanan baca")} · {tr("Riwayat lengkap")}
          </p>
          <h2 className="break-words text-xl font-semibold">{book.title}</h2>
          <p>{displayAuthor(book.author)}</p>
          <div className="flex flex-wrap gap-2">
            <button className="hr-btn-primary" onClick={open}>
              {data?.first_day ? tr("Lanjut membaca") : tr("Buka")}
            </button>
            {data && <FinishCard book={book} data={data} />}
          </div>
        </div>
      </div>
      {failed ? (
        <button className="hr-btn" onClick={() => refresh((n) => n + 1)}>
          {tr("Data belum bisa dimuat.")} {tr("Muat Ulang")}
        </button>
      ) : !data ? (
        <p>{tr("Memuat statistik membaca…")}</p>
      ) : (
        <>
          <dl className="hr-card grid grid-cols-2 gap-4 rounded-2xl p-5 sm:grid-cols-4">
            {[
              [
                tr("Progres saat ini"),
                (data.finished ? tr("Selesai") + " · " : "") +
                  data.percentage.toFixed(1) +
                  "%",
              ],
              [tr("Total Waktu Baca"), duration(data.total_seconds)],
              [
                tr("Aktivitas pertama"),
                data.first_day ? localDate(data.first_day) : "—",
              ],
              [
                tr("Aktivitas terakhir"),
                data.last_day ? localDate(data.last_day) : "—",
              ],
              [tr("Sesi baca"), data.session_count],
              [tr("Catatan"), data.notes],
              [tr("Sorotan"), data.highlights],
              [tr("Penanda halaman"), data.bookmarks],
            ].map(([label, v]) => (
              <div key={label}>
                <dt className="text-xs text-[var(--hr-text-muted)]">{label}</dt>
                <dd className="mt-1 font-semibold tabular-nums">{v}</dd>
              </div>
            ))}
          </dl>
          <div className="grid gap-4 sm:grid-cols-2">
            <section className="hr-card space-y-2 rounded-2xl p-5">
              <h3 className="font-semibold">{tr("Kecepatan baca")}</h3>
              {data.pace_per_hour !== null ? (
                <p>{tr("{0}% buku per jam", data.pace_per_hour.toFixed(1))}</p>
              ) : (
                <p className="text-xs">
                  {tr(
                    "Baca maju selama 30 detik atau lebih dalam setidaknya tiga sesi untuk melihat perkiraan.",
                  )}
                </p>
              )}
              {data.remaining_seconds !== null && (
                <p>
                  {tr("Sekitar {0} sesi lagi", data.remaining_sessions ?? "—")}{" "}
                  · {duration(data.remaining_seconds)}
                </p>
              )}
              {data.estimated_finish && (
                <>
                  <p>
                    {tr("Perkiraan selesai")} ·{" "}
                    {localDate(data.estimated_finish)}
                  </p>
                  <p className="text-xs text-[var(--hr-text-muted)]">
                    {tr("Perkiraan menggunakan ritme 28 hari terakhir.")}
                  </p>
                </>
              )}
            </section>
            {(!data.finished || data.due_day) && (
              <section className="hr-card space-y-2 rounded-2xl p-5">
                <h3 className="font-semibold">
                  {tr("Target selesai")}
                  {data.due_day && " · " + localDate(data.due_day)}
                </h3>
                {!data.finished && (
                  <form
                    className="flex flex-wrap gap-2"
                    onSubmit={(e) => {
                      e.preventDefault();
                      void save(
                        String(new FormData(e.currentTarget).get("due")),
                      );
                    }}
                  >
                    <input
                      key={data.due_day}
                      name="due"
                      aria-label={tr("Target selesai")}
                      type="date"
                      min={today}
                      required
                      defaultValue={data.due_day ?? ""}
                      className="hr-input h-10 min-w-0 px-2"
                    />
                    <button className="hr-btn" disabled={busy}>
                      {tr("Simpan")}
                    </button>
                  </form>
                )}
                {data.due_day && (
                  <button
                    className="hr-btn-ghost"
                    disabled={busy}
                    onClick={() => void save(null)}
                  >
                    {tr("Hapus target")}
                  </button>
                )}
                {data.due_day && data.due_day < today && !data.finished && (
                  <p>
                    {tr(
                      "Target sudah lewat. Pilih tanggal baru untuk menyesuaikan ritme.",
                    )}
                  </p>
                )}
                {data.daily_pages !== null && (
                  <p>{tr("Sekitar {0} halaman per hari", data.daily_pages)}</p>
                )}
                {data.daily_minutes !== null && (
                  <p>{tr("Sekitar {0} menit per hari", data.daily_minutes)}</p>
                )}
                {saveFailed && (
                  <p role="alert">{tr("Gagal menyimpan perubahan.")}</p>
                )}
              </section>
            )}
          </div>
          <section className="hr-card rounded-2xl p-5">
            <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
              <h3 className="font-semibold">{tr("Aktivitas baca")}</h3>
              <div>
                {offset > 0 && (
                  <button
                    className="hr-pill-btn"
                    onClick={() => page(offset - 30)}
                  >
                    {tr("Lebih baru")}
                  </button>
                )}
                {data.has_more && (
                  <button
                    className="hr-pill-btn"
                    onClick={() => page(offset + 30)}
                  >
                    {tr("Lebih lama")}
                  </button>
                )}
              </div>
            </div>
            {!data.timeline.length && (
              <p>{tr("Belum ada aktivitas untuk buku ini.")}</p>
            )}
            <ol>
              {data.timeline.map((row, i) => (
                <li
                  className="flex flex-wrap gap-x-4 gap-y-1 border-b border-[var(--hr-border-subtle)] py-3 tabular-nums last:border-0"
                  key={i}
                >
                  <time className="w-44 text-xs text-[var(--hr-text-muted)]">
                    {localDate(row.at)}
                  </time>
                  {detail(row)}
                </li>
              ))}
            </ol>
          </section>
        </>
      )}
    </div>
  );
}
