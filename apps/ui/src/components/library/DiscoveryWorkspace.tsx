import { useEffect, useMemo, useState, useRef } from "react";
import { Timer, X, ListFilter } from "lucide-react";
import { tr, countLabel } from "../../lib/i18n";
import {
  type ShelfFilters,
  type LibraryMatches,
  type Book,
  type ReadingPick,
  type Intent,
  chooseReading,
  discoverLibrary,
} from "../../lib/tauri";
import {
  useDiscovery,
  updateDiscovery,
  closeDiscovery,
  toCatalog,
  report,
  edit,
} from "../../store/useDiscovery";
import { useYomiriStore } from "../../store/useYomiriStore";
import { BookCollection } from "./BookCollection";
import { JourneyCover } from "./JourneyCover";

export function LibraryTools() {
  const hidden = useDiscovery((s) => s.options.hidden);
  const shelf = useYomiriStore((s) => s.activeShelfId);
  return (
    <div className="hr-discovery flex flex-wrap gap-2">
      {!hidden && (
        <button
          className="hr-pill-btn"
          onClick={() => updateDiscovery({ page: "pick" })}
        >
          <Timer size={15} />
          {tr("Pilih bacaan")}
        </button>
      )}
      <button
        className="hr-pill-btn"
        onClick={() =>
          updateDiscovery({ page: "shelves", filters: { shelf: shelf ?? "" } })
        }
      >
        <ListFilter size={15} />
        {tr("Rak Pintar")}
      </button>
    </div>
  );
}
function SeriesEditor({ book }: { book: Book }) {
  const data = useDiscovery((s) =>
    s.options.series.find((row) => row[0] === book.id),
  );
  const [name, setName] = useState(data?.[1] ?? "");
  const [volume, setVolume] = useState(String(data?.[2] ?? 1));
  return (
    <details className="text-xs">
      <summary className="cursor-pointer py-3">
        {data ? data[1] + " · " + data[2] : tr("Atur seri")}
      </summary>
      <form
        className="flex flex-wrap items-center gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          void edit({
            kind: "series",
            book: book.id,
            name: name.trim(),
            volume: Number(volume),
          });
        }}
      >
        <input
          className="hr-input min-w-0 flex-1"
          maxLength={120}
          placeholder={tr("Nama seri")}
          aria-label={tr("Nama seri")}
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <input
          className="hr-input w-20"
          type="number"
          min={1}
          max={99999}
          required
          aria-label={tr("Jilid")}
          value={volume}
          onChange={(e) => setVolume(e.target.value)}
        />
        <button className="hr-btn-ghost">{tr("Simpan")}</button>
        {data && (
          <button
            className="hr-btn-ghost"
            type="button"
            onClick={() => {
              setName("");
              void edit({ kind: "series", book: book.id, name: "", volume: 1 });
            }}
          >
            {tr("Lepas dari seri")}
          </button>
        )}
      </form>
    </details>
  );
}
function TitleRow({
  book,
  children,
  onOpen,
}: {
  book: Book;
  children?: React.ReactNode;
  onOpen: () => void;
}) {
  return (
    <div className="flex items-start gap-3 py-3">
      <div className="w-14 shrink-0">
        <JourneyCover book={book} />
      </div>
      <div className="min-w-0 flex-1">
        <button
          className="block w-full text-left"
          onClick={onOpen}
          data-result={book.id}
        >
          <strong>{book.title}</strong>
          <span className="mt-1 block text-xs text-[var(--hr-text-muted)]">
            {[book.author, book.format.toUpperCase(), book.language]
              .filter(Boolean)
              .join(" · ")}
          </span>
        </button>
        {children}
      </div>
    </div>
  );
}
function Picks() {
  const [intent, setIntent] = useState<Intent>("resume");
  const [minutes, setMinutes] = useState(15);
  const [list, setList] = useState<ReadingPick[]>();
  const books = useYomiriStore((s) => s.books);
  const skip = useDiscovery((s) => s.skip);
  const excluded = useDiscovery((s) => s.options.excluded);
  useEffect(() => {
    let live = true;
    setList(undefined);
    void chooseReading(intent, minutes, skip)
      .then((x) => {
        if (live) setList(x);
      })
      .catch(report);
    return () => {
      live = false;
    };
  }, [intent, minutes, books, skip, excluded]);
  const picks = (list ?? []).flatMap((p) => {
    const book = books.find((b) => b.id === p.book);
    return book ? [{ book, p }] : [];
  });
  const reasons = {
    resume: tr("Sedang dibaca"),
    new: tr("Belum dibaca"),
    near: tr("Hampir selesai"),
    next: tr("Jilid berikutnya"),
    subject: tr("Topik yang pernah dibaca"),
    fits: tr("Sesuai waktu Anda"),
  };
  return (
    <>
      <div className="flex flex-wrap gap-2">
        {[5, 15, 30, 0].map((t) => (
          <button
            key={t}
            className="hr-pill-btn"
            data-active={minutes === t}
            aria-pressed={minutes === t}
            onClick={() => setMinutes(t)}
          >
            {t ? tr("{0} menit", t) : tr("Bebas")}
          </button>
        ))}
      </div>
      <div className="my-3 flex flex-wrap gap-2">
        {(["resume", "finish", "new"] as const).map((v, i) => (
          <button
            key={v}
            className="hr-pill-btn"
            data-active={intent === v}
            aria-pressed={intent === v}
            onClick={() => setIntent(v)}
          >
            {[tr("Lanjutkan"), reasons.near, tr("Coba yang lain")][i]}
          </button>
        ))}
      </div>
      <BookCollection books={picks.map((item) => item.book)}>
        {(book, index) => {
          const { p } = picks[index];
          async function open(focus = false) {
            await useYomiriStore.getState().openBookInTab(p.book);
            if (focus)
              useYomiriStore.setState((s) => ({
                openTabs: s.openTabs.map((t) =>
                  t.bookId === p.book && !t.focus
                    ? { ...t, focusMinutes: minutes }
                    : t,
                ),
              }));
          }
          const range = p.minutes && Array.from(new Set(p.minutes)).join("–");
          return (
            <TitleRow key={p.book} book={book} onOpen={() => void open()}>
              <p className="my-2">
                {reasons[p.reason]}
                {range && " · " + tr("Sekitar {0} menit lagi", range)}
              </p>
              <div className="flex flex-wrap gap-1">
                <button
                  className="hr-btn-primary-sm"
                  onClick={() => void open(true)}
                >
                  {minutes
                    ? tr("Baca selama {0} menit", minutes)
                    : tr("Sesi fokus")}
                </button>
                <button
                  className="hr-btn-ghost"
                  onClick={() => updateDiscovery({ skip: [...skip, p.book] })}
                >
                  {tr("Lewati dulu")}
                </button>
                <button
                  className="hr-btn-ghost"
                  onClick={() => void edit({ kind: "exclude", book: p.book })}
                >
                  {tr("Jangan sarankan lagi")}
                </button>
              </div>
            </TitleRow>
          );
        }}
      </BookCollection>
      {!list ? (
        <p role="status">{tr("Memuat…")}</p>
      ) : (
        !list.length && <p>{tr("Belum ada pilihan lain di perangkat ini.")}</p>
      )}
      <div className="flex flex-wrap gap-2 py-4">
        {!!skip.length && (
          <button
            className="hr-pill-btn"
            onClick={() => updateDiscovery({ skip: [] })}
          >
            {tr("Tampilkan yang dilewati")}
          </button>
        )}
        <button
          className="hr-btn-ghost"
          onClick={() =>
            void edit({ kind: "hide", hidden: true }).then((ok) => {
              if (ok) closeDiscovery();
            })
          }
        >
          {tr("Sembunyikan pilihan bacaan")}
        </button>
      </div>
    </>
  );
}
export function DiscoveryWorkspace() {
  const page = useDiscovery((s) => s.page);
  const query = useYomiriStore((s) => s.searchQuery);
  const picking = page === "pick" && !query;
  useEffect(() => {
    const back = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !document.querySelector("dialog[open]")) {
        e.stopPropagation();
        closeDiscovery();
      }
    };
    window.addEventListener("keydown", back);
    return () => window.removeEventListener("keydown", back);
  }, []);
  return (
    <div className="hr-discovery flex min-h-0 flex-1 flex-col px-4 sm:px-7">
      <header className="flex items-center justify-between py-2">
        <h2 className="text-base font-semibold">
          {picking
            ? tr("Pilih bacaan")
            : query
              ? tr("Hasil di perangkat")
              : tr("Rak Pintar")}
        </h2>
        <button
          aria-label={tr("Tutup")}
          className="hr-icon-btn"
          onClick={closeDiscovery}
        >
          <X size={18} />
        </button>
      </header>
      {picking ? (
        <div className="overflow-auto pb-8">
          <Picks />
        </div>
      ) : (
        <LocalResults query={query} />
      )}
    </div>
  );
}
function LocalResults({ query }: { query: string }) {
  const books = useYomiriStore((s) => s.books);
  const shelves = useYomiriStore((s) => s.shelves);
  const shelf = useYomiriStore((s) => s.activeShelfId);
  const progress = useYomiriStore((s) => s.progressByBookId);
  const nav = useYomiriStore((s) => s.activeNav);
  const page = useDiscovery((s) => s.page);
  const options = useDiscovery((s) => s.options);
  const f = useDiscovery((s) => s.filters);
  const pages = useDiscovery((s) => s.pages);
  const limit = useDiscovery((s) => s.limit);
  const [name, setName] = useState("");
  const [results, setResults] = useState<LibraryMatches>();
  const [error, setError] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLDialogElement>(null);
  const showFilters = () => {
    if (!panel.current?.open) panel.current?.showModal();
  };
  useEffect(() => {
    if (page === "shelves") showFilters();
    const back = (e: Event) => {
      if (!panel.current?.open) return;
      e.stopImmediatePropagation();
      window.history.pushState({ yomiriBack: true }, "");
      panel.current.close();
    };
    window.addEventListener("popstate", back, true);
    return () => window.removeEventListener("popstate", back, true);
  }, [page]);
  const index = useMemo(() => new Map(books.map((b) => [b.id, b])), [books]);
  const filters = useMemo(
    () => ({
      shelf: shelf ?? "",
      favorite: nav === "favorites",
      ...f,
      query: query.trim(),
    }),
    [f, shelf, nav, query],
  );
  function apply(next: ShelfFilters) {
    updateDiscovery({
      page: "results",
      filters: next,
      limit: 18,
      returnTo: undefined,
    });
    if (next.query !== undefined)
      useYomiriStore.setState({ searchQuery: next.query });
  }
  function change(p: ShelfFilters) {
    updateDiscovery({
      filters: { ...filters, ...p, query },
      limit: 18,
      returnTo: undefined,
    });
  }
  useEffect(() => {
    let live = true;
    setError(false);
    setResults(undefined);
    const timer = setTimeout(() => {
      void discoverLibrary(filters, pages, limit)
        .then((data) => {
          if (live) setResults(data);
        })
        .catch(() => {
          if (live) setError(true);
        });
    }, 80);
    return () => {
      clearTimeout(timer);
      live = false;
    };
  }, [filters, pages, limit, books, progress, options.series]);
  useEffect(() => {
    const saved = useDiscovery.getState().returnTo;
    if (!results || !saved || !root.current) return;
    root.current.scrollTop = saved.top;
    Array.from(root.current.querySelectorAll<HTMLElement>("[data-result]"))
      .find((el) => el.dataset.result === saved.key)
      ?.focus({ preventScroll: true });
    updateDiscovery({ returnTo: undefined });
  }, [results]);
  function remember(key: string) {
    updateDiscovery({ returnTo: { key, top: root.current?.scrollTop ?? 0 } });
  }
  const more =
    results &&
    (results.total > limit ||
      [
        results.authors.length,
        results.series.length,
        results.notes.length,
        results.words.length,
        results.pages.length,
      ].some((n) => n >= limit));
  const sequence = options.series
    .filter((r) => r[1] === f.series)
    .map((r) => r[2]);
  const next = sequence.find((n, i) => n > (sequence[i - 1] ?? 0) + 1);
  const gap = next ? (sequence[sequence.indexOf(next) - 1] ?? 0) + 1 : null;
  return (
    <div className="min-h-0 flex-1 overflow-auto pb-10" ref={root}>
      {options.rules.length > 0 && (
        <div className="mb-3 flex flex-wrap gap-2">
          {options.rules.map(([label, rule]) => (
            <div className="flex" key={label}>
              <button
                className="hr-pill-btn"
                onClick={() => {
                  setName(label);
                  apply(rule);
                }}
              >
                {label}
              </button>
              <button
                className="hr-icon-btn"
                aria-label={tr("Hapus aturan {0}", label)}
                onClick={() =>
                  void edit({ kind: "rule", name: label, filters: null })
                }
              >
                <X size={14} />
              </button>
            </div>
          ))}
        </div>
      )}
      <button
        className="hr-pill-btn mb-3"
        aria-haspopup="dialog"
        onClick={showFilters}
      >
        {tr("Filter dan simpan rak")}
      </button>
      <dialog
        ref={panel}
        className="hr-editions hr-discovery"
        aria-label={tr("Filter dan simpan rak")}
        onClose={() => {
          if (page === "shelves") updateDiscovery({ page: "results" });
        }}
      >
        <header className="flex items-center justify-between">
          <h3 className="font-semibold">{tr("Filter dan simpan rak")}</h3>
          <button
            className="hr-icon-btn"
            aria-label={tr("Tutup")}
            onClick={() => panel.current?.close()}
          >
            <X size={18} />
          </button>
        </header>
        <div className="my-3 grid gap-2 sm:grid-cols-2">
          {(
            [
              "language",
              "format",
              "author",
              "series",
              "shelf",
              "status",
            ] as const
          ).map((key, i) => {
            const label = [
              tr("Bahasa"),
              tr("Format"),
              tr("Penulis"),
              tr("Seri"),
              tr("Rak"),
              tr("Status"),
            ][i];
            const values =
              key === "shelf"
                ? shelves.map((s) => [s.id, s.name])
                : key === "status"
                  ? [
                      ["unread", tr("Belum dibaca")],
                      ["reading", tr("Sedang dibaca")],
                      ["finished", tr("Selesai")],
                    ]
                  : Array.from(
                      new Set(
                        key === "series"
                          ? options.series.map((r) => r[1])
                          : books.map((b) => b[key] ?? ""),
                      ),
                    )
                      .filter(Boolean)
                      .sort()
                      .map((v) => [v, v]);
            return (
              <select
                key={key}
                className="hr-input min-w-0"
                aria-label={label}
                value={filters[key] ?? ""}
                onChange={(e) => change({ [key]: e.target.value })}
              >
                <option value="">{label}</option>
                {values.map(([id, text]) => (
                  <option key={id} value={id}>
                    {text}
                  </option>
                ))}
              </select>
            );
          })}
          {(["available", "stalled", "favorite"] as const).map((key, i) => (
            <label key={key}>
              <input
                type="checkbox"
                checked={!!filters[key]}
                onChange={(e) => change({ [key]: e.target.checked })}
              />{" "}
              {
                [
                  tr("Tersedia di perangkat"),
                  tr("Terhenti 30 hari"),
                  tr("Favorit"),
                ][i]
              }
            </label>
          ))}
          <select
            className="hr-input"
            aria-label={tr("Syarat rak")}
            value={filters.any ? "any" : "all"}
            onChange={(e) => change({ any: e.target.value === "any" })}
          >
            <option value="all">{tr("Semua syarat")}</option>
            <option value="any">{tr("Salah satu")}</option>
          </select>
        </div>
        <form
          className="flex flex-wrap gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (name.trim())
              void edit({ kind: "rule", name, filters }).then((ok) => {
                if (ok) panel.current?.close();
              });
          }}
        >
          <input
            className="hr-input min-w-0 flex-1"
            maxLength={80}
            aria-label={tr("Nama rak")}
            placeholder={tr("Nama rak")}
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
          <button
            className="hr-btn-primary-sm"
            disabled={!name.trim() || !results}
          >
            {tr("Simpan")} · {results?.total ?? "…"}
          </button>
          <button
            type="button"
            className="hr-btn-ghost"
            onClick={() => {
              apply({ query: "", shelf: "", favorite: false });
              setName("");
            }}
          >
            {tr("Atur ulang")}
          </button>
        </form>
        <button
          className="hr-pill-btn mt-3"
          onClick={() => panel.current?.close()}
        >
          {tr("Tampilkan")} ·{" "}
          {results ? countLabel("buku", results.total) : "…"}
        </button>
      </dialog>
      {query.trim() && (
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          <label>
            <input
              type="checkbox"
              checked={pages}
              onChange={(e) => updateDiscovery({ pages: e.target.checked })}
            />{" "}
            {tr("Sertakan halaman yang sudah dikenali")}
          </label>
          <button className="hr-pill-btn" onClick={() => toCatalog(query)}>
            {tr("Cari di katalog")}
          </button>
        </div>
      )}
      {f.series && (
        <button
          className="hr-pill-btn"
          onClick={() =>
            toCatalog(f.series + " " + (gap ?? (sequence.at(-1) ?? 0) + 1))
          }
        >
          {gap
            ? tr("Cari jilid {0} yang belum ada", gap)
            : tr("Cari jilid berikutnya")}
        </button>
      )}
      {error ? (
        <p role="alert">{tr("Pencarian gagal. Coba kata lain.")}</p>
      ) : !results ? (
        <p role="status">{tr("Mencari…")}</p>
      ) : (
        <>
          <h3 aria-live="polite" className="my-3 font-semibold">
            {[f.author, f.series, countLabel("buku", results.total)]
              .filter(Boolean)
              .join(" · ")}
          </h3>
          {(["authors", "series"] as const).map(
            (k) =>
              !!results[k].length && (
                <div
                  key={k}
                  className="mb-2 flex items-center gap-2 overflow-x-auto whitespace-nowrap"
                >
                  <span>{k === "authors" ? tr("Penulis") : tr("Seri")}</span>
                  {results[k].map((label) => (
                    <button
                      key={label}
                      className="hr-pill-btn shrink-0"
                      onClick={() =>
                        apply({
                          query: "",
                          [k === "authors" ? "author" : "series"]: label,
                        })
                      }
                    >
                      {label}
                    </button>
                  ))}
                </div>
              ),
          )}
          {(["notes", "words", "pages"] as const).map(
            (k, i) =>
              !!results[k].length && (
                <section key={k}>
                  <h3 className="mt-4 font-semibold">
                    {
                      [
                        tr("Kutipan dan catatan"),
                        tr("Kosakata"),
                        tr("Halaman yang dikenali"),
                      ][i]
                    }
                  </h3>
                  {results[k].map((h, j) => (
                    <button
                      key={j}
                      data-result={k + j}
                      className="block w-full rounded-xl p-2 text-left hover:bg-[var(--hr-hover)]"
                      onClick={() => {
                        remember(k + j);
                        const s = useYomiriStore.getState();
                        void (k === "words"
                          ? s.openBookInTab(h.book)
                          : s.openBookAtLocation(h.book, {
                              chapterIndex: h.chapter,
                              noteId: h.note ?? undefined,
                              page: h.page ?? undefined,
                            }));
                      }}
                    >
                      <span className="line-clamp-2">{h.label}</span>
                      <span className="text-xs text-[var(--hr-text-muted)]">
                        {index.get(h.book)?.title}
                        {h.page !== null &&
                          " · " + tr("Halaman {0}", h.page + 1)}
                      </span>
                    </button>
                  ))}
                </section>
              ),
          )}
          <BookCollection
            className="mt-3 grid gap-x-6 sm:grid-cols-2"
            source={filters.any ? undefined : filters.shelf || undefined}
            books={results.books.flatMap((id) => index.get(id) ?? [])}
          >
            {(book) => (
              <TitleRow
                book={book}
                onOpen={() => {
                  remember(book.id);
                  void useYomiriStore.getState().openBookInTab(book.id);
                }}
              >
                <SeriesEditor book={book} />
              </TitleRow>
            )}
          </BookCollection>
          {more && limit < 10000 && (
            <button
              className="hr-pill-btn"
              onClick={() =>
                updateDiscovery({ limit: Math.min(10000, limit + 30) })
              }
            >
              {tr("Muat lagi")}
            </button>
          )}
        </>
      )}
    </div>
  );
}
