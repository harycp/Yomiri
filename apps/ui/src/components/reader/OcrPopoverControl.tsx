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
          ? `Teks halaman ${currentPage + 1} berhasil dikenali (${res.lines.length} baris).`
          : `Halaman ${currentPage + 1} selesai dibaca, belum ada teks terdeteksi.`,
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
      } catch {
        setErrorMsg(`Halaman ${pageIdx + 1} belum dapat dibaca.`);
        break;
      }
    }

    setBatchProgress(null);
    if (completed > 0) {
      onToggleTextLayer(true);
      onStatus?.(
        cancelBatchRef.current
          ? `Pembacaan dihentikan (${completed} halaman tersimpan).`
          : `Semua halaman selesai dibaca dan siap dicari (${completed} halaman).`,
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
    onStatus?.("Teks halaman berhasil disalin.");
    setTimeout(() => setCopied(false), 1800);
  }, [currentPageOcr, onStatus]);

  const handleClearCache = useCallback(async () => {
    setErrorMsg(null);
    try {
      const removed = await clearBookOcrCache(bookId);
      setIndexedPages([]);
      onCacheCleared?.();
      onStatus?.(`Hasil pembacaan teks dibersihkan (${removed} halaman).`);
    } catch {
      setErrorMsg("Gagal membersihkan hasil pembacaan teks.");
    }
  }, [bookId, onCacheCleared, onStatus]);

  const isBusy = scanningSingle || batchProgress !== null;

  return (
    <div ref={containerRef} className="relative">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="hr-btn-ghost"
        data-active={open || Boolean(currentPageOcr)}
        title="Kenali teks pada halaman gambar agar dapat disorot, disalin, dan dicari"
      >
        {isBusy ? (
          <Loader2 className="h-3.5 w-3.5 animate-spin" />
        ) : (
          <ScanText className="h-3.5 w-3.5" />
        )}
        <span>Kenali teks</span>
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
          className="hr-popover absolute top-10 right-0 z-40 w-80 p-4 text-[12px]"
          style={{ color: "var(--hr-text)" }}
        >
          <div className="mb-3 flex items-start justify-between gap-2">
            <div>
              <div className="text-[13px] font-semibold">
                Kenali Teks dari Gambar
              </div>
              <div
                className="mt-0.5 text-[11px]"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Supaya teks dapat disorot, disalin, dan dicari
              </div>
            </div>
            <button
              type="button"
              onClick={() => setOpen(false)}
              className="hr-icon-btn"
              style={{ width: 28, height: 28 }}
              title="Tutup"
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
              <span>Menyiapkan pembaca teks…</span>
            </div>
          ) : !hasEngine ? (
            <div
              className="hr-card-inset p-3 text-[12px] leading-relaxed"
              style={{ color: "var(--hr-text-muted)" }}
            >
              Fitur pengenalan teks belum aktif di perangkat ini. Pastikan paket
              bahasa pada pengaturan perangkat Anda sudah terpasang.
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
                      Metode pembacaan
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
                    Bahasa teks
                  </span>
                  <select
                    value={selectedLang}
                    onChange={(e) => setSelectedLang(e.target.value)}
                    disabled={isBusy}
                    className="hr-select h-8 w-full px-2.5 text-[12px]"
                  >
                    <option value="auto">Otomatis (sesuai perangkat)</option>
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
                  <span>Aktifkan teks yang bisa dipilih</span>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={showTextLayer}
                    aria-label="Aktifkan teks yang bisa dipilih"
                    onClick={() => onToggleTextLayer(!showTextLayer)}
                    className="hr-switch"
                  >
                    <span className="hr-switch-thumb" />
                  </button>
                </div>
                <div className="flex items-center justify-between gap-3 text-[12px]">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    Tampilkan garis bantu kata
                  </span>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={showBoxes}
                    aria-label="Tampilkan garis bantu kata"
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
                      Membaca {batchProgress.done} / {batchProgress.total}…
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
                      <span>Batal</span>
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
                      ? `Baca Ulang Halaman ${currentPage + 1}`
                      : `Baca Halaman ${currentPage + 1}`}
                  </span>
                </button>

                <button
                  type="button"
                  disabled={isBusy || totalPages <= 1}
                  onClick={() => void handleScanAll()}
                  className="hr-pill-btn w-full justify-center disabled:opacity-45"
                >
                  <span>Baca Semua ({totalPages} halaman)</span>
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
                  <span>{copied ? "Tersalin" : "Salin teks"}</span>
                </button>

                <button
                  type="button"
                  disabled={indexedPages.length === 0 || isBusy}
                  onClick={() => void handleClearCache()}
                  className="hr-btn-ghost disabled:opacity-35"
                  data-danger={indexedPages.length > 0 ? "true" : undefined}
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  <span>Hapus hasil</span>
                </button>
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
