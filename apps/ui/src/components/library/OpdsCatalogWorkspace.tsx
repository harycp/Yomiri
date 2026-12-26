import { CoverPreview } from "./CoverPreview";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  ArrowLeft,
  BookOpen,
  ChevronRight,
  Download,
  FolderOpen,
  Globe,
  Loader2,
  Plus,
  Search,
  Trash2,
  X,
} from "lucide-react";
import {
  type OpdsCatalogView,
  type CatalogDownload,
  catalogDownloadHistory,
  clearCatalogDownloadHistory,
  allowCatalogSearch,
  type OpdsEntry,
  type OpdsFeed,
  browseOpdsFeed,
  deleteOpdsCatalog,
  downloadOpdsBook,
  listOpdsCatalogs,
  saveOpdsCatalog,
  searchOpdsCatalog,
} from "../../lib/tauri";

interface OpdsCatalogWorkspaceProps {
  onBookImported: () => Promise<void>;
  onStatus: (msg: string) => void;
}

import presets from "../../lib/catalogs.json";

export function OpdsCatalogWorkspace({
  onBookImported,
  onStatus,
}: OpdsCatalogWorkspaceProps) {
  const [catalogs, setCatalogs] = useState<OpdsCatalogView[]>([]);
  const [activeCatalogId, setActiveCatalogId] = useState<string | null>(null);
  const [feedStack, setFeedStack] = useState<OpdsFeed[]>([]);
  const [loadingFeed, setLoadingFeed] = useState(false);
  const [feedError, setFeedError] = useState<string | null>(null);
  const feedRequest = useRef(0);
  const results = useRef<HTMLDivElement>(null);
  const [withinPage, setWithinPage] = useState("");
  const [limit, setLimit] = useState(36);
  const [searchQuery, setSearchQuery] = useState("");
  const [downloadingHref, setDownloadingHref] = useState<string | null>(null);

  const [history, setHistory] = useState<CatalogDownload[]>([]);
  const [progress, setProgress] = useState<[number, number | null] | null>(
    null,
  );
  const [downloadTitle, setDownloadTitle] = useState("");
  const [query, setQuery] = useState("");
  const [searching, setSearching] = useState(false);
  const [selected, setSelected] = useState<string[]>([]);
  const [groups, setGroups] = useState<
    { id: string; name: string; feed?: OpdsFeed; message: string }[]
  >([]);
  const searchRun = useRef(0);
  useEffect(() => {
    void catalogDownloadHistory()
      .then(setHistory)
      .catch(() => setHistory([]));
    return () => {
      searchRun.current++;
    };
  }, []);
  // Add catalog modal state
  const [addOpen, setAddOpen] = useState(false);
  const [formName, setFormName] = useState("");
  const [formUrl, setFormUrl] = useState("");
  const [formUser, setFormUser] = useState("");
  const [formPass, setFormPass] = useState("");
  const [formLocal, setFormLocal] = useState(false);
  const [savingCat, setSavingCat] = useState(false);

  const status = useRef(onStatus);
  status.current = onStatus;
  const loadCatalogs = useCallback(async () => {
    const list = await listOpdsCatalogs();
    setCatalogs(list);
    return list;
  }, []);

  const openFeed = useCallback(
    async (catalogId: string, feedUrl?: string | null, push = false) => {
      const request = ++feedRequest.current;
      if (!push) setFeedStack([]);
      setLoadingFeed(true);
      setFeedError(null);
      try {
        const feed = await browseOpdsFeed(catalogId, feedUrl ?? null);
        if (request === feedRequest.current)
          setFeedStack((prev) => (push ? [...prev, feed] : [feed]));
      } catch (err) {
        if (request === feedRequest.current) setFeedError(String(err));
      } finally {
        if (request === feedRequest.current) setLoadingFeed(false);
      }
    },
    [],
  );

  const [filter, setFilter] = useState("");
  const visible = presets.filter((p) =>
    [p.name, p.desc, p.category]
      .join(" ")
      .toLowerCase()
      .includes(filter.trim().toLowerCase()),
  );
  useEffect(() => {
    void loadCatalogs().catch((e) => status.current(String(e)));
  }, [loadCatalogs]);

  const currentFeed =
    feedStack.length > 0 ? feedStack[feedStack.length - 1] : null;

  useEffect(() => {
    setWithinPage("");
    setLimit(36);
    results.current?.scrollTo(0, 0);
  }, [currentFeed]);
  const needle = withinPage.trim().toLocaleLowerCase();
  const matches = (currentFeed?.entries ?? []).filter(
    (entry) =>
      !needle ||
      [entry.title, ...entry.authors]
        .join(" ")
        .toLocaleLowerCase()
        .includes(needle),
  );

  const handleAddCatalog = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!formName.trim() || !formUrl.trim()) return;
    setSavingCat(true);
    try {
      const saved = await saveOpdsCatalog({
        name: formName.trim(),
        url: formUrl.trim(),
        username: formUser.trim(),
        password: formPass.trim() ? formPass : null,
        allowLocalNetwork: formLocal,
      });
      await loadCatalogs();
      setAddOpen(false);
      setFormName("");
      setFormUrl("");
      setFormUser("");
      setFormPass("");
      setFormLocal(false);
      setActiveCatalogId(saved.id);
      void openFeed(saved.id, null, false);
      onStatus(`Katalog "${saved.name}" ditambahkan.`);
    } catch (err) {
      onStatus(String(err));
    } finally {
      setSavingCat(false);
    }
  };

  const handleQuickAddPreset = async (name: string, url: string) => {
    try {
      const saved = await saveOpdsCatalog({
        name,
        url,
        username: "",
        password: null,
        allowLocalNetwork: false,
      });
      await loadCatalogs();
      setActiveCatalogId(saved.id);
      void openFeed(saved.id, null, false);
      onStatus(`Katalog "${name}" siap dijelajahi.`);
    } catch (err) {
      onStatus(String(err));
    }
  };

  const handleDeleteCatalog = async (cat: OpdsCatalogView) => {
    await deleteOpdsCatalog(cat.id);
    searchRun.current++;
    setSearching(false);
    setSelected((ids) => ids.filter((id) => id !== cat.id));
    setGroups([]);
    await loadCatalogs();
    if (activeCatalogId === cat.id) {
      setFeedStack([]);
      feedRequest.current++;
      setLoadingFeed(false);
      setActiveCatalogId(null);
      setFeedError(null);
    }
    onStatus(`Katalog "${cat.name}" dihapus.`);
  };

  const handleSearch = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!activeCatalogId || !currentFeed?.search_url || !searchQuery.trim()) {
      return;
    }
    const request = ++feedRequest.current;
    setLoadingFeed(true);
    setFeedError(null);
    try {
      const res = await searchOpdsCatalog(
        activeCatalogId,
        currentFeed.search_url,
        searchQuery.trim(),
      );
      if (request === feedRequest.current)
        setFeedStack((prev) => [...prev, res]);
    } catch (err) {
      if (request === feedRequest.current) setFeedError(String(err));
    } finally {
      if (request === feedRequest.current) setLoadingFeed(false);
    }
  };

  const across = async (e: React.FormEvent) => {
    e.preventDefault();
    const term = query.trim();
    if (!term || searching || !selected.length) return;
    const current = ++searchRun.current;
    setSearching(true);
    setGroups([]);
    try {
      await allowCatalogSearch();
      if (current !== searchRun.current) return;
      const sources = catalogs.filter((c) => selected.includes(c.id));
      const found = await Promise.all(
        sources.map(async (cat) => {
          const info = { id: cat.id, name: cat.name };
          try {
            const root = await browseOpdsFeed(cat.id, null, false);
            if (current !== searchRun.current)
              return { ...info, message: "Dibatalkan" };
            const feed = root.search_url
              ? await searchOpdsCatalog(cat.id, root.search_url, term, false)
              : {
                  ...root,
                  entries: root.entries.filter((entry) =>
                    [entry.title, ...entry.authors]
                      .join(" ")
                      .toLocaleLowerCase()
                      .includes(term.toLocaleLowerCase()),
                  ),
                };
            const count = feed.entries.length;
            return {
              ...info,
              feed,
              message:
                (count ? count + " hasil" : "Tidak ditemukan") +
                (root.search_url ? "" : " · halaman awal"),
            };
          } catch (error) {
            return { ...info, message: String(error) };
          }
        }),
      );
      if (current === searchRun.current) setGroups(found);
    } catch (error) {
      onStatus(String(error));
    } finally {
      if (current === searchRun.current) setSearching(false);
    }
  };

  const handleDownload = async (
    entry: OpdsEntry,
    href: string,
    ext?: string | null,
  ) => {
    if (!activeCatalogId || downloadingHref) return;
    setDownloadingHref(href);
    setDownloadTitle(entry.title);
    setProgress(null);
    try {
      const [book, duplicate] = await downloadOpdsBook(
        activeCatalogId,
        href,
        entry.title,
        ext ?? null,
        setProgress,
      );
      await onBookImported();
      void catalogDownloadHistory()
        .then(setHistory)
        .catch(() => {});
      onStatus(
        duplicate
          ? book.title + " sudah ada di pustaka."
          : book.title + " ditambahkan ke pustaka.",
      );
    } catch (err) {
      onStatus(`Gagal mengunduh buku: ${String(err)}`);
    } finally {
      setDownloadingHref(null);
    }
  };

  return (
    <div className="mx-auto flex h-full w-full max-w-5xl flex-col px-4 py-4 sm:px-6 sm:py-6">
      {/* Header */}
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-[20px] font-semibold">Katalog Buku</h1>
          <p
            className="mt-0.5 text-[13px]"
            style={{ color: "var(--hr-text-muted)" }}
          >
            Koleksi publik dan katalog pribadi Anda
          </p>
        </div>

        <button
          type="button"
          onClick={() => setAddOpen(true)}
          className="hr-btn-primary-sm"
        >
          <Plus className="h-3.5 w-3.5" />
          <span>Tambah Katalog</span>
        </button>
      </div>

      {/* Catalog Pills */}
      {catalogs.length > 0 && (
        <div className="mb-4 flex shrink-0 items-center gap-2 overflow-x-auto whitespace-nowrap pb-1">
          <button
            type="button"
            className="hr-pill-btn"
            onClick={() => {
              feedRequest.current++;
              setLoadingFeed(false);
              setActiveCatalogId(null);
              setFeedStack([]);
              setSearchQuery("");
              setFeedError(null);
            }}
          >
            Semua koleksi
          </button>
          {catalogs.map((cat) => {
            const active = cat.id === activeCatalogId;
            return (
              <div
                key={cat.id}
                className="flex items-center overflow-hidden rounded-full"
                style={{
                  backgroundColor: active
                    ? "var(--hr-selected)"
                    : "var(--hr-surface)",
                }}
              >
                <button
                  type="button"
                  onClick={() => {
                    setActiveCatalogId(cat.id);
                    setSearchQuery("");
                    void openFeed(cat.id, null, false);
                  }}
                  className="flex h-8 items-center gap-1.5 pr-2 pl-3 text-[12.5px] font-medium"
                  style={{
                    color: active ? "var(--hr-text)" : "var(--hr-text-muted)",
                  }}
                >
                  <Globe className="h-3.5 w-3.5" />
                  <span>{cat.name}</span>
                </button>
                <button
                  type="button"
                  onClick={() => void handleDeleteCatalog(cat)}
                  className="mr-1 flex h-6 w-6 items-center justify-center rounded-full hover:bg-[var(--hr-hover)]"
                  style={{ color: "var(--hr-text-faint)" }}
                  title="Hapus katalog"
                >
                  <Trash2 className="h-3 w-3" />
                </button>
              </div>
            );
          })}
        </div>
      )}

      {/* Feed navigation + search bar */}
      {currentFeed && (
        <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            {feedStack.length > 1 && (
              <button
                type="button"
                onClick={() => {
                  feedRequest.current++;
                  setLoadingFeed(false);
                  setFeedError(null);
                  setFeedStack((prev) => prev.slice(0, -1));
                }}
                className="hr-btn-ghost"
              >
                <ArrowLeft className="h-3.5 w-3.5" />
                <span>Kembali</span>
              </button>
            )}
            <span className="text-[14px] font-semibold">
              {currentFeed.title}
            </span>
          </div>

          {currentFeed.search_url && (
            <form
              onSubmit={(e) => void handleSearch(e)}
              className="flex h-9 w-full items-center gap-2 rounded-full px-3 sm:w-64"
              style={{ backgroundColor: "var(--hr-surface)" }}
            >
              <Search
                className="h-3.5 w-3.5 shrink-0"
                style={{ color: "var(--hr-text-muted)" }}
              />
              <input
                type="text"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="Cari di katalog ini…"
                maxLength={200}
                className="w-full bg-transparent text-[12.5px] outline-none"
                style={{ color: "var(--hr-text)" }}
              />
            </form>
          )}
        </div>
      )}

      {downloadingHref && (
        <div
          role="status"
          className="hr-card mb-3 rounded-2xl px-4 py-3 text-xs"
        >
          <div className="flex justify-between gap-2">
            <span className="truncate">{downloadTitle}</span>
            <span className="shrink-0 tabular-nums">
              {progress
                ? (progress[0] / 1048576).toFixed(1) +
                  " MB" +
                  (progress[1]
                    ? " / " + (progress[1] / 1048576).toFixed(1) + " MB"
                    : "")
                : "Menyiapkan…"}
            </span>
          </div>
          <progress
            className="mt-2 h-1.5 w-full accent-[var(--hr-accent)]"
            value={progress?.[1] ? progress[0] : undefined}
            max={progress?.[1] || 1}
          />
        </div>
      )}
      {/* Content */}
      <div ref={results} className="flex-1 overflow-y-auto pr-1">
        {!activeCatalogId ? (
          <section className="space-y-4 pb-10">
            <details className="hr-card rounded-2xl p-4 text-[13px]">
              <summary className="cursor-pointer font-medium">
                Cari judul di beberapa koleksi
              </summary>
              {catalogs.length < 1 ? (
                <p className="mt-2 text-[var(--hr-text-muted)]">
                  Tambahkan koleksi dari daftar di bawah untuk mulai mencari.
                </p>
              ) : (
                <form onSubmit={across} className="mt-3 space-y-3">
                  <p className="text-xs leading-relaxed text-[var(--hr-text-muted)]">
                    Pilih hingga tiga koleksi tersimpan. Kata kunci hanya
                    dikirim ke penyedia pilihan yang mendukung pencarian. Untuk
                    koleksi lainnya, pencarian terbatas pada halaman awal.
                  </p>
                  <div className="flex flex-wrap gap-2">
                    {catalogs.map((cat) => {
                      const checked = selected.includes(cat.id);
                      return (
                        <button
                          key={cat.id}
                          type="button"
                          disabled={
                            searching || (!checked && selected.length >= 3)
                          }
                          aria-pressed={checked}
                          className="hr-pill-btn disabled:opacity-50"
                          style={{
                            backgroundColor: checked
                              ? "var(--hr-selected)"
                              : "var(--hr-bg)",
                          }}
                          onClick={() => {
                            setGroups([]);
                            setSelected((ids) =>
                              ids.includes(cat.id)
                                ? ids.filter((id) => id !== cat.id)
                                : ids.length < 3
                                  ? [...ids, cat.id]
                                  : ids,
                            );
                          }}
                        >
                          {checked ? "✓ " : ""}
                          {cat.name}
                        </button>
                      );
                    })}
                  </div>
                  <div className="flex items-center gap-2">
                    <input
                      type="search"
                      maxLength={200}
                      disabled={searching}
                      className="hr-input min-w-0 flex-1"
                      aria-label="Judul lintas koleksi"
                      placeholder="Judul atau kata kunci…"
                      value={query}
                      onChange={(e) => {
                        setGroups([]);
                        setQuery(e.target.value);
                      }}
                    />
                    <button
                      className="hr-btn-primary-sm disabled:opacity-50"
                      disabled={searching || !query.trim() || !selected.length}
                    >
                      {searching ? "Mencari…" : "Cari"}
                    </button>
                  </div>
                  <div aria-live="polite" className="space-y-1">
                    {groups.map(({ id, name, feed, message }) => (
                      <button
                        key={id}
                        type="button"
                        disabled={!feed?.entries.length}
                        className="hr-card-inset flex w-full min-w-0 flex-wrap items-center justify-between gap-2 rounded-xl p-3 text-left disabled:opacity-70"
                        onClick={() => {
                          if (feed) {
                            feedRequest.current++;
                            setActiveCatalogId(id);
                            setFeedStack([feed]);
                            setSearchQuery(query);
                            setFeedError(null);
                            setLoadingFeed(false);
                          }
                        }}
                      >
                        <span className="font-medium">{name}</span>
                        <span className="flex items-center gap-1 break-words text-xs text-[var(--hr-text-muted)]">
                          {message}
                          {!!feed?.entries.length && <ChevronRight size={14} />}
                        </span>
                      </button>
                    ))}
                  </div>
                </form>
              )}
            </details>
            {history.length > 0 && (
              <details className="hr-card rounded-2xl p-4 text-[13px]">
                <summary className="cursor-pointer font-medium">
                  Riwayat unduhan · {history.length}
                </summary>
                <div className="mt-3 max-h-64 space-y-3 overflow-auto">
                  {history.map((item) => (
                    <div key={item.book_id}>
                      <div className="truncate">{item.title}</div>
                      <span className="text-xs text-[var(--hr-text-muted)]">
                        {item.source} ·{" "}
                        {new Date(item.downloaded_at).toLocaleDateString(
                          "id-ID",
                        )}
                      </span>
                    </div>
                  ))}
                </div>
                <button
                  className="hr-btn-ghost mt-3"
                  onClick={() =>
                    void clearCatalogDownloadHistory()
                      .then(() => setHistory([]))
                      .catch((e) => onStatus(String(e)))
                  }
                >
                  Hapus riwayat saja
                </button>
              </details>
            )}
            <div className="flex flex-wrap items-center justify-between gap-3">
              <h2 className="text-base font-semibold">
                Jelajahi {presets.length} koleksi
              </h2>
              <input
                className="hr-input rounded-full"
                aria-label="Cari koleksi"
                placeholder="Nama, topik, atau bahasa…"
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
              />
            </div>
            <p className="text-xs leading-relaxed text-[var(--hr-text-muted)]">
              Pilih koleksi untuk terhubung. Buku yang sudah diimpor bisa dibaca
              tanpa internet. Ketersediaan, persyaratan akun, dan lisensi
              mengikuti penyedia masing-masing.
            </p>
            <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
              {visible.map((p) => {
                const existing = catalogs.find((c) => c.url === p.url);
                return (
                  <button
                    type="button"
                    className="hr-card flex min-h-44 flex-col items-start gap-2 rounded-2xl p-5 text-left transition-colors hover:bg-[var(--hr-hover)]"
                    key={p.url}
                    onClick={() => {
                      if (existing) {
                        setActiveCatalogId(existing.id);
                        void openFeed(existing.id);
                      } else void handleQuickAddPreset(p.name, p.url);
                    }}
                  >
                    <span className="flex w-full items-center justify-between text-xs text-[var(--hr-text-muted)]">
                      {p.category}
                      <ChevronRight size={15} />
                    </span>
                    <span className="text-base font-semibold leading-tight">
                      {p.name}
                    </span>
                    <span className="grow text-[13px] leading-relaxed text-[var(--hr-text-muted)]">
                      {p.desc}
                    </span>
                    <span className="text-xs font-medium">
                      {existing ? "Buka koleksi" : "Tambahkan & buka"}
                    </span>
                  </button>
                );
              })}
            </div>
            {!visible.length && (
              <p>Tidak ada koleksi yang cocok. Coba bahasa atau topik lain.</p>
            )}
          </section>
        ) : loadingFeed ? (
          <div
            className="flex items-center justify-center gap-2 py-20 text-[13px]"
            style={{ color: "var(--hr-text-muted)" }}
          >
            <Loader2 className="h-4 w-4 animate-spin" />
            <span>Memuat katalog…</span>
          </div>
        ) : feedError ? (
          <div
            className="hr-card rounded-2xl p-5 text-[13px]"
            style={{ color: "var(--hr-red)" }}
          >
            {feedError}
            <button
              type="button"
              className="hr-btn-ghost mt-2"
              onClick={() => {
                setFeedError(null);
                if (!currentFeed) void openFeed(activeCatalogId);
              }}
            >
              {currentFeed ? "Kembali ke daftar" : "Coba lagi"}
            </button>
          </div>
        ) : currentFeed ? (
          <div className="space-y-3 pb-10">
            {currentFeed.entries.length > 12 && (
              <div className="flex flex-wrap items-center gap-3 text-[13px]">
                <input
                  type="search"
                  aria-label="Cari di halaman ini"
                  placeholder="Judul atau penulis di halaman ini…"
                  className="hr-input min-w-0 flex-1"
                  value={withinPage}
                  onChange={(e) => {
                    setWithinPage(e.target.value);
                    setLimit(36);
                  }}
                />
                <span role="status" className="text-[var(--hr-text-muted)]">
                  {matches.length} hasil
                </span>
              </div>
            )}
            {!matches.length && (
              <p className="py-8 text-center text-[13px] text-[var(--hr-text-muted)]">
                Tidak ada hasil di halaman ini.
              </p>
            )}
            {matches.slice(0, limit).map((entry, idx) =>
              entry.is_navigation && entry.navigation_href ? (
                <button
                  key={`${entry.id}-${idx}`}
                  type="button"
                  onClick={() => {
                    if (activeCatalogId && entry.navigation_href) {
                      void openFeed(
                        activeCatalogId,
                        entry.navigation_href,
                        true,
                      );
                    }
                  }}
                  className="hr-card flex w-full items-center justify-between gap-3 rounded-2xl px-4 py-3 text-left transition-colors hover:bg-[var(--hr-hover)]"
                >
                  <div className="flex min-w-0 items-center gap-3">
                    <FolderOpen
                      className="h-4 w-4 shrink-0"
                      style={{ color: "var(--hr-text-muted)" }}
                    />
                    <div className="min-w-0">
                      <div className="truncate text-[13.5px] font-medium">
                        {entry.title}
                      </div>
                      {entry.summary && (
                        <div
                          className="mt-0.5 line-clamp-1 text-[12px]"
                          style={{ color: "var(--hr-text-muted)" }}
                        >
                          {entry.summary}
                        </div>
                      )}
                    </div>
                  </div>
                  <ChevronRight
                    className="h-4 w-4 shrink-0"
                    style={{ color: "var(--hr-text-faint)" }}
                  />
                </button>
              ) : (
                <div
                  key={`${entry.id}-${idx}`}
                  className="hr-card flex gap-4 rounded-2xl p-4"
                >
                  <div
                    className="flex h-24 w-16 shrink-0 items-center justify-center overflow-hidden rounded-md"
                    style={{ backgroundColor: "var(--hr-bg)" }}
                  >
                    {entry.thumbnail_url?.startsWith("https://") ? (
                      <CoverPreview
                        key={entry.thumbnail_url}
                        url={entry.thumbnail_url}
                        title={entry.title}
                        onError={onStatus}
                      />
                    ) : (
                      <BookOpen className="h-5 w-5 text-[var(--hr-text-faint)]" />
                    )}
                  </div>
                  <div className="flex min-w-0 flex-1 flex-col justify-between gap-2">
                    <div>
                      <div className="text-[14px] font-semibold">
                        {entry.title}
                      </div>
                      {entry.authors.length > 0 && (
                        <div
                          className="text-[12px]"
                          style={{ color: "var(--hr-text-muted)" }}
                        >
                          {entry.authors.join(", ")}
                        </div>
                      )}
                      {entry.summary && (
                        <p
                          className="mt-1 line-clamp-2 text-[12px] leading-relaxed"
                          style={{ color: "var(--hr-text-muted)" }}
                        >
                          {entry.summary}
                        </p>
                      )}
                    </div>

                    <div className="flex flex-wrap items-center gap-2">
                      {!entry.acquisitions.length && (
                        <span className="text-xs text-[var(--hr-text-muted)]">
                          Unduhan belum tersedia dari penyedia.
                        </span>
                      )}
                      {entry.acquisitions.slice(0, 4).map((acq) => {
                        const busy = downloadingHref === acq.href;
                        return (
                          <button
                            key={acq.href}
                            type="button"
                            disabled={Boolean(downloadingHref)}
                            onClick={() =>
                              void handleDownload(
                                entry,
                                acq.href,
                                acq.format_ext,
                              )
                            }
                            className="hr-btn-primary-sm disabled:opacity-45"
                          >
                            {busy ? (
                              <Loader2 className="h-3.5 w-3.5 animate-spin" />
                            ) : (
                              <Download className="h-3.5 w-3.5" />
                            )}
                            <span>
                              {busy
                                ? "Mengunduh…"
                                : `Unduh ${(acq.format_ext ?? "EPUB").toUpperCase()}`}
                            </span>
                          </button>
                        );
                      })}
                    </div>
                  </div>
                </div>
              ),
            )}

            {matches.length > limit && (
              <button
                type="button"
                className="hr-btn-ghost mx-auto"
                onClick={() => setLimit((n) => n + 36)}
              >
                Tampilkan {Math.min(matches.length - limit, 36)} lagi
              </button>
            )}
            {/* Pagination */}
            {(currentFeed.prev_url || currentFeed.next_url) && (
              <div className="flex items-center justify-between pt-3">
                <button
                  type="button"
                  disabled={!currentFeed.prev_url}
                  onClick={() => {
                    if (activeCatalogId && currentFeed.prev_url) {
                      void openFeed(
                        activeCatalogId,
                        currentFeed.prev_url,
                        false,
                      );
                    }
                  }}
                  className="hr-pill-btn disabled:opacity-35"
                >
                  Sebelumnya
                </button>
                <button
                  type="button"
                  disabled={!currentFeed.next_url}
                  onClick={() => {
                    if (activeCatalogId && currentFeed.next_url) {
                      void openFeed(
                        activeCatalogId,
                        currentFeed.next_url,
                        true,
                      );
                    }
                  }}
                  className="hr-pill-btn disabled:opacity-35"
                >
                  Halaman Berikutnya
                </button>
              </div>
            )}
          </div>
        ) : null}
      </div>

      {/* Add Catalog Modal */}
      {addOpen && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center p-4"
          style={{ backgroundColor: "rgba(0, 0, 0, 0.55)" }}
          onClick={() => setAddOpen(false)}
        >
          <form
            onClick={(e) => e.stopPropagation()}
            onSubmit={(e) => void handleAddCatalog(e)}
            className="hr-popover max-h-[90vh] w-full max-w-md space-y-3.5 overflow-y-auto p-5"
          >
            <div className="flex items-center justify-between">
              <h2 className="text-[15px] font-semibold">Tambah Katalog Buku</h2>
              <button
                type="button"
                onClick={() => setAddOpen(false)}
                className="hr-icon-btn"
                style={{ width: 28, height: 28 }}
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <label className="block space-y-1">
              <span
                className="text-[12px]"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Nama katalog
              </span>
              <input
                type="text"
                required
                value={formName}
                onChange={(e) => setFormName(e.target.value)}
                placeholder="Mis. Perpustakaan Calibre Saya"
                className="hr-input h-9 w-full px-3 text-[13px]"
              />
            </label>

            <label className="block space-y-1">
              <span
                className="text-[12px]"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Alamat katalog
              </span>
              <input
                type="url"
                required
                value={formUrl}
                onChange={(e) => setFormUrl(e.target.value)}
                placeholder="https://www.gutenberg.org/ebooks.opds/"
                className="hr-input h-9 w-full px-3 text-[13px]"
              />
            </label>

            <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
              <label className="block space-y-1">
                <span
                  className="text-[12px]"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Nama pengguna (opsional)
                </span>
                <input
                  type="text"
                  value={formUser}
                  onChange={(e) => setFormUser(e.target.value)}
                  className="hr-input h-9 w-full px-3 text-[13px]"
                />
              </label>
              <label className="block space-y-1">
                <span
                  className="text-[12px]"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Kata sandi (opsional)
                </span>
                <input
                  type="password"
                  value={formPass}
                  onChange={(e) => setFormPass(e.target.value)}
                  className="hr-input h-9 w-full px-3 text-[13px]"
                />
              </label>
            </div>

            <div className="flex items-center justify-between gap-3 text-[12px]">
              <span style={{ color: "var(--hr-text-muted)" }}>
                Izinkan jaringan lokal (untuk server Calibre / NAS)
              </span>
              <button
                type="button"
                role="switch"
                aria-checked={formLocal}
                aria-label="Izinkan jaringan lokal"
                onClick={() => setFormLocal((v) => !v)}
                className="hr-switch"
              >
                <span className="hr-switch-thumb" />
              </button>
            </div>

            <div className="flex justify-end gap-2 pt-2">
              <button
                type="button"
                onClick={() => setAddOpen(false)}
                className="hr-pill-btn"
              >
                Batal
              </button>
              <button
                type="submit"
                disabled={savingCat}
                className="hr-btn-primary-sm disabled:opacity-50"
              >
                {savingCat ? "Menyimpan…" : "Simpan Katalog"}
              </button>
            </div>
          </form>
        </div>
      )}
    </div>
  );
}
