import { useCallback, useEffect, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  Cloud,
  FolderOpen,
  KeyRound,
  Laptop,
  LogOut,
  Mail,
  RefreshCw,
  RotateCcw,
  Save,
  ShieldCheck,
  Smartphone,
  Trash2,
  UserCheck,
  Wifi,
} from "lucide-react";
import {
  type ConflictStrategy,
  type ConnectionTestResult,
  DEFAULT_SYNC_CONFIG,
  type SyncConfig,
  type SyncProviderKind,
  type UserDevice,
  authLogin,
  authLogout,
  authRegister,
  authResetPassword,
  authSendOtp,
  authVerifyOtp,
  listDevices,
  pickSyncFolder,
  resetSyncState,
  revokeDevice,
  saveSyncConfig,
  testSyncConnection,
} from "../../lib/tauri";
import { useHareadStore } from "../../store/useHareadStore";

type AuthModeTab = "login" | "register" | "otp" | "reset";

const PROVIDER_OPTIONS: {
  id: SyncProviderKind;
  label: string;
  hint: string;
}[] = [
  {
    id: "none",
    label: "Lokal Saja",
    hint: "Data hanya disimpan di perangkat ini tanpa penyelarasan awan.",
  },
  {
    id: "haread_cloud",
    label: "haread Cloud",
    hint: "Sinkronkan progres, sorotan, catatan, sampul, dan buku via akun haread.",
  },
  {
    id: "web_dav",
    label: "WebDAV",
    hint: "Simpan pustaka terpadu di server WebDAV pribadi (Nextcloud, ownCloud, NAS).",
  },
  {
    id: "s3_r2",
    label: "S3 / R2",
    hint: "Gunakan bucket S3-kompatibel seperti Cloudflare R2, MinIO, atau Backblaze B2.",
  },
  {
    id: "local_folder",
    label: "Folder Lokal",
    hint: "Selaraskan lewat folder sinkronisasi bawaan (OneDrive, Dropbox, Syncthing).",
  },
];

const CONFLICT_OPTIONS: { id: ConflictStrategy; label: string }[] = [
  { id: "lastwritewins", label: "Terbaru Menang" },
  { id: "preferlocal", label: "Prioritaskan Lokal" },
  { id: "prefercloud", label: "Prioritaskan Cloud" },
];

const INTERVAL_OPTIONS: { value: number; label: string }[] = [
  { value: 0, label: "Mati" },
  { value: 5, label: "5 mnt" },
  { value: 15, label: "15 mnt" },
  { value: 30, label: "30 mnt" },
  { value: 60, label: "60 mnt" },
];

function formatDateTime(iso?: string | null): string {
  if (!iso) return "Belum pernah";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString("id-ID", {
    day: "2-digit",
    month: "short",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function CloudSyncWorkspace() {
  const authStatus = useHareadStore((s) => s.authStatus);
  const syncConfigView = useHareadStore((s) => s.syncConfigView);
  const syncing = useHareadStore((s) => s.syncing);
  const lastSyncReport = useHareadStore((s) => s.lastSyncReport);

  const setAuthStatus = useHareadStore((s) => s.setAuthStatus);
  const setSyncConfigView = useHareadStore((s) => s.setSyncConfigView);
  const refreshCloudState = useHareadStore((s) => s.refreshCloudState);
  const runSyncNow = useHareadStore((s) => s.runSyncNow);
  const setStatusMessage = useHareadStore((s) => s.setStatusMessage);

  const [draft, setDraft] = useState<SyncConfig>(
    syncConfigView?.config ?? DEFAULT_SYNC_CONFIG,
  );
  const [webdavPasswordInput, setWebdavPasswordInput] = useState("");
  const [s3SecretKeyInput, setS3SecretKeyInput] = useState("");
  const [smtpPasswordInput, setSmtpPasswordInput] = useState("");

  // Auth form states
  const [authTab, setAuthTab] = useState<AuthModeTab>("login");
  const [authEmail, setAuthEmail] = useState("");
  const [authPassword, setAuthPassword] = useState("");
  const [authDisplayName, setAuthDisplayName] = useState("");
  const [otpPurpose, setOtpPurpose] = useState<"login_otp" | "verify_email">(
    "login_otp",
  );
  const [otpCode, setOtpCode] = useState("");
  const [newPassword, setNewPassword] = useState("");
  const [verifyEmailCode, setVerifyEmailCode] = useState("");

  const [devices, setDevices] = useState<UserDevice[]>([]);
  const [loadingDevices, setLoadingDevices] = useState(false);
  const [authBusy, setAuthBusy] = useState(false);
  const [savingConfig, setSavingConfig] = useState(false);
  const [testingConn, setTestingConn] = useState(false);
  const [testResult, setTestResult] = useState<ConnectionTestResult | null>(
    null,
  );
  const [authFeedback, setAuthFeedback] = useState<{
    ok: boolean;
    text: string;
  } | null>(null);

  useEffect(() => {
    void refreshCloudState();
  }, [refreshCloudState]);

  useEffect(() => {
    if (syncConfigView?.config) {
      setDraft(syncConfigView.config);
    }
  }, [syncConfigView]);

  const loadDevicesList = useCallback(async () => {
    if (!authStatus?.authenticated) {
      setDevices([]);
      return;
    }
    setLoadingDevices(true);
    try {
      const list = await listDevices();
      setDevices(list);
    } catch {
      /* keep silent when offline */
    } finally {
      setLoadingDevices(false);
    }
  }, [authStatus?.authenticated]);

  useEffect(() => {
    void loadDevicesList();
  }, [loadDevicesList]);

  const persistConfig = async (
    nextConfig: SyncConfig,
    clearSecret?: "webdav" | "s3" | "smtp",
  ) => {
    setSavingConfig(true);
    try {
      const saved = await saveSyncConfig(nextConfig, {
        webdavPassword:
          clearSecret === "webdav"
            ? ""
            : webdavPasswordInput.trim()
              ? webdavPasswordInput
              : null,
        s3SecretKey:
          clearSecret === "s3"
            ? ""
            : s3SecretKeyInput.trim()
              ? s3SecretKeyInput
              : null,
        smtpAppPassword:
          clearSecret === "smtp"
            ? ""
            : smtpPasswordInput.trim()
              ? smtpPasswordInput
              : null,
      });
      setSyncConfigView(saved);
      setWebdavPasswordInput("");
      setS3SecretKeyInput("");
      setSmtpPasswordInput("");
      await refreshCloudState();
      setStatusMessage("Pengaturan Cloud & Sinkronisasi disimpan.");
      return saved;
    } catch (err) {
      setStatusMessage(`Gagal menyimpan konfigurasi: ${String(err)}`);
      return null;
    } finally {
      setSavingConfig(false);
    }
  };

  const handleSaveGatewayUrl = async () => {
    const clean = draft.gateway_url.trim().replace(/\/+$/, "");
    if (!clean) {
      setAuthFeedback({
        ok: false,
        text: "Alamat server cloud tidak boleh kosong.",
      });
      return;
    }
    const next = { ...draft, gateway_url: clean };
    setDraft(next);
    await persistConfig(next);
  };

  const handleLogin = async (e: React.FormEvent) => {
    e.preventDefault();
    setAuthBusy(true);
    setAuthFeedback(null);
    try {
      const next = await authLogin(authEmail.trim(), authPassword);
      setAuthStatus(next);
      setAuthPassword("");
      await refreshCloudState();
      setStatusMessage("Berhasil masuk ke akun haread Cloud.");
    } catch (err) {
      setAuthFeedback({ ok: false, text: String(err) });
    } finally {
      setAuthBusy(false);
    }
  };

  const handleRegister = async (e: React.FormEvent) => {
    e.preventDefault();
    setAuthBusy(true);
    setAuthFeedback(null);
    try {
      const next = await authRegister(
        authEmail.trim(),
        authPassword,
        authDisplayName.trim() || null,
      );
      setAuthStatus(next);
      setAuthPassword("");
      await refreshCloudState();
      setStatusMessage("Akun haread Cloud berhasil dibuat dan masuk.");
    } catch (err) {
      setAuthFeedback({ ok: false, text: String(err) });
    } finally {
      setAuthBusy(false);
    }
  };

  const handleSendOtp = async (
    purpose: "verify_email" | "login_otp" | "reset_password",
    targetEmail: string,
  ) => {
    if (!targetEmail.trim()) {
      setAuthFeedback({
        ok: false,
        text: "Masukkan alamat surel terlebih dahulu.",
      });
      return;
    }
    setAuthBusy(true);
    setAuthFeedback(null);
    try {
      await authSendOtp(targetEmail.trim(), purpose);
      setAuthFeedback({
        ok: true,
        text: `Kode verifikasi dikirim ke ${targetEmail.trim()}. Periksa kotak masuk Anda.`,
      });
    } catch (err) {
      setAuthFeedback({ ok: false, text: String(err) });
    } finally {
      setAuthBusy(false);
    }
  };

  const handleVerifyOtp = async (
    purpose: "verify_email" | "login_otp",
    targetEmail: string,
    code: string,
  ) => {
    setAuthBusy(true);
    setAuthFeedback(null);
    try {
      const next = await authVerifyOtp(
        targetEmail.trim(),
        purpose,
        code.trim(),
      );
      setAuthStatus(next);
      setOtpCode("");
      setVerifyEmailCode("");
      await refreshCloudState();
      setStatusMessage(
        purpose === "verify_email"
          ? "Alamat surel berhasil diverifikasi."
          : "Berhasil masuk dengan kode verifikasi.",
      );
    } catch (err) {
      setAuthFeedback({ ok: false, text: String(err) });
    } finally {
      setAuthBusy(false);
    }
  };

  const handleResetPassword = async (e: React.FormEvent) => {
    e.preventDefault();
    setAuthBusy(true);
    setAuthFeedback(null);
    try {
      await authResetPassword(authEmail.trim(), otpCode.trim(), newPassword);
      setOtpCode("");
      setNewPassword("");
      setAuthTab("login");
      setAuthFeedback({
        ok: true,
        text: "Kata sandi berhasil diperbarui. Silakan masuk dengan sandi baru.",
      });
    } catch (err) {
      setAuthFeedback({ ok: false, text: String(err) });
    } finally {
      setAuthBusy(false);
    }
  };

  const handleLogout = async () => {
    setAuthBusy(true);
    try {
      const next = await authLogout();
      setAuthStatus(next);
      setDevices([]);
      await refreshCloudState();
      setStatusMessage("Anda telah keluar dari akun haread Cloud.");
    } finally {
      setAuthBusy(false);
    }
  };

  const handleRevokeDevice = async (deviceId: string) => {
    try {
      const updated = await revokeDevice(deviceId);
      setDevices(updated);
      setStatusMessage("Akses perangkat dicabut.");
    } catch (err) {
      setStatusMessage(`Gagal mencabut perangkat: ${String(err)}`);
    }
  };

  const handlePickFolder = async () => {
    const picked = await pickSyncFolder();
    if (picked) {
      setDraft((prev) => ({ ...prev, local_folder_path: picked }));
    }
  };

  const handleTestConnection = async () => {
    setTestingConn(true);
    setTestResult(null);
    try {
      const saved = await persistConfig(draft);
      if (!saved) return;
      const result = await testSyncConnection();
      setTestResult(result);
    } catch (err) {
      setTestResult({
        ok: false,
        provider: draft.provider,
        latency_ms: 0,
        message: String(err),
      });
    } finally {
      setTestingConn(false);
    }
  };

  const handleResetCursor = async () => {
    if (
      !window.confirm(
        "Setel ulang riwayat sinkronisasi? Sinkronisasi berikutnya akan membandingkan ulang seluruh catatan dan buku.",
      )
    ) {
      return;
    }
    try {
      const updated = await resetSyncState();
      setSyncConfigView(updated);
      setTestResult(null);
      setStatusMessage("Riwayat sinkronisasi disetel ulang.");
    } catch (err) {
      setStatusMessage(`Gagal menyetel ulang: ${String(err)}`);
    }
  };

  const activeProviderMeta =
    PROVIDER_OPTIONS.find((p) => p.id === draft.provider) ??
    PROVIDER_OPTIONS[0];

  const isHealthySync =
    draft.provider !== "none" &&
    !draft.needs_reauth &&
    !draft.last_error &&
    Boolean(draft.last_sync_at);

  return (
    <div className="flex-1 overflow-y-auto p-4 sm:p-6">
      <div className="mx-auto max-w-3xl space-y-6 pb-10">
        <div>
          <h1 className="text-xl font-semibold">Cloud &amp; Sinkronisasi</h1>
          <p
            className="mt-1 text-sm leading-relaxed"
            style={{ color: "var(--hr-text-muted)" }}
          >
            Selaraskan progres baca, catatan, bookmark, sampul, dan berkas buku
            antar perangkat atau ke penyimpanan pribadi Anda.
          </p>
        </div>

        {/* 1. Ringkasan Status & Aksi Cepat */}
        <section className="hr-card space-y-4 rounded-2xl p-5">
          <div className="flex flex-wrap items-start justify-between gap-4">
            <div className="space-y-1">
              <div className="flex items-center gap-2 text-sm font-semibold">
                <Cloud
                  className="h-4 w-4"
                  style={{
                    color: draft.needs_reauth
                      ? "var(--hr-amber)"
                      : draft.last_error
                        ? "var(--hr-red)"
                        : isHealthySync
                          ? "var(--hr-green)"
                          : "var(--hr-text-muted)",
                  }}
                />
                <span>Status Sinkronisasi</span>
                <span
                  className="rounded-full px-2.5 py-0.5 text-[11px] font-medium"
                  style={{
                    backgroundColor: "var(--hr-bg)",
                    color: "var(--hr-text-muted)",
                  }}
                >
                  {activeProviderMeta.label}
                </span>
              </div>
              <div
                className="text-xs tabular-nums"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Terakhir diselaraskan: {formatDateTime(draft.last_sync_at)}
                {draft.last_sync_status ? ` · ${draft.last_sync_status}` : ""}
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                disabled={testingConn || savingConfig}
                onClick={() => void handleTestConnection()}
                className="hr-pill-btn disabled:opacity-50"
                style={{
                  backgroundColor: "var(--hr-bg)",
                  color: "var(--hr-text)",
                }}
              >
                <Wifi className="h-3.5 w-3.5" />
                <span>{testingConn ? "Menguji…" : "Uji Koneksi"}</span>
              </button>
              <button
                type="button"
                disabled={syncing || draft.provider === "none"}
                onClick={() => void runSyncNow()}
                className="hr-btn-primary-sm disabled:opacity-50"
              >
                <RefreshCw
                  className={`h-3.5 w-3.5 ${syncing ? "animate-spin" : ""}`}
                />
                <span>
                  {syncing ? "Menyelaraskan…" : "Sinkronkan Sekarang"}
                </span>
              </button>
            </div>
          </div>

          {draft.needs_reauth && (
            <div
              className="hr-card-inset flex items-start gap-2.5 rounded-xl p-3.5 text-xs"
              style={{ borderColor: "var(--hr-amber)" }}
            >
              <AlertTriangle
                className="mt-0.5 h-4 w-4 shrink-0"
                style={{ color: "var(--hr-amber)" }}
              />
              <div>
                <div
                  className="font-semibold"
                  style={{ color: "var(--hr-amber)" }}
                >
                  Sesi akun berakhir — perlu masuk ulang
                </div>
                <p
                  className="mt-0.5"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Pengaturan penyimpanan Anda tetap aman. Masuk ulang di bagian
                  Akun di bawah untuk melanjutkan sinkronisasi.
                </p>
              </div>
            </div>
          )}

          {draft.last_error && !draft.needs_reauth && (
            <div
              className="hr-card-inset flex items-start gap-2.5 rounded-xl p-3.5 text-xs"
              style={{ borderColor: "var(--hr-red)" }}
            >
              <AlertTriangle
                className="mt-0.5 h-4 w-4 shrink-0"
                style={{ color: "var(--hr-red)" }}
              />
              <div style={{ color: "var(--hr-red)" }}>{draft.last_error}</div>
            </div>
          )}

          {testResult && (
            <div
              className="hr-card-inset flex items-center justify-between gap-3 rounded-xl px-4 py-3 text-xs"
              style={{
                borderColor: testResult.ok
                  ? "var(--hr-green)"
                  : "var(--hr-red)",
              }}
            >
              <div className="flex items-center gap-2">
                {testResult.ok ? (
                  <CheckCircle2
                    className="h-4 w-4 shrink-0"
                    style={{ color: "var(--hr-green)" }}
                  />
                ) : (
                  <AlertTriangle
                    className="h-4 w-4 shrink-0"
                    style={{ color: "var(--hr-red)" }}
                  />
                )}
                <span>{testResult.message}</span>
              </div>
              {testResult.ok && (
                <span
                  className="shrink-0 tabular-nums"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {testResult.latency_ms} ms
                </span>
              )}
            </div>
          )}

          {lastSyncReport && (
            <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-5">
              {[
                { label: "Terkirim", val: lastSyncReport.pushed_records },
                { label: "Diterima", val: lastSyncReport.pulled_records },
                { label: "Konflik", val: lastSyncReport.conflicts_resolved },
                { label: "Unggah Berkas", val: lastSyncReport.uploaded_files },
                { label: "Unduh Berkas", val: lastSyncReport.downloaded_files },
              ].map((stat) => (
                <div
                  key={stat.label}
                  className="hr-card-inset rounded-xl px-3 py-2.5"
                >
                  <div
                    className="text-[11px]"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    {stat.label}
                  </div>
                  <div className="mt-0.5 text-base font-semibold tabular-nums">
                    {stat.val}
                  </div>
                </div>
              ))}
            </div>
          )}
        </section>

        {/* 2. Akun Cloud haread & Perangkat */}
        <section className="hr-card space-y-4 rounded-2xl p-5">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-2 text-sm font-semibold">
              <ShieldCheck
                className="h-4 w-4"
                style={{ color: "var(--hr-text-muted)" }}
              />
              <span>Akun haread Cloud</span>
            </div>
            {syncConfigView?.device_id && (
              <span
                className="text-[11px] tabular-nums"
                style={{ color: "var(--hr-text-faint)" }}
                title={syncConfigView.device_id}
              >
                ID Perangkat: {syncConfigView.device_id.slice(0, 8)}…
              </span>
            )}
          </div>

          {/* Alamat Server Cloud */}
          <div className="flex flex-wrap items-center gap-2">
            <input
              value={draft.gateway_url}
              onChange={(e) =>
                setDraft((prev) => ({ ...prev, gateway_url: e.target.value }))
              }
              placeholder="http://127.0.0.1:8787"
              className="hr-input h-9 min-w-[220px] flex-1 px-3 text-xs"
            />
            <button
              type="button"
              disabled={savingConfig}
              onClick={() => void handleSaveGatewayUrl()}
              className="hr-pill-btn h-9"
              style={{
                backgroundColor: "var(--hr-bg)",
                color: "var(--hr-text)",
              }}
            >
              Simpan Alamat Server
            </button>
          </div>

          {authFeedback && (
            <div
              className="hr-card-inset rounded-xl px-3.5 py-2.5 text-xs"
              style={{
                borderColor: authFeedback.ok
                  ? "var(--hr-green)"
                  : "var(--hr-red)",
                color: authFeedback.ok ? "var(--hr-green)" : "var(--hr-red)",
              }}
            >
              {authFeedback.text}
            </div>
          )}

          {authStatus?.authenticated && authStatus.user ? (
            <div className="space-y-4">
              <div className="hr-card-inset flex flex-wrap items-center justify-between gap-4 rounded-xl p-4">
                <div className="flex min-w-0 items-center gap-3">
                  <div
                    className="flex h-10 w-10 shrink-0 items-center justify-center rounded-full text-sm font-semibold uppercase"
                    style={{
                      backgroundColor: "var(--hr-surface)",
                      color: "var(--hr-text)",
                    }}
                  >
                    {(
                      authStatus.user.displayName ||
                      authStatus.user.email ||
                      "H"
                    ).slice(0, 1)}
                  </div>
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="truncate text-sm font-semibold">
                        {authStatus.user.displayName || authStatus.user.email}
                      </span>
                      <span
                        className="rounded-full px-2 py-0.5 text-[10.5px] font-medium"
                        style={{
                          backgroundColor: "var(--hr-surface)",
                          color: authStatus.user.emailVerifiedAt
                            ? "var(--hr-green)"
                            : "var(--hr-amber)",
                        }}
                      >
                        {authStatus.user.emailVerifiedAt
                          ? "Terverifikasi"
                          : "Belum verifikasi"}
                      </span>
                    </div>
                    <div
                      className="truncate text-xs"
                      style={{ color: "var(--hr-text-muted)" }}
                    >
                      {authStatus.user.email}
                    </div>
                  </div>
                </div>

                <button
                  type="button"
                  disabled={authBusy}
                  onClick={() => void handleLogout()}
                  className="hr-pill-btn"
                  data-danger="true"
                  style={{ backgroundColor: "var(--hr-surface)" }}
                >
                  <LogOut className="h-3.5 w-3.5" />
                  <span>Keluar</span>
                </button>
              </div>

              {!authStatus.user.emailVerifiedAt && (
                <div className="hr-card-inset space-y-2.5 rounded-xl p-4">
                  <div className="text-xs font-semibold">
                    Verifikasi Alamat Surel
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    <button
                      type="button"
                      disabled={authBusy}
                      onClick={() =>
                        void handleSendOtp(
                          "verify_email",
                          authStatus.user?.email ?? "",
                        )
                      }
                      className="hr-pill-btn"
                      style={{
                        backgroundColor: "var(--hr-surface)",
                        color: "var(--hr-text)",
                      }}
                    >
                      Kirim Kode OTP
                    </button>
                    <input
                      value={verifyEmailCode}
                      onChange={(e) => setVerifyEmailCode(e.target.value)}
                      placeholder="Kode 6 digit"
                      className="hr-input h-8 w-32 px-3 text-xs tabular-nums"
                    />
                    <button
                      type="button"
                      disabled={authBusy || !verifyEmailCode.trim()}
                      onClick={() =>
                        void handleVerifyOtp(
                          "verify_email",
                          authStatus.user?.email ?? "",
                          verifyEmailCode,
                        )
                      }
                      className="hr-btn-primary-sm h-8 disabled:opacity-50"
                    >
                      Verifikasi
                    </button>
                  </div>
                </div>
              )}

              {/* Perangkat Aktif */}
              <div className="hr-card-inset space-y-3 rounded-xl p-4">
                <div className="flex items-center justify-between">
                  <div className="text-xs font-semibold">
                    Perangkat Terhubung ({devices.length})
                  </div>
                  <button
                    type="button"
                    disabled={loadingDevices}
                    onClick={() => void loadDevicesList()}
                    className="hr-btn-ghost"
                  >
                    <RefreshCw
                      className={`h-3.5 w-3.5 ${loadingDevices ? "animate-spin" : ""}`}
                    />
                    <span>Muat Ulang</span>
                  </button>
                </div>

                {devices.length === 0 ? (
                  <div
                    className="text-xs"
                    style={{ color: "var(--hr-text-faint)" }}
                  >
                    Belum ada daftar perangkat atau server sedang tidak
                    terjangkau.
                  </div>
                ) : (
                  <div className="space-y-1.5">
                    {devices.map((dev) => (
                      <div
                        key={dev.id}
                        className="flex items-center justify-between gap-3 rounded-lg px-3 py-2"
                        style={{ backgroundColor: "var(--hr-surface)" }}
                      >
                        <div className="flex min-w-0 items-center gap-2.5">
                          {dev.platform === "android" ||
                          dev.platform === "ios" ? (
                            <Smartphone
                              className="h-4 w-4 shrink-0"
                              style={{ color: "var(--hr-text-muted)" }}
                            />
                          ) : (
                            <Laptop
                              className="h-4 w-4 shrink-0"
                              style={{ color: "var(--hr-text-muted)" }}
                            />
                          )}
                          <div className="min-w-0">
                            <div className="flex items-center gap-2 text-xs font-medium">
                              <span className="truncate">{dev.device_name}</span>
                              {dev.is_current && (
                                <span
                                  className="rounded-full px-2 py-0.5 text-[10px]"
                                  style={{
                                    backgroundColor: "var(--hr-selected)",
                                    color: "var(--hr-green)",
                                  }}
                                >
                                  Perangkat ini
                                </span>
                              )}
                            </div>
                            <div
                              className="text-[11px] tabular-nums"
                              style={{ color: "var(--hr-text-faint)" }}
                            >
                              {dev.platform} · v{dev.app_version} · Aktif{" "}
                              {formatDateTime(dev.last_seen_at)}
                            </div>
                          </div>
                        </div>
                        {!dev.is_current && (
                          <button
                            type="button"
                            onClick={() => void handleRevokeDevice(dev.id)}
                            className="hr-btn-ghost shrink-0"
                            data-danger="true"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                            <span>Putus</span>
                          </button>
                        )}
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          ) : (
            <div className="hr-card-inset space-y-4 rounded-xl p-4">
              <div className="hr-segment flex-wrap">
                {(
                  [
                    { id: "login", label: "Masuk" },
                    { id: "register", label: "Daftar" },
                    { id: "otp", label: "Masuk OTP" },
                    { id: "reset", label: "Reset Sandi" },
                  ] as const
                ).map((t) => (
                  <button
                    key={t.id}
                    type="button"
                    onClick={() => {
                      setAuthTab(t.id);
                      setAuthFeedback(null);
                    }}
                    className="hr-segment-btn"
                    data-active={authTab === t.id}
                  >
                    {t.label}
                  </button>
                ))}
              </div>

              {authTab === "login" && (
                <form
                  onSubmit={(e) => void handleLogin(e)}
                  className="grid grid-cols-1 gap-3 sm:grid-cols-2"
                >
                  <input
                    type="email"
                    required
                    value={authEmail}
                    onChange={(e) => setAuthEmail(e.target.value)}
                    placeholder="Alamat surel"
                    className="hr-input h-9 px-3 text-xs"
                  />
                  <input
                    type="password"
                    required
                    value={authPassword}
                    onChange={(e) => setAuthPassword(e.target.value)}
                    placeholder="Kata sandi"
                    className="hr-input h-9 px-3 text-xs"
                  />
                  <div className="sm:col-span-2 flex justify-end">
                    <button
                      type="submit"
                      disabled={authBusy}
                      className="hr-btn-primary-sm disabled:opacity-50"
                    >
                      <UserCheck className="h-3.5 w-3.5" />
                      <span>{authBusy ? "Memproses…" : "Masuk"}</span>
                    </button>
                  </div>
                </form>
              )}

              {authTab === "register" && (
                <form
                  onSubmit={(e) => void handleRegister(e)}
                  className="grid grid-cols-1 gap-3 sm:grid-cols-3"
                >
                  <input
                    value={authDisplayName}
                    onChange={(e) => setAuthDisplayName(e.target.value)}
                    placeholder="Nama panggilan (opsional)"
                    className="hr-input h-9 px-3 text-xs"
                  />
                  <input
                    type="email"
                    required
                    value={authEmail}
                    onChange={(e) => setAuthEmail(e.target.value)}
                    placeholder="Alamat surel"
                    className="hr-input h-9 px-3 text-xs"
                  />
                  <input
                    type="password"
                    required
                    minLength={8}
                    value={authPassword}
                    onChange={(e) => setAuthPassword(e.target.value)}
                    placeholder="Kata sandi (min. 8 karakter)"
                    className="hr-input h-9 px-3 text-xs"
                  />
                  <div className="sm:col-span-3 flex justify-end">
                    <button
                      type="submit"
                      disabled={authBusy}
                      className="hr-btn-primary-sm disabled:opacity-50"
                    >
                      <span>{authBusy ? "Mendaftar…" : "Buat Akun"}</span>
                    </button>
                  </div>
                </form>
              )}

              {authTab === "otp" && (
                <div className="space-y-3">
                  <div className="flex flex-wrap items-center gap-2">
                    <input
                      type="email"
                      value={authEmail}
                      onChange={(e) => setAuthEmail(e.target.value)}
                      placeholder="Alamat surel terdaftar"
                      className="hr-input h-9 min-w-[200px] flex-1 px-3 text-xs"
                    />
                    <select
                      value={otpPurpose}
                      onChange={(e) =>
                        setOtpPurpose(
                          e.target.value as "login_otp" | "verify_email",
                        )
                      }
                      className="hr-select h-9 px-2.5 text-xs"
                    >
                      <option value="login_otp">Masuk tanpa sandi</option>
                      <option value="verify_email">Verifikasi surel</option>
                    </select>
                    <button
                      type="button"
                      disabled={authBusy}
                      onClick={() => void handleSendOtp(otpPurpose, authEmail)}
                      className="hr-pill-btn h-9"
                      style={{
                        backgroundColor: "var(--hr-surface)",
                        color: "var(--hr-text)",
                      }}
                    >
                      Kirim OTP
                    </button>
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    <input
                      value={otpCode}
                      onChange={(e) => setOtpCode(e.target.value)}
                      placeholder="Masukkan kode OTP 6 digit"
                      className="hr-input h-9 w-48 px-3 text-xs tabular-nums"
                    />
                    <button
                      type="button"
                      disabled={authBusy || !otpCode.trim() || !authEmail.trim()}
                      onClick={() =>
                        void handleVerifyOtp(otpPurpose, authEmail, otpCode)
                      }
                      className="hr-btn-primary-sm h-9 disabled:opacity-50"
                    >
                      <KeyRound className="h-3.5 w-3.5" />
                      <span>Verifikasi OTP</span>
                    </button>
                  </div>
                </div>
              )}

              {authTab === "reset" && (
                <form
                  onSubmit={(e) => void handleResetPassword(e)}
                  className="space-y-3"
                >
                  <div className="flex flex-wrap gap-2">
                    <input
                      type="email"
                      required
                      value={authEmail}
                      onChange={(e) => setAuthEmail(e.target.value)}
                      placeholder="Alamat surel akun"
                      className="hr-input h-9 flex-1 px-3 text-xs"
                    />
                    <button
                      type="button"
                      disabled={authBusy}
                      onClick={() =>
                        void handleSendOtp("reset_password", authEmail)
                      }
                      className="hr-pill-btn h-9"
                      style={{
                        backgroundColor: "var(--hr-surface)",
                        color: "var(--hr-text)",
                      }}
                    >
                      Kirim Kode Reset
                    </button>
                  </div>
                  <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    <input
                      required
                      value={otpCode}
                      onChange={(e) => setOtpCode(e.target.value)}
                      placeholder="Kode OTP reset"
                      className="hr-input h-9 px-3 text-xs tabular-nums"
                    />
                    <input
                      type="password"
                      required
                      minLength={8}
                      value={newPassword}
                      onChange={(e) => setNewPassword(e.target.value)}
                      placeholder="Kata sandi baru (min. 8 karakter)"
                      className="hr-input h-9 px-3 text-xs"
                    />
                  </div>
                  <div className="flex justify-end">
                    <button
                      type="submit"
                      disabled={authBusy}
                      className="hr-btn-primary-sm disabled:opacity-50"
                    >
                      Perbarui Kata Sandi
                    </button>
                  </div>
                </form>
              )}
            </div>
          )}
        </section>

        {/* 3. Target Penyimpanan & Aturan Sinkronisasi */}
        <section className="hr-card space-y-5 rounded-2xl p-5">
          <div>
            <div className="text-sm font-semibold">Target Penyimpanan</div>
            <p
              className="mt-0.5 text-xs"
              style={{ color: "var(--hr-text-muted)" }}
            >
              {activeProviderMeta.hint}
            </p>
            <div className="hr-segment mt-3 flex-wrap">
              {PROVIDER_OPTIONS.map((opt) => (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() =>
                    setDraft((prev) => ({ ...prev, provider: opt.id }))
                  }
                  className="hr-segment-btn"
                  data-active={draft.provider === opt.id}
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </div>

          {draft.provider === "haread_cloud" && (
            <div className="hr-card-inset space-y-2 rounded-xl p-4 text-xs">
              <div className="font-semibold">haread Cloud Terintegrasi</div>
              <p style={{ color: "var(--hr-text-muted)" }}>
                Seluruh metadata, progres baca, catatan, sampul, dan berkas buku
                diselaraskan aman menggunakan akun haread Cloud di atas.
              </p>
              {!authStatus?.authenticated && (
                <p style={{ color: "var(--hr-amber)" }}>
                  Masuk ke akun haread Cloud di bagian atas sebelum menjalankan
                  sinkronisasi.
                </p>
              )}
            </div>
          )}

          {draft.provider === "web_dav" && (
            <div className="hr-card-inset space-y-3 rounded-xl p-4">
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <label className="space-y-1 text-xs">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    URL Server WebDAV
                  </span>
                  <input
                    value={draft.webdav_url}
                    onChange={(e) =>
                      setDraft((prev) => ({
                        ...prev,
                        webdav_url: e.target.value,
                      }))
                    }
                    placeholder="https://cloud.example.com/remote.php/dav/files/user"
                    className="hr-input h-9 w-full px-3 text-xs"
                  />
                </label>
                <label className="space-y-1 text-xs">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    Folder Root di Server
                  </span>
                  <input
                    value={draft.webdav_root_path}
                    onChange={(e) =>
                      setDraft((prev) => ({
                        ...prev,
                        webdav_root_path: e.target.value,
                      }))
                    }
                    placeholder="/haread-sync"
                    className="hr-input h-9 w-full px-3 text-xs"
                  />
                </label>
                <label className="space-y-1 text-xs">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    Nama Pengguna
                  </span>
                  <input
                    value={draft.webdav_username}
                    onChange={(e) =>
                      setDraft((prev) => ({
                        ...prev,
                        webdav_username: e.target.value,
                      }))
                    }
                    placeholder="nama@email.com"
                    className="hr-input h-9 w-full px-3 text-xs"
                  />
                </label>
                <label className="space-y-1 text-xs">
                  <div className="flex items-center justify-between">
                    <span style={{ color: "var(--hr-text-muted)" }}>
                      Kata Sandi / App Password
                    </span>
                    {syncConfigView?.has_webdav_password && (
                      <button
                        type="button"
                        onClick={() => void persistConfig(draft, "webdav")}
                        className="text-[11px] hover:underline"
                        style={{ color: "var(--hr-red)" }}
                      >
                        Hapus sandi
                      </button>
                    )}
                  </div>
                  <input
                    type="password"
                    value={webdavPasswordInput}
                    onChange={(e) => setWebdavPasswordInput(e.target.value)}
                    placeholder={
                      syncConfigView?.has_webdav_password
                        ? "Tersimpan aman — isi untuk mengganti"
                        : "Masukkan kata sandi WebDAV"
                    }
                    className="hr-input h-9 w-full px-3 text-xs"
                  />
                </label>
              </div>
            </div>
          )}

          {draft.provider === "s3_r2" && (
            <div className="hr-card-inset space-y-3 rounded-xl p-4">
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <label className="space-y-1 text-xs">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    Endpoint URL S3 / R2
                  </span>
                  <input
                    value={draft.s3_endpoint}
                    onChange={(e) =>
                      setDraft((prev) => ({
                        ...prev,
                        s3_endpoint: e.target.value,
                      }))
                    }
                    placeholder="https://<account-id>.r2.cloudflarestorage.com"
                    className="hr-input h-9 w-full px-3 text-xs"
                  />
                </label>
                <label className="space-y-1 text-xs">
                  <span style={{ color: "var(--hr-text-muted)" }}>Region</span>
                  <input
                    value={draft.s3_region}
                    onChange={(e) =>
                      setDraft((prev) => ({
                        ...prev,
                        s3_region: e.target.value,
                      }))
                    }
                    placeholder="auto / us-east-1"
                    className="hr-input h-9 w-full px-3 text-xs"
                  />
                </label>
                <label className="space-y-1 text-xs">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    Nama Bucket
                  </span>
                  <input
                    value={draft.s3_bucket}
                    onChange={(e) =>
                      setDraft((prev) => ({
                        ...prev,
                        s3_bucket: e.target.value,
                      }))
                    }
                    placeholder="haread-library"
                    className="hr-input h-9 w-full px-3 text-xs"
                  />
                </label>
                <label className="space-y-1 text-xs">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    Prefix Folder
                  </span>
                  <input
                    value={draft.s3_prefix}
                    onChange={(e) =>
                      setDraft((prev) => ({
                        ...prev,
                        s3_prefix: e.target.value,
                      }))
                    }
                    placeholder="haread-sync"
                    className="hr-input h-9 w-full px-3 text-xs"
                  />
                </label>
                <label className="space-y-1 text-xs">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    Access Key ID
                  </span>
                  <input
                    value={draft.s3_access_key_id}
                    onChange={(e) =>
                      setDraft((prev) => ({
                        ...prev,
                        s3_access_key_id: e.target.value,
                      }))
                    }
                    placeholder="Access Key ID"
                    className="hr-input h-9 w-full px-3 text-xs"
                  />
                </label>
                <label className="space-y-1 text-xs">
                  <div className="flex items-center justify-between">
                    <span style={{ color: "var(--hr-text-muted)" }}>
                      Secret Access Key
                    </span>
                    {syncConfigView?.has_s3_secret_key && (
                      <button
                        type="button"
                        onClick={() => void persistConfig(draft, "s3")}
                        className="text-[11px] hover:underline"
                        style={{ color: "var(--hr-red)" }}
                      >
                        Hapus kunci
                      </button>
                    )}
                  </div>
                  <input
                    type="password"
                    value={s3SecretKeyInput}
                    onChange={(e) => setS3SecretKeyInput(e.target.value)}
                    placeholder={
                      syncConfigView?.has_s3_secret_key
                        ? "Tersimpan aman — isi untuk mengganti"
                        : "Secret Access Key"
                    }
                    className="hr-input h-9 w-full px-3 text-xs"
                  />
                </label>
              </div>
              <label className="flex items-center gap-2.5 text-xs">
                <input
                  type="checkbox"
                  checked={draft.s3_force_path_style}
                  onChange={(e) =>
                    setDraft((prev) => ({
                      ...prev,
                      s3_force_path_style: e.target.checked,
                    }))
                  }
                />
                <span>
                  Gunakan Path-Style URL (disarankan untuk Cloudflare R2 &amp;
                  MinIO)
                </span>
              </label>
            </div>
          )}

          {draft.provider === "local_folder" && (
            <div className="hr-card-inset space-y-2.5 rounded-xl p-4">
              <div
                className="text-xs font-medium"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Lokasi Folder Sinkronisasi
              </div>
              <div className="flex flex-wrap gap-2">
                <input
                  value={draft.local_folder_path}
                  onChange={(e) =>
                    setDraft((prev) => ({
                      ...prev,
                      local_folder_path: e.target.value,
                    }))
                  }
                  placeholder="Pilih folder OneDrive, Dropbox, iCloud, atau Syncthing…"
                  className="hr-input h-9 min-w-[220px] flex-1 px-3 text-xs"
                />
                <button
                  type="button"
                  onClick={() => void handlePickFolder()}
                  className="hr-pill-btn h-9"
                  style={{
                    backgroundColor: "var(--hr-surface)",
                    color: "var(--hr-text)",
                  }}
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                  <span>Pilih Folder…</span>
                </button>
              </div>
            </div>
          )}

          {/* Resolusi Konflik & Jadwal Otomatis */}
          <div
            className="grid grid-cols-1 gap-4 border-t pt-4 md:grid-cols-2"
            style={{ borderColor: "var(--hr-border-subtle)" }}
          >
            <div className="space-y-2">
              <div className="text-xs font-semibold">Penyelesaian Konflik</div>
              <div className="hr-segment flex-wrap">
                {CONFLICT_OPTIONS.map((opt) => (
                  <button
                    key={opt.id}
                    type="button"
                    onClick={() =>
                      setDraft((prev) => ({
                        ...prev,
                        conflict_strategy: opt.id,
                      }))
                    }
                    className="hr-segment-btn"
                    data-active={draft.conflict_strategy === opt.id}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
            </div>

            <div className="space-y-2">
              <div className="text-xs font-semibold">Interval Otomatis</div>
              <div className="hr-segment flex-wrap">
                {INTERVAL_OPTIONS.map((opt) => (
                  <button
                    key={opt.value}
                    type="button"
                    onClick={() =>
                      setDraft((prev) => ({
                        ...prev,
                        auto_sync_interval_minutes: opt.value,
                      }))
                    }
                    className="hr-segment-btn tabular-nums"
                    data-active={draft.auto_sync_interval_minutes === opt.value}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
            </div>
          </div>

          <div className="grid grid-cols-1 gap-2.5 text-xs sm:grid-cols-2">
            {(
              [
                {
                  key: "auto_sync_on_startup",
                  label: "Sinkronkan saat aplikasi dibuka",
                },
                {
                  key: "auto_sync_on_book_close",
                  label: "Sinkronkan saat menutup buku",
                },
                {
                  key: "auto_upload_books",
                  label: "Unggah berkas buku ke awan",
                },
                {
                  key: "auto_download_books",
                  label: "Unduh buku baru otomatis dari awan",
                },
                {
                  key: "auto_upload_covers",
                  label: "Unggah gambar sampul secara otomatis",
                },
              ] as const
            ).map((toggle) => (
              <label key={toggle.key} className="flex items-center gap-2.5">
                <input
                  type="checkbox"
                  checked={draft[toggle.key]}
                  onChange={(e) =>
                    setDraft((prev) => ({
                      ...prev,
                      [toggle.key]: e.target.checked,
                    }))
                  }
                />
                <span>{toggle.label}</span>
              </label>
            ))}
          </div>

          {/* Pengaturan Email SMTP Pribadi untuk Kirim ke Kindle */}
          <div
            className="space-y-3 border-t pt-4"
            style={{ borderColor: "var(--hr-border-subtle)" }}
          >
            <div className="flex items-center gap-2 text-xs font-semibold">
              <Mail
                className="h-4 w-4"
                style={{ color: "var(--hr-text-muted)" }}
              />
              <span>Pengirim Email Pribadi (Kirim ke Kindle Tanpa Cloud)</span>
            </div>
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <label className="space-y-1 text-xs">
                <span style={{ color: "var(--hr-text-muted)" }}>
                  Surel Pengirim (Gmail / Outlook / Yahoo)
                </span>
                <input
                  type="email"
                  value={draft.smtp_email}
                  onChange={(e) =>
                    setDraft((prev) => ({
                      ...prev,
                      smtp_email: e.target.value,
                    }))
                  }
                  placeholder="nama@gmail.com"
                  className="hr-input h-9 w-full px-3 text-xs"
                />
              </label>
              <label className="space-y-1 text-xs">
                <div className="flex items-center justify-between">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    Sandi Aplikasi SMTP
                  </span>
                  {syncConfigView?.has_smtp_password && (
                    <button
                      type="button"
                      onClick={() => void persistConfig(draft, "smtp")}
                      className="text-[11px] hover:underline"
                      style={{ color: "var(--hr-red)" }}
                    >
                      Hapus sandi
                    </button>
                  )}
                </div>
                <input
                  type="password"
                  value={smtpPasswordInput}
                  onChange={(e) => setSmtpPasswordInput(e.target.value)}
                  placeholder={
                    syncConfigView?.has_smtp_password
                      ? "Tersimpan aman — isi untuk mengganti"
                      : "App Password Gmail / SMTP"
                  }
                  className="hr-input h-9 w-full px-3 text-xs"
                />
              </label>
            </div>
            <p
              className="text-[11px]"
              style={{ color: "var(--hr-text-faint)" }}
            >
              Pastikan alamat pengirim ini telah terdaftar di daftar pengirim
              yang disetujui pada akun Amazon Kindle Anda.
            </p>
          </div>

          <div
            className="flex flex-wrap items-center justify-between gap-3 border-t pt-4"
            style={{ borderColor: "var(--hr-border-subtle)" }}
          >
            <button
              type="button"
              onClick={() => void handleResetCursor()}
              className="hr-btn-ghost"
              data-danger="true"
            >
              <RotateCcw className="h-3.5 w-3.5" />
              <span>Setel Ulang Riwayat Sinkronisasi</span>
            </button>

            <button
              type="button"
              disabled={savingConfig}
              onClick={() => void persistConfig(draft)}
              className="hr-btn-primary-sm disabled:opacity-50"
            >
              <Save className="h-3.5 w-3.5" />
              <span>{savingConfig ? "Menyimpan…" : "Simpan Pengaturan"}</span>
            </button>
          </div>
        </section>
      </div>
    </div>
  );
}
