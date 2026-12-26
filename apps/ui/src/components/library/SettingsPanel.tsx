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
import {
  AppLockSettingsCard,
  DictionariesSettingsCard,
  IntegrationsSettingsTab,
  ShortcutsSettingsCard,
  UpdatesSettingsCard,
  NetworkSettingsCard,
} from "./Phase5SettingsSections";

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

type SettingsTab = "general" | "reading" | "data" | "integrations";

const GOAL_PRESET_MINUTES = [15, 30, 45, 60];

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
  desc: string;
  bg: string;
  surface: string;
  fg: string;
}[] = [
  {
    id: "obsidian_dark",
    label: "Obsidian Dark",
    desc: "Nyaman di ruangan redup",
    bg: "#18181a",
    surface: "#202023",
    fg: "#ececef",
  },
  {
    id: "paper_light",
    label: "Paper Light",
    desc: "Terang & bersih seperti kertas",
    bg: "#f6f6f4",
    surface: "#eeeeea",
    fg: "#1c1c1e",
  },
  {
    id: "warm_sepia",
    label: "Warm Sepia",
    desc: "Hangat untuk baca lama",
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
  const [tab, setTab] = useState<SettingsTab>("general");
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

  const isCustomSearchUrl = !WEB_SEARCH_PRESETS.some(
    (p) => p.url === searchUrlDraft,
  );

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
      onStatus(`Gagal memulihkan titik pulih: ${String(err)}`);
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
        onStatus("Impor paket buku dilewati (buku duplikat dipertahankan).");
        return;
      }
      await onRefreshLibrary();
      onStatus(
        `Paket buku berhasil diimpor (${rep.imported_notes} catatan, ${rep.imported_bookmarks} bookmark, ${rep.imported_vocab} kosakata).`,
      );
    } catch (err) {
      onStatus(`Gagal mengimpor paket buku: ${String(err)}`);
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
      onStatus(`Gagal memeriksa paket buku: ${String(err)}`);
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
        "Pulihkan seluruh perpustakaan dari arsip cadangan? Data saat ini akan digantikan setelah cadangan pengaman dibuat.",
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
    <div className="mx-auto max-w-3xl space-y-5 pb-10">
      {/* Header + 4 Clean Single-Word Category Tabs */}
      <div className="space-y-4">
        <div>
          <h1 className="text-xl font-semibold">Pengaturan</h1>
          <p className="mt-1 text-sm" style={{ color: "var(--hr-text-muted)" }}>
            Atur tampilan, alat baca, cadangan data, dan layanan tambahan.
          </p>
        </div>

        <div
          className="hr-segment-full max-w-md"
          style={{ backgroundColor: "var(--hr-surface)" }}
        >
          {(
            [
              { id: "general", label: "Umum" },
              { id: "reading", label: "Baca" },
              { id: "data", label: "Data" },
              { id: "integrations", label: "Integrasi" },
            ] as { id: SettingsTab; label: string }[]
          ).map((t) => (
            <button
              key={t.id}
              type="button"
              onClick={() => setTab(t.id)}
              className="hr-segment-btn"
              data-active={tab === t.id}
            >
              {t.label}
            </button>
          ))}
        </div>
      </div>

      {/* ========================== TAB 1: UMUM ========================== */}
      {tab === "general" && (
        <div className="space-y-4">
          {/* Theme & Daily Reading Goal */}
          <section className="hr-card space-y-5 rounded-2xl p-5">
            <div>
              <div className="text-sm font-semibold">Tema Antarmuka</div>
              <p
                className="mt-0.5 text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Pilih suasana warna ruang kerja dan pustaka Anda.
              </p>
              <div className="mt-3 grid grid-cols-1 gap-2.5 sm:grid-cols-3">
                {THEME_CARDS.map((opt) => {
                  const active = theme === opt.id;
                  return (
                    <button
                      key={opt.id}
                      type="button"
                      onClick={() => onSetTheme(opt.id)}
                      className="flex items-center gap-3 rounded-xl px-3.5 py-3 text-left transition-all"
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
                      <div className="min-w-0">
                        <div className="text-xs font-semibold">{opt.label}</div>
                        <div className="truncate text-[10.5px] opacity-65">
                          {opt.desc}
                        </div>
                      </div>
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Daily Goal with 1-Click Quick Chips */}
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
                  Ditampilkan sebagai progres harian di Statistik Baca.
                </div>
              </div>
              <div className="flex flex-wrap items-center gap-1.5">
                {GOAL_PRESET_MINUTES.map((min) => {
                  const active = settings.daily_goal_minutes === min;
                  return (
                    <button
                      key={min}
                      type="button"
                      onClick={() =>
                        onUpdateSettings({ daily_goal_minutes: min })
                      }
                      className="hr-pill-btn h-8 px-3 text-xs tabular-nums"
                      data-active={active}
                      style={{
                        backgroundColor: active
                          ? "var(--hr-selected)"
                          : "var(--hr-bg)",
                      }}
                    >
                      {min} mnt
                    </button>
                  );
                })}
                <div className="ml-1 flex items-center gap-1.5">
                  <input
                    type="number"
                    min={5}
                    max={600}
                    step={5}
                    value={settings.daily_goal_minutes}
                    onChange={(e) =>
                      onUpdateSettings({
                        daily_goal_minutes: Math.max(
                          5,
                          Number(e.target.value) || 30,
                        ),
                      })
                    }
                    aria-label="Target baca harian dalam menit"
                    className="hr-input h-8 w-16 px-2.5 text-right text-xs tabular-nums"
                  />
                  <span
                    className="text-xs"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    mnt
                  </span>
                </div>
              </div>
            </div>

            {/* Web Search Engine with Progressive Disclosure for Custom Address */}
            <div
              className="space-y-3 border-t pt-4"
              style={{ borderColor: "var(--hr-border-subtle)" }}
            >
              <div>
                <div className="flex items-center gap-2 text-sm font-semibold">
                  <Globe
                    className="h-4 w-4"
                    style={{ color: "var(--hr-text-muted)" }}
                  />
                  <span>Pencarian Web</span>
                </div>
                <p
                  className="mt-0.5 text-xs"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Dipakai saat Anda memilih “Cari di web” pada kata di dalam
                  buku.
                </p>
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
                        onStatus(`Pencarian web diatur ke ${preset.label}.`);
                      }}
                      className="hr-pill-btn h-8 px-3 text-xs"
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

              <details
                open={isCustomSearchUrl}
                className="group text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                <summary className="inline-flex cursor-pointer list-none items-center gap-1 text-[11px] hover:underline">
                  <ChevronRight className="h-3 w-3 transition-transform group-open:rotate-90" />
                  <span>Gunakan alamat pencari lain</span>
                </summary>
                <div className="mt-2 flex gap-2">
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
                      onStatus("Alamat pencarian web disimpan.");
                    }}
                    className="hr-btn-primary-sm h-9 px-4"
                  >
                    Simpan
                  </button>
                </div>
              </details>
            </div>
          </section>

          {/* App Lock (Compact switch-gated card) */}
          <AppLockSettingsCard
            onStatus={onStatus}
            onAppLockChanged={onAppLockChanged}
            onLockNow={onLockNow}
          />

          {/* App Updates */}
          <NetworkSettingsCard />
          <UpdatesSettingsCard
            settings={settings}
            onUpdateSettings={onUpdateSettings}
            onStatus={onStatus}
          />
        </div>
      )}

      {/* ========================== TAB 2: BACA ========================== */}
      {tab === "reading" && (
        <div className="space-y-4">
          {/* Custom Fonts */}
          <section className="hr-card space-y-3.5 rounded-2xl p-5">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <div className="flex items-center gap-2 text-sm font-semibold">
                  <Type
                    className="h-4 w-4"
                    style={{ color: "var(--hr-text-muted)" }}
                  />
                  <span>Font Kustom</span>
                </div>
                <p
                  className="mt-0.5 text-xs"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Tambahkan jenis huruf favorit Anda untuk dipakai saat membaca.
                </p>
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
              <div
                className="hr-card-inset rounded-xl p-3.5 text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Belum ada font tambahan. Mendukung berkas .ttf, .otf, .woff, dan
                .woff2.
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
                      title="Hapus font"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </div>
                ))}
              </div>
            )}
          </section>

          {/* Offline Dictionaries */}
          <DictionariesSettingsCard onStatus={onStatus} />

          {/* Keyboard Shortcuts (Collapsible) */}
          <ShortcutsSettingsCard
            settings={settings}
            onUpdateSettings={onUpdateSettings}
            onStatus={onStatus}
          />

          {/* Advanced Custom Styles (Collapsible, zero technical jargon) */}
          <details className="hr-card group rounded-2xl p-5">
            <summary className="flex cursor-pointer list-none items-center justify-between text-sm font-semibold">
              <span className="flex items-center gap-2">
                <ChevronRight className="h-4 w-4 transition-transform group-open:rotate-90" />
                <span>Gaya Tampilan Lanjutan</span>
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
                    Gaya halaman buku
                  </div>
                  <textarea
                    rows={4}
                    value={bookCssDraft}
                    onChange={(e) => setBookCssDraft(e.target.value)}
                    placeholder="Aturan tampilan khusus untuk isi buku…"
                    className="hr-input font-mono-hr w-full p-3 text-xs"
                  />
                </div>
                <div>
                  <div
                    className="mb-1.5 text-xs font-medium"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    Gaya ruang kerja aplikasi
                  </div>
                  <textarea
                    rows={4}
                    value={appCssDraft}
                    onChange={(e) => setAppCssDraft(e.target.value)}
                    placeholder="Aturan tampilan khusus untuk aplikasi…"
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
                    onStatus("Gaya tampilan lanjutan disimpan dan diterapkan.");
                  }}
                  className="hr-btn-primary-sm"
                >
                  <Save className="h-3.5 w-3.5" />
                  <span>Simpan Gaya</span>
                </button>
              </div>
            </div>
          </details>
        </div>
      )}

      {/* ========================== TAB 3: DATA ========================== */}
      {tab === "data" && (
        <div className="space-y-4">
          {/* Backup, Book Packages & Notes Export */}
          <section className="hr-card space-y-4 rounded-2xl p-5">
            <div className="flex items-center gap-2 text-sm font-semibold">
              <Package
                className="h-4 w-4"
                style={{ color: "var(--hr-text-muted)" }}
              />
              <span>Cadangan &amp; Ekspor Data</span>
            </div>

            {pendingHdzConflict && (
              <div
                className="hr-card-inset space-y-2.5 rounded-xl p-4 text-xs"
                style={{ borderColor: "var(--hr-amber)" }}
              >
                <div
                  className="font-semibold"
                  style={{ color: "var(--hr-amber)" }}
                >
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
                      void executeHdzImport(
                        pendingHdzConflict.source_path,
                        "merge",
                      )
                    }
                    className="hr-btn-primary-sm"
                  >
                    Gabungkan Catatan
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() =>
                      void executeHdzImport(
                        pendingHdzConflict.source_path,
                        "skip",
                      )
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
                <div>
                  <div className="text-xs font-semibold">
                    Cadangan Perpustakaan &amp; Paket Buku
                  </div>
                  <p
                    className="mt-1 text-xs leading-relaxed"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    Simpan seluruh koleksi, sampul, dan catatan dalam satu arsip
                    cadangan atau pindahkan buku satuan (.hdz).
                  </p>
                </div>
                <div className="flex flex-wrap gap-2 pt-0.5">
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void handleFullBackup()}
                    className="hr-btn-primary-sm"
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
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void handleImportHdz()}
                    className="hr-pill-btn"
                    style={{ color: "var(--hr-text)" }}
                  >
                    <Upload className="h-3.5 w-3.5" />
                    <span>Impor Paket Buku</span>
                  </button>
                </div>
              </div>

              <div className="hr-card-inset space-y-3 rounded-xl p-4">
                <div className="text-xs font-semibold">
                  Ekspor &amp; Impor Catatan
                </div>
                <div
                  className="hr-segment-full"
                  style={{ backgroundColor: "var(--hr-surface)" }}
                >
                  {(["md", "pdf", "html", "json", "csv", "txt"] as const).map(
                    (f) => (
                      <button
                        key={f}
                        type="button"
                        onClick={() => setExportFmt(f)}
                        className="hr-segment-btn text-[11px] uppercase"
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
                    <span>Impor Catatan</span>
                  </button>
                </div>
              </div>
            </div>
          </section>

          {/* Auto Restore Points */}
          <section className="hr-card space-y-3.5 rounded-2xl p-5">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <div className="flex items-center gap-2 text-sm font-semibold">
                  <History
                    className="h-4 w-4"
                    style={{ color: "var(--hr-green)" }}
                  />
                  <span>Titik Pulih Otomatis</span>
                </div>
                <p
                  className="mt-0.5 text-xs"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Salinan pengaman harian dibuat otomatis saat aplikasi dibuka.
                </p>
              </div>
              <div className="flex items-center gap-2.5">
                <label
                  className="flex items-center gap-2 text-xs"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  <span>Simpan maks</span>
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
                  Buat Sekarang
                </button>
              </div>
            </div>

            {snapshots.length === 0 ? (
              <div
                className="hr-card-inset rounded-xl p-3.5 text-xs"
                style={{ color: "var(--hr-text-faint)" }}
              >
                Belum ada titik pulih tersimpan.
              </div>
            ) : (
              <div className="max-h-56 space-y-1.5 overflow-y-auto">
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
                        onClick={() =>
                          void handleRestoreSnapshot(snap.file_name)
                        }
                        className="hr-btn-ghost"
                        style={{ color: "var(--hr-amber)" }}
                      >
                        <RotateCcw className="h-3.5 w-3.5" />
                        <span>Pulihkan</span>
                      </button>
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() =>
                          void handleDeleteSnapshot(snap.file_name)
                        }
                        className="hr-icon-btn"
                        style={{
                          width: 28,
                          height: 28,
                          color: "var(--hr-red)",
                        }}
                        title="Hapus titik pulih"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </section>

          {/* Local Storage Location */}
          <section className="hr-card rounded-2xl p-5">
            <div className="text-sm font-semibold">Lokasi Penyimpanan</div>
            <p
              className="mt-0.5 text-xs"
              style={{ color: "var(--hr-text-muted)" }}
            >
              Folder tempat buku, sampul, dan basis data perpustakaan disimpan
              di perangkat ini.
            </p>
            <div
              className="hr-card-inset mt-2.5 truncate rounded-xl px-3.5 py-2.5 text-xs select-text"
              style={{ color: "var(--hr-text-muted)" }}
              title={appInfo?.vault_path ?? ""}
            >
              {appInfo?.vault_path ?? "…"}
            </div>
          </section>
        </div>
      )}

      {/* ======================== TAB 4: INTEGRASI ======================== */}
      {tab === "integrations" && (
        <IntegrationsSettingsTab onStatus={onStatus} />
      )}
    </div>
  );
}
