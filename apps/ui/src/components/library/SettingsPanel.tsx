import { useCallback, useEffect, useState } from "react";
import {
  Archive,
  ChevronRight,
  Download,
  Globe,
  History,
  Package,
  RotateCcw,
  Save,
  Trash2,
  Type,
  Upload,
} from "lucide-react";
import {
  type AppInfo,
  type AppLockStatus,
  type AppTheme,
  type CustomFont,
  type HdzInspectReport,
  type SnapshotInfo,
  type UserSettings,
  createSnapshot,
  deleteCustomFont,
  deleteSnapshot,
  exportAnnotations,
  exportFullBackup,
  importBookHdzPath,
  listSnapshots,
  pickAndImportAnnotations,
  pickAndImportFont,
  pickAndInspectHdz,
  pickAndRestoreFullBackup,
  restoreSnapshot,
} from "../../lib/tauri";
import { Phase5SettingsSections } from "./Phase5SettingsSections";

interface SettingsPanelProps {
  theme: AppTheme;
  settings: UserSettings;
  appInfo: AppInfo | null;
  customFonts: CustomFont[];
  onSetTheme: (theme: AppTheme) => void;
  onUpdateSettings: (patch: Partial<UserSettings>) => void;
  onRefreshFonts: () => Promise<void>;
  onRefreshLibrary: () => Promise<void>;
  onStatus: (msg: string) => void;
  onAppLockChanged?: (status: AppLockStatus) => void;
  onLockNow?: () => void;
}

const WEB_SEARCH_PRESETS = [
  { label: "Google", url: "https://www.google.com/search?q={query}" },
  { label: "DuckDuckGo", url: "https://duckduckgo.com/?q={query}" },
  { label: "Bing", url: "https://www.bing.com/search?q={query}" },
  {
    label: "Wikipedia (ID)",
    url: "https://id.wikipedia.org/w/index.php?search={query}",
  },
  {
    label: "Wikipedia (EN)",
    url: "https://en.wikipedia.org/w/index.php?search={query}",
  },
  { label: "Kagi", url: "https://kagi.com/search?q={query}" },
];

const THEME_CARDS: {
  id: AppTheme;
  label: string;
  bg: string;
  surface: string;
  fg: string;
}[] = [
  {
    id: "obsidian_dark",
    label: "Obsidian Dark",
    bg: "#18181a",
    surface: "#202023",
    fg: "#ececef",
  },
  {
    id: "paper_light",
    label: "Paper Light",
    bg: "#f6f6f4",
    surface: "#eeeeea",
    fg: "#1c1c1e",
  },
  {
    id: "warm_sepia",
    label: "Warm Sepia",
    bg: "#f3ede2",
    surface: "#eae2d3",
    fg: "#2c241d",
  },
];

function formatBytes(b: number): string {
  if (b < 1024) return `${b} B`;
  if (b < 1024 * 1024) return `${(b / 1024).toFixed(1)} KB`;
  return `${(b / (1024 * 1024)).toFixed(2)} MB`;
}

export function SettingsPanel({
  theme,
  settings,
  appInfo,
  customFonts,
  onSetTheme,
  onUpdateSettings,
  onRefreshFonts,
  onRefreshLibrary,
  onStatus,
  onAppLockChanged,
  onLockNow,
}: SettingsPanelProps) {
  const [snapshots, setSnapshots] = useState<SnapshotInfo[]>([]);
  const [busy, setBusy] = useState(false);
  const [appCssDraft, setAppCssDraft] = useState(settings.custom_app_css);
  const [bookCssDraft, setBookCssDraft] = useState(settings.custom_book_css);
  const [searchUrlDraft, setSearchUrlDraft] = useState(
    settings.web_search_url || "https://www.google.com/search?q={query}",
  );
  const [exportFmt, setExportFmt] = useState<
    "md" | "csv" | "json" | "txt" | "html" | "pdf"
  >("md");
  const [pendingHdzConflict, setPendingHdzConflict] =
    useState<HdzInspectReport | null>(null);

  useEffect(() => {
    setAppCssDraft(settings.custom_app_css);
    setBookCssDraft(settings.custom_book_css);
    setSearchUrlDraft(
      settings.web_search_url || "https://www.google.com/search?q={query}",
    );
  }, [
    settings.custom_app_css,
    settings.custom_book_css,
    settings.web_search_url,
  ]);

  const loadSnapshots = useCallback(async () => {
    const list = await listSnapshots();
    setSnapshots(list);
  }, []);

  useEffect(() => {
    void loadSnapshots();
  }, [loadSnapshots]);

  const handleCreateSnapshot = async () => {
    setBusy(true);
    try {
      const snap = await createSnapshot();
      if (snap) {
        onStatus(`Titik pulih dibuat: ${snap.file_name}`);
        await loadSnapshots();
      }
    } finally {
      setBusy(false);
    }
  };

  const handleRestoreSnapshot = async (fileName: string) => {
    if (
      !window.confirm(
        `Pulihkan perpustakaan dari titik pulih ${fileName}? Cadangan pengaman akan dibuat otomatis terlebih dahulu.`,
      )
    ) {
      return;
    }
    setBusy(true);
    try {
      await restoreSnapshot(fileName);
      await Promise.all([
        loadSnapshots(),
        onRefreshLibrary(),
        onRefreshFonts(),
      ]);
      onStatus(`Perpustakaan dipulihkan dari ${fileName}.`);
    } catch (err) {
      onStatus(`Gagal memulihkan snapshot: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleDeleteSnapshot = async (fileName: string) => {
    await deleteSnapshot(fileName);
    await loadSnapshots();
    onStatus(`Titik pulih ${fileName} dihapus.`);
  };

  const handleImportFont = async () => {
    setBusy(true);
    try {
      const added = await pickAndImportFont();
      if (added) {
        await onRefreshFonts();
        onStatus(`Font "${added.family_name}" berhasil ditambahkan.`);
      }
    } catch (err) {
      onStatus(`Gagal mengimpor font: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleDeleteFont = async (font: CustomFont) => {
    await deleteCustomFont(font.id);
    await onRefreshFonts();
    onStatus(`Font "${font.family_name}" dihapus.`);
  };

  const handleExportAllAnnotations = async () => {
    setBusy(true);
    try {
      const count = await exportAnnotations(exportFmt, null, false);
      if (count !== null) {
        onStatus(`${count} catatan diekspor ke ${exportFmt.toUpperCase()}.`);
      }
    } finally {
      setBusy(false);
    }
  };

  const handleImportAnnotations = async () => {
    setBusy(true);
    try {
      const rep = await pickAndImportAnnotations();
      if (rep) {
        onStatus(
          `Impor catatan: ${rep.imported_notes} masuk, ${rep.skipped_duplicates} duplikat dilewati.`,
        );
      }
    } finally {
      setBusy(false);
    }
  };

  const executeHdzImport = async (
    sourcePath: string,
    policy: "merge" | "skip",
  ) => {
    setBusy(true);
    try {
      const rep = await importBookHdzPath(sourcePath, policy);
      setPendingHdzConflict(null);
      if (rep.skipped_book) {
        onStatus("Impor paket .hdz dilewati (buku duplikat dipertahankan).");
        return;
      }
      await onRefreshLibrary();
      onStatus(
        `Paket .hdz berhasil diimpor (${rep.imported_notes} catatan, ${rep.imported_bookmarks} bookmark, ${rep.imported_vocab} kosakata).`,
      );
    } catch (err) {
      onStatus(`Gagal mengimpor .hdz: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleImportHdz = async () => {
    setBusy(true);
    try {
      const inspected = await pickAndInspectHdz();
      if (!inspected) return;
      if (inspected.existing_book_id) {
        setPendingHdzConflict(inspected);
        return;
      }
      await executeHdzImport(inspected.source_path, "merge");
    } catch (err) {
      onStatus(`Gagal memeriksa .hdz: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleFullBackup = async () => {
    setBusy(true);
    try {
      const bytes = await exportFullBackup();
      if (bytes !== null) {
        onStatus(`Cadangan perpustakaan disimpan (${formatBytes(bytes)}).`);
      }
    } catch (err) {
      onStatus(`Gagal membuat cadangan penuh: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleRestoreFullBackup = async () => {
    if (
      !window.confirm(
        "Pulihkan seluruh perpustakaan dari arsip cadangan ZIP? Data saat ini akan digantikan setelah cadangan pengaman dibuat.",
      )
    ) {
      return;
    }
    setBusy(true);
    try {
      const ok = await pickAndRestoreFullBackup();
      if (ok) {
        await Promise.all([
          loadSnapshots(),
          onRefreshLibrary(),
          onRefreshFonts(),
        ]);
        onStatus("Cadangan penuh berhasil dipulihkan.");
      }
    } catch (err) {
      onStatus(`Gagal memulihkan cadangan penuh: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="mx-auto max-w-3xl space-y-6 pb-10">
      <div>
        <h1 className="text-xl font-semibold">Pengaturan</h1>
        <p className="mt-1 text-sm" style={{ color: "var(--hr-text-muted)" }}>
          Tampilan, target baca, font kustom, dan cadangan perpustakaan.
        </p>
      </div>

      {/* 1. Tampilan & Kebiasaan */}
      <section className="hr-card space-y-5 rounded-2xl p-5">
        <div>
          <div className="text-sm font-semibold">Tema Antarmuka</div>
          <p
            className="mt-0.5 text-xs"
            style={{ color: "var(--hr-text-muted)" }}
          >
            Pilih palet warna ruang kerja dan pustaka Anda.
          </p>
          <div className="mt-3 grid grid-cols-1 gap-2.5 sm:grid-cols-3">
            {THEME_CARDS.map((opt) => {
              const active = theme === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => onSetTheme(opt.id)}
                  className="flex items-center gap-3 rounded-xl px-3.5 py-2.5 text-left transition-all"
                  style={{
                    backgroundColor: opt.bg,
                    color: opt.fg,
                    boxShadow: active
                      ? "0 0 0 2px var(--hr-surface), 0 0 0 3.5px var(--hr-text)"
                      : "inset 0 0 0 1px rgba(128,128,128,0.22)",
                  }}
                >
                  <span
                    className="h-5 w-5 shrink-0 rounded-full border"
                    style={{
                      backgroundColor: opt.surface,
                      borderColor: "rgba(128,128,128,0.3)",
                    }}
                  />
                  <span className="text-xs font-medium">{opt.label}</span>
                </button>
              );
            })}
          </div>
        </div>

        <div
          className="flex flex-wrap items-center justify-between gap-3 border-t pt-4"
          style={{ borderColor: "var(--hr-border-subtle)" }}
        >
          <div>
            <div className="text-sm font-semibold">Target Baca Harian</div>
            <div
              className="mt-0.5 text-xs"
              style={{ color: "var(--hr-text-muted)" }}
            >
              Ditampilkan pada kartu target di Statistik Baca.
            </div>
          </div>
          <div className="flex items-center gap-2">
            <input
              type="number"
              min={5}
              max={600}
              step={5}
              value={settings.daily_goal_minutes}
              onChange={(e) =>
                onUpdateSettings({
                  daily_goal_minutes: Math.max(5, Number(e.target.value) || 30),
                })
              }
              className="hr-input h-9 w-20 px-3 text-right text-sm tabular-nums"
            />
            <span className="text-xs" style={{ color: "var(--hr-text-muted)" }}>
              menit / hari
            </span>
          </div>
        </div>

        {/* Web Search Engine */}
        <div
          className="space-y-3 border-t pt-4"
          style={{ borderColor: "var(--hr-border-subtle)" }}
        >
          <div className="flex items-center gap-2 text-sm font-semibold">
            <Globe
              className="h-4 w-4"
              style={{ color: "var(--hr-text-muted)" }}
            />
            <span>Mesin Pencari Web</span>
          </div>
          <div className="flex flex-wrap gap-1.5">
            {WEB_SEARCH_PRESETS.map((preset) => {
              const active = searchUrlDraft === preset.url;
              return (
                <button
                  key={preset.label}
                  type="button"
                  onClick={() => {
                    setSearchUrlDraft(preset.url);
                    onUpdateSettings({ web_search_url: preset.url });
                    onStatus(`Mesin pencari web diatur ke ${preset.label}.`);
                  }}
                  className="hr-pill-btn h-7 px-3 text-xs"
                  data-active={active}
                  style={{
                    backgroundColor: active
                      ? "var(--hr-selected)"
                      : "var(--hr-bg)",
                  }}
                >
                  {preset.label}
                </button>
              );
            })}
          </div>
          <div className="flex gap-2">
            <input
              value={searchUrlDraft}
              onChange={(e) => setSearchUrlDraft(e.target.value)}
              placeholder="https://www.google.com/search?q={query}"
              className="hr-input h-9 flex-1 px-3 text-xs"
            />
            <button
              type="button"
              onClick={() => {
                const trimmed = searchUrlDraft.trim();
                if (!trimmed) return;
                onUpdateSettings({ web_search_url: trimmed });
                onStatus("URL mesin pencari web disimpan.");
              }}
              className="hr-btn-primary-sm h-9 px-4"
            >
              Simpan
            </button>
          </div>
        </div>

        <div
          className="border-t pt-4"
          style={{ borderColor: "var(--hr-border-subtle)" }}
        >
          <div className="text-sm font-semibold">Lokasi Penyimpanan</div>
          <div
            className="hr-card-inset mt-2 truncate px-3.5 py-2.5 text-xs select-text"
            style={{ color: "var(--hr-text-muted)" }}
            title={appInfo?.vault_path ?? ""}
          >
            {appInfo?.vault_path ?? "…"}
          </div>
        </div>
      </section>

      {/* 2. Portabilitas Data, Paket .hdz & Cadangan Penuh */}
      <section className="hr-card space-y-4 rounded-2xl p-5">
        <div className="flex items-center gap-2 text-sm font-semibold">
          <Package
            className="h-4 w-4"
            style={{ color: "var(--hr-text-muted)" }}
          />
          <span>Ekspor, Paket .hdz & Cadangan</span>
        </div>

        {pendingHdzConflict && (
          <div
            className="hr-card-inset space-y-2.5 rounded-xl p-4 text-xs"
            style={{ borderColor: "var(--hr-amber)" }}
          >
            <div className="font-semibold" style={{ color: "var(--hr-amber)" }}>
              Buku ini sudah ada di perpustakaan
            </div>
            <p style={{ color: "var(--hr-text-muted)" }}>
              Paket <strong>{pendingHdzConflict.book_title}</strong> (
              {pendingHdzConflict.notes_count} catatan,{" "}
              {pendingHdzConflict.bookmarks_count} bookmark,{" "}
              {pendingHdzConflict.vocab_count} kosakata) cocok dengan{" "}
              <strong>{pendingHdzConflict.existing_book_title}</strong>.
            </p>
            <div className="flex flex-wrap gap-2 pt-1">
              <button
                type="button"
                disabled={busy}
                onClick={() =>
                  void executeHdzImport(pendingHdzConflict.source_path, "merge")
                }
                className="hr-btn-primary-sm"
              >
                Gabungkan Catatan
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() =>
                  void executeHdzImport(pendingHdzConflict.source_path, "skip")
                }
                className="hr-pill-btn"
              >
                Lewati
              </button>
              <button
                type="button"
                onClick={() => setPendingHdzConflict(null)}
                className="hr-btn-ghost"
              >
                Batal
              </button>
            </div>
          </div>
        )}

        <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
          <div className="hr-card-inset space-y-3 rounded-xl p-4">
            <div className="text-xs font-semibold">Ekspor & Impor Catatan</div>
            <div className="hr-segment flex-wrap">
              {(["md", "pdf", "html", "json", "csv", "txt"] as const).map(
                (f) => (
                  <button
                    key={f}
                    type="button"
                    onClick={() => setExportFmt(f)}
                    className="hr-segment-btn px-2.5 uppercase"
                    data-active={exportFmt === f}
                  >
                    {f}
                  </button>
                ),
              )}
            </div>
            <div className="flex flex-wrap gap-2 pt-0.5">
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleExportAllAnnotations()}
                className="hr-btn-primary-sm"
              >
                <Download className="h-3.5 w-3.5" />
                <span>Ekspor {exportFmt.toUpperCase()}</span>
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleImportAnnotations()}
                className="hr-pill-btn"
                style={{ color: "var(--hr-text)" }}
              >
                <Upload className="h-3.5 w-3.5" />
                <span>Impor JSON/CSV</span>
              </button>
            </div>
          </div>

          <div className="hr-card-inset space-y-3 rounded-xl p-4">
            <div className="text-xs font-semibold">
              Paket Buku (.hdz) & Cadangan ZIP
            </div>
            <p
              className="text-xs leading-relaxed"
              style={{ color: "var(--hr-text-muted)" }}
            >
              Pindahkan buku beserta sampul, catatan, kosakata, dan gaya dalam
              satu berkas .hdz, atau cadangkan seluruh perpustakaan.
            </p>
            <div className="flex flex-wrap gap-2 pt-0.5">
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleImportHdz()}
                className="hr-btn-primary-sm"
              >
                <Upload className="h-3.5 w-3.5" />
                <span>Impor .hdz</span>
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleFullBackup()}
                className="hr-pill-btn"
                style={{ color: "var(--hr-text)" }}
              >
                <Archive className="h-3.5 w-3.5" />
                <span>Cadangkan</span>
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleRestoreFullBackup()}
                className="hr-pill-btn"
                style={{ color: "var(--hr-amber)" }}
              >
                <RotateCcw className="h-3.5 w-3.5" />
                <span>Pulihkan</span>
              </button>
            </div>
          </div>
        </div>
      </section>

      {/* 3. Titik Pulih (Snapshot) */}
      <section className="hr-card space-y-3.5 rounded-2xl p-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2 text-sm font-semibold">
            <History className="h-4 w-4" style={{ color: "var(--hr-green)" }} />
            <span>Titik Pulih Otomatis</span>
          </div>
          <div className="flex items-center gap-2.5">
            <label
              className="flex items-center gap-2 text-xs"
              style={{ color: "var(--hr-text-muted)" }}
            >
              <span>Batas simpan</span>
              <input
                type="number"
                min={3}
                max={90}
                value={settings.auto_snapshot_limit}
                onChange={(e) =>
                  onUpdateSettings({
                    auto_snapshot_limit: Math.max(
                      3,
                      Math.min(90, Number(e.target.value) || 30),
                    ),
                  })
                }
                className="hr-input h-8 w-16 px-2.5 text-right text-xs tabular-nums"
              />
            </label>
            <button
              type="button"
              disabled={busy}
              onClick={() => void handleCreateSnapshot()}
              className="hr-pill-btn"
              style={{
                backgroundColor: "var(--hr-bg)",
                color: "var(--hr-text)",
              }}
            >
              Buat Titik Pulih
            </button>
          </div>
        </div>

        {snapshots.length === 0 ? (
          <div className="text-xs" style={{ color: "var(--hr-text-faint)" }}>
            Belum ada titik pulih. Salinan harian dibuat otomatis saat aplikasi
            dibuka.
          </div>
        ) : (
          <div className="max-h-52 space-y-1.5 overflow-y-auto">
            {snapshots.map((snap) => (
              <div
                key={snap.file_name}
                className="hr-card-inset flex items-center justify-between gap-3 rounded-xl px-3.5 py-2.5"
              >
                <div className="min-w-0">
                  <div className="truncate text-xs font-medium">
                    {snap.file_name}
                  </div>
                  <div
                    className="mt-0.5 text-[11px] tabular-nums"
                    style={{ color: "var(--hr-text-faint)" }}
                  >
                    {formatBytes(snap.size_bytes)}
                  </div>
                </div>
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void handleRestoreSnapshot(snap.file_name)}
                    className="hr-btn-ghost"
                    style={{ color: "var(--hr-amber)" }}
                  >
                    <RotateCcw className="h-3.5 w-3.5" />
                    <span>Pulihkan</span>
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void handleDeleteSnapshot(snap.file_name)}
                    className="hr-icon-btn"
                    style={{ width: 28, height: 28, color: "var(--hr-red)" }}
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* 4. Font Kustom */}
      <section className="hr-card space-y-3.5 rounded-2xl p-5">
        <div className="flex items-center justify-between gap-3">
          <div className="flex items-center gap-2 text-sm font-semibold">
            <Type className="h-4 w-4" style={{ color: "var(--hr-purple)" }} />
            <span>Font Kustom</span>
          </div>
          <button
            type="button"
            disabled={busy}
            onClick={() => void handleImportFont()}
            className="hr-btn-primary-sm"
          >
            <Upload className="h-3.5 w-3.5" />
            <span>Impor Font</span>
          </button>
        </div>

        {customFonts.length === 0 ? (
          <div className="text-xs" style={{ color: "var(--hr-text-faint)" }}>
            Tambahkan berkas font (.ttf, .otf, .woff, .woff2) untuk digunakan
            saat membaca buku.
          </div>
        ) : (
          <div className="space-y-1.5">
            {customFonts.map((font) => (
              <div
                key={font.id}
                className="hr-card-inset flex items-center justify-between gap-3 rounded-xl px-3.5 py-2.5"
              >
                <div className="min-w-0">
                  <div className="truncate text-xs font-semibold">
                    {font.family_name}
                  </div>
                  <div
                    className="mt-0.5 truncate text-[11px] tabular-nums"
                    style={{ color: "var(--hr-text-faint)" }}
                  >
                    {font.file_name} • {font.format.toUpperCase()} •{" "}
                    {formatBytes(font.file_size)}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => void handleDeleteFont(font)}
                  className="hr-icon-btn"
                  style={{ width: 28, height: 28, color: "var(--hr-red)" }}
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* 5. CSS Kustom Lanjutan (Collapsible) */}
      <details className="hr-card group rounded-2xl p-5">
        <summary className="flex cursor-pointer list-none items-center justify-between text-sm font-semibold">
          <span className="flex items-center gap-2">
            <ChevronRight className="h-4 w-4 transition-transform group-open:rotate-90" />
            <span>CSS Kustom (Lanjutan)</span>
          </span>
          <span
            className="text-xs font-normal"
            style={{ color: "var(--hr-text-faint)" }}
          >
            Opsional
          </span>
        </summary>

        <div className="mt-4 space-y-4">
          <div className="grid grid-cols-1 gap-3.5 md:grid-cols-2">
            <div>
              <div
                className="mb-1.5 text-xs font-medium"
                style={{ color: "var(--hr-text-muted)" }}
              >
                CSS Halaman Buku
              </div>
              <textarea
                rows={5}
                value={bookCssDraft}
                onChange={(e) => setBookCssDraft(e.target.value)}
                placeholder=".hr-book-scope p { hyphens: auto; }"
                className="hr-input font-mono-hr w-full p-3 text-xs"
              />
            </div>
            <div>
              <div
                className="mb-1.5 text-xs font-medium"
                style={{ color: "var(--hr-text-muted)" }}
              >
                CSS Antarmuka Aplikasi
              </div>
              <textarea
                rows={5}
                value={appCssDraft}
                onChange={(e) => setAppCssDraft(e.target.value)}
                placeholder=":root { --hr-accent: #d9b36c; }"
                className="hr-input font-mono-hr w-full p-3 text-xs"
              />
            </div>
          </div>
          <div className="flex justify-end">
            <button
              type="button"
              onClick={() => {
                onUpdateSettings({
                  custom_app_css: appCssDraft,
                  custom_book_css: bookCssDraft,
                });
                onStatus("CSS kustom disimpan dan diterapkan.");
              }}
              className="hr-btn-primary-sm"
            >
              <Save className="h-3.5 w-3.5" />
              <span>Terapkan CSS</span>
            </button>
          </div>
        </div>
      </details>

      <Phase5SettingsSections
        settings={settings}
        onUpdateSettings={onUpdateSettings}
        onStatus={onStatus}
        onAppLockChanged={onAppLockChanged}
        onLockNow={onLockNow}
      />
    </div>
  );
}
