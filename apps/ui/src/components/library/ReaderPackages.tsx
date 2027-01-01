import { useYomiriStore } from "../../store/useYomiriStore";
import { pdfLimit } from "../../lib/pdfRetention";
import { useEffect, useRef, useState } from "react";
import { tr } from "../../lib/i18n";
import {
  readerIndex,
  readerPackages,
  studyModel,
  listOcrLanguages,
  changeOcrLanguage,
  clearBookOcrCache,
} from "../../lib/tauri";
import type { ReaderPackage } from "../../lib/readerStudy";

function size(n: number) {
  return n < 1048576
    ? Math.ceil(n / 1024) + " KiB"
    : (n / 1048576).toFixed(1) + " MiB";
}

export function ReaderPackages() {
  const options = useYomiriStore((s) => s.settings.typography.reader_options);
  const update = useYomiriStore((s) => s.updateTypography);
  const [data, setData] = useState<ReaderPackage[]>();
  const [languages, setLanguages] = useState<string[]>([]);
  const [bytes, setBytes] = useState<number>();
  const [digest, setDigest] = useState("");
  const [busy, setBusy] = useState(false);
  const pending = useRef(false);
  const revision = useRef(0);
  const [missing, setMissing] = useState<string[]>([]);
  const [confirm, setConfirm] = useState("");
  const [message, setMessage] = useState("");
  async function refresh() {
    const id = ++revision.current;
    const [books, model, langs] = await Promise.allSettled([
      readerPackages(),
      studyModel("status"),
      listOcrLanguages(),
    ]);
    if (id !== revision.current) return;
    const failed: string[] = [];
    if (books.status === "fulfilled") setData(books.value);
    else {
      setData(undefined);
      failed.push(tr("Indeks dan hasil OCR"));
    }
    if (model.status === "fulfilled") setBytes(model.value.bytes);
    else {
      setBytes(undefined);
      failed.push(tr("Paket kata"));
    }
    if (langs.status === "fulfilled") setLanguages(langs.value);
    else {
      setLanguages([]);
      failed.push(tr("Bahasa pengenalan teks"));
    }
    setMissing(failed);
  }
  useEffect(() => {
    void refresh();
    return () => {
      revision.current++;
    };
  }, []);
  async function run(
    action: () => Promise<unknown>,
    key = "",
    install = false,
  ) {
    if (pending.current) return;
    if (key && key !== confirm) {
      setConfirm(key);
      return;
    }
    pending.current = true;
    const id = ++revision.current;
    setBusy(true);
    setConfirm("");
    setMessage("");
    try {
      await action();
    } catch {
      setMessage(
        install
          ? tr("Gagal memperbarui paket. Periksa berkas dan SHA-256.")
          : tr("Perubahan gagal. Coba lagi."),
      );
    } finally {
      if (id === revision.current) await refresh();
      pending.current = false;
      setBusy(false);
    }
  }
  function remove(key: string, label: string, action: () => Promise<unknown>) {
    return (
      <>
        <button
          data-danger={key === confirm}
          className="hr-btn-ghost"
          disabled={busy}
          onClick={() => void run(action, key)}
        >
          {key === confirm
            ? tr("Konfirmasi hapus {0}", label)
            : tr("Hapus {0}", label)}
        </button>
        {key === confirm && (
          <button className="hr-btn-ghost" onClick={() => setConfirm("")}>
            {tr("Batal")}
          </button>
        )}
      </>
    );
  }
  return (
    <section className="hr-card space-y-3 rounded-2xl p-5">
      <h2 className="font-semibold">{tr("Paket & Penyimpanan")}</h2>
      <label className="block space-y-1">
        <span>{tr("Batas cache PDF")}</span>
        <select
          className="hr-input w-full"
          value={pdfLimit(options?.idlePdfs)}
          onChange={(e) =>
            update({
              reader_options: { ...options, idlePdfs: Number(e.target.value) },
            })
          }
        >
          {[0, 1, 2, 4].map((n) => (
            <option key={n} value={n}>
              {n ? tr("{0} dokumen", n) : tr("Lepas setelah ditutup")}
            </option>
          ))}
        </select>
        <span className="text-xs text-[var(--hr-text-muted)]">
          {tr(
            "Jumlah PDF yang disimpan sementara setelah ditutup. Dokumen aktif tetap tersedia.",
          )}
        </span>
      </label>
      <details className="hr-card-inset p-3" onToggle={() => setConfirm("")}>
        <summary className="cursor-pointer">
          {tr("Asisten lokal")} · {bytes === undefined ? "—" : size(bytes)}
        </summary>
        <p className="my-2 text-[var(--hr-text-muted)]">
          {tr(
            "Opsional. Model vektor kata .vec UTF-8, maksimal 16 MiB. Masukkan SHA-256 dari penerbit untuk memeriksa berkas. Model memperluas pencarian dengan istilah terkait.",
          )}
        </p>
        <input
          className="hr-input w-full"
          disabled={busy}
          value={digest}
          onChange={(e) => {
            setConfirm("");
            setDigest(e.target.value.trim());
          }}
          placeholder="SHA-256"
          aria-label="SHA-256"
          maxLength={128}
          autoComplete="off"
          spellCheck={false}
        />
        <button
          className="hr-pill-btn mt-2"
          disabled={
            busy || bytes === undefined || !/^[0-9a-f]{64}$/i.test(digest)
          }
          onClick={() =>
            void run(
              async () => {
                const info = await studyModel("install", digest);
                if (info.cancelled) return;
                setBytes(info.bytes);
                setDigest("");
                setMessage(tr("Paket kata berhasil dipasang."));
              },
              "",
              true,
            )
          }
        >
          {tr("Pasang atau ganti")}
        </button>
        {!!bytes &&
          remove("model", tr("Paket kata"), () => studyModel("remove"))}
      </details>
      {languages.map((code) => (
        <div key={code}>
          {remove("lang:" + code, "OCR · " + code, () =>
            changeOcrLanguage(code, true),
          )}
        </div>
      ))}
      <details className="hr-card-inset p-3" onToggle={() => setConfirm("")}>
        <summary className="cursor-pointer">
          {tr("Indeks dan hasil OCR")} ·{" "}
          {!data
            ? "—"
            : size(
                data.reduce((n, b) => n + b.usage.bytes + b.usage.ocr_bytes, 0),
              )}
        </summary>
        <p className="my-2 text-[var(--hr-text-muted)]">
          {tr(
            "Ukuran teks sebelum pengindeksan. Menghapus OCR juga menghapus koreksi halaman. Ruang kosong dapat digunakan kembali oleh aplikasi.",
          )}
        </p>
        <div className="max-h-64 overflow-y-auto">
          {data?.map(({ id, title, usage }) => (
            <div className="border-t border-[var(--hr-border)] py-2" key={id}>
              <p className="break-words">{title}</p>
              {!!usage.sections &&
                remove(
                  "idx:" + id,
                  tr("Indeks lokal") + " · " + size(usage.bytes),
                  () => readerIndex(id, true),
                )}
              {!!usage.ocr_bytes &&
                remove("ocr:" + id, "OCR · " + size(usage.ocr_bytes), () =>
                  clearBookOcrCache(id),
                )}
            </div>
          ))}
        </div>
      </details>
      <button
        className="hr-btn-ghost"
        disabled={busy}
        onClick={() =>
          void run(async () => {
            const { releaseOcrWorker } = await import("../../lib/pdfOcr");
            await releaseOcrWorker();
            setMessage(tr("Memori OCR dilepas."));
          })
        }
      >
        {tr("Lepaskan memori OCR")}
      </button>
      {!!missing.length && (
        <div role="alert">
          {tr("Data penyimpanan tidak tersedia.")} {missing.join(" · ")}{" "}
          <button
            disabled={busy}
            className="hr-btn-ghost"
            onClick={() => void refresh()}
          >
            {tr("Coba lagi")}
          </button>
        </div>
      )}
      {message && <p role="status">{message}</p>}
    </section>
  );
}
