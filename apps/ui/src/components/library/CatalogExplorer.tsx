import { useState, useRef, useEffect } from "react";
import { tr, appLocale } from "../../lib/i18n";
import {
  type OpdsEntry,
  type OpdsCatalogView,
  curatedCatalog,
  browseOpdsFeed,
  searchOpdsCatalog,
  openWebSearch,
  saveCatalogReference,
} from "../../lib/tauri";
import { useYomiriStore } from "../../store/useYomiriStore";
import {
  useDiscovery,
  updateDiscovery,
  refreshOptions,
  report,
  edit,
} from "../../store/useDiscovery";
import {
  useTransfers,
  enqueue,
  cancel,
  rememberTitle,
} from "../../store/useTransfers";
import { EmptyCover } from "./EmptyCover";
import { CoverPreview } from "./CoverPreview";
import { X } from "lucide-react";

type Edition = { entry: OpdsEntry; source: string };
type Source = {
  cat: OpdsCatalogView;
  term: string;
  items: OpdsEntry[];
  pageOnly?: boolean;
  next?: string | null;
  loading?: boolean;
  failed?: boolean;
  retry?: string;
};
const mb = (n: number) =>
  (n / 1048576).toLocaleString(appLocale, { maximumFractionDigits: 1 }) + " MB";
function contains(entry: OpdsEntry, term: string) {
  const text = [entry.title, entry.id, ...entry.authors]
    .join(" ")
    .toLowerCase();
  return term
    .toLowerCase()
    .split(/\s+/)
    .every((v) => text.includes(v));
}
export function Transfers() {
  const jobs = useTransfers((s) => s.jobs);
  if (!jobs.length) return null;
  return (
    <section
      aria-live="polite"
      className="hr-discovery max-h-40 shrink-0 overflow-auto border-b border-[var(--hr-border)] pb-2"
    >
      {jobs.map((job) => (
        <div key={job.link.token} className="flex flex-wrap items-center gap-2">
          <div className="min-w-0 flex-1">
            <div className="truncate">{job.entry.title}</div>
            {job.status === "running" && job.progress ? (
              <>
                <progress
                  className="max-w-full"
                  max={job.progress[1] || 1}
                  value={job.progress[1] ? job.progress[0] : undefined}
                />{" "}
                {mb(job.progress[0])}
                {job.progress[1] && " / " + mb(job.progress[1])}
              </>
            ) : (
              (job.error ??
              {
                waiting: tr("Menunggu"),
                running: tr("Mengunduh…"),
                cancelled: tr("Dibatalkan"),
                done: tr("Siap luring"),
                failed: tr("Gagal"),
              }[job.status])
            )}
          </div>
          {job.book && (
            <button
              className="hr-pill-btn"
              onClick={() =>
                void useYomiriStore.getState().openBookInTab(job.book!)
              }
            >
              {tr("Buka")}
            </button>
          )}
          {["failed", "cancelled"].includes(job.status) && (
            <button
              className="hr-pill-btn"
              onClick={() => void enqueue(job.entry, job.link)}
            >
              {tr("Coba lagi")}
            </button>
          )}
          {["running", "waiting"].includes(job.status) ? (
            <button className="hr-btn-ghost" onClick={() => void cancel(job)}>
              {tr("Batalkan")}
            </button>
          ) : (
            <button
              className="hr-icon-btn"
              aria-label={tr("Tutup")}
              onClick={() =>
                useTransfers.setState((s) => ({
                  jobs: s.jobs.filter((j) => j !== job),
                }))
              }
            >
              <X size={15} />
            </button>
          )}
        </div>
      ))}
    </section>
  );
}

function Offer({ entry: e, source }: Edition) {
  const books = useYomiriStore((s) => s.books);
  const info = e.discovery;
  const options = useDiscovery((s) => s.options);
  const current = options.saved.find((r) => r.key === info.key);
  const jobs = useTransfers((s) => s.jobs);
  const job = jobs.find((j) => j.entry.discovery.key === info.key);
  const local = new Set(
    info.local.filter(
      (book) =>
        !options.distinct.some(([id, key]) => book === id && key === info.key),
    ),
  );
  if (job?.book) local.add(job.book);
  const access = e.acquisitions;
  return (
    <section className="my-3 border-t border-[var(--hr-border-subtle)] pt-3">
      <h3 className="font-semibold">{e.title}</h3>
      <p>
        {[
          ...e.authors,
          info.translator && tr("Penerjemah {0}", info.translator),
          info.rights,
          e.language,
          e.published?.slice(0, 10),
          e.publisher !== source && e.publisher,
          source,
        ]
          .filter(Boolean)
          .join(" · ")}
      </p>
      {info.page?.startsWith(
        "https://penerbit.brin.go.id/press/catalog/book/",
      ) && <p className="text-xs">CC BY-NC-SA 4.0 · 2026-12-28</p>}
      {e.summary && (
        <p className="my-2 line-clamp-4 text-[var(--hr-text-muted)]">
          {e.summary}
        </p>
      )}
      {[...local, ...info.possible.filter((id) => !local.has(id))].map((id) => {
        const book = books.find((b) => b.id === id);
        if (
          !book ||
          options.distinct.some(([a, b]) => a === id && b === info.key)
        )
          return null;
        return (
          <div key={id} className="my-2">
            <p>
              {local.has(id) ? tr("Di pustaka") : tr("Mungkin edisi serupa")} ·{" "}
              {book.title} · {book.author}
            </p>
            <button
              className="hr-pill-btn"
              onClick={() => void useYomiriStore.getState().openBookInTab(id)}
            >
              {tr("Lanjutkan {0}", book.format.toUpperCase())}
            </button>
            <button
              className="hr-btn-ghost"
              onClick={() =>
                void edit({ kind: "distinct", book: id, other: info.key })
              }
            >
              {tr("Bukan buku yang sama")}
            </button>
          </div>
        );
      })}
      {!access.some((a) => a.token) && (
        <p className="my-2 text-[var(--hr-text-muted)]">
          {tr("Unduhan penuh belum terverifikasi.")}
        </p>
      )}
      <div className="my-2 flex flex-wrap items-center gap-2">
        {access.map((a, i) => {
          const format = a.format_ext?.toUpperCase() || "";
          if (!a.token)
            return (
              <span key={i}>
                {format} ·{" "}
                {a.access === "borrow"
                  ? tr("Pinjam di sumber")
                  : a.access === "sample"
                    ? tr("Cuplikan")
                    : tr("Periksa akses di sumber")}
              </span>
            );
          const owned = books.some(
            (b) =>
              local.has(b.id) &&
              b.format.toUpperCase() === format &&
              !options.distinct.some(
                ([id, k]) => id === b.id && k === info.key,
              ),
          );
          if (owned) return null;
          return (
            <button
              key={i}
              className="hr-btn-primary-sm"
              disabled={job?.status === "running" || job?.status === "waiting"}
              onClick={() => void enqueue(e, a)}
            >
              {a.access === "page"
                ? tr("Ekspor halaman EPUB")
                : local.size
                  ? tr("Simpan {0} juga", format)
                  : tr("Unduh {0}", format)}
              {a.bytes ? " · " + mb(a.bytes) : ""}
            </button>
          );
        })}
        {info.page && (
          <button
            className="hr-pill-btn"
            onClick={() => void openWebSearch(info.page!).catch(report)}
          >
            {tr("Buka sumber")}
          </button>
        )}
        <button
          className="hr-pill-btn"
          aria-pressed={!!current?.wanted}
          data-active={!!current?.wanted}
          onClick={() => void rememberTitle(e, !current?.wanted).catch(report)}
        >
          {current?.wanted ? "✓ " : ""}
          {tr("Ingin dibaca")}
        </button>
      </div>
      {access.some((a) => a.format_ext === "epub" && a.token) && (
        <p className="text-xs">
          {tr(
            "Ukuran teks EPUB bisa disesuaikan. Progres setiap berkas terpisah.",
          )}
        </p>
      )}
    </section>
  );
}
export function Compare({ items }: { items: Edition[] }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (!open) return;
    const back = (e: Event) => {
      e.stopImmediatePropagation();
      window.history.pushState({ yomiriBack: true }, "");
      dialog.current?.close();
    };
    if (!window.history.state?.yomiriBack)
      window.history.pushState({ yomiriBack: true }, "");
    window.addEventListener("popstate", back, true);
    return () => window.removeEventListener("popstate", back, true);
  }, [open]);
  return (
    <>
      <button
        className="hr-pill-btn"
        aria-label={tr("Bandingkan edisi") + " · " + items[0].entry.title}
        aria-haspopup="dialog"
        onClick={() => {
          setOpen(true);
          dialog.current?.showModal();
          requestAnimationFrame(() =>
            dialog.current?.querySelector("button")?.focus(),
          );
        }}
      >
        {tr("Bandingkan edisi")}
        {items.length > 1 ? " · " + items.length : ""}
      </button>
      <dialog
        ref={dialog}
        className="hr-discovery hr-editions"
        onClose={() => setOpen(false)}
        aria-label={tr("Bandingkan edisi")}
      >
        {open && (
          <>
            <header className="flex items-center justify-between">
              <h2 className="font-semibold">{tr("Bandingkan edisi")}</h2>
              <button
                className="hr-icon-btn"
                aria-label={tr("Tutup")}
                onClick={() => dialog.current?.close()}
              >
                <X size={18} />
              </button>
            </header>
            {items.map((item) => (
              <Offer key={item.entry.discovery.key} {...item} />
            ))}
          </>
        )}
      </dialog>
    </>
  );
}

export function CatalogExplorer({
  catalogs,
  showSaved,
  openSource,
  showSources,
  explore,
}: {
  catalogs: OpdsCatalogView[];
  showSaved: boolean;
  openSource: (id: string, url: string) => void;
  showSources: () => void;
  explore: () => void;
}) {
  const [pack, setPack] = useState<OpdsEntry[]>([]);
  const saved = useDiscovery((s) => s.options.saved);
  const progress = useYomiriStore((s) => s.progressByBookId);
  const books = useYomiriStore((s) => s.books);
  const [query, setQuery] = useState(() => useDiscovery.getState().seed);
  const [chosen, setChosen] = useState<string[]>([]);
  const [groups, setGroups] = useState<Source[]>([]);
  const [language, setLanguage] = useState("");
  const [only, setOnly] = useState(false);
  const [limit, setLimit] = useState(24);
  const [skip, setSkip] = useState<string[]>([]);
  const run = useRef(0);
  useEffect(() => {
    updateDiscovery({ seed: "" });
    return () => {
      run.current++;
    };
  }, []);
  useEffect(() => {
    let live = true;
    void curatedCatalog()
      .then((f) => {
        if (live) setPack(f.entries);
      })
      .catch(report);
    return () => {
      live = false;
    };
  }, [books]);
  useEffect(() => {
    run.current++;
    setGroups([]);
  }, [showSaved]);
  const term = query.trim();
  function reset() {
    run.current++;
    setGroups([]);
    if (language !== "id" && language !== "en") setLanguage("");
    setLimit(24);
  }
  async function load(g: Source, id: number, url?: string) {
    const patch = (change: Partial<Source>) => {
      if (id === run.current)
        setGroups((all) =>
          all.map((a) => (a.cat.id === g.cat.id ? { ...a, ...change } : a)),
        );
    };
    patch({ loading: true, failed: false });
    try {
      const root = await browseOpdsFeed(g.cat.id, url ?? null);
      if (id !== run.current) return;
      const pageOnly = url ? g.pageOnly : !root.search_url;
      const feed =
        !url && root.search_url
          ? await searchOpdsCatalog(g.cat.id, root.search_url, g.term)
          : root;
      const items = pageOnly
        ? feed.entries.filter((e) => contains(e, g.term))
        : feed.entries;
      patch({
        items: [...g.items, ...items],
        pageOnly,
        next: feed.next_url,
        loading: false,
      });
    } catch {
      patch({ loading: false, failed: true, retry: url });
    }
  }
  function submit() {
    if (!term || !chosen.length) return;
    const id = ++run.current;
    const requests = catalogs
      .filter((c) => chosen.includes(c.id))
      .slice(0, 3)
      .map((cat) => ({ cat, term, items: [], loading: true }));
    setGroups(requests);
    setLimit(24);
    for (const g of requests) void load(g, id);
  }
  const local = pack.filter((e, i) =>
    contains(
      {
        ...e,
        authors: [
          ...e.authors,
          i < 3
            ? "kuliner makanan budaya Indonesia food history"
            : "laut karang ikan Indonesia ocean sea marine",
          "BRIN",
        ],
      },
      term,
    ),
  );
  const results = new Map<string, Edition[]>();
  for (const { entry, source } of [
    ...local.map((entry) => ({ entry, source: "Penerbit BRIN" })),
    ...groups.flatMap((g) =>
      g.items.map((entry) => ({ entry, source: g.cat.name })),
    ),
  ]) {
    if (
      entry.is_navigation ||
      (language && !entry.language?.toLowerCase().startsWith(language)) ||
      (only && !entry.acquisitions.some((a) => a.access === "download"))
    )
      continue;
    const key = entry.discovery.group;
    const list = results.get(key) ?? [];
    // Providers sometimes split the formats of an edition between pages.
    const existing = list.find(
      (v) => v.entry.discovery.key === entry.discovery.key,
    );
    if (!existing) list.push({ entry, source });
    else {
      const additions = entry.acquisitions.filter(
        (a) =>
          !existing.entry.acquisitions.some(
            (b) =>
              b.access === a.access &&
              b.format_ext === a.format_ext &&
              b.bytes === a.bytes,
          ),
      );
      if (additions.length)
        existing.entry = {
          ...existing.entry,
          acquisitions: [...existing.entry.acquisitions, ...additions],
        };
    }
    results.set(key, list);
  }
  const reasons = [
    tr("Mulai dari asal-usul tahu Sumedang."),
    tr("Ikuti hidangan dalam ritual masyarakat Osing."),
    tr("Telusuri upaya merawat warisan kuliner."),
    tr("Kenali karang yang hidup di Teluk Ambon."),
    tr("Lihat kehidupan ikan sejak fase awal."),
    tr("Hubungkan sains dengan pengelolaan perikanan."),
  ];
  return (
    <section className="hr-discovery space-y-3">
      <form
        className="flex flex-wrap gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (!showSaved) submit();
        }}
      >
        <input
          type="search"
          className="hr-input min-w-0 flex-1"
          maxLength={200}
          aria-label={tr("Cari judul")}
          placeholder={tr("Cari judul, penulis, atau topik")}
          value={query}
          onChange={(e) => {
            reset();
            setQuery(e.target.value);
          }}
        />
        {!showSaved && (
          <button
            className="hr-btn-primary-sm"
            disabled={!term || !chosen.length}
          >
            {tr("Cari")}
          </button>
        )}
      </form>
      {showSaved ? (
        <>
          {!saved.length && (
            <p>{tr("Simpan judul dari perbandingan edisi.")}</p>
          )}
          {saved
            .filter((s) =>
              (s.title + " " + s.author)
                .toLowerCase()
                .includes(term.toLowerCase()),
            )
            .map((s) => {
              const e = pack.find((b) => b.discovery.key === s.key);
              const cat = catalogs.find((c) => c.id === s.source);
              return (
                <div
                  key={s.key}
                  className="border-b border-[var(--hr-border-subtle)] py-3"
                >
                  <strong>{s.title}</strong>
                  <p>
                    {[
                      s.author,
                      s.language,
                      s.published,
                      s.formats.join(", "),
                      e ? "Penerbit BRIN" : cat?.name,
                      new Date(s.checked).toLocaleDateString(appLocale),
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </p>
                  {s.pending && (
                    <p>
                      {tr("Menunggu pemeriksaan ulang")} · {s.pending}
                    </p>
                  )}
                  <div className="mt-2 flex flex-wrap gap-2">
                    {e ? (
                      <Compare
                        items={[{ entry: e, source: "Penerbit BRIN" }]}
                      />
                    ) : (
                      <button
                        className="hr-pill-btn"
                        disabled={!cat}
                        onClick={() => {
                          reset();
                          setQuery(s.title.slice(0, 200));
                          setChosen([s.source]);
                          explore();
                        }}
                      >
                        {tr("Periksa di sumber")}
                      </button>
                    )}
                    <button
                      className="hr-btn-ghost"
                      onClick={() =>
                        void saveCatalogReference(s.key, null, false, null)
                          .then(refreshOptions)
                          .catch(report)
                      }
                    >
                      {tr("Hapus dari tersimpan")}
                    </button>
                  </div>
                </div>
              );
            })}
        </>
      ) : (
        <>
          <p className="text-xs text-[var(--hr-text-muted)]">
            {tr(
              "Pilihan lokal langsung disaring. Pilih hingga tiga sumber daring lalu tekan Cari.",
            )}
          </p>
          <div className="flex flex-wrap gap-2">
            {catalogs.map((c) => (
              <button
                className="hr-pill-btn"
                key={c.id}
                disabled={chosen.length >= 3 && !chosen.includes(c.id)}
                aria-pressed={chosen.includes(c.id)}
                data-active={chosen.includes(c.id)}
                onClick={() => {
                  reset();
                  setChosen(
                    chosen.includes(c.id)
                      ? chosen.filter((v) => v !== c.id)
                      : [...chosen, c.id],
                  );
                }}
              >
                {c.name}
              </button>
            ))}
            <button
              className="hr-btn-ghost"
              onClick={() => {
                updateDiscovery({ seed: query });
                showSources();
              }}
            >
              {tr("Pilih sumber")}
            </button>
          </div>
          <div className="flex flex-wrap items-center gap-3">
            <select
              className="hr-input"
              aria-label={tr("Bahasa")}
              value={language}
              onChange={(e) => setLanguage(e.target.value)}
            >
              <option value="">{tr("Semua bahasa")}</option>
              <option value="id">Bahasa Indonesia</option>
              <option value="en">English</option>
              {Array.from(
                new Set(
                  groups.flatMap((g) =>
                    g.items.map(
                      (e) =>
                        e.language?.trim().toLowerCase().split("-")[0] ?? "",
                    ),
                  ),
                ),
              )
                .filter((code) => code && code !== "id" && code !== "en")
                .sort()
                .map((code) => (
                  <option key={code} value={code}>
                    {code}
                  </option>
                ))}
            </select>
            <label>
              <input
                type="checkbox"
                checked={only}
                onChange={(e) => setOnly(e.target.checked)}
              />{" "}
              {tr("Bisa diunduh")}
            </label>
            {groups.some((g) => g.loading) && (
              <button className="hr-pill-btn" onClick={reset}>
                {tr("Batalkan")}
              </button>
            )}
          </div>
          {!term && !language && (
            <p className="pt-3 text-xs text-[var(--hr-text-muted)]">
              {tr("Jalur baca")} · Penerbit BRIN · CC BY-NC-SA 4.0 · v1 ·
              2026-12-28
            </p>
          )}
          {groups.map((g) => (
            <div key={g.cat.id} aria-live="polite">
              <strong>{g.cat.name}</strong> ·{" "}
              {g.loading
                ? tr("Mencari…")
                : g.failed
                  ? tr("Sumber tidak merespons")
                  : (g.pageOnly
                      ? tr("Halaman yang dimuat")
                      : tr("Pencarian sumber")) +
                    " · " +
                    (g.items.length || tr("Tidak ditemukan"))}
              {g.failed ? (
                <button
                  className="hr-pill-btn"
                  onClick={() => void load(g, run.current, g.retry)}
                >
                  {tr("Coba lagi")}
                </button>
              ) : (
                g.next &&
                !g.loading && (
                  <button
                    className="hr-pill-btn"
                    onClick={() => void load(g, run.current, g.next!)}
                  >
                    {tr("Halaman Berikutnya")}
                  </button>
                )
              )}
              {!only &&
                g.items
                  .filter((e) => e.is_navigation && e.navigation_href)
                  .slice(0, limit)
                  .map((e, i) => (
                    <button
                      key={i}
                      className="my-1 flex w-full items-center gap-2 text-left"
                      onClick={() => openSource(g.cat.id, e.navigation_href!)}
                    >
                      <div className="hr-cover h-14 w-10 shrink-0">
                        <CoverPreview
                          title={e.title}
                          url={e.thumbnail_url}
                          fallbackUrl={e.cover_url}
                        />
                      </div>
                      {e.title} ›
                    </button>
                  ))}
            </div>
          ))}
          {Array.from(results.entries())
            .slice(0, limit)
            .map(([key, items]) => {
              const e = items[0].entry;
              const i = pack.indexOf(e);
              const owned = e.discovery.local[0];
              return (
                <div key={key}>
                  {!term && (i === 0 || i === 3) && (
                    <h2 className="mb-3 mt-5 text-base font-semibold">
                      {i === 0
                        ? tr("Dari dapur ke sejarah Indonesia")
                        : tr("Menjelajahi laut Indonesia")}
                    </h2>
                  )}
                  <div className="flex gap-3 py-2">
                    <div className="w-16 shrink-0 sm:w-20">
                      {e.thumbnail_url || e.cover_url ? (
                        <div className="hr-cover aspect-[2/3]">
                          <CoverPreview
                            title={e.title}
                            url={e.thumbnail_url}
                            fallbackUrl={e.cover_url}
                          />
                        </div>
                      ) : (
                        <EmptyCover
                          title={e.title}
                          author={e.authors.join(", ")}
                          format={e.acquisitions[0]?.format_ext ?? ""}
                          compact
                        />
                      )}
                    </div>
                    <div className="min-w-0 flex-1">
                      <strong>{e.title}</strong>
                      <p className="my-1 text-xs text-[var(--hr-text-muted)]">
                        {[
                          e.authors.join(", "),
                          items[0].source,
                          e.language,
                          owned && tr("Di pustaka"),
                          owned &&
                            progress[owned] &&
                            Math.round(progress[owned].percentage) + "%",
                        ]
                          .filter(Boolean)
                          .join(" · ")}
                      </p>
                      {i >= 0 && !term && !skip.includes(key) && (
                        <p className="mb-2">{reasons[i]}</p>
                      )}
                      <Compare items={items} />
                      {i >= 0 && !term && (
                        <button
                          className="hr-btn-ghost"
                          onClick={() =>
                            setSkip(
                              skip.includes(key)
                                ? skip.filter((v) => v !== key)
                                : [...skip, key],
                            )
                          }
                        >
                          {skip.includes(key)
                            ? tr("Tampilkan")
                            : tr("Lewati dulu")}
                        </button>
                      )}
                    </div>
                  </div>
                </div>
              );
            })}
          {!results.size &&
            !groups.some(
              (g) => g.loading || g.items.some((e) => e.is_navigation),
            ) && <p>{tr("Tidak ditemukan")}</p>}
          {(results.size > limit ||
            groups.some((g) => g.items.length > limit)) && (
            <button
              className="hr-pill-btn"
              onClick={() => setLimit(limit + 24)}
            >
              {tr("Muat lagi")}
            </button>
          )}
        </>
      )}
    </section>
  );
}
