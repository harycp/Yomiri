import { useEffect, useRef, useState } from "react";
import {
  prepareScan,
  regionText,
  validateScanImage,
  type ScanOptions,
} from "../../lib/ocrPreparation";
import { tr } from "../../lib/i18n";
import {
  correctOcrLine,
  changeOcrLanguage,
  type OcrPageResult,
} from "../../lib/tauri";

export function OcrReview({
  page,
  save,
}: {
  page: OcrPageResult;
  save: (p: OcrPageResult) => void;
}) {
  const [active, setActive] = useState(0);
  const [value, setValue] = useState(page.lines[0]?.text ?? "");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState(false);
  if (!page.lines.length) return null;
  const weak = page.lines.map((l) => l.words.some((w) => w.confidence < 0.65));
  const uncertain =
    page.lines[active]?.words.filter((w) => w.confidence < 0.65) ?? [];
  return (
    <details className="hr-card-inset p-3">
      <summary className="cursor-pointer">
        {tr("Periksa teks")} ·{" "}
        {tr("{0} baris meragukan", weak.filter(Boolean).length)}
      </summary>
      <select
        className="hr-select mt-2 w-full"
        aria-label={tr("Pilih baris")}
        value={active}
        disabled={pending}
        onChange={(e) => {
          const i = Number(e.target.value);
          setActive(i);
          setValue(page.lines[i].text);
          setError(false);
        }}
      >
        {page.lines.map((line, i) => (
          <option key={i} value={i}>
            {weak[i] ? "⚠ " : ""}
            {i + 1} · {line.text.slice(0, 50)}
          </option>
        ))}
      </select>
      {uncertain.length > 0 && (
        <p
          className="mt-2 break-words text-xs"
          style={{ color: "var(--hr-text-muted)" }}
        >
          {uncertain
            .slice(0, 10)
            .map((w) => w.text + " (" + Math.round(100 * w.confidence) + "%)")
            .join(" · ")}
        </p>
      )}
      <textarea
        className="hr-input my-2 w-full"
        rows={3}
        maxLength={4096}
        aria-label={tr("Koreksi teks")}
        value={value}
        disabled={pending}
        onChange={(e) => setValue(e.target.value)}
      />
      <button
        className="hr-pill-btn"
        disabled={
          pending ||
          !value.trim() ||
          /[\r\n\t]/.test(value.trim()) ||
          new TextEncoder().encode(value.trim()).length > 4096 ||
          value.trim() === page.lines[active]?.text
        }
        onClick={async () => {
          setPending(true);
          setError(false);
          try {
            save(await correctOcrLine(page, active, value));
          } catch {
            setError(true);
          } finally {
            setPending(false);
          }
        }}
      >
        {tr("Simpan koreksi baris")}
      </button>
      {error && <p role="alert">{tr("Koreksi belum tersimpan.")}</p>}
    </details>
  );
}

export function LanguagePacks({
  codes,
  refresh,
}: {
  codes: string[];
  refresh: () => Promise<void>;
}) {
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  async function change(value: string, remove = false) {
    setBusy(true);
    setFailed(false);
    try {
      if (await changeOcrLanguage(value, remove)) {
        setCode("");
        await refresh();
      }
    } catch {
      setFailed(true);
    } finally {
      setBusy(false);
    }
  }
  return (
    <details className="hr-card-inset p-3">
      <summary className="cursor-pointer">{tr("Paket bahasa lokal")}</summary>
      <p className="my-2">
        {tr(
          "Masukkan kode tiga huruf dan pilih berkas .traineddata hingga 32 MiB.",
        )}
      </p>
      <div className="flex gap-1">
        <input
          value={code}
          className="hr-input min-w-0 flex-1"
          placeholder="fra"
          aria-label={tr("Kode bahasa")}
          maxLength={3}
          onChange={(e) => setCode(e.target.value.toLowerCase())}
        />
        <button
          className="hr-pill-btn"
          disabled={busy || !/^[a-z]{3}$/.test(code) || codes.includes(code)}
          onClick={() => void change(code)}
        >
          {tr("Pasang paket")}
        </button>
      </div>
      {codes
        .filter((c) => !["ind", "eng"].includes(c))
        .map((c) => (
          <div className="mt-2 flex items-center justify-between" key={c}>
            {c.toUpperCase()}
            <button
              disabled={busy}
              className="hr-btn-ghost"
              onClick={() => void change(c, true)}
            >
              {tr("Hapus paket")}
            </button>
          </div>
        ))}
      {failed && <p role="alert">{tr("Periksa kode dan berkas bahasa.")}</p>}
    </details>
  );
}

export function RegionReader({
  preview,
  language,
  options,
}: {
  options: ScanOptions;
  preview: () => Promise<Uint8Array>;
  language: string;
}) {
  const [image, setImage] = useState<HTMLCanvasElement | null>(null);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState("");
  const [message, setMessage] = useState("");
  async function copy() {
    try {
      await navigator.clipboard.writeText(result);
      setMessage(tr("Tersalin"));
    } catch {
      setMessage(tr("Teks belum dapat disalin."));
    }
  }
  const controller = useRef<AbortController | null>(null);
  useEffect(() => () => controller.current?.abort(), []);
  useEffect(
    () => () => {
      if (image) image.width = image.height = 0;
    },
    [image],
  );
  const start = useRef<[number, number] | null>(null);
  const [box, setBox] = useState([0, 0, 1, 1]);
  async function load() {
    setBusy(true);
    setResult("");
    setMessage("");
    try {
      const task = new AbortController();
      controller.current = task;
      const data = await preview();
      task.signal.throwIfAborted();
      validateScanImage(data);
      const bitmap = await createImageBitmap(
        new Blob([new Uint8Array(data)], { type: "image/png" }),
      );
      const canvas = document.createElement("canvas");
      try {
        task.signal.throwIfAborted();
        canvas.width = bitmap.width;
        canvas.height = bitmap.height;
        canvas.getContext("2d")!.drawImage(bitmap, 0, 0);
      } finally {
        bitmap.close();
      }
      setImage(canvas);
    } catch {
      setResult(tr("Teks pada halaman ini belum dapat dikenali."));
    } finally {
      setBusy(false);
    }
  }
  function point(e: React.PointerEvent<HTMLCanvasElement>): [number, number] {
    const r = e.currentTarget.getBoundingClientRect();
    return [
      Math.max(0, Math.min(1, (e.clientX - r.left) / r.width)),
      Math.max(0, Math.min(1, (e.clientY - r.top) / r.height)),
    ];
  }
  async function scan() {
    if (!image) return;
    const [x, y, w, h] = box;
    setMessage("");
    const part = document.createElement("canvas");
    part.width = Math.round(w * image.width);
    part.height = Math.round(h * image.height);
    part
      .getContext("2d")!
      .drawImage(image, -x * image.width, -y * image.height);
    setBusy(true);
    try {
      const blob = await new Promise<Blob | null>((r) => part.toBlob(r));
      if (!blob) throw Error();
      const { recognizePdfImage } = await import("../../lib/pdfOcr");
      const signal = controller.current!.signal;
      const text = await prepareScan(
        new Uint8Array(await blob.arrayBuffer()),
        { ...options, signal },
        (bytes) => recognizePdfImage(bytes, language, signal),
      );
      setResult(
        regionText(text) || tr("Teks pada halaman ini belum dapat dikenali."),
      );
    } catch {
      setResult(tr("Teks pada halaman ini belum dapat dikenali."));
    } finally {
      part.width = part.height = 0;
      setBusy(false);
    }
  }
  return (
    <div className="space-y-2">
      {!image ? (
        <button
          disabled={busy}
          className="hr-pill-btn w-full"
          onClick={() => void load()}
        >
          {tr("Pilih area halaman")}
        </button>
      ) : (
        <>
          <p>{tr("Tarik untuk memilih area. Hasil hanya untuk disalin.")}</p>
          <div className="relative">
            <canvas
              className="w-full touch-none cursor-crosshair"
              ref={(el) => {
                if (el) el.getContext("2d")?.drawImage(image, 0, 0);
              }}
              width={image.width}
              height={image.height}
              onPointerDown={(e) => {
                if (busy || !e.isPrimary) return;
                start.current = point(e);
                e.currentTarget.setPointerCapture(e.pointerId);
                setResult("");
                setMessage("");
              }}
              onPointerMove={(e) => {
                if (!start.current || !e.isPrimary) return;
                const [x, y] = start.current,
                  [a, b] = point(e);
                setBox([
                  Math.min(x, a),
                  Math.min(y, b),
                  Math.abs(x - a),
                  Math.abs(y - b),
                ]);
              }}
              onLostPointerCapture={(e) => {
                if (!e.isPrimary) return;
                start.current = null;
              }}
            />
            <div
              className="absolute pointer-events-none"
              style={{
                left: box[0] * 100 + "%",
                top: box[1] * 100 + "%",
                width: box[2] * 100 + "%",
                height: box[3] * 100 + "%",
                border: "2px solid var(--hr-amber)",
                background:
                  "color-mix(in srgb,var(--hr-amber) 12%, transparent)",
              }}
            />
          </div>
          <div className="flex justify-between">
            <button
              className="hr-pill-btn"
              disabled={busy || box[2] < 0.02 || box[3] < 0.01}
              onClick={() => void scan()}
            >
              {busy ? tr("Membaca…") : tr("Baca area")}
            </button>
            <button
              disabled={busy}
              className="hr-btn-ghost"
              onClick={() => {
                setImage(null);
                setBox([0, 0, 1, 1]);
                setResult("");
                setMessage("");
              }}
            >
              {tr("Tutup")}
            </button>
          </div>
        </>
      )}
      {result === tr("Teks pada halaman ini belum dapat dikenali.") ? (
        <p role="alert">{result}</p>
      ) : (
        result && (
          <>
            <textarea
              readOnly
              aria-label={tr("Teks area")}
              value={result}
              className="hr-input w-full select-text"
              rows={4}
            />
            <button
              type="button"
              className="hr-pill-btn"
              onClick={() => void copy()}
            >
              {tr("Salin teks")}
            </button>
            <span role="status">{message}</span>
          </>
        )
      )}
    </div>
  );
}
