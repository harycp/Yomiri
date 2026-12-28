import { useYomiriStore } from "../../store/useYomiriStore";
import {
  checkUpdates,
  fetchUpdate,
  installReady,
  saveManually,
  savePreference,
  cancelUpdate,
  visitUpdates,
  useUpdates,
} from "../../store/useUpdates";

import { canStage, updateFile, releaseSummary } from "../../lib/updatePlan";
import { countLabel, tr, appLocale } from "../../lib/i18n";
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
  type UserSettings,
  configureAppLock,
  deleteLocalDictionary,
  disableAppLock,
  getAppLockStatus,
  getIntegrationsConfig,
  getKoreaderConfig,
  listLocalDictionaries,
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
      onStatus(tr("Kunci aplikasi berhasil diperbarui."));
    } catch (err) {
      onStatus(String(err));
    } finally {
      setBusyLock(false);
    }
  };

  const handleDisableLock = async () => {
    if (!curSecret.trim()) {
      onStatus(
        tr("Masukkan PIN atau kata sandi saat ini untuk menonaktifkan kunci."),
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
      onStatus(tr("Kunci aplikasi dinonaktifkan."));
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
            <span>{tr("Kunci Aplikasi")}</span>
            {lockStatus.enabled && (
              <span
                className="rounded-full px-2 py-0.5 text-[10.5px] font-medium"
                style={{
                  backgroundColor: "var(--hr-selected)",
                  color: "var(--hr-text)",
                }}
              >
                {tr("Aktif")}
              </span>
            )}
          </h2>
          <p
            className="mt-0.5 text-xs"
            style={{ color: "var(--hr-text-muted)" }}
          >
            {tr(
              "Lindungi perpustakaan dan catatan dengan PIN atau kata sandi lokal.",
            )}
          </p>
        </div>

        <div className="flex items-center gap-2">
          {lockStatus.enabled && onLockNow && (
            <button type="button" onClick={onLockNow} className="hr-pill-btn">
              <Lock className="h-3.5 w-3.5" />
              <span>{tr("Kunci Sekarang")}</span>
            </button>
          )}
          {!lockStatus.enabled && (
            <button
              type="button"
              onClick={() => setExpanded((v) => !v)}
              className={expanded ? "hr-btn-ghost" : "hr-pill-btn"}
            >
              <span>{expanded ? tr("Tutup") : tr("Atur Kunci")}</span>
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
                {tr("PIN (4–8 angka)")}
              </button>
              <button
                type="button"
                onClick={() => setLockMode("password")}
                className="hr-segment-btn"
                data-active={lockMode === "password"}
              >
                {tr("Kata Sandi")}
              </button>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-3 sm:justify-end">
              <div className="flex items-center gap-2 text-xs">
                <QuietSwitch
                  checked={lockStartup}
                  onChange={setLockStartup}
                  label={tr("Kunci saat aplikasi dibuka")}
                />
                <span>{tr("Saat dibuka")}</span>
              </div>
              <select
                value={lockIdleMin}
                onChange={(e) => setLockIdleMin(Number(e.target.value))}
                aria-label={tr("Kunci otomatis saat diam")}
                className="hr-select h-8 px-2.5 text-xs"
                style={{ backgroundColor: "var(--hr-surface)" }}
              >
                <option value={0}>{tr("Kunci otomatis: Mati")}</option>
                <option value={5}>{tr("Diam 5 menit")}</option>
                <option value={15}>{tr("Diam 15 menit")}</option>
                <option value={30}>{tr("Diam 30 menit")}</option>
                <option value={60}>{tr("Diam 60 menit")}</option>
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
                  {tr("Kode kunci saat ini")}
                </span>
                <input
                  type="password"
                  value={curSecret}
                  onChange={(e) => setCurSecret(e.target.value)}
                  placeholder={tr("Wajib untuk mengubah atau menonaktifkan")}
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
                  ? tr("Kode kunci baru (opsional)")
                  : tr("Buat kode kunci baru")}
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
                  lockMode === "pin"
                    ? tr("Contoh: 2580")
                    : tr("Minimal 4 karakter")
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
                <span>{tr("Nonaktifkan")}</span>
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
                {lockStatus.enabled
                  ? tr("Simpan Perubahan")
                  : tr("Aktifkan Kunci")}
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
}: {
  settings: UserSettings;
  onUpdateSettings: (patch: Partial<UserSettings>) => void;
}) {
  const platform = useYomiriStore((s) => s.appInfo?.platform);
  const { phase, result, prefs, context, percent, message, savingPrefs } =
    useUpdates();
  useEffect(() => {
    void visitUpdates();
  }, []);
  const extension = context?.extension ?? "";
  const isAndroid = platform === "android";
  const available = (
    isAndroid ? ["apk"] : platform === "windows" ? ["exe", "msi"] : []
  ).filter((e) =>
    result?.downloads.includes(updateFile(result.latest_version, e)),
  );
  const size =
    result?.download_sizes?.[updateFile(result.latest_version, extension)];
  const ready = phase === "ready";
  const working = phase !== "idle";
  const downloading = phase === "downloading" || phase === "saving";
  const skipped =
    !!result && settings.skipped_update_version === result.latest_version;
  const direct = result && canStage(result, extension);
  const labels = {
    check_on_settings: tr("Periksa saat membuka Pengaturan"),
    download: tr("Unduh setelah pemeriksaan"),
    wifi_only: tr("Unduh pembaruan dalam aplikasi hanya lewat Wi-Fi"),
  };
  return (
    <section id="app-updates" className="hr-card space-y-4 rounded-2xl p-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="flex items-center gap-2 text-sm font-semibold">
            <ArrowDownCircle size={16} />
            {tr("Pembaruan Aplikasi")}
          </h2>
          <p className="mt-1 text-xs text-[var(--hr-text-muted)]">
            {tr("Versi terpasang {0}", context?.version ?? "—")}
          </p>
        </div>
        <button
          type="button"
          className="hr-pill-btn disabled:opacity-50"
          disabled={working || savingPrefs}
          onClick={() => void checkUpdates()}
        >
          <RefreshCw
            size={14}
            className={phase === "checking" ? "animate-spin" : ""}
          />
          {phase === "checking" ? tr("Memeriksa…") : tr("Periksa Sekarang")}
        </button>
      </div>
      {result && (
        <div className="hr-card-inset space-y-3 rounded-xl p-4 text-xs">
          <div className="flex flex-wrap justify-between gap-1">
            <h3 className="text-sm font-semibold">
              {result.has_update
                ? tr("Versi {0} tersedia", result.latest_version)
                : tr(
                    "Anda menggunakan versi terbaru ({0})",
                    result.current_version,
                  )}
            </h3>
            {!!size && result.has_update && (
              <span className="tabular-nums">
                {(size / 1048576).toLocaleString(appLocale, {
                  maximumFractionDigits: 1,
                })}{" "}
                MiB
              </span>
            )}
          </div>
          {result.release_notes && (
            <details>
              <summary className="cursor-pointer py-1">
                {tr("Yang baru")}
              </summary>
              <p className="mt-2 max-h-48 overflow-auto whitespace-pre-wrap break-words leading-relaxed text-[var(--hr-text-muted)]">
                {releaseSummary(result.release_notes)}
              </p>
            </details>
          )}
          {downloading && (
            <div className="space-y-1">
              <div className="flex justify-between tabular-nums">
                <span>{tr("Mengunduh…")}</span>
                {percent}%
              </div>
              <div
                role="progressbar"
                aria-label={tr("Mengunduh…")}
                aria-valuenow={percent}
                className="h-1.5 overflow-hidden rounded-full bg-[var(--hr-border)]"
              >
                <div
                  className="h-full bg-[var(--hr-accent)]"
                  style={{ width: percent + "%" }}
                />
              </div>
            </div>
          )}
          {result.has_update && (
            <>
              {skipped && !working && <p>{tr("Versi ini dilewati.")}</p>}
              {ready && (
                <p className="leading-relaxed">
                  {isAndroid
                    ? tr(
                        "Paket terverifikasi. Android akan meminta konfirmasi pemasangan.",
                      )
                    : tr(
                        "Paket terverifikasi. Yomiri akan menyimpan sesi dan memulai ulang. Windows mungkin meminta konfirmasi.",
                      )}
                </p>
              )}
              {phase === "installing" && (
                <p role="status">
                  {tr("Menyimpan sesi dan membuat titik pemulihan…")}
                </p>
              )}
              {phase === "cancelling" && <p>{tr("Membatalkan…")}</p>}
              <div className="flex flex-wrap gap-2">
                {direct && !working && (
                  <button
                    className="hr-btn-primary"
                    onClick={() => {
                      if (skipped)
                        onUpdateSettings({ skipped_update_version: "" });
                      void fetchUpdate();
                    }}
                  >
                    {tr("Perbarui")}
                  </button>
                )}
                {ready && (
                  <button
                    className="hr-btn-primary"
                    onClick={() => void installReady()}
                  >
                    {isAndroid ? tr("Pasang") : tr("Pasang dan mulai ulang")}
                  </button>
                )}
                {phase === "downloading" && (
                  <button
                    className="hr-btn"
                    onClick={() => void cancelUpdate()}
                  >
                    {tr("Batalkan unduhan")}
                  </button>
                )}
                {ready && (
                  <button
                    className="hr-btn"
                    onClick={() => {
                      useUpdates.setState({ later: true });
                      useYomiriStore.getState().setActiveNav("all");
                    }}
                  >
                    {tr("Nanti saja")}
                  </button>
                )}
                {ready && (
                  <button
                    className="hr-btn-ghost"
                    onClick={() => void cancelUpdate()}
                  >
                    {tr("Buang unduhan")}
                  </button>
                )}
                {!working && (
                  <button
                    className="hr-btn-ghost"
                    onClick={() => {
                      onUpdateSettings({
                        skipped_update_version: skipped
                          ? ""
                          : result.latest_version,
                      });
                      useUpdates.setState({ later: !skipped, message: "" });
                    }}
                  >
                    {skipped ? tr("Ingatkan lagi") : tr("Lewati versi ini")}
                  </button>
                )}
              </div>
              {!working && !direct && (
                <p>
                  {available.length
                    ? tr(
                        "Untuk rilis ini, simpan paket lalu buka secara manual.",
                      )
                    : tr("Belum ada paket untuk perangkat ini.")}
                </p>
              )}
              {!working && available.length > 0 && (
                <details open={!direct}>
                  <summary className="cursor-pointer py-1">
                    {tr("Simpan berkas manual")}
                  </summary>
                  <p className="my-2 leading-relaxed text-[var(--hr-text-muted)]">
                    {isAndroid
                      ? tr("Unduhan diperiksa dengan SHA-256.")
                      : tr(
                          "Berkas diperiksa dengan SHA-256. Windows mungkin menampilkan peringatan karena belum ada tanda tangan Authenticode.",
                        )}
                  </p>
                  <div className="flex flex-wrap gap-2">
                    {available.map((ext) => (
                      <button
                        className="hr-pill-btn"
                        key={ext}
                        onClick={() => void saveManually(ext)}
                      >
                        {tr("Unduh")} {ext.toUpperCase()}
                      </button>
                    ))}
                  </div>
                </details>
              )}
            </>
          )}
        </div>
      )}
      {message && (
        <p className="text-xs leading-relaxed" role="status">
          {message}
        </p>
      )}
      <details className="border-t border-[var(--hr-border-subtle)] pt-3 text-xs">
        <summary className="cursor-pointer py-1 font-medium">
          {tr("Pilihan pembaruan")}
        </summary>
        <fieldset
          className="mt-3 space-y-1 disabled:opacity-60"
          disabled={working || savingPrefs}
        >
          <div className="hr-segment-full">
            {(["stable", "prerelease"] as const).map((channel) => (
              <button
                type="button"
                className="hr-segment-btn"
                key={channel}
                data-active={(settings.update_channel ?? "stable") === channel}
                onClick={() => {
                  useUpdates.setState({ result: null, message: "" });
                  onUpdateSettings({ update_channel: channel });
                }}
              >
                {channel === "stable" ? tr("Stabil") : tr("Pratinjau")}
              </button>
            ))}
          </div>
          {(Object.keys(labels) as (keyof typeof labels)[]).map((key) => (
            <label
              className="flex min-h-11 items-center justify-between gap-3"
              key={key}
            >
              {labels[key]}
              <QuietSwitch
                label={labels[key]}
                checked={prefs[key]}
                onChange={(v) => void savePreference({ [key]: v })}
              />
            </label>
          ))}
        </fieldset>
        <p className="leading-relaxed text-[var(--hr-text-muted)]">
          {tr(
            "Pemeriksaan otomatis hanya sekali per sesi saat membuka Pengaturan. Pemasangan selalu menunggu keputusan Anda.",
          )}
        </p>
      </details>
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
          tr(
            'Kamus "{0}" berhasil ditambahkan ({1} entri).',
            added.name,
            added.entry_count.toLocaleString(appLocale),
          ),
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
            <span>{tr("Kamus Offline")}</span>
          </h2>
          <p
            className="mt-0.5 text-xs"
            style={{ color: "var(--hr-text-muted)" }}
          >
            {tr(
              "Pasang berkas kamus lokal agar arti kata bisa langsung dicek tanpa internet.",
            )}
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
          <span>{importingDict ? tr("Mengimpor…") : tr("Tambah Kamus")}</span>
        </button>
      </div>

      {dicts.length === 0 ? (
        <div
          className="hr-card-inset rounded-xl p-3.5 text-xs"
          style={{ color: "var(--hr-text-muted)" }}
        >
          {tr(
            "Belum ada kamus terpasang. Mendukung berkas .mdx dan .ifo beserta file pendamping di folder yang sama.",
          )}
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
                  label={tr("Aktifkan kamus {0}", d.name)}
                />
                <div className="min-w-0">
                  <div className="truncate text-[13px] font-medium">
                    {d.name}
                  </div>
                  <div
                    className="text-[11px] tabular-nums"
                    style={{ color: "var(--hr-text-faint)" }}
                  >
                    {countLabel("kata", d.entry_count)}
                  </div>
                </div>
              </div>
              <button
                type="button"
                onClick={() => {
                  void deleteLocalDictionary(d.id).then(() => {
                    setDicts((prev) => prev.filter((x) => x.id !== d.id));
                    onStatus(tr('Kamus "{0}" dihapus.', d.name));
                  });
                }}
                className="hr-icon-btn"
                style={{ width: 28, height: 28, color: "var(--hr-red)" }}
                title={tr("Hapus kamus")}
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
          tr(
            'Tombol {0} sudah dipakai oleh "{1}".',
            formatBindingLabel(binding),
            tr(conflict.label),
          ),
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
      onStatus(tr("Pintasan {0} ditambahkan.", formatBindingLabel(binding)));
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
              <span>{tr("Pintasan Keyboard")}</span>
            </div>
            <div
              className="mt-0.5 text-xs"
              style={{ color: "var(--hr-text-muted)" }}
            >
              {tr(
                "Atur tombol cepat untuk membuka halaman, mencari, atau menandai buku.",
              )}
            </div>
          </div>
        </div>
        <span
          className="shrink-0 text-xs tabular-nums"
          style={{ color: "var(--hr-text-faint)" }}
        >
          {customCount > 0 ? tr("{0} diubah", customCount) : tr("Bawaan")}
        </span>
      </summary>

      <div className="mt-4 space-y-3">
        <div className="flex justify-end">
          <button
            type="button"
            onClick={() => {
              onUpdateSettings({ shortcuts: {} });
              onStatus(tr("Pintasan keyboard dikembalikan ke bawaan."));
            }}
            className="hr-btn-ghost text-xs"
          >
            <RotateCcw className="h-3.5 w-3.5" />
            <span>{tr("Kembalikan Bawaan")}</span>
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
                    {tr(action.label)}
                  </div>
                  <div
                    className="text-[10.5px]"
                    style={{ color: "var(--hr-text-faint)" }}
                  >
                    {tr(action.group)}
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
                          title={tr("Hapus tombol")}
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
                    {isRec ? tr("Tekan tombol… (Esc batal)") : tr("+ Ubah")}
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
      if (!silent) onStatus(tr("Pengaturan integrasi disimpan."));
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
      if (!silent) onStatus(tr("Pengaturan sinkronisasi KOReader disimpan."));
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
                <span>{tr("Folder Catatan Obsidian")}</span>
              </h2>
              <p
                className="mt-0.5 text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {tr(
                  "Simpan catatan dan sorotan buku secara otomatis ke folder catatan lokal Anda.",
                )}
              </p>
            </div>
            <QuietSwitch
              checked={intCfg.obsidian_enabled}
              onChange={(next) => {
                const updated = { ...intCfg, obsidian_enabled: next };
                setIntCfg(updated);
                if (!next) void persistIntegrations(updated, null, true);
              }}
              label={tr("Aktifkan Folder Catatan Obsidian")}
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
                  placeholder={tr("Pilih folder tujuan catatan…")}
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
                  <span>{tr("Pilih Folder")}</span>
                </button>
              </div>

              <div className="space-y-2.5 text-xs">
                <div className="flex items-center justify-between gap-3">
                  <span>{tr("Perbarui otomatis saat catatan disimpan")}</span>
                  <QuietSwitch
                    checked={intCfg.obsidian_auto_sync}
                    onChange={(next) =>
                      setIntCfg({ ...intCfg, obsidian_auto_sync: next })
                    }
                    label={tr("Perbarui otomatis saat catatan disimpan")}
                  />
                </div>
                <div className="flex items-center justify-between gap-3">
                  <span>{tr("Sertakan info buku di bagian atas berkas")}</span>
                  <QuietSwitch
                    checked={intCfg.obsidian_include_frontmatter}
                    onChange={(next) =>
                      setIntCfg({
                        ...intCfg,
                        obsidian_include_frontmatter: next,
                      })
                    }
                    label={tr("Sertakan info buku di bagian atas berkas")}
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
                          tr(
                            "Berhasil menulis {0} berkas ({1} catatan).",
                            rep.files_written,
                            rep.notes_exported,
                          ),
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
                  <span>{tr("Ekspor Semua Sekarang")}</span>
                </button>
                <button
                  type="button"
                  onClick={() => void persistIntegrations(intCfg)}
                  className="hr-btn-primary-sm"
                >
                  <Save className="h-3.5 w-3.5" />
                  <span>{tr("Simpan")}</span>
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
                <span>{tr("Kartu Belajar Anki")}</span>
              </h2>
              <p
                className="mt-0.5 text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {tr(
                  "Kirim kosakata dan catatan penting langsung menjadi kartu hafalan di aplikasi Anki.",
                )}
              </p>
            </div>
            <QuietSwitch
              checked={intCfg.anki_enabled}
              onChange={(next) => {
                const updated = { ...intCfg, anki_enabled: next };
                setIntCfg(updated);
                if (!next) void persistIntegrations(updated, null, true);
              }}
              label={tr("Aktifkan Kartu Belajar Anki")}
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
                    {tr("Alamat Anki lokal")}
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
                    {tr("Kunci akses")}{" "}
                    {intCfg.has_anki_api_key
                      ? tr("(tersimpan aman)")
                      : tr("(opsional)")}
                  </span>
                  <input
                    type="password"
                    value={ankiKeyDraft}
                    onChange={(e) => setAnkiKeyDraft(e.target.value)}
                    placeholder={
                      intCfg.has_anki_api_key
                        ? tr("Kosongkan bila tidak diubah")
                        : tr("Opsional")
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
                    {tr("Nama dek catatan")}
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
                    {tr("Nama dek kosakata")}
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
                          tr(
                            "Terhubung ke Anki ({0} dek ditemukan).",
                            decks.length,
                          ),
                        ),
                      )
                      .catch((err) => onStatus(String(err)))
                      .finally(() => setTestingAnki(false));
                  }}
                  className="hr-pill-btn disabled:opacity-45"
                >
                  <span>
                    {testingAnki ? tr("Menguji…") : tr("Uji Koneksi")}
                  </span>
                </button>
                <button
                  type="button"
                  onClick={() => void persistIntegrations(intCfg)}
                  className="hr-btn-primary-sm"
                >
                  <Save className="h-3.5 w-3.5" />
                  <span>{tr("Simpan")}</span>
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
                <span>{tr("Sinkronisasi KOReader")}</span>
              </h2>
              <p
                className="mt-0.5 text-xs"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {tr(
                  "Samakan halaman terakhir yang dibaca antara Yomiri dan perangkat e-ink KOReader.",
                )}
              </p>
            </div>
            <QuietSwitch
              checked={koCfg.enabled}
              onChange={(next) => {
                const updated = { ...koCfg, enabled: next };
                setKoCfg(updated);
                if (!next) void persistKoreader(updated, true);
              }}
              label={tr("Aktifkan Sinkronisasi KOReader")}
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
                    {tr("Alamat layanan")}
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
                    {tr("Nama pengguna")}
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
                    {tr("Kata sandi")}{" "}
                    {koCfg.has_password ? tr("(tersimpan)") : ""}
                  </span>
                  <input
                    type="password"
                    value={koPassDraft}
                    onChange={(e) => setKoPassDraft(e.target.value)}
                    placeholder={
                      koCfg.has_password
                        ? tr("Kosongkan bila tetap")
                        : tr("Kata sandi")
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
                    ? tr(
                        "Terakhir sinkron: {0}",
                        new Date(koCfg.last_synced_at).toLocaleString(
                          appLocale,
                        ),
                      )
                    : tr("Belum pernah disinkronkan")}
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
                          onStatus(tr("Akun KOReader berhasil didaftarkan."));
                        })
                        .catch((err) => onStatus(String(err)))
                        .finally(() => setBusyKo(false));
                    }}
                    className="hr-btn-ghost disabled:opacity-40"
                  >
                    {tr("Daftar Akun")}
                  </button>
                  <button
                    type="button"
                    disabled={busyKo}
                    onClick={() => {
                      setBusyKo(true);
                      void persistKoreader(koCfg, true)
                        .then(() => testKoreaderConnection())
                        .then(() =>
                          onStatus(tr("Koneksi ke akun KOReader berhasil.")),
                        )
                        .catch((err) => onStatus(String(err)))
                        .finally(() => setBusyKo(false));
                    }}
                    className="hr-pill-btn disabled:opacity-45"
                  >
                    {tr("Uji Koneksi")}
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
                            tr(
                              "Sinkron KOReader selesai: {0} ditarik, {1} dikirim, {2} sama.",
                              rep.pulled,
                              rep.pushed,
                              rep.unchanged,
                            ),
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
                    <span>{tr("Sinkronkan")}</span>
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
        <h2 className="text-sm font-semibold">{tr("Akses jaringan")}</h2>
        <button
          className="hr-pill-btn"
          disabled={!grants.length}
          onClick={() => change(null, false)}
        >
          {tr("Matikan semua")}
        </button>
      </div>
      <p className="mt-1 text-xs text-[var(--hr-text-muted)]">
        {tr(
          "Katalog, sampul, metadata, pencarian web dan pembaruan tersedia saat aplikasi dibuka. Pengiriman data pribadi perlu izin. Perubahan berlaku sampai aplikasi ditutup.",
        )}
      </p>
      {error && <p role="alert">{error}</p>}
      <details className="mt-3">
        <summary className="cursor-pointer text-[13px] font-medium">
          {tr("Atur per layanan")}
        </summary>
        {(Object.keys(networkLabels) as NetworkFeature[]).map((f) => (
          <div
            key={f}
            className="mt-3 flex items-center justify-between gap-4 border-t border-[var(--hr-border-subtle)] pt-3"
          >
            <div>
              <h3 className="text-[13px] font-medium">
                {tr(networkLabels[f][0])}
              </h3>
              <p className="text-xs text-[var(--hr-text-muted)]">
                {tr(networkLabels[f][1])}
              </p>
            </div>
            <QuietSwitch
              label={tr(networkLabels[f][0])}
              checked={grants.includes(f)}
              onChange={(v) => change(f, v)}
            />
          </div>
        ))}
      </details>
    </section>
  );
}
