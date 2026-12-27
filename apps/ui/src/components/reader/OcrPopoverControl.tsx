import { countLabel, tr } from "../../lib/i18n";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  Check,
  Copy,
  Loader2,
  ScanText,
  Square,
  Trash2,
  X,
} from "lucide-react";
import {
  type OcrCapabilities,
  type OcrPageResult,
  clearBookOcrCache,
  getOcrCapabilities,
  getPdfOcrCapabilities,
  listOcrBookPages,
} from "../../lib/tauri";

interface OcrPopoverControlProps {
  pdf?: boolean;
  bookId: string;
  currentPage: number; // 0-based
  totalPages: number;
  currentPageOcr: OcrPageResult | null;
  showTextLayer: boolean;
  onToggleTextLayer: (show: boolean) => void;
  showBoxes: boolean;
  onToggleBoxes: (show: boolean) => void;
  /** Runs OCR for a single 0-based page index and persists it. */
  onRecognizePage: (
    pageIndex: number,
    engine: string | null,
    lang: string | null,
  ) => Promise<OcrPageResult>;
  onCacheCleared?: () => void;
  onStatus?: (msg: string) => void;
}

export function OcrPopoverControl({
  pdf = false,
  bookId,
  currentPage,
  totalPages,
  currentPageOcr,
  showTextLayer,
  onToggleTextLayer,
  showBoxes,
  onToggleBoxes,
  onRecognizePage,
  onCacheCleared,
  onStatus,
}: OcrPopoverControlProps) {
  const [placement, setPlacement] = useState({ top: 0, right: 0 });
  const [open, setOpen] = useState(false);
  const [caps, setCaps] = useState<OcrCapabilities | null>(null);
  const [selectedEngine, setSelectedEngine] = useState<string>("");
  const [selectedLang, setSelectedLang] = useState<string>("auto");
  const [indexedPages, setIndexedPages] = useState<number[]>([]);
  const [scanningSingle, setScanningSingle] = useState(false);
  const [batchProgress, setBatchProgress] = useState<{
    done: number;
    total: number;
  } | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  const containerRef = useRef<HTMLDivElement | null>(null);
  const cancelBatchRef = useRef(false);

  useEffect(() => {
    let active = true;
    void listOcrBookPages(bookId).then((pages) => {
      if (active) setIndexedPages(pages);
    });
    return () => {
      active = false;
    };
  }, [bookId]);

  useEffect(() => {
    if (!open || caps) return;
    let active = true;
    void (pdf ? getPdfOcrCapabilities() : getOcrCapabilities())
      .then((c) => {
        if (!active) return;
        setCaps(c);
        if (c.defaultEngine) setSelectedEngine(c.defaultEngine);
        if (c.defaultLang) setSelectedLang(c.defaultLang);
      })
      .catch((err) => {
        if (active) setErrorMsg(String(err));
      });
    return () => {
      active = false;
    };
  }, [open, caps, pdf]);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (
        containerRef.current &&
        !containerRef.current.contains(e.target as Node)
      ) {
        setOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  const activeEngineInfo = caps?.engines.find((e) => e.id === selectedEngine);
  const availableEngines = caps?.engines.filter((e) => e.available) ?? [];
  const hasEngine = availableEngines.length > 0;

  const handleScanCurrent = useCallback(async () => {
    setErrorMsg(null);
    setScanningSingle(true);
    try {
      const res = await onRecognizePage(
        currentPage,
        selectedEngine || null,
        selectedLang === "auto" ? null : selectedLang,
      );
      setIndexedPages((prev) =>
        prev.includes(currentPage)
          ? prev
          : [...prev, currentPage].sort((a, b) => a - b),
      );
      onToggleTextLayer(true);
      onStatus?.(
        res.plainText.trim()
          ? tr(
              "Teks halaman {0} berhasil dikenali ({1} baris).",
              currentPage + 1,
              res.lines.length,
            )
          : tr(
              "Halaman {0} selesai dibaca, belum ada teks terdeteksi.",
              currentPage + 1,
            ),
      );
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setScanningSingle(false);
    }
  }, [
    currentPage,
    onRecognizePage,
    onStatus,
    onToggleTextLayer,
    selectedEngine,
    selectedLang,
  ]);

  const handleScanAll = useCallback(async () => {
    if (totalPages <= 0) return;
    setErrorMsg(null);
    cancelBatchRef.current = false;
    const existingSet = new Set(indexedPages);
    const pending: number[] = [];
    for (let i = 0; i < totalPages; i++) {
      if (!existingSet.has(i)) pending.push(i);
    }
    const queue =
      pending.length > 0
        ? pending
        : Array.from({ length: totalPages }, (_, i) => i);
    setBatchProgress({ done: 0, total: queue.length });

    let completed = 0;
    for (const pageIdx of queue) {
      if (cancelBatchRef.current) break;
      try {
        await onRecognizePage(
          pageIdx,
          selectedEngine || null,
          selectedLang === "auto" ? null : selectedLang,
        );
        completed += 1;
        setIndexedPages((prev) =>
          prev.includes(pageIdx)
            ? prev
            : [...prev, pageIdx].sort((a, b) => a - b),
        );
        setBatchProgress({ done: completed, total: queue.length });
      } catch {
        setErrorMsg(tr("Halaman {0} belum dapat dibaca.", pageIdx + 1));
        break;
      }
    }

    setBatchProgress(null);
    if (completed > 0) {
      onToggleTextLayer(true);
      onStatus?.(
        cancelBatchRef.current
          ? tr("Pembacaan dihentikan ({0} halaman tersimpan).", completed)
          : tr(
              "Semua halaman selesai dibaca dan siap dicari ({0} halaman).",
              completed,
            ),
      );
    }
  }, [
    indexedPages,
    onRecognizePage,
    onStatus,
    onToggleTextLayer,
    selectedEngine,
    selectedLang,
    totalPages,
  ]);

  const handleCopyText = useCallback(() => {
    if (!currentPageOcr?.plainText.trim()) return;
    void navigator.clipboard.writeText(currentPageOcr.plainText);
    setCopied(true);
    onStatus?.(tr("Teks halaman berhasil disalin."));
    setTimeout(() => setCopied(false), 1800);
  }, [currentPageOcr, onStatus]);

  const handleClearCache = useCallback(async () => {
    setErrorMsg(null);
    try {
      const removed = await clearBookOcrCache(bookId);
      setIndexedPages([]);
      onCacheCleared?.();
      onStatus?.(
        tr("Hasil pembacaan teks dibersihkan ({0} halaman).", removed),
      );
    } catch {
      setErrorMsg(tr("Gagal membersihkan hasil pembacaan teks."));
    }
  }, [bookId, onCacheCleared, onStatus]);

  const isBusy = scanningSingle || batchProgress !== null;

  return (
    <div ref={containerRef} className="relative">
      <button
        type="button"
        onClick={(event) => {
          const rect = event.currentTarget.getBoundingClientRect();
          setPlacement({
            top: Math.min(rect.bottom + 6, window.innerHeight * 0.4),
            right: Math.max(
              10,
              Math.min(window.innerWidth - 340, window.innerWidth - rect.right),
            ),
          });
          setOpen((v) => !v);
        }}
        className="hr-btn-ghost"
        data-active={open || Boolean(currentPageOcr)}
        title={tr(
          "Kenali teks pada halaman gambar agar dapat disorot, disalin, dan dicari",
        )}
      >
        {isBusy ? (
          <Loader2 className="h-3.5 w-3.5 animate-spin" />
        ) : (
          <ScanText className="h-3.5 w-3.5" />
        )}
        <span>{tr("Kenali teks")}</span>
        {indexedPages.length > 0 && (
          <span
            className="text-[11px] tabular-nums"
            style={{ color: "var(--hr-text-faint)" }}
          >
            {indexedPages.length}/{totalPages}
          </span>
        )}
      </button>

      {open && (
        <div
          className="hr-popover fixed z-40 w-80 overflow-y-auto p-4 text-[12px]"
          style={{
            ...placement,
            maxWidth: "calc(100vw - 20px)",
            maxHeight: "calc(100dvh - " + (placement.top + 12) + "px)",
            color: "var(--hr-text)",
          }}
        >
          <div className="mb-3 flex items-start justify-between gap-2">
            <div>
              <div className="text-[13px] font-semibold">
                {tr("Kenali Teks dari Gambar")}
              </div>
              <div
                className="mt-0.5 text-[11px]"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {tr("Supaya teks dapat disorot, disalin, dan dicari")}
              </div>
            </div>
            <button
              type="button"
              onClick={() => setOpen(false)}
              className="hr-icon-btn"
              style={{ width: 28, height: 28 }}
              title={tr("Tutup")}
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>

          {!caps ? (
            <div
              className="flex items-center gap-2 py-4 text-[12px]"
              style={{ color: "var(--hr-text-muted)" }}
            >
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
              <span>{tr("Menyiapkan pembaca teks…")}</span>
            </div>
          ) : !hasEngine ? (
            <div
              className="hr-card-inset p-3 text-[12px] leading-relaxed"
              style={{ color: "var(--hr-text-muted)" }}
            >
              {tr(
                "Fitur pengenalan teks belum aktif di perangkat ini. Pastikan paket bahasa pada pengaturan perangkat Anda sudah terpasang.",
              )}
            </div>
          ) : (
            <div className="space-y-3">
              {/* Language & optional method selector */}
              <div className="space-y-2.5">
                {availableEngines.length > 1 && (
                  <label className="block space-y-1">
                    <span
                      className="text-[11px]"
                      style={{ color: "var(--hr-text-muted)" }}
                    >
                      {tr("Metode pembacaan")}
                    </span>
                    <select
                      value={selectedEngine}
                      onChange={(e) => {
                        const nextId = e.target.value;
                        setSelectedEngine(nextId);
                        const eng = caps.engines.find((x) => x.id === nextId);
                        setSelectedLang(eng?.languages[0]?.code ?? "auto");
                      }}
                      disabled={isBusy}
                      className="hr-select h-8 w-full px-2.5 text-[12px]"
                    >
                      {availableEngines.map((e) => (
                        <option key={e.id} value={e.id}>
                          {e.label}
                        </option>
                      ))}
                    </select>
                  </label>
                )}

                <label className="block space-y-1">
                  <span
                    className="text-[11px]"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    {tr("Bahasa teks")}
                  </span>
                  <select
                    value={selectedLang}
                    onChange={(e) => setSelectedLang(e.target.value)}
                    disabled={isBusy}
                    className="hr-select h-8 w-full px-2.5 text-[12px]"
                  >
                    <option value="auto">
                      {tr("Otomatis (sesuai perangkat)")}
                    </option>
                    {(activeEngineInfo?.languages ?? []).map((lang) => (
                      <option key={lang.code} value={lang.code}>
                        {lang.label}
                      </option>
                    ))}
                  </select>
                </label>
              </div>

              {/* Layer toggles */}
              <div className="hr-card-inset space-y-2.5 p-3">
                <div className="flex items-center justify-between gap-3 text-[12px]">
                  <span>{tr("Aktifkan teks yang bisa dipilih")}</span>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={showTextLayer}
                    aria-label={tr("Aktifkan teks yang bisa dipilih")}
                    onClick={() => onToggleTextLayer(!showTextLayer)}
                    className="hr-switch"
                  >
                    <span className="hr-switch-thumb" />
                  </button>
                </div>
                <div className="flex items-center justify-between gap-3 text-[12px]">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    {tr("Tampilkan garis bantu kata")}
                  </span>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={showBoxes}
                    aria-label={tr("Tampilkan garis bantu kata")}
                    onClick={() => onToggleBoxes(!showBoxes)}
                    className="hr-switch"
                  >
                    <span className="hr-switch-thumb" />
                  </button>
                </div>
              </div>

              {/* Batch progress */}
              {batchProgress && (
                <div className="hr-card-inset space-y-2 p-3">
                  <div className="flex items-center justify-between text-[12px] tabular-nums">
                    <span>
                      {tr("Membaca")} {batchProgress.done} /{" "}
                      {batchProgress.total}…
                    </span>
                    <button
                      type="button"
                      onClick={() => {
                        cancelBatchRef.current = true;
                      }}
                      className="hr-btn-ghost h-6 px-2 text-[11px]"
                      data-danger="true"
                    >
                      <Square className="h-2.5 w-2.5 fill-current" />
                      <span>{tr("Batal")}</span>
                    </button>
                  </div>
                  <div
                    className="h-[3px] w-full overflow-hidden rounded-full"
                    style={{ backgroundColor: "var(--hr-border)" }}
                  >
                    <div
                      className="h-full rounded-full transition-all"
                      style={{
                        width: `${Math.round((batchProgress.done / Math.max(batchProgress.total, 1)) * 100)}%`,
                        backgroundColor: "var(--hr-text)",
                      }}
                    />
                  </div>
                </div>
              )}

              {errorMsg && (
                <div
                  className="hr-card-inset p-3 text-[12px]"
                  style={{ color: "var(--hr-red)" }}
                >
                  {errorMsg}
                </div>
              )}

              {/* Primary actions */}
              <div className="flex flex-col gap-2">
                <button
                  type="button"
                  disabled={isBusy}
                  onClick={() => void handleScanCurrent()}
                  className="hr-btn-primary-sm w-full justify-center disabled:opacity-45"
                >
                  {scanningSingle ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <ScanText className="h-3.5 w-3.5" />
                  )}
                  <span>
                    {currentPageOcr
                      ? tr("Baca Ulang Halaman {0}", currentPage + 1)
                      : tr("Baca Halaman {0}", currentPage + 1)}
                  </span>
                </button>

                <button
                  type="button"
                  disabled={isBusy || totalPages <= 1}
                  onClick={() => void handleScanAll()}
                  className="hr-pill-btn w-full justify-center disabled:opacity-45"
                >
                  <span>
                    {tr("Baca Semua ({0})", countLabel("halaman", totalPages))}
                  </span>
                </button>
              </div>

              {/* Footer utility actions */}
              <div
                className="flex items-center justify-between border-t pt-2.5"
                style={{ borderColor: "var(--hr-border-subtle)" }}
              >
                <button
                  type="button"
                  disabled={!currentPageOcr?.plainText.trim()}
                  onClick={handleCopyText}
                  className="hr-btn-ghost disabled:opacity-35"
                >
                  {copied ? (
                    <Check className="h-3.5 w-3.5" />
                  ) : (
                    <Copy className="h-3.5 w-3.5" />
                  )}
                  <span>{copied ? tr("Tersalin") : tr("Salin teks")}</span>
                </button>

                <button
                  type="button"
                  disabled={indexedPages.length === 0 || isBusy}
                  onClick={() => void handleClearCache()}
                  className="hr-btn-ghost disabled:opacity-35"
                  data-danger={indexedPages.length > 0 ? "true" : undefined}
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  <span>{tr("Hapus hasil")}</span>
                </button>
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
