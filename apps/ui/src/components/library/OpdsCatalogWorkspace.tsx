import { useCallback, useEffect, useState } from "react";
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

const PUBLIC_CATALOG_PRESETS = [
  {
    name: "Standard Ebooks",
    url: "https://standardebooks.org/feeds/opds",
    desc: "Buku klasik berbahasa Inggris dengan tipografi rapi (gratis).",
  },
  {
    name: "Project Gutenberg",
    url: "https://m.gutenberg.org/ebooks.opds/",
    desc: "Koleksi puluhan ribu buku domain publik gratis.",
  },
  {
    name: "ManyBooks",
    url: "https://manybooks.net/opds/index.php",
    desc: "Katalog buku gratis lintas genre.",
  },
];

export function OpdsCatalogWorkspace({
  onBookImported,
  onStatus,
}: OpdsCatalogWorkspaceProps) {
  const [catalogs, setCatalogs] = useState<OpdsCatalogView[]>([]);
  const [activeCatalogId, setActiveCatalogId] = useState<string | null>(null);
  const [feedStack, setFeedStack] = useState<OpdsFeed[]>([]);
  const [loadingFeed, setLoadingFeed] = useState(false);
  const [feedError, setFeedError] = useState<string | null>(null);
  const [searchQuery, setSearchQuery] = useState("");
  const [downloadingHref, setDownloadingHref] = useState<string | null>(null);

  // Add catalog modal state
  const [addOpen, setAddOpen] = useState(false);
  const [formName, setFormName] = useState("");
  const [formUrl, setFormUrl] = useState("");
  const [formUser, setFormUser] = useState("");
  const [formPass, setFormPass] = useState("");
  const [formLocal, setFormLocal] = useState(false);
  const [savingCat, setSavingCat] = useState(false);

  const loadCatalogs = useCallback(async () => {
    const list = await listOpdsCatalogs();
    setCatalogs(list);
    return list;
  }, []);

  const openFeed = useCallback(
    async (catalogId: string, feedUrl?: string | null, push = false) => {
      setLoadingFeed(true);
      setFeedError(null);
      try {
        const feed = await browseOpdsFeed(catalogId, feedUrl ?? null);
        setFeedStack((prev) => (push ? [...prev, feed] : [feed]));
      } catch (err) {
        setFeedError(String(err));
      } finally {
        setLoadingFeed(false);
      }
    },
    [],
  );

  useEffect(() => {
    void loadCatalogs().then((list) => {
      if (list.length > 0 && !activeCatalogId) {
        setActiveCatalogId(list[0].id);
        void openFeed(list[0].id, null, false);
      }
    });
  }, [activeCatalogId, loadCatalogs, openFeed]);

  const currentFeed =
    feedStack.length > 0 ? feedStack[feedStack.length - 1] : null;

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
    const next = await loadCatalogs();
    if (activeCatalogId === cat.id) {
      if (next.length > 0) {
        setActiveCatalogId(next[0].id);
        void openFeed(next[0].id, null, false);
      } else {
        setActiveCatalogId(null);
        setFeedStack([]);
      }
    }
    onStatus(`Katalog "${cat.name}" dihapus.`);
  };

  const handleSearch = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!activeCatalogId || !currentFeed?.search_url || !searchQuery.trim()) {
      return;
    }
    setLoadingFeed(true);
    setFeedError(null);
    try {
      const res = await searchOpdsCatalog(
        activeCatalogId,
        currentFeed.search_url,
        searchQuery.trim(),
      );
      setFeedStack((prev) => [...prev, res]);
    } catch (err) {
      setFeedError(String(err));
    } finally {
      setLoadingFeed(false);
    }
  };

  const handleDownload = async (entry: OpdsEntry, href: string, ext?: string | null) => {
    if (!activeCatalogId || downloadingHref) return;
    setDownloadingHref(href);
    try {
      const book = await downloadOpdsBook(
        activeCatalogId,
        href,
        entry.title,
        ext ?? null,
      );
      await onBookImported();
      onStatus(`"${book.title}" berhasil diunduh ke perpustakaan.`);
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
            Jelajahi dan unduh buku gratis dari perpustakaan online atau server
            pribadi Anda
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
        <div className="mb-4 flex flex-wrap items-center gap-2">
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
                onClick={() => setFeedStack((prev) => prev.slice(0, -1))}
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
                className="w-full bg-transparent text-[12.5px] outline-none"
                style={{ color: "var(--hr-text)" }}
              />
            </form>
          )}
        </div>
      )}

      {/* Content */}
      <div className="flex-1 overflow-y-auto pr-1">
        {catalogs.length === 0 ? (
          <div className="space-y-4 py-8">
            <div className="text-center">
              <div className="text-[15px] font-semibold">
                Pilih Katalog Buku Gratis
              </div>
              <p
                className="mt-1 text-[13px]"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Mulai cepat dengan salah satu katalog buku gratis populer di
                bawah ini, atau tambahkan alamat server buku pribadi Anda.
              </p>
            </div>
            <div className="mx-auto grid max-w-2xl grid-cols-1 gap-3 sm:grid-cols-3">
              {PUBLIC_CATALOG_PRESETS.map((p) => (
                <button
                  key={p.url}
                  type="button"
                  onClick={() => void handleQuickAddPreset(p.name, p.url)}
                  className="hr-card flex flex-col items-start gap-2 rounded-2xl p-4 text-left transition-colors hover:bg-[var(--hr-hover)]"
                >
                  <Globe
                    className="h-4 w-4"
                    style={{ color: "var(--hr-text-muted)" }}
                  />
                  <div className="text-[13px] font-semibold">{p.name}</div>
                  <p
                    className="text-[12px] leading-relaxed"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    {p.desc}
                  </p>
                </button>
              ))}
            </div>
          </div>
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
          </div>
        ) : currentFeed ? (
          <div className="space-y-3 pb-10">
            {currentFeed.entries.map((entry, idx) =>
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
                    {entry.thumbnail_url ? (
                      <img
                        src={entry.thumbnail_url}
                        alt={entry.title}
                        className="h-full w-full object-cover"
                        loading="lazy"
                      />
                    ) : (
                      <BookOpen
                        className="h-5 w-5"
                        style={{ color: "var(--hr-text-faint)" }}
                      />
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

            {/* Pagination */}
            {(currentFeed.prev_url || currentFeed.next_url) && (
              <div className="flex items-center justify-between pt-3">
                <button
                  type="button"
                  disabled={!currentFeed.prev_url}
                  onClick={() => {
                    if (activeCatalogId && currentFeed.prev_url) {
                      void openFeed(activeCatalogId, currentFeed.prev_url, false);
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
                      void openFeed(activeCatalogId, currentFeed.next_url, true);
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
              <h2 className="text-[15px] font-semibold">
                Tambah Katalog Buku
              </h2>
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
                placeholder="https://standardebooks.org/feeds/opds"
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
