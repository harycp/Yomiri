import {stopTransfers} from "../../store/useTransfers";
import {edit,updateDiscovery,clearDiscovery} from "../../store/useDiscovery";
import { tr, appLocale, APP_LANGUAGES, type Message } from "../../lib/i18n";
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
  desc: Message;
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
        onStatus(tr("Titik pulih dibuat: {0}", snap.file_name));
        await loadSnapshots();
      }
    } finally {
      setBusy(false);
    }
  };

  const handleRestoreSnapshot = async (fileName: string) => {
    if (
      !window.confirm(
        tr(
          "Pulihkan perpustakaan dari titik pulih {0}? Cadangan pengaman akan dibuat otomatis terlebih dahulu.",
          fileName,
        ),
      )
    ) {
      return;
    }
    setBusy(true);
    try {
      await restoreSnapshot(fileName);
      stopTransfers();clearDiscovery();
      await Promise.all([
        loadSnapshots(),
        onRefreshLibrary(),
        onRefreshFonts(),
      ]);
      onStatus(tr("Perpustakaan dipulihkan dari {0}.", fileName));
    } catch (err) {
      onStatus(tr("Gagal memulihkan titik pulih: {0}", String(err)));
    } finally {
      setBusy(false);
    }
  };

  const handleDeleteSnapshot = async (fileName: string) => {
    await deleteSnapshot(fileName);
    await loadSnapshots();
    onStatus(tr("Titik pulih {0} dihapus.", fileName));
  };

  const handleImportFont = async () => {
    setBusy(true);
    try {
      const added = await pickAndImportFont();
      if (added) {
        await onRefreshFonts();
        onStatus(tr('Font "{0}" berhasil ditambahkan.', added.family_name));
      }
    } catch (err) {
      onStatus(tr("Gagal mengimpor font: {0}", String(err)));
    } finally {
      setBusy(false);
    }
  };

  const handleDeleteFont = async (font: CustomFont) => {
    await deleteCustomFont(font.id);
    await onRefreshFonts();
    onStatus(tr('Font "{0}" dihapus.', font.family_name));
  };

  const handleExportAllAnnotations = async () => {
    setBusy(true);
    try {
      const count = await exportAnnotations(exportFmt, null, false);
      if (count !== null) {
        onStatus(
          tr("{0} catatan diekspor ke {1}.", count, exportFmt.toUpperCase()),
        );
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
          tr(
            "Impor catatan: {0} masuk, {1} duplikat dilewati.",
            rep.imported_notes,
            rep.skipped_duplicates,
          ),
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
        onStatus(
          tr("Impor paket buku dilewati (buku duplikat dipertahankan)."),
        );
        return;
      }
      await onRefreshLibrary();
      onStatus(
        tr(
          "Paket buku berhasil diimpor ({0} catatan, {1} bookmark, {2} kosakata).",
          rep.imported_notes,
          rep.imported_bookmarks,
          rep.imported_vocab,
        ),
      );
    } catch (err) {
      onStatus(tr("Gagal mengimpor paket buku: {0}", String(err)));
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
      onStatus(tr("Gagal memeriksa paket buku: {0}", String(err)));
    } finally {
      setBusy(false);
    }
  };

  const handleFullBackup = async () => {
    setBusy(true);
    try {
      const bytes = await exportFullBackup();
      if (bytes !== null) {
        onStatus(
          tr("Cadangan perpustakaan disimpan ({0}).", formatBytes(bytes)),
        );
      }
    } catch (err) {
      onStatus(tr("Gagal membuat cadangan penuh: {0}", String(err)));
    } finally {
      setBusy(false);
    }
  };

  const handleRestoreFullBackup = async () => {
    if (
      !window.confirm(
        tr(
          "Pulihkan seluruh perpustakaan dari arsip cadangan? Data saat ini akan digantikan setelah cadangan pengaman dibuat.",
        ),
      )
    ) {
      return;
    }
    setBusy(true);
    try {
      const ok = await pickAndRestoreFullBackup();
      if (ok) {
        stopTransfers();clearDiscovery();
        await Promise.all([
          loadSnapshots(),
          onRefreshLibrary(),
          onRefreshFonts(),
        ]);
        onStatus(tr("Cadangan penuh berhasil dipulihkan."));
      }
    } catch (err) {
      onStatus(tr("Gagal memulihkan cadangan penuh: {0}", String(err)));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="mx-auto max-w-3xl space-y-5 pb-10">
      {/* Header + 4 Clean Single-Word Category Tabs */}
      <div className="space-y-4">
        <div>
          <h1 className="text-[20px] font-semibold md:text-xl">
            {tr("Pengaturan")}
          </h1>
          <p
            className="mt-1 hidden text-sm md:block"
            style={{ color: "var(--hr-text-muted)" }}
          >
            {tr(
              "Atur tampilan, alat baca, cadangan data, dan layanan tambahan.",
            )}
          </p>
        </div>

        <div
          className="hr-segment-full max-w-md"
          style={{ backgroundColor: "var(--hr-surface)" }}
        >
          {(
            [
              { id: "general", label: tr("Umum") },
              { id: "reading", label: tr("Baca") },
              { id: "data", label: "Data" },
              { id: "integrations", label: tr("Integrasi") },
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
            <div role="group" aria-labelledby="app-language">
              <div id="app-language" className="text-sm font-semibold">
                {tr("Bahasa aplikasi")}
              </div>
              <div className="hr-segment-full mt-3 max-w-sm">
                {APP_LANGUAGES.map(({ id, name }) => (
                  <button
                    key={id}
                    type="button"
                    lang={id}
                    className="hr-segment-btn"
                    data-active={id === appLocale}
                    aria-pressed={id === appLocale}
                    onClick={() => {
                      if (id !== appLocale) onUpdateSettings({ locale: id });
                    }}
                  >
                    {name}
                  </button>
                ))}
              </div>
            </div>
            <div>
              <div className="text-sm font-semibold">
                {tr("Tema Antarmuka")}
              </div>
              <p
                className="mt-0.5 text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {tr("Pilih suasana warna ruang kerja dan pustaka Anda.")}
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
                          {tr(opt.desc)}
                        </div>
                      </div>
                    </button>
                  );
                })}
              </div>
            </div>

            <label className="flex min-h-11 cursor-pointer items-center justify-between gap-3 border-t border-[var(--hr-border-subtle)] pt-4 text-sm font-semibold">
              {tr("Lanjut membaca di pustaka")}
              <button type="button" role="switch" className="hr-switch"
                aria-label={tr("Lanjut membaca di pustaka")}
                aria-checked={settings.show_continue_reading !== false}
                onClick={() => onUpdateSettings({show_continue_reading: settings.show_continue_reading === false})}>
                <span className="hr-switch-thumb" />
              </button>
            </label>

            <button className="hr-btn-ghost" onClick={()=>{updateDiscovery({skip:[]});void edit({kind:"reset"})}}>{tr("Pulihkan pilihan bacaan")}</button>
            {/* Daily Goal with 1-Click Quick Chips */}
            <div
              className="flex flex-wrap items-center justify-between gap-3 border-t pt-4"
              style={{ borderColor: "var(--hr-border-subtle)" }}
            >
              <div>
                <div className="text-sm font-semibold">
                  {tr("Target Baca Harian")}
                </div>
                <div
                  className="mt-0.5 text-xs"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {tr("Ditampilkan sebagai progres harian di Statistik Baca.")}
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
                      {min} {tr("mnt")}
                    </button>
                  );
                })}
                <div className="ml-1 flex items-center gap-1.5">
                  <input
                    type="number"
                    min={0}
                    max={1440}
                    step={1}
                    value={settings.daily_goal_minutes}
                    onChange={(e) =>
                      onUpdateSettings({
                        daily_goal_minutes: Math.min(1440, Math.max(0, Math.floor(Number(e.target.value)))),
                      })
                    }
                    aria-label={tr("Target baca harian dalam menit")}
                    className="hr-input h-8 w-16 px-2.5 text-right text-xs tabular-nums"
                  />
                  <span
                    className="text-xs"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    {tr("mnt")}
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
                  <span>{tr("Pencarian Web")}</span>
                </div>
                <p
                  className="mt-0.5 text-xs"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {tr(
                    "Dipakai saat Anda memilih “Cari di web” pada kata di dalam buku.",
                  )}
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
                        onStatus(
                          tr("Pencarian web diatur ke {0}.", preset.label),
                        );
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
                  <span>{tr("Gunakan alamat pencari lain")}</span>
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
                      onStatus(tr("Alamat pencarian web disimpan."));
                    }}
                    className="hr-btn-primary-sm h-9 px-4"
                  >
                    {tr("Simpan")}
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
                  <span>{tr("Font Kustom")}</span>
                </div>
                <p
                  className="mt-0.5 text-xs"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {tr(
                    "Tambahkan jenis huruf favorit Anda untuk dipakai saat membaca.",
                  )}
                </p>
              </div>
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleImportFont()}
                className="hr-btn-primary-sm"
              >
                <Upload className="h-3.5 w-3.5" />
                <span>{tr("Impor Font")}</span>
              </button>
            </div>

            {customFonts.length === 0 ? (
              <div
                className="hr-card-inset rounded-xl p-3.5 text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {tr(
                  "Belum ada font tambahan. Mendukung berkas .ttf, .otf, .woff, dan .woff2.",
                )}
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
                      title={tr("Hapus font")}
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
                <span>{tr("Gaya Tampilan Lanjutan")}</span>
              </span>
              <span
                className="text-xs font-normal"
                style={{ color: "var(--hr-text-faint)" }}
              >
                {tr("Opsional")}
              </span>
            </summary>

            <div className="mt-4 space-y-4">
              <div className="grid grid-cols-1 gap-3.5 md:grid-cols-2">
                <div>
                  <div
                    className="mb-1.5 text-xs font-medium"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    {tr("Gaya halaman buku")}
                  </div>
                  <textarea
                    rows={4}
                    value={bookCssDraft}
                    onChange={(e) => setBookCssDraft(e.target.value)}
                    placeholder={tr("Aturan tampilan khusus untuk isi buku…")}
                    className="hr-input font-mono-hr w-full p-3 text-xs"
                  />
                </div>
                <div>
                  <div
                    className="mb-1.5 text-xs font-medium"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    {tr("Gaya ruang kerja aplikasi")}
                  </div>
                  <textarea
                    rows={4}
                    value={appCssDraft}
                    onChange={(e) => setAppCssDraft(e.target.value)}
                    placeholder={tr("Aturan tampilan khusus untuk aplikasi…")}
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
                    onStatus(
                      tr("Gaya tampilan lanjutan disimpan dan diterapkan."),
                    );
                  }}
                  className="hr-btn-primary-sm"
                >
                  <Save className="h-3.5 w-3.5" />
                  <span>{tr("Simpan Gaya")}</span>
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
              <span>{tr("Cadangan & Ekspor Data")}</span>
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
                  {tr("Buku ini sudah ada di perpustakaan")}
                </div>
                <p style={{ color: "var(--hr-text-muted)" }}>
                  {tr("Paket")} <strong>{pendingHdzConflict.book_title}</strong>{" "}
                  ({pendingHdzConflict.notes_count} {tr("catatan,")}{" "}
                  {pendingHdzConflict.bookmarks_count} {tr("bookmark,")}{" "}
                  {pendingHdzConflict.vocab_count}{" "}
                  {tr("kosakata) cocok dengan")}{" "}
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
                    {tr("Gabungkan Catatan")}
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
                    {tr("Lewati")}
                  </button>
                  <button
                    type="button"
                    onClick={() => setPendingHdzConflict(null)}
                    className="hr-btn-ghost"
                  >
                    {tr("Batal")}
                  </button>
                </div>
              </div>
            )}

            <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
              <div className="hr-card-inset space-y-3 rounded-xl p-4">
                <div>
                  <div className="text-xs font-semibold">
                    {tr("Cadangan Perpustakaan & Paket Buku")}
                  </div>
                  <p
                    className="mt-1 text-xs leading-relaxed"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    {tr(
                      "Simpan seluruh koleksi, sampul, dan catatan dalam satu arsip cadangan atau pindahkan buku satuan (.hdz).",
                    )}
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
                    <span>{tr("Cadangkan")}</span>
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void handleRestoreFullBackup()}
                    className="hr-pill-btn"
                    style={{ color: "var(--hr-amber)" }}
                  >
                    <RotateCcw className="h-3.5 w-3.5" />
                    <span>{tr("Pulihkan")}</span>
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void handleImportHdz()}
                    className="hr-pill-btn"
                    style={{ color: "var(--hr-text)" }}
                  >
                    <Upload className="h-3.5 w-3.5" />
                    <span>{tr("Impor Paket Buku")}</span>
                  </button>
                </div>
              </div>

              <div className="hr-card-inset space-y-3 rounded-xl p-4">
                <div className="text-xs font-semibold">
                  {tr("Ekspor & Impor Catatan")}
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
                    <span>
                      {tr("Ekspor")} {exportFmt.toUpperCase()}
                    </span>
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void handleImportAnnotations()}
                    className="hr-pill-btn"
                    style={{ color: "var(--hr-text)" }}
                  >
                    <Upload className="h-3.5 w-3.5" />
                    <span>{tr("Impor Catatan")}</span>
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
                  <span>{tr("Titik Pulih Otomatis")}</span>
                </div>
                <p
                  className="mt-0.5 text-xs"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {tr(
                    "Salinan pengaman harian dibuat otomatis saat aplikasi dibuka.",
                  )}
                </p>
              </div>
              <div className="flex items-center gap-2.5">
                <label
                  className="flex items-center gap-2 text-xs"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  <span>{tr("Simpan maks")}</span>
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
                  {tr("Buat Sekarang")}
                </button>
              </div>
            </div>

            {snapshots.length === 0 ? (
              <div
                className="hr-card-inset rounded-xl p-3.5 text-xs"
                style={{ color: "var(--hr-text-faint)" }}
              >
                {tr("Belum ada titik pulih tersimpan.")}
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
                        <span>{tr("Pulihkan")}</span>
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
                        title={tr("Hapus titik pulih")}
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
            <div className="text-sm font-semibold">
              {tr("Lokasi Penyimpanan")}
            </div>
            <p
              className="mt-0.5 text-xs"
              style={{ color: "var(--hr-text-muted)" }}
            >
              {tr(
                "Folder tempat buku, sampul, dan basis data perpustakaan disimpan di perangkat ini.",
              )}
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
