import { ReaderPackages } from "./ReaderPackages";
import {translationPack} from "../../lib/tauri";
import { builtinLabel, countLabel, tr } from "../../lib/i18n";
import { useEffect, useState } from "react";
import { Archive, BookOpen, HardDrive, Mail, RefreshCw } from "lucide-react";
import { useYomiriStore } from "../../store/useYomiriStore";
import {
  DEFAULT_SYNC_CONFIG,
  createSnapshot,
  exportFullBackup,
  pickSyncFolder,
  saveSyncConfig,
  testSyncConnection,
  resetSyncState,
  storageReport,
  clearStaleTransfers,
  type StorageReport,
  type SyncProviderKind,
} from "../../lib/tauri";
import { QuietSwitch } from "./Phase5SettingsSections";

const formatBytes = (bytes: number) =>
  bytes < 1048576
    ? Math.ceil(bytes / 1024) + " KB"
    : bytes < 1073741824
      ? (bytes / 1048576).toFixed(1) + " MB"
      : (bytes / 1073741824).toFixed(2) + " GB";
const providers = {
  none: "Hanya perangkat ini",
  local_folder: "Folder pribadi",
  web_dav: "WebDAV",
  s3_r2: "Penyimpanan S3",
} as const;
export function StorageWorkspace() {
  const view = useYomiriStore((s) => s.syncConfigView);
  const info = useYomiriStore((s) => s.appInfo);
  const setView = useYomiriStore((s) => s.setSyncConfigView);
  const run = useYomiriStore((s) => s.runSyncNow);
  const navigate = useYomiriStore((s) => s.setActiveNav);
  const [cfg, set] = useState(view?.config ?? DEFAULT_SYNC_CONFIG);
  const [report, setReport] = useState<StorageReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, say] = useState("");
  const [pwd, setPwd] = useState("");
  const [key, setKey] = useState("");
  const [smtp, setSmtp] = useState("");
  const [cleared, setCleared] = useState<("webdav" | "s3" | "mail")[]>([]);
  const [tab, setTab] = useState<"data" | "sync" | "mail">("data");
  const reload = () =>
    storageReport()
      .then(setReport)
      .catch((e) => say(String(e)));
  useEffect(() => {
    void reload();
  }, []);
  const task = async (work: () => Promise<string>) => {
    setBusy(true);
    say("");
    try {
      say(await work());
    } catch (e) {
      say(String(e));
    } finally {
      setBusy(false);
    }
  };
  const save = async () => {
    const fresh = await saveSyncConfig(
      {
        ...cfg,
        auto_sync_on_startup: false,
        auto_sync_on_book_close: false,
        auto_sync_interval_minutes: 0,
      },
      {
        webdavPassword: cleared.includes("webdav") ? "" : pwd || null,
        s3SecretKey: cleared.includes("s3") ? "" : key || null,
        smtpAppPassword: cleared.includes("mail") ? "" : smtp || null,
      },
    );
    setView(fresh);
    set(fresh.config);
    setCleared([]);
    setPwd("");
    setKey("");
    setSmtp("");
    return tr("Pengaturan tersimpan di perangkat ini.");
  };
  const field = (label: string, name: keyof typeof cfg) => (
    <label className="grid gap-1 text-xs">
      {label}
      <input
        className="hr-input h-10 w-full px-3"
        value={String(cfg[name] ?? "")}
        onChange={(e) => set({ ...cfg, [name]: e.target.value })}
      />
    </label>
  );
  const secret = (
    id: "webdav" | "s3" | "mail",
    label: string,
    value: string,
    change: (s: string) => void,
    saved?: boolean,
  ) => (
    <>
      <label className="grid gap-1 text-xs">
        {label}
        <input
          type="password"
          disabled={cleared.includes(id)}
          autoComplete="new-password"
          className="hr-input h-10 w-full px-3"
          value={value}
          placeholder={
            saved ? tr("Tersimpan · kosongkan untuk mempertahankan") : ""
          }
          onChange={(e) => change(e.target.value)}
        />
      </label>
      {saved && (
        <label className="flex items-center gap-2 text-xs text-[var(--hr-text-muted)]">
          <input
            type="checkbox"
            className="accent-[var(--hr-accent)]"
            checked={cleared.includes(id)}
            onChange={(e) => {
              change("");
              setCleared(
                e.target.checked
                  ? [...cleared, id]
                  : cleared.filter((value) => value !== id),
              );
            }}
          />
          {tr("Hapus")} {label.toLowerCase()}{" "}
          {tr("tersimpan saat menyimpan perubahan")}
        </label>
      )}
    </>
  );
  const dirty = !!(
    cleared.length ||
    key ||
    pwd ||
    smtp ||
    JSON.stringify(cfg) !== JSON.stringify(view?.config ?? DEFAULT_SYNC_CONFIG)
  );
  return (
    <div className="h-full overflow-y-auto px-4 py-4 md:py-6">
      <div className="mx-auto max-w-2xl space-y-5 text-[13px]">
        <header>
          <h1 className="text-[20px] font-semibold md:text-xl">
            {tr("Penyimpanan & Cadangan")}
          </h1>
          <p className="mt-1 hidden text-[var(--hr-text-muted)] md:block">
            {tr(
              "Pustaka Anda tersimpan di perangkat ini. Akun Yomiri tidak diperlukan.",
            )}
          </p>
        </header>
        <div
          className="hr-segment-full"
          style={{ backgroundColor: "var(--hr-surface)" }}
        >
          {(["data", "sync", "mail"] as const).map((id, i) => (
            <button
              key={id}
              type="button"
              disabled={busy}
              className="hr-segment-btn"
              aria-pressed={tab === id}
              data-active={tab === id}
              onClick={() => {
                setTab(id);
                say("");
              }}
            >
              {[tr("Lokal"), tr("Sinkronisasi"), "Email"][i]}
            </button>
          ))}
        </div>
        {tab === "data" ? (
          <>
            <ReaderPackages />
            <PhrasePack/>
            <section className="hr-card space-y-4 rounded-2xl p-5">
              <h2 className="flex items-center gap-2 font-semibold">
                <HardDrive size={17} />
                {tr("Pustaka lokal")}
              </h2>
              {report && (
                <>
                  <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
                    {Object.entries(report.sizes).map(([name, size]) => (
                      <div key={name} className="hr-card-inset rounded-xl p-3">
                        <div className="text-xs text-[var(--hr-text-muted)]">
                          {builtinLabel(name)}
                        </div>
                        <strong className="text-base tabular-nums">
                          {formatBytes(size)}
                        </strong>
                      </div>
                    ))}
                  </div>
                  <p className="flex items-center gap-2">
                    <BookOpen size={16} />
                    {report.total - report.missing.length} {tr("dari")}{" "}
                    {countLabel("buku tersedia secara lokal", report.total)}
                  </p>
                  <div className="my-3 space-y-2 text-xs">
                    {report.available != null && <p>{tr("Ruang tersedia")} · {formatBytes(report.available)}</p>}
                    <button type="button" className="hr-pill-btn" disabled={busy} onClick={() => void task(async () => {
                      const freed = await clearStaleTransfers();
                      await reload();
                      return tr("Ruang dibebaskan · {0}", formatBytes(freed));
                    })}>{tr("Bersihkan berkas sementara")}</button>
                    <p className="text-[var(--hr-text-muted)]">{tr("Hanya salinan sementara yang berusia lebih dari satu hari. Buku, catatan, progres, dan hasil pengenalan teks tetap tersimpan.")}</p>
                  </div>
                  {report.missing.length > 0 && (
                    <details>
                      <summary className="cursor-pointer">
                        {tr("Berkas belum ditemukan (")}
                        {report.missing.length})
                      </summary>
                      <p className="my-2">
                        {tr(
                          "Pulihkan berkas aslinya sebelum memindahkan pustaka. Catatan tetap disimpan.",
                        )}
                      </p>
                      <ul>
                        {report.missing.map((name, i) => (
                          <li key={i}>{name}</li>
                        ))}
                      </ul>
                    </details>
                  )}
                </>
              )}
              <button className="hr-pill-btn" onClick={() => void reload()}>
                <RefreshCw size={14} />
                {tr("Periksa ulang")}
              </button>
            </section>
            <section className="hr-card space-y-3 rounded-2xl p-5">
              <h2 className="flex items-center gap-2 font-semibold">
                <Archive size={17} />
                {tr("Lindungi koleksi")}
              </h2>
              <p>
                {tr(
                  "Cadangan lengkap memuat data, berkas buku lokal, sampul, font dan kamus. Simpan salinan di perangkat lain. Arsip ZIP tidak dienkripsi.",
                )}
              </p>
              <p className="text-xs text-[var(--hr-text-muted)]">
                {tr(
                  "Snapshot hanya menyimpan database. Untuk memulihkan arsip, buka Pengaturan → Data.",
                )}
              </p>
              <div className="flex flex-wrap gap-2">
                <button
                  disabled={busy}
                  className="hr-btn-primary-sm"
                  onClick={() =>
                    void task(async () => {
                      const n = await exportFullBackup();
                      return n
                        ? tr("Cadangan tersimpan · ") + formatBytes(n)
                        : tr("Dibatalkan.");
                    })
                  }
                >
                  {tr("Ekspor cadangan")}
                </button>
                <button
                  disabled={busy}
                  className="hr-pill-btn"
                  onClick={() =>
                    void task(async () => {
                      await createSnapshot();
                      await reload();
                      return tr("Snapshot tersimpan.");
                    })
                  }
                >
                  {tr("Buat snapshot")}
                </button>
                <button
                  className="hr-pill-btn"
                  onClick={() => navigate("settings")}
                >
                  {tr("Pengaturan")}
                </button>
              </div>
            </section>
          </>
        ) : (
          <fieldset
            disabled={busy}
            className="hr-card min-w-0 space-y-4 rounded-2xl p-5"
          >
            {tab === "mail" ? (
              <>
                <h2 className="flex items-center gap-2 font-semibold">
                  <Mail size={16} />
                  {tr("Kirim ke Kindle")}
                </h2>
                <p>
                  {tr(
                    "Gunakan email dan sandi aplikasi pribadi. Pengiriman hanya dilakukan saat Anda memilih buku dan penerima.",
                  )}
                </p>
                {field(tr("Email pengirim"), "smtp_email")}
                {secret(
                  "mail",
                  tr("Sandi aplikasi"),
                  smtp,
                  setSmtp,
                  view?.has_smtp_password,
                )}
              </>
            ) : (
              <>
                <label className="grid gap-2">
                  {tr("Tujuan sinkronisasi manual")}
                  <select
                    className="hr-select h-10 w-full px-3"
                    value={cfg.provider}
                    onChange={(e) =>
                      set({
                        ...cfg,
                        provider: e.target.value as SyncProviderKind,
                      })
                    }
                  >
                    {Object.entries(providers)
                      .filter(
                        ([id]) =>
                          id !== "local_folder" || info?.platform !== "android",
                      )
                      .map(([id, label]) => (
                        <option key={id} value={id}>
                          {tr(label)}
                        </option>
                      ))}
                  </select>
                </label>
                {cfg.provider === "local_folder" && (
                  <>
                    <p className="break-all">
                      {cfg.local_folder_path ||
                        tr("Pilih folder terpisah dari pustaka.")}
                    </p>
                    <button
                      className="hr-pill-btn"
                      onClick={() =>
                        void task(async () => {
                          const path = await pickSyncFolder();
                          if (path) set({ ...cfg, local_folder_path: path });
                          return "";
                        })
                      }
                    >
                      {tr("Pilih folder")}
                    </button>
                    <p>
                      {tr(
                        "Folder terhubung dapat disalin oleh aplikasi lain ke internet.",
                      )}
                    </p>
                  </>
                )}
                {cfg.provider === "web_dav" && (
                  <>
                    {field(tr("URL WebDAV"), "webdav_url")}
                    {field(tr("Nama pengguna"), "webdav_username")}
                    {secret(
                      "webdav",
                      tr("Sandi"),
                      pwd,
                      setPwd,
                      view?.has_webdav_password,
                    )}
                    {field("Folder", "webdav_root_path")}
                  </>
                )}
                {cfg.provider === "s3_r2" && (
                  <>
                    {field("Endpoint", "s3_endpoint")}
                    {field("Region", "s3_region")}
                    {field("Bucket", "s3_bucket")}
                    {field("Access key ID", "s3_access_key_id")}
                    {secret(
                      "s3",
                      "Secret key",
                      key,
                      setKey,
                      view?.has_s3_secret_key,
                    )}
                    {field("Prefix", "s3_prefix")}
                    <QuietSwitch
                      label="Path style"
                      checked={cfg.s3_force_path_style}
                      onChange={(v) => set({ ...cfg, s3_force_path_style: v })}
                    />{" "}
                    {tr("Gunakan path style")}
                  </>
                )}
                {cfg.provider !== "none" && (
                  <>
                    <label className="grid gap-2">
                      {tr("Saat perubahan bertentangan")}
                      <select
                        className="hr-select"
                        value={cfg.conflict_strategy}
                        onChange={(e) =>
                          set({
                            ...cfg,
                            conflict_strategy: e.target
                              .value as typeof cfg.conflict_strategy,
                          })
                        }
                      >
                        <option value="lastwritewins">
                          {tr("Paling baru")}
                        </option>
                        <option value="preferlocal">
                          {tr("Utamakan perangkat ini")}
                        </option>
                        <option value="prefercloud">
                          {tr("Utamakan penyimpanan tujuan")}
                        </option>
                      </select>
                    </label>
                    <p>
                      {tr(
                        "Setiap sinkronisasi menyalin data pustaka dan anotasi. Pilih berkas tambahan yang ingin disertakan.",
                      )}
                    </p>
                    {(
                      [
                        "auto_upload_books",
                        "auto_download_books",
                        "auto_upload_covers",
                      ] as const
                    ).map((name, i) => {
                      const label = [
                        tr("Unggah buku"),
                        tr("Unduh buku yang belum tersedia"),
                        tr("Unggah sampul"),
                      ][i];
                      return (
                        <div key={name} className="flex justify-between">
                          {label}
                          <QuietSwitch
                            label={label}
                            checked={cfg[name]}
                            onChange={(v) => set({ ...cfg, [name]: v })}
                          />
                        </div>
                      );
                    })}
                    {view?.config.last_sync_status && (
                      <p>{view.config.last_sync_status}</p>
                    )}
                  </>
                )}
              </>
            )}
            <div className="flex flex-wrap gap-2">
              <button
                className="hr-btn-primary-sm"
                onClick={() => void task(save)}
              >
                {tr("Simpan")}
              </button>
              {tab === "sync" && cfg.provider !== "none" && (
                <>
                  <button
                    disabled={dirty}
                    className="hr-pill-btn"
                    onClick={() =>
                      void task(
                        async () => (await testSyncConnection()).message,
                      )
                    }
                  >
                    {tr("Uji koneksi")}
                  </button>
                  <button
                    disabled={dirty}
                    className="hr-pill-btn"
                    onClick={() =>
                      void task(
                        async () =>
                          (await run())?.status_message ??
                          tr("Periksa pesan sinkronisasi."),
                      )
                    }
                  >
                    {tr("Sinkronkan")}
                  </button>
                  <button
                    disabled={dirty}
                    className="hr-btn-ghost"
                    onClick={() => {
                      if (
                        window.confirm(
                          tr(
                            "Periksa ulang seluruh perubahan saat sinkronisasi berikutnya?",
                          ),
                        )
                      )
                        void task(async () => {
                          const v = await resetSyncState();
                          setView(v);
                          set(v.config);
                          return tr("Penanda direset.");
                        });
                    }}
                  >
                    {tr("Reset penanda")}
                  </button>
                </>
              )}
            </div>
          </fieldset>
        )}
        <p role="status" className="break-words">
          {busy ? tr("Memproses…") : notice}
        </p>
      </div>
    </div>
  );
}

function PhrasePack() {
  const [count, setCount] = useState(0);
  const [size,setSize] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState(false);
  const [confirm, setConfirm] = useState(false);
  async function change(action: "read" | "install" | "remove") {
    setBusy(true);
    setError(false);
    setConfirm(false);
    try {
      const entries=await translationPack(action);
      setCount(entries.length);
      setSize(new Blob(entries.map(pair=>pair.join("\t")+"\n")).size);
    } catch {
      setError(true);
    } finally {
      setBusy(false);
    }
  }
  useEffect(() => {
    void change("read");
  }, []);
  return (
    <section className="hr-card space-y-3 rounded-2xl p-5 text-sm">
      <h3 className="font-semibold">{tr("Paket frasa Inggris–Indonesia")}</h3>
      <p>
        {tr(
          "Pilih berkas teks UTF-8, satu pasangan Inggris dan Indonesia per baris dipisahkan tab. Maksimal 2 MiB dan 30.000 pasangan.",
        )}
      </p>
      <p>{tr("{0} pasangan tambahan", count)} · {formatBytes(size)}</p>
      <div className="flex flex-wrap gap-2">
        <button
          className="hr-pill-btn"
          disabled={busy}
          onClick={() => void change("install")}
        >
          {tr("Pasang atau ganti")}
        </button>
        {count > 0 && (
          <button
            className="hr-btn-ghost"
            disabled={busy}
            onClick={() => (confirm ? void change("remove") : setConfirm(true))}
          >
            {confirm ? tr("Hapus") : tr("Hapus paket")}
          </button>
        )}
      </div>
      {error && <p role="alert">{tr("Paket frasa tidak valid.")}</p>}
    </section>
  );
}
