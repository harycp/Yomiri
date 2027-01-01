import { useState, useEffect, useRef, type RefObject } from "react";
import { appLocale, tr } from "../../lib/i18n";
import {
  studyBook,
  studyReview,
  studyModel,
  readerIndex,
  isTauriRuntime,
  readerState,
  type ReaderState,
  type ReadingProgress,
  type Note,
  type BookSearchMatch,
} from "../../lib/tauri";
import {
  combineBatches,
  recallExercises,
  type Citation,
  earlierNote,
  studyRange,
  type StudyView,
  type Batch,
  type Review,
  type StudyRequest,
  type IndexUsage,
  type Passage,
} from "../../lib/readerStudy";

interface Props {
  bookId: string;
  chapter: number;
  total: number;
  page: number | null;
  initial: StudyView;
  inputRef: RefObject<HTMLInputElement | null>;
  query: string;
  getBoundary: () => { prefix: string; raw: string; tooLong?: boolean };
  getText: () => string;
  title: (i: number) => string;
  progress?: ReadingProgress | null;
  history: ReadingProgress[];
  notes: Note[];
  onChange: (q: string) => void;
  onHit: (hit: BookSearchMatch) => void;
  onNote: (n: Note) => void;
  onPoint: (p: ReadingProgress) => void;
}
const quiet = "text-[var(--hr-text-muted)]";
const row =
  "block w-full rounded-lg px-2 py-2 text-left hover:bg-[var(--hr-selected)]";
const chip =
  "rounded-full bg-[var(--hr-selected)] px-3 py-1.5 break-words max-w-full";
const empty = (): Batch => ({ hits: [], counts: {}, skipped: 0, next: 0 });

function IndexControl({ bookId, total }: { bookId: string; total: number }) {
  const [confirm, setConfirm] = useState(false);
  const [usage, setUsage] = useState<IndexUsage>();
  const [progress, setProgress] = useState<number>();
  const [message, setMessage] = useState("");
  const job = useRef<AbortController | null>(null);
  const [deleting, setDeleting] = useState(false);
  useEffect(() => {
    let active = true;
    readerIndex(bookId)
      .then((u) => {
        if (active) setUsage(u);
      })
      .catch(() => {
        if (active) setMessage(tr("Indeks tidak tersedia"));
      });
    return () => {
      active = false;
      job.current?.abort();
    };
  }, [bookId]);
  async function run(remove: boolean) {
    if (job.current) return;
    if (remove && !confirm) {
      setConfirm(true);
      return;
    }
    setConfirm(false);
    const controller = new AbortController();
    job.current = controller;
    setMessage("");
    setProgress(0);
    setDeleting(remove);
    try {
      let start = 0,
        skipped = 0;
      while (!remove && start < total && !controller.signal.aborted) {
        const b = await studyBook(bookId, {
          start,
          through: total - 1,
          fence: null,
          build: true,
          query: "",
          prefix: "",
          mode: "phrase",
          source: "text",
          related: [],
        });
        if (b.next <= start || b.next > total) throw Error();
        start = b.next;
        skipped += b.skipped;
        setProgress(start);
      }
      if (skipped) setMessage(tr("{0} bagian dilewati", skipped));
    } catch {
      setMessage(tr("Indeks terhenti. Periksa ruang penyimpanan."));
    } finally {
      try {
        setUsage(await readerIndex(bookId, remove));
      } catch {
        setMessage(tr("Indeks tidak tersedia"));
      }
      job.current = null;
      setProgress(undefined);
      setDeleting(false);
    }
  }
  return (
    <details className="hr-card-inset p-2" onToggle={() => setConfirm(false)}>
      <summary className="cursor-pointer">
        {tr("Indeks lokal")} · {usage?.sections ?? 0}/{total}
      </summary>
      <p className={quiet}>
        {tr(
          "Salinan teks seluruh buku untuk mempercepat pencarian frasa. Maks. 64 MiB sebelum indeks.",
        )}{" "}
        {Math.ceil((usage?.bytes ?? 0) / 1024)} KiB
      </p>
      {deleting ? (
        <span role="status">{tr("Hapus indeks")}…</span>
      ) : progress !== undefined ? (
        <button className="hr-btn-ghost" onClick={() => job.current?.abort()}>
          {tr("Hentikan")} · {progress}/{total}
        </button>
      ) : (
        <>
          {usage && !confirm && usage.sections < total && (
            <button className="hr-btn-ghost" onClick={() => void run(false)}>
              {usage?.sections ? tr("Lanjutkan") : tr("Buat indeks")}
            </button>
          )}
          {!!usage?.sections && (
            <>
              <button
                className="hr-btn-ghost"
                data-danger={confirm}
                onClick={() => void run(true)}
              >
                {confirm ? tr("Konfirmasi hapus") : tr("Hapus indeks")}
              </button>
              {confirm && (
                <button
                  className="hr-btn-ghost"
                  onClick={() => setConfirm(false)}
                >
                  {tr("Batal")}
                </button>
              )}
            </>
          )}
        </>
      )}
      <div role="status">{message}</div>
    </details>
  );
}

export function ReaderStudy(p: Props) {
  const { bookId, chapter, total, title } = p;
  const [view, setView] = useState(p.initial);
  const [{ prefix, raw, tooLong }] = useState(p.getBoundary);
  const [folded] = useState(() => prefix.toLowerCase());
  const [eta] = useState(() =>
    Math.ceil((p.getText().slice(raw.length).match(/\S+/g)?.length ?? 0) / 200),
  );
  const [mode, setMode] =
    useState<Exclude<StudyRequest["mode"], "related">>("phrase");
  const [source, setSource] = useState<StudyRequest["source"]>("all");
  const [protect, setProtect] = useState(true);
  const [first, setFirst] = useState(""),
    [last, setLast] = useState("");
  const [review, setReview] = useState<Review>();
  const [reader, setReader] = useState<ReaderState>();
  const [report, setReport] = useState<{
    id: string;
    data: Batch;
    extras: string[];
    warning: boolean;
  }>();
  const [failed, setFailed] = useState("");
  const [stateError, setStateError] = useState(false);
  const [reload, setReload] = useState(0);
  const [focusSection, setFocusSection] = useState<number | null>(null);
  const [exercise, setExercise] = useState(0);
  const [compare, setCompare] = useState<Passage[]>([]);
  const [stopped, setStopped] = useState("");
  const [tick, setTick] = useState(0);
  const [processed, setProcessed] = useState(0);
  const assistant = view === "assistant";
  const safe = protect || assistant;
  const query = p.query.replace(/\s+/g, " ").trim();
  const fence = safe ? chapter : null;
  const range = studyRange(
    assistant ? (focusSection === null ? "" : String(focusSection + 1)) : first,
    assistant ? (focusSection === null ? "" : String(focusSection + 1)) : last,
    total,
    fence,
  );
  const id = JSON.stringify([
    bookId,
    chapter,
    focusSection,
    view,
    mode,
    source,
    safe,
    query,
    first,
    last,
    tick,
  ]);
  const active =
    view !== "memory" &&
    query.length > 0 &&
    !!range &&
    range.start <= range.through &&
    stopped !== id;
  const results = active && report?.id === id ? report.data : null;
  const recap = review?.recap;
  const sources = {
    all: tr("Teks dan OCR"),
    text: tr("Teks buku"),
    ocr: "OCR",
    notes: tr("Catatan"),
    highlights: tr("Sorotan"),
  };
  useEffect(() => {
    let alive = true;
    setStateError(false);
    setReview(undefined);
    setExercise(0);
    void readerState(bookId)
      .then((s) => {
        if (alive) setReader(s);
      })
      .catch(() => {
        if (alive) setStateError(true);
      });
    if (view !== "search")
      void studyReview(bookId, chapter, prefix)
        .then((s) => {
          if (alive) setReview(s);
        })
        .catch(() => {
          if (alive) setStateError(true);
        });
    return () => {
      alive = false;
    };
  }, [bookId, chapter, prefix, view, reload]);

  useEffect(() => {
    setCompare([]);
    setReport(undefined);
    setProcessed(0);
    setFailed("");
    if (!active || !range) return;
    const { start, through } = range;
    let alive = true;
    const timer = setTimeout(async () => {
      try {
        let extras: string[] = [],
          warning = false;
        if (assistant) {
          try {
            extras = (await studyModel("expand", "", query)).terms;
          } catch {
            warning = true;
          }
        }
        let data = empty(),
          cursor = start;
        while (alive && cursor <= through) {
          const b = await studyBook(bookId, {
            start: cursor,
            through,
            fence,
            prefix:
              isTauriRuntime() &&
              (fence === null || fence > through || cursor + 31 < fence)
                ? ""
                : prefix,
            query,
            related: extras,
            build: false,
            source: assistant ? "all" : source,
            mode: assistant ? "related" : mode,
          });
          if (!alive) return;
          if (b.next <= cursor || b.next > through + 1) throw Error();
          data = combineBatches(data, b, assistant);
          cursor = b.next;
          setProcessed(cursor);
        }
        if (alive) setReport({ id, data, extras, warning });
      } catch {
        if (alive) setFailed(id);
      }
    }, 350);
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [
    id,
    bookId,
    active,
    assistant,
    query,
    prefix,
    fence,
    mode,
    source,
    range?.start,
    range?.through,
  ]);
  const saveHistory = (q: string) => {
    void readerState(
      bookId,
      q ? { kind: "search", query: q } : { kind: "clear_searches" },
    )
      .then(setReader)
      .catch(() => setStateError(true));
  };
  function resetRange() {
    setFocusSection(null);
    setFirst("");
    setLast("");
  }
  function explore(word: string, asQuestion = false) {
    setProtect(true);
    setSource("all");
    setMode("phrase");
    resetRange();
    p.onChange(word.slice(0, 200));
    setView(asQuestion ? "assistant" : "search");
    setTick((v) => v + 1);
  }
  function go(hit: Passage) {
    const note = hit.note_id ? p.notes.find((n) => n.id === hit.note_id) : null;
    if (!assistant) saveHistory(query);
    if (note) p.onNote(note);
    else p.onHit({ ...hit, section_title: title(hit.section_index) });
  }
  const earlier = p.notes
    .filter((n) => earlierNote(n, chapter, raw))
    .sort((a, b) => b.updated_at.localeCompare(a.updated_at));
  const note = earlier.find((n) => n.note_content.trim());
  const words = reader?.history
    .filter((w) => folded.includes(w.toLowerCase()))
    .slice(0, 5);
  const points = p.history
    .filter(
      (v) =>
        v.chapter_index < chapter ||
        (v.chapter_index === chapter && p.page !== null && v.page < p.page),
    )
    .slice(0, 5);
  const counts = Object.entries(results?.counts ?? {}).map(([i, n]) => ({
    i: Number(i),
    n,
  }));
  const sum = counts.reduce((acc, c) => acc + c.n, 0);
  const peak = counts.reduce((acc, c) => Math.max(acc, c.n), 1);
  const evidence = results?.hits ?? [];
  const comparison = results ? compare.filter((h) => evidence.includes(h)) : [];
  const exercises = recap ? recallExercises(recap) : [];
  const practice = exercises[exercise] ?? exercises[0];
  const cite = (s: Citation) => {
    if (review)
      p.onHit({
        section_index: review.section,
        section_title: title(review.section),
        snippet: s.text,
        match_text: s.text,
        occurrence_in_section: s.occurrence_in_section,
      });
  };
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2 px-3 pb-3 text-xs leading-relaxed">
      <div className="hr-segment-full">
        {(["search", "memory", "assistant"] as const).map((v, i) => (
          <button
            key={v}
            className="hr-segment-btn px-1 text-[11px]"
            data-active={v === view}
            aria-pressed={v === view}
            onClick={() => {
              setFocusSection(null);
              setView(v);
              if (v === "search")
                requestAnimationFrame(() => p.inputRef.current?.focus());
            }}
          >
            {[tr("Cari"), tr("Ingatan"), tr("Asisten")][i]}
          </button>
        ))}
      </div>
      <div
        key={view}
        className="min-h-0 flex-1 space-y-3 overflow-y-auto pb-6 [overflow-wrap:anywhere]"
      >
        {tooLong && safe && (
          <p role="status">
            {tr(
              "Bagian ini terlalu panjang. Tinjauan dibatasi ke bagian sebelumnya.",
            )}
          </p>
        )}
        {view !== "memory" && (
          <>
            <form
              className="flex items-center gap-1"
              onSubmit={(e) => {
                e.preventDefault();
                if (query && range) {
                  if (!assistant) saveHistory(query);
                  setTick((v) => v + 1);
                }
              }}
            >
              <input
                ref={p.inputRef}
                className="hr-input min-w-0 flex-1 text-xs"
                type="search"
                maxLength={200}
                value={p.query}
                aria-label={
                  assistant
                    ? tr("Pertanyaan atau konsep")
                    : tr("Cari dalam buku")
                }
                placeholder={
                  assistant
                    ? tr("Pertanyaan atau konsep")
                    : tr("Cari dalam buku")
                }
                onChange={(e) => {
                  setFocusSection(null);
                  p.onChange(e.target.value);
                }}
              />
              <button className="hr-btn-primary-sm">{tr("Cari")}</button>
            </form>
            {!assistant && (
              <>
                <div className="grid grid-cols-2 gap-1">
                  <select
                    className="hr-input min-w-0 text-xs"
                    aria-label={tr("Metode pencarian")}
                    value={mode}
                    onChange={(e) => setMode(e.target.value as typeof mode)}
                  >
                    <option value="phrase">{tr("Frasa persis")}</option>
                    <option value="keywords">{tr("Semua kata")}</option>
                    <option value="fuzzy">{tr("Toleransi typo")}</option>
                  </select>
                  <select
                    className="hr-input min-w-0 text-xs"
                    aria-label={tr("Sumber")}
                    value={source}
                    onChange={(e) => setSource(e.target.value as typeof source)}
                  >
                    {Object.entries(sources).map(([k, v]) => (
                      <option key={k} value={k}>
                        {v}
                      </option>
                    ))}
                  </select>
                </div>
                {mode === "fuzzy" && (
                  <p className={quiet}>
                    {tr("Gunakan satu kata. Selisih maksimal satu huruf.")}
                  </p>
                )}
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={protect}
                    onChange={(e) => setProtect(e.target.checked)}
                  />
                  {tr("Hindari spoiler")}
                </label>
                <div className="flex items-center gap-2">
                  <span>{tr("Rentang")}</span>
                  <input
                    className="hr-input w-0 flex-1"
                    aria-label={tr("Dari bagian")}
                    type="number"
                    min={1}
                    max={total}
                    placeholder="1"
                    value={first}
                    onChange={(e) => setFirst(e.target.value)}
                  />
                  –
                  <input
                    className="hr-input w-0 flex-1"
                    aria-label={tr("Sampai bagian")}
                    type="number"
                    min={1}
                    max={total}
                    placeholder={String(safe ? chapter + 1 : total)}
                    value={last}
                    onChange={(e) => setLast(e.target.value)}
                  />
                  {(first || last) && (
                    <button className="hr-btn-ghost" onClick={resetRange}>
                      {tr("Reset")}
                    </button>
                  )}
                </div>
                {(!range || range.start > range.through) && (
                  <div role="alert">{tr("Rentang di luar batas baca.")}</div>
                )}
              </>
            )}
            {assistant && (
              <p className={quiet}>
                {tr(
                  "Temukan kutipan terkait dari bagian yang sudah dibaca. Periksa konteks di sumbernya.",
                )}
              </p>
            )}
            {assistant && focusSection !== null && (
              <button
                className="hr-pill-btn"
                onClick={() => setFocusSection(null)}
              >
                {title(focusSection)} · {tr("Reset")}
              </button>
            )}
            {safe && (
              <p className={quiet}>
                {prefix && (assistant || source === "all" || source === "text")
                  ? tr("Sampai posisi baca di {0}", title(chapter))
                  : tr("Hanya bagian sebelum {0}", title(chapter))}
              </p>
            )}
            {active &&
              !results &&
              (failed === id ? (
                <div role="alert">
                  {tr("Pencarian gagal. Coba lagi.")}{" "}
                  <button
                    className="hr-btn-ghost"
                    onClick={() => setTick((v) => v + 1)}
                  >
                    {tr("Coba lagi")}
                  </button>
                </div>
              ) : (
                <div role="status">
                  {tr("Mencari…")} {processed}/{(range?.through ?? 0) + 1}{" "}
                  <button
                    className="hr-btn-ghost"
                    onClick={() => setStopped(id)}
                  >
                    {tr("Hentikan")}
                  </button>
                </div>
              ))}
            {results && (
              <>
                {report?.warning && (
                  <p>
                    {tr("Paket kata tidak tersedia. Menggunakan kata asli.")}
                  </p>
                )}
                {!!report?.extras.length && (
                  <p className={quiet}>
                    {tr("Istilah terkait")} · {report.extras.join(", ")}
                  </p>
                )}
                <div role="status">
                  {sum
                    ? assistant
                      ? tr("Kutipan terkait")
                      : tr("{0} kecocokan", sum)
                    : tr("Belum ada bukti di bagian ini.")}
                </div>
                {results.skipped > 0 && (
                  <p>{tr("{0} bagian dilewati", results.skipped)}</p>
                )}
                {!!counts.length && (
                  <>
                    <p>
                      {tr("Pertama")} · {title(counts[0].i)}
                      <br />
                      {tr("Terakhir")} · {title(counts[counts.length - 1].i)}
                    </p>
                    <div
                      className="relative h-2 rounded-full bg-[var(--hr-selected)]"
                      aria-hidden
                    >
                      {counts.slice(0, 1000).map(({ i }) => (
                        <span
                          key={i}
                          className="absolute h-2 rounded-full bg-[var(--hr-accent)]"
                          style={{
                            left: (i / total) * 100 + "%",
                            width: "max(2px, " + 100 / total + "%)",
                          }}
                        />
                      ))}
                    </div>
                    <div className="flex max-h-32 gap-1 overflow-auto">
                      {counts.slice(0, 200).map(({ i, n }) => (
                        <button
                          key={i}
                          title={title(i)}
                          aria-label={title(i) + " · " + n}
                          className="flex min-w-8 flex-col items-center justify-end rounded-lg hover:bg-[var(--hr-selected)] tabular-nums"
                          onClick={() => {
                            if (assistant) {
                              const h = evidence.find(
                                (h) => h.section_index === i,
                              );
                              if (h) go(h);
                              else setFocusSection(i);
                            } else {
                              setFirst(String(i + 1));
                              setLast(String(i + 1));
                            }
                          }}
                        >
                          {n}
                          <span
                            className="w-4 rounded-sm bg-[var(--hr-accent)]"
                            style={{ height: 4 + (28 * n) / peak + "px" }}
                          />
                          {i + 1}
                        </button>
                      ))}
                    </div>
                    {sum > evidence.length && (
                      <p className={quiet}>
                        {tr(
                          "Menampilkan {0} cuplikan. Persempit rentang untuk melihat lainnya.",
                          evidence.length,
                        )}
                      </p>
                    )}
                  </>
                )}
                {comparison.length === 2 && (
                  <div className="hr-card-inset space-y-2 p-2">
                    <strong>{tr("Bandingkan kutipan")}</strong>
                    {comparison.map((h, i) => (
                      <button key={i} className={row} onClick={() => go(h)}>
                        {title(h.section_index)} · {sources[h.source]} ·{" "}
                        {h.snippet}
                      </button>
                    ))}
                    <button
                      className="hr-btn-ghost"
                      onClick={() => setCompare([])}
                    >
                      {tr("Reset")}
                    </button>
                  </div>
                )}
                {evidence.map((h, i) => (
                  <div
                    key={i}
                    className="border-b border-[var(--hr-border)] pb-2"
                  >
                    <button className={row} onClick={() => go(h)}>
                      <span className={quiet}>
                        {title(h.section_index)} · {sources[h.source]}
                      </span>
                      <br />
                      {h.snippet}
                    </button>
                    {assistant && (
                      <label className="flex items-center gap-1 px-2">
                        <input
                          type="checkbox"
                          aria-label={
                            tr("Bandingkan kutipan") +
                            " " +
                            (i + 1) +
                            " · " +
                            title(h.section_index)
                          }
                          disabled={
                            comparison.length >= 2 && !comparison.includes(h)
                          }
                          checked={comparison.includes(h)}
                          onChange={(e) =>
                            setCompare(
                              e.target.checked
                                ? [...comparison, h]
                                : comparison.filter((x) => x !== h),
                            )
                          }
                        />
                        {tr("Bandingkan")}
                      </label>
                    )}
                  </div>
                ))}
              </>
            )}
          </>
        )}

        {view === "search" ? (
          <>
            {!query && !!reader?.searches.length && (
              <details>
                <summary className="cursor-pointer">
                  {tr("Riwayat pencarian")} · {reader.searches.length}
                </summary>
                {reader.searches.map((q) => (
                  <button className={row} key={q} onClick={() => p.onChange(q)}>
                    {q}
                  </button>
                ))}
                <button
                  className="hr-btn-ghost"
                  onClick={() => saveHistory("")}
                >
                  {tr("Hapus riwayat")}
                </button>
              </details>
            )}
            {isTauriRuntime() && <IndexControl bookId={bookId} total={total} />}
          </>
        ) : (
          <>
            {view === "memory" && (
              <div className="hr-card-inset p-3">
                <strong>{tr("Sebelumnya Anda membaca")}</strong>
                <p>
                  {title(chapter)}{" "}
                  {p.page !== null && " · " + tr("Halaman {0}", p.page)}
                </p>
                {p.progress && (
                  <p className={quiet}>
                    {new Date(p.progress.updated_at).toLocaleDateString(
                      appLocale,
                    )}
                  </p>
                )}
                {eta > 0 && (
                  <p className={quiet}>
                    {tr("Sekitar {0} menit lagi di bagian ini", eta)}
                  </p>
                )}
                {recap?.previous && (
                  <button
                    className={row}
                    onClick={() => recap.previous && cite(recap.previous)}
                  >
                    “{recap.previous.text}”
                  </button>
                )}
              </div>
            )}
            {review && recap && (
              <>
                <h4 className="font-semibold">
                  {tr("Inti bacaan")} · {title(review.section)} ·{" "}
                  {sources[review.source]}
                </h4>
                <div className="flex flex-wrap gap-1">
                  {recap.terms.slice(0, assistant ? 6 : 3).map((t) => (
                    <button
                      key={t}
                      className={chip}
                      onClick={() => explore(t, assistant)}
                    >
                      {t}
                    </button>
                  ))}
                </div>
                {!recap.previous && (
                  <p className={quiet}>
                    {tr("Belum ada bukti di bagian ini.")}
                  </p>
                )}
                {recap.sentences
                  .filter((s) => assistant || s.text !== recap.previous?.text)
                  .map((s, i) => (
                    <button className={row} key={i} onClick={() => cite(s)}>
                      {s.text}
                    </button>
                  ))}
                {assistant && practice && (
                  <div className="hr-card-inset p-3">
                    <details key={practice.term}>
                      <summary className="cursor-pointer">
                        {tr(
                          "Latihan ingatan. Apa yang dibahas tentang “{0}”?",
                          practice.term,
                        )}
                      </summary>
                      {practice.answers.map((s, i) => (
                        <button className={row} onClick={() => cite(s)} key={i}>
                          {s.text}
                        </button>
                      ))}
                    </details>
                    {exercises.length > 1 && (
                      <button
                        className="hr-btn-ghost mt-2"
                        onClick={() =>
                          setExercise((exercise + 1) % exercises.length)
                        }
                      >
                        {tr("Soal berikutnya")} · {exercise + 1}/
                        {exercises.length}
                      </button>
                    )}
                  </div>
                )}
              </>
            )}
            {view === "memory" && (
              <>
                {earlier.length > 0 && (
                  <>
                    <h4>{tr("Sorotan sebelumnya")}</h4>
                    {earlier
                      .filter((n) => n.quote_text.trim())
                      .slice(0, 2)
                      .map((n) => (
                        <button
                          key={n.id}
                          className={row}
                          onClick={() => p.onNote(n)}
                        >
                          {n.quote_text.slice(0, 280)}
                        </button>
                      ))}
                  </>
                )}
                {note && (
                  <button className={row} onClick={() => p.onNote(note)}>
                    {tr("Catatan terakhir")} · {note.note_content.slice(0, 280)}
                  </button>
                )}
                {!!words?.length && (
                  <>
                    <h4>{tr("Pernah dicari di kamus")}</h4>
                    <div className="flex flex-wrap gap-1">
                      {words.map((w) => (
                        <button
                          className={chip}
                          key={w}
                          onClick={() => explore(w)}
                        >
                          {w}
                        </button>
                      ))}
                    </div>
                  </>
                )}
                {!!points.length && (
                  <>
                    <h4>{tr("Jejak baca")}</h4>
                    {points.map((point, i) => (
                      <button
                        className={row}
                        key={i}
                        onClick={() => p.onPoint(point)}
                      >
                        {title(point.chapter_index)} ·{" "}
                        {tr("Halaman {0}", point.page)}
                      </button>
                    ))}
                  </>
                )}
              </>
            )}
          </>
        )}
        {stateError && (
          <div role="alert">
            {tr("Riwayat atau tinjauan belum tersedia.")}{" "}
            <button
              className="hr-btn-ghost"
              onClick={() => setReload((v) => v + 1)}
            >
              {tr("Coba lagi")}
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
