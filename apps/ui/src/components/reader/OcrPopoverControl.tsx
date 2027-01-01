import { LanguagePacks, OcrReview, RegionReader } from "./OcrReview";
import {
  type ScanOptions,
  pageRange,
  runScanBatch,
} from "../../lib/ocrPreparation";
import { tr } from "../../lib/i18n";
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
  ocrTextBytes,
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
    options?: ScanOptions,
  ) => Promise<OcrPageResult>;
  onCorrected: (page: OcrPageResult) => void;
  preview?: () => Promise<Uint8Array>;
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
  onCorrected,
  preview,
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
  const task = useRef<AbortController | null>(null);
  const [confirmPage, setConfirmPage] = useState<string | null>(null);
  const revision = currentPageOcr?.updatedAt;
  const revisionKey = revision ? currentPage + ":" + revision : null;
  useEffect(() => setConfirmPage(null), [revisionKey, open, currentPage]);
  const running = useRef(false);
  const [paused, setPaused] = useState(false);
  const [stopping, setStopping] = useState(false);
  const pause = useRef<{ wait: Promise<void>; resume: () => void } | null>(
    null,
  );
  function togglePause() {
    if (task.current?.signal.aborted) return;
    if (pause.current) {
      pause.current.resume();
      pause.current = null;
      setPaused(false);
    } else {
      let resume!: () => void;
      const wait = new Promise<void>((resolve) => {
        resume = resolve;
      });
      pause.current = { wait, resume };
      setPaused(true);
    }
  }
  function cancelBatch() {
    task.current?.abort();
    pause.current?.resume();
    pause.current = null;
  }
  const [first, setFirst] = useState(1);
  const [last, setLast] = useState(totalPages);
  const [size, setSize] = useState(0);
  const [confirmClear, setConfirmClear] = useState(false);
  const [clean, setClean] = useState(true);
  const [rotation, setRotation] = useState<ScanOptions["rotation"]>("auto");
  const bundled = pdf && selectedEngine === "local-pdf";
  const options = { clean, rotation };

  useEffect(() => {
    setFirst(1);
    setLast(totalPages);
    return cancelBatch;
  }, [bookId, totalPages]);
  useEffect(() => {
    if (!open || running.current) return;
    let alive = true;
    void ocrTextBytes(bookId)
      .then((value) => {
        if (alive) setSize(value);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [
    bookId,
    open,
    indexedPages,
    batchProgress,
    scanningSingle,
    currentPageOcr,
  ]);

  useEffect(() => {
    let active = true;
    void listOcrBookPages(bookId)
      .then((pages) => {
        if (active && !running.current) setIndexedPages(pages);
      })
      .catch(() => {
        if (active) setErrorMsg(tr("Hasil tersimpan belum dapat diperiksa."));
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
        if (c.defaultLang && c.defaultEngine !== "local-pdf")
          setSelectedLang(c.defaultLang);
      })
      .catch(() => {
        if (active) {
          setCaps({ engines: [], defaultLang: "auto", defaultEngine: null });
          setErrorMsg(tr("Teks pada halaman ini belum dapat dikenali."));
        }
      });
    return () => {
      active = false;
    };
  }, [open, caps, pdf]);

  useEffect(() => {
    if (!open) {
      setConfirmClear(false);
      return;
    }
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

  useEffect(() => {
    if (!open) return;
    const place = () => {
      const rect = containerRef.current?.getBoundingClientRect();
      if (!rect) return;
      setPlacement({
        top: Math.min(rect.bottom + 6, window.innerHeight * 0.4),
        right: Math.max(
          10,
          Math.min(window.innerWidth - 340, window.innerWidth - rect.right),
        ),
      });
    };
    place();
    window.addEventListener("resize", place);
    return () => window.removeEventListener("resize", place);
  }, [open]);
  const activeEngineInfo = caps?.engines.find((e) => e.id === selectedEngine);
  const availableEngines = caps?.engines.filter((e) => e.available) ?? [];
  const hasEngine = availableEngines.length > 0;

  const handleScanCurrent = useCallback(async () => {
    setErrorMsg(null);
    setConfirmClear(false);
    if (running.current) return;
    if (revisionKey && confirmPage !== revisionKey) {
      setConfirmPage(revisionKey);
      return;
    }
    setConfirmPage(null);
    const controller = new AbortController();
    task.current = controller;
    running.current = true;
    setScanningSingle(true);
    try {
      const res = await onRecognizePage(
        currentPage,
        selectedEngine || null,
        selectedLang === "auto" ? null : selectedLang,
        { ...options, expected: revision, signal: controller.signal },
      );
      if (controller.signal.aborted) return;
      if (res.plainText.trim())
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
    } catch {
      if (!controller.signal.aborted)
        setErrorMsg(tr("Teks pada halaman ini belum dapat dikenali."));
    } finally {
      task.current = null;
      running.current = false;
      setScanningSingle(false);
    }
  }, [
    currentPage,
    onRecognizePage,
    onStatus,
    onToggleTextLayer,
    selectedEngine,
    selectedLang,
    options,
    revision,
    revisionKey,
    confirmPage,
  ]);

  async function handleScanAll() {
    if (running.current) return;
    setErrorMsg(null);
    setConfirmClear(false);
    running.current = true;
    setConfirmPage(null);
    const controller = new AbortController();
    task.current = controller;
    setStopping(false);
    setBatchProgress({ done: 0, total: 0 });
    try {
      const saved = await listOcrBookPages(bookId);
      if (controller.signal.aborted) return;
      setIndexedPages(saved);
      const pages = pageRange(first, last, totalPages, saved);
      if (!pages) {
        setErrorMsg(tr("Periksa rentang halaman."));
        return;
      }
      if (!pages.length) {
        setErrorMsg(tr("Rentang ini sudah tersimpan."));
        return;
      }
      setBatchProgress({ done: 0, total: pages.length });
      const { completed, empty, failed, stopped } = await runScanBatch(
        pages,
        controller.signal,
        () => pause.current?.wait,
        (page) =>
          onRecognizePage(
            page,
            selectedEngine || null,
            selectedLang === "auto" ? null : selectedLang,
            { ...options, signal: controller.signal },
          ),
        (done) => setBatchProgress({ done, total: pages.length }),
      );
      setIndexedPages((prev) =>
        Array.from(new Set([...prev, ...completed])).sort((a, b) => a - b),
      );
      if (completed.length) onToggleTextLayer(true);
      const messages = [];
      if (stopped)
        messages.push(
          tr("Pembacaan dihentikan setelah tiga kesalahan berturut-turut."),
        );
      if (failed.length)
        messages.push(
          tr("Belum terbaca · {0}", failed.slice(0, 15).join(", ")),
        );
      if (empty.length)
        messages.push(
          tr(
            "Tanpa teks · {0}",
            empty.slice(0, 15).join(", ") + (empty.length > 15 ? "…" : ""),
          ),
        );
      if (messages.length) setErrorMsg(messages.join(" "));
      onStatus?.(
        tr("{0} dari {1} halaman tersimpan.", completed.length, pages.length),
      );
    } catch {
      setErrorMsg(tr("Hasil tersimpan belum dapat diperiksa."));
    } finally {
      cancelBatch();
      task.current = null;
      setPaused(false);
      running.current = false;
      setBatchProgress(null);
    }
  }

  const handleCopyText = useCallback(async () => {
    if (!currentPageOcr?.plainText.trim()) return;
    try {
      await navigator.clipboard.writeText(currentPageOcr.plainText);
    } catch {
      setErrorMsg(tr("Teks belum dapat disalin."));
      return;
    }
    setCopied(true);
    onStatus?.(tr("Teks halaman berhasil disalin."));
    setTimeout(() => setCopied(false), 1800);
  }, [currentPageOcr, onStatus]);

  const handleClearCache = useCallback(async () => {
    setErrorMsg(null);
    if (running.current) return;
    if (!confirmClear) {
      setConfirmClear(true);
      return;
    }
    running.current = true;
    setConfirmPage(null);
    setConfirmClear(false);
    setScanningSingle(true);
    try {
      const removed = await clearBookOcrCache(bookId);
      setIndexedPages([]);
      onCacheCleared?.();
      onStatus?.(
        tr("Hasil pembacaan teks dibersihkan ({0} halaman).", removed),
      );
    } catch {
      setErrorMsg(tr("Gagal membersihkan hasil pembacaan teks."));
    } finally {
      running.current = false;
      setScanningSingle(false);
    }
  }, [bookId, onCacheCleared, onStatus, confirmClear]);

  const isBusy = scanningSingle || batchProgress !== null;

  return (
    <div ref={containerRef} className="relative">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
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
                        setSelectedLang(
                          nextId === "local-pdf"
                            ? "auto"
                            : (eng?.languages[0]?.code ?? "auto"),
                        );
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
                      {bundled
                        ? "Bahasa Indonesia + English"
                        : tr("Otomatis (sesuai perangkat)")}
                    </option>
                    {(activeEngineInfo?.languages ?? []).map((lang) => (
                      <option key={lang.code} value={lang.code}>
                        {lang.label}
                      </option>
                    ))}
                  </select>
                </label>
              </div>

              {bundled && !isBusy && (
                <>
                  <label className="flex gap-2">
                    <input
                      type="checkbox"
                      checked={clean}
                      onChange={(e) => setClean(e.target.checked)}
                    />
                    {tr("Bersihkan bayangan dan bintik")}
                  </label>
                  <label className="block">
                    {tr("Orientasi teks")}
                    <select
                      className="hr-select w-full"
                      value={rotation}
                      onChange={(e) =>
                        setRotation(e.target.value as ScanOptions["rotation"])
                      }
                    >
                      <option value="auto">{tr("Luruskan otomatis")}</option>
                      {["0", "90", "180", "270"].map((v) => (
                        <option key={v} value={v}>
                          {v}°
                        </option>
                      ))}
                    </select>
                  </label>
                  {preview && !isBusy && (
                    <RegionReader
                      key={[
                        bookId,
                        currentPage,
                        selectedLang,
                        clean,
                        rotation,
                      ].join(":")}
                      options={options}
                      preview={preview}
                      language={
                        selectedLang === "auto" ? "ind+eng" : selectedLang
                      }
                    />
                  )}
                  {!isBusy && (
                    <LanguagePacks
                      codes={
                        activeEngineInfo?.languages.map((l) => l.code) ?? []
                      }
                      refresh={async () => {
                        setCaps(await getPdfOcrCapabilities());
                        setSelectedLang("auto");
                      }}
                    />
                  )}
                </>
              )}
              {currentPageOcr && !isBusy && (
                <OcrReview
                  key={currentPageOcr.updatedAt + currentPage}
                  page={currentPageOcr}
                  save={onCorrected}
                />
              )}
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
                      className="hr-pill-btn"
                      type="button"
                      disabled={stopping}
                      onClick={togglePause}
                    >
                      {paused ? tr("Lanjutkan") : tr("Jeda")}
                    </button>
                    <button
                      type="button"
                      disabled={stopping}
                      onClick={() => {
                        setStopping(true);
                        cancelBatch();
                      }}
                      className="hr-btn-ghost h-6 px-2 text-[11px]"
                      data-danger="true"
                    >
                      <Square className="h-2.5 w-2.5 fill-current" />
                      <span>{stopping ? tr("Membatalkan…") : tr("Batal")}</span>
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

              {confirmPage && confirmPage === revisionKey && (
                <p role="status">
                  {tr(
                    "Baca ulang akan mengganti teks dan koreksi halaman ini.",
                  )}
                </p>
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
                    {confirmPage && confirmPage === revisionKey
                      ? tr("Ganti hasil halaman {0}", currentPage + 1)
                      : currentPageOcr
                        ? tr("Baca Ulang Halaman {0}", currentPage + 1)
                        : tr("Baca Halaman {0}", currentPage + 1)}
                  </span>
                </button>

                {scanningSingle && bundled && task.current && (
                  <button
                    type="button"
                    className="hr-pill-btn"
                    onClick={cancelBatch}
                  >
                    {tr("Batal")}
                  </button>
                )}
                {totalPages > 1 && (
                  <>
                    <div className="flex gap-2">
                      <label className="min-w-0">
                        {tr("Dari halaman")}
                        <input
                          type="number"
                          min={1}
                          max={totalPages}
                          className="hr-input w-full"
                          value={first || ""}
                          disabled={isBusy}
                          onChange={(e) => setFirst(Number(e.target.value))}
                        />
                      </label>
                      <label className="min-w-0">
                        {tr("Sampai halaman")}
                        <input
                          type="number"
                          min={first}
                          max={totalPages}
                          className="hr-input w-full"
                          disabled={isBusy}
                          value={last || ""}
                          onChange={(e) => setLast(Number(e.target.value))}
                        />
                      </label>
                    </div>
                    <button
                      type="button"
                      disabled={isBusy || totalPages <= 1}
                      onClick={() => void handleScanAll()}
                      className="hr-pill-btn w-full justify-center disabled:opacity-45"
                    >
                      <span>{tr("Baca yang belum tersimpan")}</span>
                    </button>
                  </>
                )}
              </div>
              {indexedPages.length > 0 && (
                <p>{tr("Teks dan posisi · {0} KiB", Math.ceil(size / 1024))}</p>
              )}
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
                  <span>
                    {confirmClear ? tr("Konfirmasi hapus") : tr("Hapus hasil")}
                  </span>
                </button>
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
