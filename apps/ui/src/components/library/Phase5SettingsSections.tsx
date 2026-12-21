import { useCallback, useEffect, useState } from "react";
import {
  ArrowDownCircle,
  BookMarked,
  Check,
  ExternalLink,
  FolderOpen,
  Keyboard,
  Layers,
  Loader2,
  Lock,
  Plus,
  RefreshCw,
  RotateCcw,
  Save,
  Trash2,
  Unlock,
} from "lucide-react";
import {
  SHORTCUT_ACTIONS,
  type ShortcutActionId,
  findShortcutConflict,
  formatBindingLabel,
  getEffectiveBindings,
  recordKeyEvent,
} from "../../lib/shortcuts";
import {
  type AppLockMode,
  type AppLockStatus,
  type IntegrationsConfigView,
  type KoreaderConfigView,
  type LocalDictionary,
  type UpdateCheckResult,
  type UserSettings,
  checkAppUpdates,
  configureAppLock,
  deleteLocalDictionary,
  disableAppLock,
  getAppLockStatus,
  getIntegrationsConfig,
  getKoreaderConfig,
  listLocalDictionaries,
  openExternalUrl,
  pickAndImportDictionary,
  pickObsidianFolder,
  registerKoreaderAccount,
  saveIntegrationsConfig,
  saveKoreaderConfig,
  syncKoreaderProgress,
  syncObsidianNow,
  testAnkiConnection,
  testKoreaderConnection,
  toggleLocalDictionary,
} from "../../lib/tauri";

interface Phase5SettingsSectionsProps {
  settings: UserSettings;
  onUpdateSettings: (patch: Partial<UserSettings>) => void;
  onStatus: (msg: string) => void;
  onAppLockChanged?: (status: AppLockStatus) => void;
  onLockNow?: () => void;
}

export function Phase5SettingsSections({
  settings,
  onUpdateSettings,
  onStatus,
  onAppLockChanged,
  onLockNow,
}: Phase5SettingsSectionsProps) {
  // 1. Local Dictionaries
  const [dicts, setDicts] = useState<LocalDictionary[]>([]);
  const [importingDict, setImportingDict] = useState(false);

  // 2. Integrations (Obsidian / Markdown Folder & Anki)
  const [intCfg, setIntCfg] = useState<IntegrationsConfigView | null>(null);
  const [ankiKeyDraft, setAnkiKeyDraft] = useState("");
  const [syncingObsidian, setSyncingObsidian] = useState(false);
  const [testingAnki, setTestingAnki] = useState(false);

  // 3. KOReader Progress Sync
  const [koCfg, setKoCfg] = useState<KoreaderConfigView | null>(null);
  const [koPassDraft, setKoPassDraft] = useState("");
  const [busyKo, setBusyKo] = useState(false);

  // 4. Custom Keyboard Shortcuts
  const [recordingAction, setRecordingAction] =
    useState<ShortcutActionId | null>(null);

  // 5. App Lock
  const [lockStatus, setLockStatus] = useState<AppLockStatus | null>(null);
  const [lockMode, setLockMode] = useState<AppLockMode>("pin");
  const [lockStartup, setLockStartup] = useState(true);
  const [lockIdleMin, setLockIdleMin] = useState(0);
  const [newSecret, setNewSecret] = useState("");
  const [curSecret, setCurSecret] = useState("");
  const [busyLock, setBusyLock] = useState(false);

  // 6. Updates
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateResult, setUpdateResult] = useState<UpdateCheckResult | null>(
    null,
  );

  const loadAll = useCallback(async () => {
    const [dList, iCfg, kCfg, lStat] = await Promise.all([
      listLocalDictionaries().catch(() => []),
      getIntegrationsConfig().catch(() => null),
      getKoreaderConfig().catch(() => null),
      getAppLockStatus().catch(() => null),
    ]);
    setDicts(dList);
    if (iCfg) setIntCfg(iCfg);
    if (kCfg) setKoCfg(kCfg);
    if (lStat) {
      setLockStatus(lStat);
      setLockMode(lStat.mode);
      setLockStartup(lStat.lock_on_startup);
      setLockIdleMin(lStat.idle_timeout_minutes);
    }
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  // Shortcut recorder capture listener
  useEffect(() => {
    if (!recordingAction) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") {
        setRecordingAction(null);
        return;
      }
      const binding = recordKeyEvent(e);
      if (!binding) return;
      const conflict = findShortcutConflict(
        binding,
        recordingAction,
        settings.shortcuts,
      );
      if (conflict) {
        onStatus(
          `Tombol ${formatBindingLabel(binding)} sudah dipakai oleh "${conflict.label}".`,
        );
        setRecordingAction(null);
        return;
      }
      const prev = getEffectiveBindings(recordingAction, settings.shortcuts);
      const nextList = prev.includes(binding) ? prev : [...prev, binding];
      onUpdateSettings({
        shortcuts: { ...(settings.shortcuts ?? {}), [recordingAction]: nextList },
      });
      onStatus(`Pintasan ${formatBindingLabel(binding)} ditambahkan.`);
      setRecordingAction(null);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onStatus, onUpdateSettings, recordingAction, settings.shortcuts]);

  const handleImportDict = async () => {
    if (importingDict) return;
    setImportingDict(true);
    try {
      const added = await pickAndImportDictionary();
      if (added) {
        setDicts((prev) => [...prev, added]);
        onStatus(
          `Kamus "${added.name}" berhasil ditambahkan (${added.entry_count.toLocaleString("id-ID")} entri).`,
        );
      }
    } catch (err) {
      onStatus(String(err));
    } finally {
      setImportingDict(false);
    }
  };

  const handleSaveIntegrations = async () => {
    if (!intCfg) return;
    try {
      const saved = await saveIntegrationsConfig(
        {
          obsidian_enabled: intCfg.obsidian_enabled,
          obsidian_folder: intCfg.obsidian_folder,
          obsidian_auto_sync: intCfg.obsidian_auto_sync,
          obsidian_include_frontmatter: intCfg.obsidian_include_frontmatter,
          anki_enabled: intCfg.anki_enabled,
          anki_url: intCfg.anki_url,
          anki_deck_name: intCfg.anki_deck_name,
          anki_vocab_deck_name: intCfg.anki_vocab_deck_name,
        },
        ankiKeyDraft.trim() ? ankiKeyDraft.trim() : null,
      );
      setIntCfg(saved);
      setAnkiKeyDraft("");
      onStatus("Pengaturan ekspor catatan disimpan.");
    } catch (err) {
      onStatus(String(err));
    }
  };

  const handleSaveKoreader = async () => {
    if (!koCfg) return;
    setBusyKo(true);
    try {
      const saved = await saveKoreaderConfig(
        {
          enabled: koCfg.enabled,
          server_url: koCfg.server_url,
          username: koCfg.username,
          auto_sync: koCfg.auto_sync,
          last_synced_at: koCfg.last_synced_at,
        },
        koPassDraft ? koPassDraft : null,
      );
      setKoCfg(saved);
      setKoPassDraft("");
      onStatus("Pengaturan sinkronisasi KOReader disimpan.");
    } catch (err) {
      onStatus(String(err));
    } finally {
      setBusyKo(false);
    }
  };

  const handleConfigureLock = async () => {
    setBusyLock(true);
    try {
      const st = await configureAppLock({
        mode: lockMode,
        newSecret: newSecret.trim() || null,
        currentSecret: curSecret.trim() || null,
        lockOnStartup: lockStartup,
        idleTimeoutMinutes: lockIdleMin,
      });
      setLockStatus(st);
      setNewSecret("");
      setCurSecret("");
      onAppLockChanged?.(st);
      onStatus("Kunci aplikasi berhasil diperbarui.");
    } catch (err) {
      onStatus(String(err));
    } finally {
      setBusyLock(false);
    }
  };

  const handleDisableLock = async () => {
    if (!curSecret.trim()) {
      onStatus("Masukkan PIN atau kata sandi saat ini untuk menonaktifkan kunci.");
      return;
    }
    setBusyLock(true);
    try {
      const st = await disableAppLock(curSecret.trim());
      setLockStatus(st);
      setCurSecret("");
      setNewSecret("");
      onAppLockChanged?.(st);
      onStatus("Kunci aplikasi dinonaktifkan.");
    } catch (err) {
      onStatus(String(err));
    } finally {
      setBusyLock(false);
    }
  };

  const handleCheckUpdates = async () => {
    setCheckingUpdate(true);
    try {
      const res = await checkAppUpdates(
        settings.update_channel === "prerelease",
      );
      setUpdateResult(res);
      onStatus(
        res.has_update
          ? `Versi baru ${res.latest_version} tersedia.`
          : `Aplikasi sudah menggunakan versi terbaru (${res.current_version}).`,
      );
    } catch (err) {
      onStatus(String(err));
    } finally {
      setCheckingUpdate(false);
    }
  };

  return (
    <div className="space-y-5">
      {/* 1. Kamus Lokal */}
      <section className="hr-card space-y-4 rounded-2xl p-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="flex items-center gap-2 text-sm font-semibold">
              <BookMarked className="h-4 w-4" />
              <span>Kamus Lokal</span>
            </h2>
            <p
              className="mt-0.5 text-xs"
              style={{ color: "var(--hr-text-muted)" }}
            >
              Tambahkan berkas kamus MDict (.mdx) atau StarDict (.ifo) agar arti
              kata bisa dibuka langsung tanpa internet.
            </p>
          </div>
          <button
            type="button"
            disabled={importingDict}
            onClick={() => void handleImportDict()}
            className="hr-btn-primary-sm disabled:opacity-50"
          >
            {importingDict ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Plus className="h-3.5 w-3.5" />
            )}
            <span>{importingDict ? "Mengimpor…" : "Tambah Kamus"}</span>
          </button>
        </div>

        {dicts.length === 0 ? (
          <div
            className="hr-card-inset p-3.5 text-xs"
            style={{ color: "var(--hr-text-muted)" }}
          >
            Belum ada kamus lokal terpasang. Berkas pendamping (gambar, suara,
            indeks) di folder yang sama akan ikut disalin otomatis.
          </div>
        ) : (
          <div className="space-y-2">
            {dicts.map((d) => (
              <div
                key={d.id}
                className="hr-card-inset flex items-center justify-between gap-3 px-3.5 py-2.5"
              >
                <label className="flex min-w-0 flex-1 cursor-pointer items-center gap-3">
                  <input
                    type="checkbox"
                    checked={d.enabled}
                    onChange={(e) => {
                      const next = e.target.checked;
                      setDicts((prev) =>
                        prev.map((x) =>
                          x.id === d.id ? { ...x, enabled: next } : x,
                        ),
                      );
                      void toggleLocalDictionary(d.id, next);
                    }}
                  />
                  <div className="min-w-0">
                    <div className="truncate text-[13px] font-medium">
                      {d.name}
                    </div>
                    <div
                      className="text-[11px] tabular-nums"
                      style={{ color: "var(--hr-text-faint)" }}
                    >
                      {d.format === "mdx" ? "MDict" : "StarDict"} ·{" "}
                      {d.entry_count.toLocaleString("id-ID")} entri
                    </div>
                  </div>
                </label>
                <button
                  type="button"
                  onClick={() => {
                    void deleteLocalDictionary(d.id).then(() => {
                      setDicts((prev) => prev.filter((x) => x.id !== d.id));
                      onStatus(`Kamus "${d.name}" dihapus.`);
                    });
                  }}
                  className="hr-icon-btn"
                  style={{ width: 28, height: 28, color: "var(--hr-red)" }}
                  title="Hapus kamus"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* 2. Ekspor ke Folder Catatan (Obsidian / Markdown) & Anki */}
      {intCfg && (
        <section className="hr-card space-y-4 rounded-2xl p-5">
          <div>
            <h2 className="flex items-center gap-2 text-sm font-semibold">
              <Layers className="h-4 w-4" />
              <span>Integrasi Catatan (Obsidian & Anki)</span>
            </h2>
            <p
              className="mt-0.5 text-xs"
              style={{ color: "var(--hr-text-muted)" }}
            >
              Simpan catatan buku otomatis ke folder Markdown / Obsidian atau
              kirim kartu belajar langsung ke aplikasi Anki lokal.
            </p>
          </div>

          {/* Obsidian / Markdown folder */}
          <div className="hr-card-inset space-y-3 p-4">
            <div className="flex items-center justify-between gap-2">
              <span className="text-[13px] font-semibold">
                Folder Catatan Markdown / Obsidian
              </span>
              <label className="flex cursor-pointer items-center gap-2 text-xs">
                <input
                  type="checkbox"
                  checked={intCfg.obsidian_enabled}
                  onChange={(e) =>
                    setIntCfg({ ...intCfg, obsidian_enabled: e.target.checked })
                  }
                />
                <span>Aktifkan</span>
              </label>
            </div>

            <div className="flex gap-2">
              <input
                type="text"
                value={intCfg.obsidian_folder}
                onChange={(e) =>
                  setIntCfg({ ...intCfg, obsidian_folder: e.target.value })
                }
                placeholder="Pilih folder tujuan berkas .md…"
                className="hr-input h-9 flex-1 px-3 text-xs"
              />
              <button
                type="button"
                onClick={() => {
                  void pickObsidianFolder().then((folder) => {
                    if (folder) {
                      setIntCfg({
                        ...intCfg,
                        obsidian_folder: folder,
                        obsidian_enabled: true,
                      });
                    }
                  });
                }}
                className="hr-pill-btn h-9"
              >
                <FolderOpen className="h-3.5 w-3.5" />
                <span>Pilih Folder</span>
              </button>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex flex-wrap gap-4 text-xs">
                <label className="flex cursor-pointer items-center gap-2">
                  <input
                    type="checkbox"
                    checked={intCfg.obsidian_auto_sync}
                    onChange={(e) =>
                      setIntCfg({
                        ...intCfg,
                        obsidian_auto_sync: e.target.checked,
                      })
                    }
                  />
                  <span>Perbarui otomatis saat catatan disimpan</span>
                </label>
                <label className="flex cursor-pointer items-center gap-2">
                  <input
                    type="checkbox"
                    checked={intCfg.obsidian_include_frontmatter}
                    onChange={(e) =>
                      setIntCfg({
                        ...intCfg,
                        obsidian_include_frontmatter: e.target.checked,
                      })
                    }
                  />
                  <span>Sertakan properti buku di awal berkas</span>
                </label>
              </div>
              <button
                type="button"
                disabled={syncingObsidian || !intCfg.obsidian_folder.trim()}
                onClick={() => {
                  setSyncingObsidian(true);
                  void handleSaveIntegrations()
                    .then(() => syncObsidianNow(null))
                    .then((rep) => {
                      onStatus(
                        `Berhasil menulis ${rep.files_written} berkas (${rep.notes_exported} catatan).`,
                      );
                    })
                    .catch((err) => onStatus(String(err)))
                    .finally(() => setSyncingObsidian(false));
                }}
                className="hr-pill-btn disabled:opacity-45"
              >
                <RefreshCw
                  className={`h-3.5 w-3.5 ${syncingObsidian ? "animate-spin" : ""}`}
                />
                <span>Ekspor Semua Sekarang</span>
              </button>
            </div>
          </div>

          {/* Anki local */}
          <div className="hr-card-inset space-y-3 p-4">
            <div className="flex items-center justify-between gap-2">
              <span className="text-[13px] font-semibold">
                Anki Lokal (Kartu Belajar)
              </span>
              <label className="flex cursor-pointer items-center gap-2 text-xs">
                <input
                  type="checkbox"
                  checked={intCfg.anki_enabled}
                  onChange={(e) =>
                    setIntCfg({ ...intCfg, anki_enabled: e.target.checked })
                  }
                />
                <span>Aktifkan</span>
              </label>
            </div>

            <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
              <label className="block space-y-1">
                <span
                  className="text-[11px]"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Alamat layanan Anki lokal
                </span>
                <input
                  type="url"
                  value={intCfg.anki_url}
                  onChange={(e) =>
                    setIntCfg({ ...intCfg, anki_url: e.target.value })
                  }
                  className="hr-input h-9 w-full px-3 text-xs"
                />
              </label>
              <label className="block space-y-1">
                <span
                  className="text-[11px]"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Kunci akses opsional{" "}
                  {intCfg.has_anki_api_key ? "(tersimpan aman)" : ""}
                </span>
                <input
                  type="password"
                  value={ankiKeyDraft}
                  onChange={(e) => setAnkiKeyDraft(e.target.value)}
                  placeholder={
                    intCfg.has_anki_api_key
                      ? "Biarkan kosong untuk mempertahankan"
                      : "Opsional"
                  }
                  className="hr-input h-9 w-full px-3 text-xs"
                />
              </label>
              <label className="block space-y-1">
                <span
                  className="text-[11px]"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Nama dek catatan
                </span>
                <input
                  type="text"
                  value={intCfg.anki_deck_name}
                  onChange={(e) =>
                    setIntCfg({ ...intCfg, anki_deck_name: e.target.value })
                  }
                  className="hr-input h-9 w-full px-3 text-xs"
                />
              </label>
              <label className="block space-y-1">
                <span
                  className="text-[11px]"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Nama dek kosakata
                </span>
                <input
                  type="text"
                  value={intCfg.anki_vocab_deck_name}
                  onChange={(e) =>
                    setIntCfg({
                      ...intCfg,
                      anki_vocab_deck_name: e.target.value,
                    })
                  }
                  className="hr-input h-9 w-full px-3 text-xs"
                />
              </label>
            </div>

            <div className="flex flex-wrap items-center justify-end gap-2">
              <button
                type="button"
                disabled={testingAnki}
                onClick={() => {
                  setTestingAnki(true);
                  void handleSaveIntegrations()
                    .then(() => testAnkiConnection())
                    .then((decks) =>
                      onStatus(
                        `Terhubung ke Anki (${decks.length} dek ditemukan).`,
                      ),
                    )
                    .catch((err) => onStatus(String(err)))
                    .finally(() => setTestingAnki(false));
                }}
                className="hr-pill-btn disabled:opacity-45"
              >
                <span>{testingAnki ? "Menguji…" : "Uji Koneksi Anki"}</span>
              </button>
              <button
                type="button"
                onClick={() => void handleSaveIntegrations()}
                className="hr-btn-primary-sm"
              >
                <Save className="h-3.5 w-3.5" />
                <span>Simpan Integrasi</span>
              </button>
            </div>
          </div>
        </section>
      )}

      {/* 3. Sinkronisasi Progres KOReader */}
      {koCfg && (
        <section className="hr-card space-y-4 rounded-2xl p-5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h2 className="flex items-center gap-2 text-sm font-semibold">
                <RefreshCw className="h-4 w-4" />
                <span>Sinkronisasi Progres KOReader</span>
              </h2>
              <p
                className="mt-0.5 text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Samakan halaman terakhir yang dibaca antara haread dan perangkat
                e-ink KOReader secara gratis.
              </p>
            </div>
            <label className="flex cursor-pointer items-center gap-2 text-xs">
              <input
                type="checkbox"
                checked={koCfg.enabled}
                onChange={(e) =>
                  setKoCfg({ ...koCfg, enabled: e.target.checked })
                }
              />
              <span>Aktifkan</span>
            </label>
          </div>

          <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-3">
            <label className="block space-y-1">
              <span
                className="text-[11px]"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Alamat server sinkron
              </span>
              <input
                type="url"
                value={koCfg.server_url}
                onChange={(e) =>
                  setKoCfg({ ...koCfg, server_url: e.target.value })
                }
                className="hr-input h-9 w-full px-3 text-xs"
              />
            </label>
            <label className="block space-y-1">
              <span
                className="text-[11px]"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Nama pengguna
              </span>
              <input
                type="text"
                value={koCfg.username}
                onChange={(e) =>
                  setKoCfg({ ...koCfg, username: e.target.value })
                }
                className="hr-input h-9 w-full px-3 text-xs"
              />
            </label>
            <label className="block space-y-1">
              <span
                className="text-[11px]"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Kata sandi {koCfg.has_password ? "(tersimpan aman)" : ""}
              </span>
              <input
                type="password"
                value={koPassDraft}
                onChange={(e) => setKoPassDraft(e.target.value)}
                placeholder={
                  koCfg.has_password ? "Biarkan kosong bila tetap" : "Kata sandi"
                }
                className="hr-input h-9 w-full px-3 text-xs"
              />
            </label>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-2">
            <span
              className="text-[11px]"
              style={{ color: "var(--hr-text-faint)" }}
            >
              {koCfg.last_synced_at
                ? `Terakhir sinkron: ${new Date(koCfg.last_synced_at).toLocaleString("id-ID")}`
                : "Belum pernah disinkronkan"}
            </span>
            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                disabled={busyKo || !koCfg.username.trim() || !koPassDraft}
                onClick={() => {
                  setBusyKo(true);
                  void registerKoreaderAccount(
                    koCfg.server_url,
                    koCfg.username,
                    koPassDraft,
                  )
                    .then((saved) => {
                      setKoCfg(saved);
                      setKoPassDraft("");
                      onStatus("Akun KOReader berhasil didaftarkan.");
                    })
                    .catch((err) => onStatus(String(err)))
                    .finally(() => setBusyKo(false));
                }}
                className="hr-btn-ghost disabled:opacity-40"
              >
                Daftar Akun Baru
              </button>
              <button
                type="button"
                disabled={busyKo}
                onClick={() => {
                  setBusyKo(true);
                  void handleSaveKoreader()
                    .then(() => testKoreaderConnection())
                    .then(() => onStatus("Koneksi ke akun KOReader berhasil."))
                    .catch((err) => onStatus(String(err)))
                    .finally(() => setBusyKo(false));
                }}
                className="hr-pill-btn disabled:opacity-45"
              >
                Uji Koneksi
              </button>
              <button
                type="button"
                disabled={busyKo}
                onClick={() => {
                  setBusyKo(true);
                  void handleSaveKoreader()
                    .then(() => syncKoreaderProgress(null))
                    .then((rep) => {
                      onStatus(
                        `Sinkron KOReader selesai: ${rep.pulled} ditarik, ${rep.pushed} dikirim, ${rep.unchanged} sama.`,
                      );
                      void loadAll();
                    })
                    .catch((err) => onStatus(String(err)))
                    .finally(() => setBusyKo(false));
                }}
                className="hr-btn-primary-sm disabled:opacity-45"
              >
                <RefreshCw
                  className={`h-3.5 w-3.5 ${busyKo ? "animate-spin" : ""}`}
                />
                <span>Sinkronkan Progres</span>
              </button>
            </div>
          </div>
        </section>
      )}

      {/* 4. Pintasan Keyboard */}
      <section className="hr-card space-y-4 rounded-2xl p-5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="flex items-center gap-2 text-sm font-semibold">
              <Keyboard className="h-4 w-4" />
              <span>Pintasan Keyboard</span>
            </h2>
            <p
              className="mt-0.5 text-xs"
              style={{ color: "var(--hr-text-muted)" }}
            >
              Sesuaikan tombol pintasan untuk navigasi cepat di pustaka maupun
              ruang baca.
            </p>
          </div>
          <button
            type="button"
            onClick={() => {
              onUpdateSettings({ shortcuts: {} });
              onStatus("Pintasan keyboard dikembalikan ke bawaan.");
            }}
            className="hr-btn-ghost"
          >
            <RotateCcw className="h-3.5 w-3.5" />
            <span>Kembalikan Bawaan</span>
          </button>
        </div>

        <div className="space-y-1.5">
          {SHORTCUT_ACTIONS.map((action) => {
            const bindings = getEffectiveBindings(
              action.id,
              settings.shortcuts,
            );
            const isRec = recordingAction === action.id;
            return (
              <div
                key={action.id}
                className="hr-card-inset flex flex-wrap items-center justify-between gap-2 px-3.5 py-2"
              >
                <div>
                  <div className="text-[12.5px] font-medium">
                    {action.label}
                  </div>
                  <div
                    className="text-[10.5px]"
                    style={{ color: "var(--hr-text-faint)" }}
                  >
                    {action.group}
                  </div>
                </div>
                <div className="flex flex-wrap items-center gap-1.5">
                  {bindings.map((b) => (
                    <span
                      key={b}
                      className="inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-medium tabular-nums"
                      style={{
                        backgroundColor: "var(--hr-surface)",
                        color: "var(--hr-text)",
                      }}
                    >
                      <span>{formatBindingLabel(b)}</span>
                      {bindings.length > 1 && (
                        <button
                          type="button"
                          onClick={() => {
                            const next = bindings.filter((x) => x !== b);
                            onUpdateSettings({
                              shortcuts: {
                                ...(settings.shortcuts ?? {}),
                                [action.id]: next,
                              },
                            });
                          }}
                          className="ml-0.5 opacity-60 hover:opacity-100"
                          title="Hapus tombol"
                        >
                          ×
                        </button>
                      )}
                    </span>
                  ))}
                  <button
                    type="button"
                    onClick={() =>
                      setRecordingAction(isRec ? null : action.id)
                    }
                    className="hr-pill-btn h-7 px-2.5 text-[11px]"
                    data-active={isRec}
                  >
                    {isRec ? "Tekan tombol… (Esc batal)" : "+ Ubah"}
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </section>

      {/* 5. Kunci Aplikasi */}
      {lockStatus && (
        <section className="hr-card space-y-4 rounded-2xl p-5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h2 className="flex items-center gap-2 text-sm font-semibold">
                <Lock className="h-4 w-4" />
                <span>Kunci Aplikasi</span>
              </h2>
              <p
                className="mt-0.5 text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Lindungi perpustakaan dan catatan Anda dengan PIN atau kata
                sandi lokal.
              </p>
            </div>
            {lockStatus.enabled && onLockNow && (
              <button
                type="button"
                onClick={onLockNow}
                className="hr-pill-btn"
              >
                <Lock className="h-3.5 w-3.5" />
                <span>Kunci Sekarang</span>
              </button>
            )}
          </div>

          <div className="hr-card-inset space-y-3 p-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="hr-segment">
                <button
                  type="button"
                  onClick={() => setLockMode("pin")}
                  className="hr-segment-btn"
                  data-active={lockMode === "pin"}
                >
                  PIN (4–8 angka)
                </button>
                <button
                  type="button"
                  onClick={() => setLockMode("password")}
                  className="hr-segment-btn"
                  data-active={lockMode === "password"}
                >
                  Kata Sandi
                </button>
              </div>

              <div className="flex flex-wrap items-center gap-4 text-xs">
                <label className="flex cursor-pointer items-center gap-2">
                  <input
                    type="checkbox"
                    checked={lockStartup}
                    onChange={(e) => setLockStartup(e.target.checked)}
                  />
                  <span>Kunci saat aplikasi dibuka</span>
                </label>
                <label className="flex items-center gap-2">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    Kunci otomatis
                  </span>
                  <select
                    value={lockIdleMin}
                    onChange={(e) => setLockIdleMin(Number(e.target.value))}
                    className="hr-select h-8 px-2.5 text-xs"
                  >
                    <option value={0}>Mati</option>
                    <option value={5}>5 menit</option>
                    <option value={15}>15 menit</option>
                    <option value={30}>30 menit</option>
                    <option value={60}>60 menit</option>
                  </select>
                </label>
              </div>
            </div>

            <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
              {lockStatus.enabled && (
                <label className="block space-y-1">
                  <span
                    className="text-[11px]"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    Kode kunci saat ini
                  </span>
                  <input
                    type="password"
                    value={curSecret}
                    onChange={(e) => setCurSecret(e.target.value)}
                    placeholder="Wajib untuk mengubah atau menonaktifkan"
                    className="hr-input h-9 w-full px-3 text-xs"
                  />
                </label>
              )}
              <label className="block space-y-1">
                <span
                  className="text-[11px]"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {lockStatus.enabled ? "Kode kunci baru (opsional)" : "Buat kode kunci baru"}
                </span>
                <input
                  type="password"
                  value={newSecret}
                  onChange={(e) =>
                    setNewSecret(
                      lockMode === "pin"
                        ? e.target.value.replace(/\D/g, "").slice(0, 8)
                        : e.target.value,
                    )
                  }
                  placeholder={
                    lockMode === "pin" ? "Contoh: 2580" : "Minimal 4 karakter"
                  }
                  className="hr-input h-9 w-full px-3 text-xs"
                />
              </label>
            </div>

            <div className="flex flex-wrap items-center justify-end gap-2">
              {lockStatus.enabled && (
                <button
                  type="button"
                  disabled={busyLock}
                  onClick={() => void handleDisableLock()}
                  className="hr-btn-ghost"
                  data-danger="true"
                >
                  <Unlock className="h-3.5 w-3.5" />
                  <span>Nonaktifkan Kunci</span>
                </button>
              )}
              <button
                type="button"
                disabled={busyLock}
                onClick={() => void handleConfigureLock()}
                className="hr-btn-primary-sm disabled:opacity-45"
              >
                <Check className="h-3.5 w-3.5" />
                <span>
                  {lockStatus.enabled ? "Perbarui Kunci" : "Aktifkan Kunci"}
                </span>
              </button>
            </div>
          </div>
        </section>
      )}

      {/* 6. Pembaruan Aplikasi */}
      <section className="hr-card space-y-4 rounded-2xl p-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="flex items-center gap-2 text-sm font-semibold">
              <ArrowDownCircle className="h-4 w-4" />
              <span>Pembaruan Aplikasi</span>
            </h2>
            <p
              className="mt-0.5 text-xs"
              style={{ color: "var(--hr-text-muted)" }}
            >
              Periksa rilis terbaru secara otomatis dan unduh langsung dari
              halaman rilis resmi.
            </p>
          </div>
          <button
            type="button"
            disabled={checkingUpdate}
            onClick={() => void handleCheckUpdates()}
            className="hr-pill-btn disabled:opacity-50"
          >
            <RefreshCw
              className={`h-3.5 w-3.5 ${checkingUpdate ? "animate-spin" : ""}`}
            />
            <span>
              {checkingUpdate ? "Memeriksa…" : "Periksa Pembaruan"}
            </span>
          </button>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-3 text-xs">
          <label className="flex cursor-pointer items-center gap-2">
            <input
              type="checkbox"
              checked={settings.auto_check_updates ?? true}
              onChange={(e) =>
                onUpdateSettings({ auto_check_updates: e.target.checked })
              }
            />
            <span>Periksa pembaruan otomatis saat aplikasi dibuka</span>
          </label>

          <div className="hr-segment">
            <button
              type="button"
              onClick={() => onUpdateSettings({ update_channel: "stable" })}
              className="hr-segment-btn"
              data-active={(settings.update_channel ?? "stable") === "stable"}
            >
              Stabil
            </button>
            <button
              type="button"
              onClick={() => onUpdateSettings({ update_channel: "prerelease" })}
              className="hr-segment-btn"
              data-active={settings.update_channel === "prerelease"}
            >
              Pratinjau
            </button>
          </div>
        </div>

        {updateResult && (
          <div className="hr-card-inset space-y-2.5 p-4 text-xs">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <div className="text-[13px] font-semibold">
                  {updateResult.has_update
                    ? `Versi ${updateResult.latest_version} tersedia`
                    : `Anda menggunakan versi terbaru (${updateResult.current_version})`}
                </div>
                {updateResult.published_at && (
                  <div
                    className="mt-0.5 text-[11px]"
                    style={{ color: "var(--hr-text-faint)" }}
                  >
                    Dirilis{" "}
                    {new Date(updateResult.published_at).toLocaleDateString(
                      "id-ID",
                    )}
                  </div>
                )}
              </div>

              {updateResult.has_update && (
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => {
                      onUpdateSettings({
                        skipped_update_version: updateResult.latest_version,
                      });
                      onStatus(
                        `Versi ${updateResult.latest_version} dilewati.`,
                      );
                    }}
                    className="hr-btn-ghost"
                  >
                    Lewati Versi Ini
                  </button>
                  <button
                    type="button"
                    onClick={() => void openExternalUrl(updateResult.release_url)}
                    className="hr-btn-primary-sm"
                  >
                    <ExternalLink className="h-3.5 w-3.5" />
                    <span>Unduh Rilis</span>
                  </button>
                </div>
              )}
            </div>

            {updateResult.release_notes && (
              <p
                className="line-clamp-4 whitespace-pre-wrap text-[12px] leading-relaxed"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {updateResult.release_notes}
              </p>
            )}
          </div>
        )}
      </section>
    </div>
  );
}
