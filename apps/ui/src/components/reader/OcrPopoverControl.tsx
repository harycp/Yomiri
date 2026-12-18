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
  listOcrBookPages,
} from "../../lib/tauri";

interface OcrPopoverControlProps {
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
    void getOcrCapabilities()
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
  }, [open, caps]);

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
          ? `OCR halaman ${currentPage + 1} selesai (${res.lines.length} baris dikenali).`
          : `OCR halaman ${currentPage + 1} selesai, tidak ada teks terdeteksi.`,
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
    const queue = pending.length > 0 ? pending : Array.from({ length: totalPages }, (_, i) => i);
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
      } catch (err) {
        setErrorMsg(`Gagal pada halaman ${pageIdx + 1}: ${String(err)}`);
        break;
      }
    }

    setBatchProgress(null);
    if (completed > 0) {
      onToggleTextLayer(true);
      onStatus?.(
        cancelBatchRef.current
          ? `Pemindaian OCR dibatalkan (${completed} halaman tersimpan).`
          : `Pemindaian OCR selesai (${completed} halaman terindeks dan dapat dicari).`,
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
    onStatus?.("Teks hasil OCR disalin ke clipboard.");
    setTimeout(() => setCopied(false), 1800);
  }, [currentPageOcr, onStatus]);

  const handleClearCache = useCallback(async () => {
    setErrorMsg(null);
    try {
      const removed = await clearBookOcrCache(bookId);
      setIndexedPages([]);
      onCacheCleared?.();
      onStatus?.(`Cache OCR dibersihkan (${removed} halaman).`);
    } catch (err) {
      setErrorMsg(String(err));
    }
  }, [bookId, onCacheCleared, onStatus]);

  const isBusy = scanningSingle || batchProgress !== null;

  return (
    <div ref={containerRef} className="relative">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="hr-pill-btn h-7 px-2.5 text-[11px]"
        data-active={open || Boolean(currentPageOcr)}
        title="Kenali teks secara lokal tanpa internet (OCR Lokal)"
      >
        {isBusy ? (
          <Loader2 className="h-3.5 w-3.5 animate-spin" />
        ) : (
          <ScanText className="h-3.5 w-3.5" />
        )}
        <span>OCR Lokal</span>
        {indexedPages.length > 0 && (
          <span
            className="ml-0.5 rounded-full px-1.5 py-0.2 text-[10px] tabular-nums"
            style={{
              backgroundColor: "var(--hr-bg)",
              color: "var(--hr-text-muted)",
            }}
          >
            {indexedPages.length}/{totalPages}
          </span>
        )}
      </button>

      {open && (
        <div
          className="hr-popover absolute top-9 right-0 z-40 w-80 p-3.5 text-xs"
          style={{ color: "var(--hr-text)" }}
        >
          <div className="mb-2.5 flex items-center justify-between">
            <div>
              <div className="text-[12px] font-semibold">
                Pengenalan Teks Lokal
              </div>
              <div
                className="text-[11px]"
                style={{ color: "var(--hr-text-muted)" }}
              >
                100% offline di perangkat · Terindeks pencarian
              </div>
            </div>
            <button
              type="button"
              onClick={() => setOpen(false)}
              className="hr-icon-btn"
              style={{ width: 24, height: 24 }}
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>

          {!caps ? (
            <div
              className="flex items-center gap-2 py-4 text-[11px]"
              style={{ color: "var(--hr-text-muted)" }}
            >
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
              <span>Memeriksa mesin OCR lokal…</span>
            </div>
          ) : !hasEngine ? (
            <div
              className="rounded-xl p-3 text-[11px] leading-relaxed"
              style={{
                backgroundColor: "var(--hr-surface)",
                color: "var(--hr-text-muted)",
              }}
            >
              Belum ada mesin OCR lokal yang aktif. Aktifkan paket bahasa
              Windows OCR atau pasang Tesseract OCR di perangkat Anda.
            </div>
          ) : (
            <div className="space-y-3">
              {/* Engine & Language Selectors */}
              <div className="grid grid-cols-1 gap-2">
                {availableEngines.length > 1 && (
                  <label className="block space-y-1">
                    <span
                      className="text-[11px]"
                      style={{ color: "var(--hr-text-muted)" }}
                    >
                      Mesin OCR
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
                      className="hr-select h-8 w-full px-2.5 text-xs"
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
                    Bahasa Teks ({activeEngineInfo?.label ?? "Sistem"})
                  </span>
                  <select
                    value={selectedLang}
                    onChange={(e) => setSelectedLang(e.target.value)}
                    disabled={isBusy}
                    className="hr-select h-8 w-full px-2.5 text-xs"
                  >
                    <option value="auto">Otomatis (Bahasa Sistem)</option>
                    {(activeEngineInfo?.languages ?? []).map((lang) => (
                      <option key={lang.code} value={lang.code}>
                        {lang.label} ({lang.code})
                      </option>
                    ))}
                  </select>
                </label>
              </div>

              {/* Layer toggles */}
              <div
                className="space-y-1.5 rounded-xl p-2.5"
                style={{ backgroundColor: "var(--hr-surface)" }}
              >
                <label className="flex cursor-pointer items-center justify-between text-[11px]">
                  <span>Lapisan teks dapat disorot & disalin</span>
                  <input
                    type="checkbox"
                    checked={showTextLayer}
                    onChange={(e) => onToggleTextLayer(e.target.checked)}
                  />
                </label>
                <label className="flex cursor-pointer items-center justify-between text-[11px]">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    Tandai posisi kotak kata
                  </span>
                  <input
                    type="checkbox"
                    checked={showBoxes}
                    onChange={(e) => onToggleBoxes(e.target.checked)}
                  />
                </label>
              </div>

              {/* Batch progress */}
              {batchProgress && (
                <div
                  className="space-y-1.5 rounded-xl p-2.5"
                  style={{ backgroundColor: "var(--hr-surface)" }}
                >
                  <div className="flex items-center justify-between text-[11px] tabular-nums">
                    <span>
                      Memindai {batchProgress.done} / {batchProgress.total}…
                    </span>
                    <button
                      type="button"
                      onClick={() => {
                        cancelBatchRef.current = true;
                      }}
                      className="flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-medium hover:bg-[var(--hr-hover)]"
                      style={{ color: "var(--hr-red)" }}
                    >
                      <Square className="h-2.5 w-2.5 fill-current" />
                      <span>Batal</span>
                    </button>
                  </div>
                  <div
                    className="h-1.5 w-full overflow-hidden rounded-full"
                    style={{ backgroundColor: "var(--hr-bg)" }}
                  >
                    <div
                      className="h-full rounded-full transition-all"
                      style={{
                        width: `${Math.round((batchProgress.done / Math.max(batchProgress.total, 1)) * 100)}%`,
                        backgroundColor: "var(--hr-accent)",
                      }}
                    />
                  </div>
                </div>
              )}

              {errorMsg && (
                <div
                  className="rounded-xl p-2.5 text-[11px]"
                  style={{
                    backgroundColor: "var(--hr-surface)",
                    color: "var(--hr-red)",
                  }}
                >
                  {errorMsg}
                </div>
              )}

              {/* Primary actions */}
              <div className="flex flex-col gap-1.5">
                <button
                  type="button"
                  disabled={isBusy}
                  onClick={() => void handleScanCurrent()}
                  className="hr-btn-primary-sm w-full justify-center text-xs disabled:opacity-45"
                >
                  {scanningSingle ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <ScanText className="h-3.5 w-3.5" />
                  )}
                  <span>
                    {currentPageOcr
                      ? `Pindai Ulang Halaman ${currentPage + 1}`
                      : `Pindai Halaman ${currentPage + 1}`}
                  </span>
                </button>

                <button
                  type="button"
                  disabled={isBusy || totalPages <= 1}
                  onClick={() => void handleScanAll()}
                  className="hr-pill-btn h-8 w-full justify-center text-xs disabled:opacity-45"
                >
                  <span>
                    Pindai Semua ({totalPages} halaman)
                  </span>
                </button>
              </div>

              {/* Footer utility actions */}
              <div
                className="flex items-center justify-between border-t pt-2.5 text-[11px]"
                style={{ borderColor: "var(--hr-border-subtle)" }}
              >
                <button
                  type="button"
                  disabled={!currentPageOcr?.plainText.trim()}
                  onClick={handleCopyText}
                  className="flex items-center gap-1 rounded-full px-2 py-1 transition-colors hover:bg-[var(--hr-hover)] disabled:opacity-35"
                  style={{ color: "var(--hr-text)" }}
                >
                  {copied ? (
                    <Check className="h-3.5 w-3.5" />
                  ) : (
                    <Copy className="h-3.5 w-3.5" />
                  )}
                  <span>{copied ? "Tersalin" : "Salin Teks"}</span>
                </button>

                <button
                  type="button"
                  disabled={indexedPages.length === 0 || isBusy}
                  onClick={() => void handleClearCache()}
                  className="flex items-center gap-1 rounded-full px-2 py-1 transition-colors hover:bg-[var(--hr-hover)] disabled:opacity-35"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  <span>Hapus Cache</span>
                </button>
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
