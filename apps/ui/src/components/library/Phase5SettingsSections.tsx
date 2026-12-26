import { useYomiriStore } from "../../store/useYomiriStore";
import { useCallback, useEffect, useState } from "react";
import {
  ArrowDownCircle,
  BookMarked,
  Check,
  ChevronRight,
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
  downloadUpdate,
  networkLabels,
  networkPermissions,
  setNetworkPermission,
  type NetworkFeature,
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

export function QuietSwitch({
  checked,
  onChange,
  label,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className="hr-switch"
    >
      <span className="hr-switch-thumb" />
    </button>
  );
}

/* ============================================================================
   1. App Lock Card (Used in Umum tab — progressive disclosure when OFF)
   ============================================================================ */

export function AppLockSettingsCard({
  onStatus,
  onAppLockChanged,
  onLockNow,
}: {
  onStatus: (msg: string) => void;
  onAppLockChanged?: (status: AppLockStatus) => void;
  onLockNow?: () => void;
}) {
  const [lockStatus, setLockStatus] = useState<AppLockStatus | null>(null);
  const [expanded, setExpanded] = useState(false);
  const [lockMode, setLockMode] = useState<AppLockMode>("pin");
  const [lockStartup, setLockStartup] = useState(true);
  const [lockIdleMin, setLockIdleMin] = useState(0);
  const [newSecret, setNewSecret] = useState("");
  const [curSecret, setCurSecret] = useState("");
  const [busyLock, setBusyLock] = useState(false);

  useEffect(() => {
    void getAppLockStatus()
      .then((lStat) => {
        setLockStatus(lStat);
        setLockMode(lStat.mode);
        setLockStartup(lStat.lock_on_startup);
        setLockIdleMin(lStat.idle_timeout_minutes);
      })
      .catch(() => null);
  }, []);

  if (!lockStatus) return null;

  const showForm = expanded || lockStatus.enabled;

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
      setExpanded(false);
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
      onStatus(
        "Masukkan PIN atau kata sandi saat ini untuk menonaktifkan kunci.",
      );
      return;
    }
    setBusyLock(true);
    try {
      const st = await disableAppLock(curSecret.trim());
      setLockStatus(st);
      setCurSecret("");
      setNewSecret("");
      setExpanded(false);
      onAppLockChanged?.(st);
      onStatus("Kunci aplikasi dinonaktifkan.");
    } catch (err) {
      onStatus(String(err));
    } finally {
      setBusyLock(false);
    }
  };

  return (
    <section className="hr-card space-y-4 rounded-2xl p-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="flex items-center gap-2 text-sm font-semibold">
            <Lock
              className="h-4 w-4"
              style={{ color: "var(--hr-text-muted)" }}
            />
            <span>Kunci Aplikasi</span>
            {lockStatus.enabled && (
              <span
                className="rounded-full px-2 py-0.5 text-[10.5px] font-medium"
                style={{
                  backgroundColor: "var(--hr-selected)",
                  color: "var(--hr-text)",
                }}
              >
                Aktif
              </span>
            )}
          </h2>
          <p
            className="mt-0.5 text-xs"
            style={{ color: "var(--hr-text-muted)" }}
          >
            Lindungi perpustakaan dan catatan dengan PIN atau kata sandi lokal.
          </p>
        </div>

        <div className="flex items-center gap-2">
          {lockStatus.enabled && onLockNow && (
            <button type="button" onClick={onLockNow} className="hr-pill-btn">
              <Lock className="h-3.5 w-3.5" />
              <span>Kunci Sekarang</span>
            </button>
          )}
          {!lockStatus.enabled && (
            <button
              type="button"
              onClick={() => setExpanded((v) => !v)}
              className={expanded ? "hr-btn-ghost" : "hr-pill-btn"}
            >
              <span>{expanded ? "Tutup" : "Atur Kunci"}</span>
            </button>
          )}
        </div>
      </div>

      {showForm && (
        <div className="hr-card-inset space-y-3.5 rounded-xl p-4">
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 sm:items-center">
            <div
              className="hr-segment-full"
              style={{ backgroundColor: "var(--hr-surface)" }}
            >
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

            <div className="flex flex-wrap items-center justify-between gap-3 sm:justify-end">
              <div className="flex items-center gap-2 text-xs">
                <QuietSwitch
                  checked={lockStartup}
                  onChange={setLockStartup}
                  label="Kunci saat aplikasi dibuka"
                />
                <span>Saat dibuka</span>
              </div>
              <select
                value={lockIdleMin}
                onChange={(e) => setLockIdleMin(Number(e.target.value))}
                aria-label="Kunci otomatis saat diam"
                className="hr-select h-8 px-2.5 text-xs"
                style={{ backgroundColor: "var(--hr-surface)" }}
              >
                <option value={0}>Kunci otomatis: Mati</option>
                <option value={5}>Diam 5 menit</option>
                <option value={15}>Diam 15 menit</option>
                <option value={30}>Diam 30 menit</option>
                <option value={60}>Diam 60 menit</option>
              </select>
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
                  style={{ backgroundColor: "var(--hr-surface)" }}
                />
              </label>
            )}
            <label className="block space-y-1">
              <span
                className="text-[11px]"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {lockStatus.enabled
                  ? "Kode kunci baru (opsional)"
                  : "Buat kode kunci baru"}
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
                style={{ backgroundColor: "var(--hr-surface)" }}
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
                <span>Nonaktifkan</span>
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
                {lockStatus.enabled ? "Simpan Perubahan" : "Aktifkan Kunci"}
              </span>
            </button>
          </div>
        </div>
      )}
    </section>
  );
}

/* ============================================================================
   2. App Updates Card (Used in Umum tab)
   ============================================================================ */

export function UpdatesSettingsCard({
  settings,
  onUpdateSettings,
  onStatus,
}: {
  settings: UserSettings;
  onUpdateSettings: (patch: Partial<UserSettings>) => void;
  onStatus: (msg: string) => void;
}) {
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateResult, setUpdateResult] = useState<UpdateCheckResult | null>(
    null,
  );

  const [percent, setPercent] = useState<number | null>(null);
  const [notice, setNotice] = useState("");
  const handleDownload = async (version: string, ext: string) => {
    setPercent(0);
    setNotice("");
    try {
      const saved = await downloadUpdate(
        version,
        ext,
        settings.update_channel === "prerelease",
        setPercent,
      );
      setNotice(
        saved
          ? "SHA-256 cocok. Buka installer yang Anda simpan untuk melanjutkan."
          : "Unduhan dibatalkan.",
      );
    } catch (error) {
      setNotice(String(error));
    } finally {
      setPercent(null);
    }
  };
  const platform = useYomiriStore((s) => s.appInfo?.platform);
  const available = (
    platform === "windows"
      ? ["exe", "msi"]
      : platform === "android"
        ? ["apk"]
        : []
  ).filter((ext) => {
    const v = updateResult?.latest_version;
    return updateResult?.downloads.includes(
      "Yomiri_" +
        v +
        { exe: "_x64-setup.exe", msi: "_x64.msi", apk: "_arm64.apk" }[ext],
    );
  });
  const handleCheckUpdates = async () => {
    setCheckingUpdate(true);
    setUpdateResult(null);
    setNotice("");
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
    <section className="hr-card space-y-4 rounded-2xl p-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="flex items-center gap-2 text-sm font-semibold">
            <ArrowDownCircle
              className="h-4 w-4"
              style={{ color: "var(--hr-text-muted)" }}
            />
            <span>Pembaruan Aplikasi</span>
          </h2>
          <p
            className="mt-0.5 text-xs"
            style={{ color: "var(--hr-text-muted)" }}
          >
            Periksa GitHub saat diperlukan. Instalasi tetap Anda kendalikan.
          </p>
        </div>
        <button
          type="button"
          disabled={checkingUpdate || percent !== null}
          onClick={() => void handleCheckUpdates()}
          className="hr-pill-btn disabled:opacity-50"
        >
          <RefreshCw
            className={`h-3.5 w-3.5 ${checkingUpdate ? "animate-spin" : ""}`}
          />
          <span>{checkingUpdate ? "Memeriksa…" : "Periksa Sekarang"}</span>
        </button>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-3 text-xs">
        <div className="hr-segment">
          <button
            type="button"
            disabled={checkingUpdate || percent !== null}
            onClick={() => {
              setUpdateResult(null);
              onUpdateSettings({ update_channel: "stable" });
            }}
            className="hr-segment-btn"
            data-active={(settings.update_channel ?? "stable") === "stable"}
          >
            Stabil
          </button>
          <button
            type="button"
            disabled={checkingUpdate || percent !== null}
            onClick={() => {
              setUpdateResult(null);
              onUpdateSettings({ update_channel: "prerelease" });
            }}
            className="hr-segment-btn"
            data-active={settings.update_channel === "prerelease"}
          >
            Pratinjau
          </button>
        </div>
      </div>

      {updateResult && (
        <div className="hr-card-inset space-y-2.5 rounded-xl p-4 text-xs">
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
              <div className="flex flex-wrap gap-2">
                {available.length === 0 && (
                  <span className="text-xs">
                    Belum ada paket untuk perangkat ini.
                  </span>
                )}
                {available.map((ext) => (
                  <button
                    key={ext}
                    type="button"
                    className="hr-btn-primary-sm"
                    disabled={checkingUpdate || percent !== null}
                    onClick={() =>
                      void handleDownload(updateResult.latest_version, ext)
                    }
                  >
                    <ArrowDownCircle className="h-4 w-4" />
                    Unduh {ext.toUpperCase()}
                  </button>
                ))}
              </div>
            )}
          </div>

          {updateResult.has_update && available.length > 0 && (
            <p className="text-xs text-[var(--hr-text-muted)]">
              Unduhan diperiksa dengan SHA-256. Installer Windows belum
              ditandatangani.
            </p>
          )}
          {percent !== null && (
            <div role="status">
              <progress
                className="w-full accent-[var(--hr-accent)]"
                value={percent}
                max={100}
              />
              {percent === 0 ? "Menunggu unduhan…" : percent + "%"}
            </div>
          )}
          {notice && (
            <p role="status" className="text-sm">
              {notice}
            </p>
          )}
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
  );
}

/* ============================================================================
   3. Local Dictionaries Card (Used in Baca tab)
   ============================================================================ */

export function DictionariesSettingsCard({
  onStatus,
}: {
  onStatus: (msg: string) => void;
}) {
  const [dicts, setDicts] = useState<LocalDictionary[]>([]);
  const [importingDict, setImportingDict] = useState(false);

  useEffect(() => {
    void listLocalDictionaries()
      .then(setDicts)
      .catch(() => []);
  }, []);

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

  return (
    <section className="hr-card space-y-4 rounded-2xl p-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="flex items-center gap-2 text-sm font-semibold">
            <BookMarked
              className="h-4 w-4"
              style={{ color: "var(--hr-text-muted)" }}
            />
            <span>Kamus Offline</span>
          </h2>
          <p
            className="mt-0.5 text-xs"
            style={{ color: "var(--hr-text-muted)" }}
          >
            Pasang berkas kamus lokal agar arti kata bisa langsung dicek tanpa
            internet.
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
          className="hr-card-inset rounded-xl p-3.5 text-xs"
          style={{ color: "var(--hr-text-muted)" }}
        >
          Belum ada kamus terpasang. Mendukung berkas .mdx dan .ifo beserta file
          pendamping di folder yang sama.
        </div>
      ) : (
        <div className="space-y-2">
          {dicts.map((d) => (
            <div
              key={d.id}
              className="hr-card-inset flex items-center justify-between gap-3 rounded-xl px-3.5 py-2.5"
            >
              <div className="flex min-w-0 flex-1 items-center gap-3">
                <QuietSwitch
                  checked={d.enabled}
                  onChange={(next) => {
                    setDicts((prev) =>
                      prev.map((x) =>
                        x.id === d.id ? { ...x, enabled: next } : x,
                      ),
                    );
                    void toggleLocalDictionary(d.id, next);
                  }}
                  label={`Aktifkan kamus ${d.name}`}
                />
                <div className="min-w-0">
                  <div className="truncate text-[13px] font-medium">
                    {d.name}
                  </div>
                  <div
                    className="text-[11px] tabular-nums"
                    style={{ color: "var(--hr-text-faint)" }}
                  >
                    {d.entry_count.toLocaleString("id-ID")} kata
                  </div>
                </div>
              </div>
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
  );
}

/* ============================================================================
   4. Collapsible Keyboard Shortcuts Card (Used in Baca tab)
   ============================================================================ */

export function ShortcutsSettingsCard({
  settings,
  onUpdateSettings,
  onStatus,
}: {
  settings: UserSettings;
  onUpdateSettings: (patch: Partial<UserSettings>) => void;
  onStatus: (msg: string) => void;
}) {
  const [recordingAction, setRecordingAction] =
    useState<ShortcutActionId | null>(null);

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
        shortcuts: {
          ...(settings.shortcuts ?? {}),
          [recordingAction]: nextList,
        },
      });
      onStatus(`Pintasan ${formatBindingLabel(binding)} ditambahkan.`);
      setRecordingAction(null);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onStatus, onUpdateSettings, recordingAction, settings.shortcuts]);

  const customCount = Object.keys(settings.shortcuts ?? {}).length;

  return (
    <details className="hr-card group rounded-2xl p-5">
      <summary className="flex cursor-pointer list-none items-center justify-between gap-3">
        <div className="flex items-center gap-2.5">
          <ChevronRight className="h-4 w-4 transition-transform group-open:rotate-90" />
          <div>
            <div className="flex items-center gap-2 text-sm font-semibold">
              <Keyboard
                className="h-4 w-4"
                style={{ color: "var(--hr-text-muted)" }}
              />
              <span>Pintasan Keyboard</span>
            </div>
            <div
              className="mt-0.5 text-xs"
              style={{ color: "var(--hr-text-muted)" }}
            >
              Atur tombol cepat untuk membuka halaman, mencari, atau menandai
              buku.
            </div>
          </div>
        </div>
        <span
          className="shrink-0 text-xs tabular-nums"
          style={{ color: "var(--hr-text-faint)" }}
        >
          {customCount > 0 ? `${customCount} diubah` : "Bawaan"}
        </span>
      </summary>

      <div className="mt-4 space-y-3">
        <div className="flex justify-end">
          <button
            type="button"
            onClick={() => {
              onUpdateSettings({ shortcuts: {} });
              onStatus("Pintasan keyboard dikembalikan ke bawaan.");
            }}
            className="hr-btn-ghost text-xs"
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
                className="hr-card-inset flex flex-wrap items-center justify-between gap-2 rounded-xl px-3.5 py-2"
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
                    onClick={() => setRecordingAction(isRec ? null : action.id)}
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
      </div>
    </details>
  );
}

/* ============================================================================
   5. Integrations Tab Content (Obsidian, Anki, KOReader — switch-gated forms!)
   ============================================================================ */

export function IntegrationsSettingsTab({
  onStatus,
}: {
  onStatus: (msg: string) => void;
}) {
  const [intCfg, setIntCfg] = useState<IntegrationsConfigView | null>(null);
  const [ankiKeyDraft, setAnkiKeyDraft] = useState("");
  const [syncingObsidian, setSyncingObsidian] = useState(false);
  const [testingAnki, setTestingAnki] = useState(false);

  const [koCfg, setKoCfg] = useState<KoreaderConfigView | null>(null);
  const [koPassDraft, setKoPassDraft] = useState("");
  const [busyKo, setBusyKo] = useState(false);

  const loadAll = useCallback(async () => {
    const [iCfg, kCfg] = await Promise.all([
      getIntegrationsConfig().catch(() => null),
      getKoreaderConfig().catch(() => null),
    ]);
    if (iCfg) setIntCfg(iCfg);
    if (kCfg) setKoCfg(kCfg);
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const persistIntegrations = async (
    nextCfg: IntegrationsConfigView,
    apiKeyOverride?: string | null,
    silent = false,
  ) => {
    try {
      const saved = await saveIntegrationsConfig(
        {
          obsidian_enabled: nextCfg.obsidian_enabled,
          obsidian_folder: nextCfg.obsidian_folder,
          obsidian_auto_sync: nextCfg.obsidian_auto_sync,
          obsidian_include_frontmatter: nextCfg.obsidian_include_frontmatter,
          anki_enabled: nextCfg.anki_enabled,
          anki_url: nextCfg.anki_url,
          anki_deck_name: nextCfg.anki_deck_name,
          anki_vocab_deck_name: nextCfg.anki_vocab_deck_name,
        },
        apiKeyOverride ?? (ankiKeyDraft.trim() ? ankiKeyDraft.trim() : null),
      );
      setIntCfg(saved);
      setAnkiKeyDraft("");
      if (!silent) onStatus("Pengaturan integrasi disimpan.");
    } catch (err) {
      onStatus(String(err));
    }
  };

  const persistKoreader = async (
    nextCfg: KoreaderConfigView,
    silent = false,
  ) => {
    setBusyKo(true);
    try {
      const saved = await saveKoreaderConfig(
        {
          enabled: nextCfg.enabled,
          server_url: nextCfg.server_url,
          username: nextCfg.username,
          auto_sync: nextCfg.auto_sync,
          last_synced_at: nextCfg.last_synced_at,
        },
        koPassDraft ? koPassDraft : null,
      );
      setKoCfg(saved);
      setKoPassDraft("");
      if (!silent) onStatus("Pengaturan sinkronisasi KOReader disimpan.");
    } catch (err) {
      onStatus(String(err));
    } finally {
      setBusyKo(false);
    }
  };

  return (
    <div className="space-y-4">
      {/* 1. Folder Catatan (Obsidian) */}
      {intCfg && (
        <section className="hr-card space-y-4 rounded-2xl p-5">
          <div className="flex items-center justify-between gap-3">
            <div>
              <h2 className="flex items-center gap-2 text-sm font-semibold">
                <Layers
                  className="h-4 w-4"
                  style={{ color: "var(--hr-text-muted)" }}
                />
                <span>Folder Catatan Obsidian</span>
              </h2>
              <p
                className="mt-0.5 text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Simpan catatan dan sorotan buku secara otomatis ke folder
                catatan lokal Anda.
              </p>
            </div>
            <QuietSwitch
              checked={intCfg.obsidian_enabled}
              onChange={(next) => {
                const updated = { ...intCfg, obsidian_enabled: next };
                setIntCfg(updated);
                if (!next) void persistIntegrations(updated, null, true);
              }}
              label="Aktifkan Folder Catatan Obsidian"
            />
          </div>

          {intCfg.obsidian_enabled && (
            <div className="hr-card-inset space-y-3 rounded-xl p-4">
              <div className="flex gap-2">
                <input
                  type="text"
                  value={intCfg.obsidian_folder}
                  onChange={(e) =>
                    setIntCfg({ ...intCfg, obsidian_folder: e.target.value })
                  }
                  placeholder="Pilih folder tujuan catatan…"
                  className="hr-input h-9 flex-1 px-3 text-xs"
                  style={{ backgroundColor: "var(--hr-surface)" }}
                />
                <button
                  type="button"
                  onClick={() => {
                    void pickObsidianFolder().then((folder) => {
                      if (folder) {
                        const updated = {
                          ...intCfg,
                          obsidian_folder: folder,
                          obsidian_enabled: true,
                        };
                        setIntCfg(updated);
                        void persistIntegrations(updated);
                      }
                    });
                  }}
                  className="hr-pill-btn h-9"
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                  <span>Pilih Folder</span>
                </button>
              </div>

              <div className="space-y-2.5 text-xs">
                <div className="flex items-center justify-between gap-3">
                  <span>Perbarui otomatis saat catatan disimpan</span>
                  <QuietSwitch
                    checked={intCfg.obsidian_auto_sync}
                    onChange={(next) =>
                      setIntCfg({ ...intCfg, obsidian_auto_sync: next })
                    }
                    label="Perbarui otomatis saat catatan disimpan"
                  />
                </div>
                <div className="flex items-center justify-between gap-3">
                  <span>Sertakan info buku di bagian atas berkas</span>
                  <QuietSwitch
                    checked={intCfg.obsidian_include_frontmatter}
                    onChange={(next) =>
                      setIntCfg({
                        ...intCfg,
                        obsidian_include_frontmatter: next,
                      })
                    }
                    label="Sertakan info buku di bagian atas berkas"
                  />
                </div>
              </div>

              <div className="flex flex-wrap items-center justify-end gap-2 pt-1">
                <button
                  type="button"
                  disabled={syncingObsidian || !intCfg.obsidian_folder.trim()}
                  onClick={() => {
                    setSyncingObsidian(true);
                    void persistIntegrations(intCfg, null, true)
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
                <button
                  type="button"
                  onClick={() => void persistIntegrations(intCfg)}
                  className="hr-btn-primary-sm"
                >
                  <Save className="h-3.5 w-3.5" />
                  <span>Simpan</span>
                </button>
              </div>
            </div>
          )}
        </section>
      )}

      {/* 2. Anki Lokal */}
      {intCfg && (
        <section className="hr-card space-y-4 rounded-2xl p-5">
          <div className="flex items-center justify-between gap-3">
            <div>
              <h2 className="flex items-center gap-2 text-sm font-semibold">
                <Layers
                  className="h-4 w-4"
                  style={{ color: "var(--hr-text-muted)" }}
                />
                <span>Kartu Belajar Anki</span>
              </h2>
              <p
                className="mt-0.5 text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Kirim kosakata dan catatan penting langsung menjadi kartu
                hafalan di aplikasi Anki.
              </p>
            </div>
            <QuietSwitch
              checked={intCfg.anki_enabled}
              onChange={(next) => {
                const updated = { ...intCfg, anki_enabled: next };
                setIntCfg(updated);
                if (!next) void persistIntegrations(updated, null, true);
              }}
              label="Aktifkan Kartu Belajar Anki"
            />
          </div>

          {intCfg.anki_enabled && (
            <div className="hr-card-inset space-y-3 rounded-xl p-4">
              <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                <label className="block space-y-1">
                  <span
                    className="text-[11px]"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    Alamat Anki lokal
                  </span>
                  <input
                    type="url"
                    value={intCfg.anki_url}
                    onChange={(e) =>
                      setIntCfg({ ...intCfg, anki_url: e.target.value })
                    }
                    className="hr-input h-9 w-full px-3 text-xs"
                    style={{ backgroundColor: "var(--hr-surface)" }}
                  />
                </label>
                <label className="block space-y-1">
                  <span
                    className="text-[11px]"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    Kunci akses{" "}
                    {intCfg.has_anki_api_key
                      ? "(tersimpan aman)"
                      : "(opsional)"}
                  </span>
                  <input
                    type="password"
                    value={ankiKeyDraft}
                    onChange={(e) => setAnkiKeyDraft(e.target.value)}
                    placeholder={
                      intCfg.has_anki_api_key
                        ? "Kosongkan bila tidak diubah"
                        : "Opsional"
                    }
                    className="hr-input h-9 w-full px-3 text-xs"
                    style={{ backgroundColor: "var(--hr-surface)" }}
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
                    style={{ backgroundColor: "var(--hr-surface)" }}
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
                    style={{ backgroundColor: "var(--hr-surface)" }}
                  />
                </label>
              </div>

              <div className="flex flex-wrap items-center justify-end gap-2">
                <button
                  type="button"
                  disabled={testingAnki}
                  onClick={() => {
                    setTestingAnki(true);
                    void persistIntegrations(intCfg, null, true)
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
                  <span>{testingAnki ? "Menguji…" : "Uji Koneksi"}</span>
                </button>
                <button
                  type="button"
                  onClick={() => void persistIntegrations(intCfg)}
                  className="hr-btn-primary-sm"
                >
                  <Save className="h-3.5 w-3.5" />
                  <span>Simpan</span>
                </button>
              </div>
            </div>
          )}
        </section>
      )}

      {/* 3. Sinkronisasi Progres KOReader */}
      {koCfg && (
        <section className="hr-card space-y-4 rounded-2xl p-5">
          <div className="flex items-center justify-between gap-3">
            <div>
              <h2 className="flex items-center gap-2 text-sm font-semibold">
                <RefreshCw
                  className="h-4 w-4"
                  style={{ color: "var(--hr-text-muted)" }}
                />
                <span>Sinkronisasi KOReader</span>
              </h2>
              <p
                className="mt-0.5 text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Samakan halaman terakhir yang dibaca antara Yomiri dan perangkat
                e-ink KOReader.
              </p>
            </div>
            <QuietSwitch
              checked={koCfg.enabled}
              onChange={(next) => {
                const updated = { ...koCfg, enabled: next };
                setKoCfg(updated);
                if (!next) void persistKoreader(updated, true);
              }}
              label="Aktifkan Sinkronisasi KOReader"
            />
          </div>

          {koCfg.enabled && (
            <div className="hr-card-inset space-y-3 rounded-xl p-4">
              <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-3">
                <label className="block space-y-1">
                  <span
                    className="text-[11px]"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    Alamat layanan
                  </span>
                  <input
                    type="url"
                    value={koCfg.server_url}
                    onChange={(e) =>
                      setKoCfg({ ...koCfg, server_url: e.target.value })
                    }
                    className="hr-input h-9 w-full px-3 text-xs"
                    style={{ backgroundColor: "var(--hr-surface)" }}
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
                    style={{ backgroundColor: "var(--hr-surface)" }}
                  />
                </label>
                <label className="block space-y-1">
                  <span
                    className="text-[11px]"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    Kata sandi {koCfg.has_password ? "(tersimpan)" : ""}
                  </span>
                  <input
                    type="password"
                    value={koPassDraft}
                    onChange={(e) => setKoPassDraft(e.target.value)}
                    placeholder={
                      koCfg.has_password ? "Kosongkan bila tetap" : "Kata sandi"
                    }
                    className="hr-input h-9 w-full px-3 text-xs"
                    style={{ backgroundColor: "var(--hr-surface)" }}
                  />
                </label>
              </div>

              <div className="flex flex-wrap items-center justify-between gap-2 pt-0.5">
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
                    Daftar Akun
                  </button>
                  <button
                    type="button"
                    disabled={busyKo}
                    onClick={() => {
                      setBusyKo(true);
                      void persistKoreader(koCfg, true)
                        .then(() => testKoreaderConnection())
                        .then(() =>
                          onStatus("Koneksi ke akun KOReader berhasil."),
                        )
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
                      void persistKoreader(koCfg, true)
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
                    <span>Sinkronkan</span>
                  </button>
                </div>
              </div>
            </div>
          )}
        </section>
      )}
    </div>
  );
}

export function NetworkSettingsCard() {
  const [grants, setGrants] = useState<NetworkFeature[]>([]);
  const [error, setError] = useState("");
  useEffect(() => {
    const refresh = () =>
      void networkPermissions()
        .then(setGrants)
        .catch((e) => setError(String(e)));
    refresh();
    window.addEventListener("yomiri-network", refresh);
    return () => window.removeEventListener("yomiri-network", refresh);
  }, []);
  const change = (f: NetworkFeature | null, enabled: boolean) =>
    void setNetworkPermission(f, enabled)
      .then(setGrants)
      .catch((e) => setError(String(e)));
  return (
    <section className="hr-card rounded-2xl p-5">
      <div className="flex flex-wrap justify-between gap-3">
        <h2 className="text-sm font-semibold">Akses jaringan</h2>
        <button
          className="hr-pill-btn"
          disabled={!grants.length}
          onClick={() => change(null, false)}
        >
          Matikan semua
        </button>
      </div>
      <p className="mt-1 text-xs text-[var(--hr-text-muted)]">
        Izin hanya berlaku sampai aplikasi ditutup. Setiap layanan berjalan saat
        Anda memintanya.
      </p>
      {error && <p role="alert">{error}</p>}
      {(Object.keys(networkLabels) as NetworkFeature[]).map((f) => (
        <div
          key={f}
          className="mt-3 flex items-center justify-between gap-4 border-t border-[var(--hr-border-subtle)] pt-3"
        >
          <div>
            <h3 className="text-[13px] font-medium">{networkLabels[f][0]}</h3>
            <p className="text-xs text-[var(--hr-text-muted)]">
              {networkLabels[f][1]}
            </p>
          </div>
          <QuietSwitch
            label={networkLabels[f][0]}
            checked={grants.includes(f)}
            onChange={(v) => change(f, v)}
          />
        </div>
      ))}
    </section>
  );
}
