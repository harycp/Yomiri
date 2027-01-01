import { usePageSwipe } from "../../lib/usePageSwipe";
import { tr } from "../../lib/i18n";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  BookOpen,
  Columns2,
  FileText,
  Loader2,
  Maximize2,
  MoveHorizontal,
  ScrollText,
  StickyNote,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import {
  type FixedPageMeta,
  type OcrPageResult,
  buildYomiriUrl,
  getFixedPageMeta,
  getOcrPage,
  ocrBookPage,
} from "../../lib/tauri";
import { OcrPopoverControl } from "./OcrPopoverControl";
import { OcrTextLayerOverlay } from "./OcrTextLayerOverlay";

type FixedLayoutMode = "single" | "double" | "scroll";
type FixedZoomMode = "fit-width" | "fit-page" | "custom";

interface FixedDocumentViewerProps {
  motion?: import("../../lib/readerProfiles").Motion;
  allowSwipe?:boolean;
  rtl?: boolean;
  bookId: string;
  format: string; // xps | oxps | ofd | pptx | ppt | djvu
  protocolOrigin: string;
  totalPages: number;
  currentPage: number; // 0-based
  pageDimensions?: [number, number][];
  onChangePage: (page: number) => void;
  onStatus?: (msg: string) => void;
}

function computeSpread(
  currentPage: number,
  totalPages: number,
  startFromEven: boolean,
): number[] {
  if (totalPages <= 0) return [];
  const clamped = Math.max(0, Math.min(currentPage, totalPages - 1));
  if (startFromEven) {
    if (clamped === 0) return [0];
    const first = clamped % 2 === 1 ? clamped : clamped - 1;
    return first + 1 < totalPages ? [first, first + 1] : [first];
  }
  const first = clamped % 2 === 0 ? clamped : clamped - 1;
  return first + 1 < totalPages ? [first, first + 1] : [first];
}

interface FixedPageSurfaceProps {
  bookId: string;
  format: string;
  protocolOrigin: string;
  pageIndex: number;
  targetWidthPx: number;
  aspectRatio: number;
  svgCache: React.MutableRefObject<Map<number, string>>;
  ocrResult?: OcrPageResult | null;
  pageMeta?: FixedPageMeta | null;
  showTextLayer: boolean;
  showOcrBoxes: boolean;
  lazy?: boolean;
}

function FixedPageSurface({
  bookId,
  format,
  protocolOrigin,
  pageIndex,
  targetWidthPx,
  aspectRatio,
  svgCache,
  ocrResult,
  pageMeta,
  showTextLayer,
  showOcrBoxes,
  lazy = false,
}: FixedPageSurfaceProps) {
  const isVectorSvg = format !== "djvu";
  const pageUrl = useMemo(
    () => buildYomiriUrl(protocolOrigin, `book/${bookId}/page/${pageIndex}`),
    [bookId, pageIndex, protocolOrigin],
  );

  const [svgMarkup, setSvgMarkup] = useState<string | null>(() =>
    isVectorSvg ? (svgCache.current.get(pageIndex) ?? null) : null,
  );
  const [loading, setLoading] = useState(
    isVectorSvg && !svgCache.current.has(pageIndex),
  );
  const [error, setError] = useState<string | null>(null);
  const [visible, setVisible] = useState(!lazy);
  const hostRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!lazy) {
      setVisible(true);
      return;
    }
    const el = hostRef.current;
    if (!el) return;
    const obs = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) {
          setVisible(true);
          obs.disconnect();
        }
      },
      { rootMargin: "420px 0px" },
    );
    obs.observe(el);
    return () => obs.disconnect();
  }, [lazy]);

  useEffect(() => {
    if (!isVectorSvg || !visible) return;
    const cached = svgCache.current.get(pageIndex);
    if (cached) {
      setSvgMarkup(cached);
      setLoading(false);
      setError(null);
      return;
    }

    let cancelled = false;
    setLoading(true);
    setError(null);

    fetch(pageUrl)
      .then(async (resp) => {
        if (!resp.ok) {
          throw new Error(`HTTP ${resp.status}`);
        }
        return resp.text();
      })
      .then((text) => {
        if (cancelled) return;
        // Bounded LRU cache (max 24 SVGs per document)
        if (svgCache.current.size >= 24) {
          const oldestKey = svgCache.current.keys().next().value;
          if (oldestKey !== undefined) svgCache.current.delete(oldestKey);
        }
        svgCache.current.set(pageIndex, text);
        setSvgMarkup(text);
        setLoading(false);
      })
      .catch(() => {
        if (!cancelled) {
          setError(tr("Halaman {0} belum dapat ditampilkan.", pageIndex + 1));
          setLoading(false);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [isVectorSvg, pageIndex, pageUrl, svgCache, visible]);

  const widthPx = Math.max(180, Math.round(targetWidthPx));
  const heightPx = Math.max(
    120,
    Math.round(widthPx / Math.max(aspectRatio, 0.25)),
  );

  return (
    <div
      ref={hostRef}
      data-fixed-page={pageIndex}
      className="relative shrink-0 overflow-hidden rounded-lg border bg-white shadow-lg"
      style={{
        width: `${widthPx}px`,
        height: `${heightPx}px`,
        borderColor: "var(--hr-border-subtle)",
      }}
    >
      {isVectorSvg ? (
        loading ? (
          <div
            className="flex h-full w-full items-center justify-center gap-2 text-xs"
            style={{ color: "var(--hr-text-muted)" }}
          >
            <Loader2 className="h-4 w-4 animate-spin" />
            <span className="tabular-nums">
              {tr("Halaman")} {pageIndex + 1}…
            </span>
          </div>
        ) : error ? (
          <div
            className="flex h-full w-full items-center justify-center p-4 text-center text-xs"
            style={{ color: "var(--hr-red)" }}
          >
            {error}
          </div>
        ) : (
          <div
            className="h-full w-full select-text [&>svg]:h-full [&>svg]:w-full"
            dangerouslySetInnerHTML={{ __html: svgMarkup ?? "" }}
          />
        )
      ) : (
        <>
          {visible && (
            <img
              src={pageUrl}
              alt={tr("Halaman {0}", pageIndex + 1)}
              draggable={false}
              className="h-full w-full object-contain select-none"
            />
          )}
          {showTextLayer && (
            <OcrTextLayerOverlay
              ocrResult={ocrResult}
              nativeSpans={pageMeta?.textOverlay}
              widthPx={widthPx}
              heightPx={heightPx}
              showBoxes={showOcrBoxes}
            />
          )}
        </>
      )}
    </div>
  );
}

/**
 * Quiet Ivory fixed-layout document viewer for XPS / OXPS / OFD / PPTX / PPT (crisp inline
 * vector SVG with native text selection + speaker notes) and DjVu (MRC PNG + hidden text / OCR).
 */
export function FixedDocumentViewer({
  motion,
  allowSwipe=true,
  rtl,
  bookId,
  format,
  protocolOrigin,
  totalPages,
  currentPage,
  pageDimensions,
  onChangePage,
  onStatus,
}: FixedDocumentViewerProps) {
  const isPresentation = format === "pptx" || format === "ppt";
  const isDjvu = format === "djvu";

  const [layout, setLayout] = useState<FixedLayoutMode>("single");
  const [zoomMode, setZoomMode] = useState<FixedZoomMode>(
    isPresentation ? "fit-page" : "fit-width",
  );
  const [zoomPct, setZoomPct] = useState<number>(100);
  const [startFromEven, setStartFromEven] = useState<boolean>(false);
  const [viewportSize, setViewportSize] = useState({ width: 920, height: 680 });
  const [showNotes, setShowNotes] = useState<boolean>(false);
  const [metaByPage, setMetaByPage] = useState<Record<number, FixedPageMeta>>(
    {},
  );
  const [ocrByPage, setOcrByPage] = useState<
    Record<number, OcrPageResult | null>
  >({});
  const [showTextLayer, setShowTextLayer] = useState<boolean>(true);
  const [showOcrBoxes, setShowOcrBoxes] = useState<boolean>(false);

  const scrollerRef = useRef<HTMLDivElement | null>(null);
  const svgCacheRef = useRef<Map<number, string>>(new Map());

  // Clear caches when switching book
  useEffect(() => {
    svgCacheRef.current.clear();
    setMetaByPage({});
    setOcrByPage({});
  }, [bookId]);

  useEffect(() => {
    const el = scrollerRef.current;
    if (!el) return;
    const ro = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect;
      if (rect && rect.width > 0 && rect.height > 0) {
        setViewportSize({ width: rect.width, height: rect.height });
      }
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const spreadPages = useMemo(
    () => computeSpread(currentPage, totalPages, startFromEven),
    [currentPage, startFromEven, totalPages],
  );

  const activePages = useMemo(() => {
    if (layout === "double") return spreadPages;
    return [Math.max(0, Math.min(currentPage, Math.max(totalPages - 1, 0)))];
  }, [currentPage, layout, spreadPages, totalPages]);

  // Fetch fixed-page metadata (PPTX/PPT speaker notes & DjVu native TXTa/TXTz spans)
  useEffect(() => {
    if (!isPresentation && !isDjvu) return;
    let cancelled = false;
    for (const pIdx of activePages) {
      if (metaByPage[pIdx] !== undefined) continue;
      void getFixedPageMeta(bookId, pIdx)
        .then((meta) => {
          if (!cancelled) {
            setMetaByPage((prev) => ({ ...prev, [pIdx]: meta }));
          }
        })
        .catch(() => undefined);
    }
    return () => {
      cancelled = true;
    };
  }, [activePages, bookId, isDjvu, isPresentation, metaByPage]);

  // Load cached OCR for visible DjVu pages
  useEffect(() => {
    if (!isDjvu) return;
    let cancelled = false;
    for (const pIdx of activePages) {
      if (ocrByPage[pIdx] !== undefined) continue;
      void getOcrPage(bookId, pIdx)
        .then((res) => {
          if (!cancelled) {
            setOcrByPage((prev) => prev[pIdx]!==undefined ? prev : { ...prev, [pIdx]: res });
          }
        })
        .catch(() => undefined);
    }
    return () => {
      cancelled = true;
    };
  }, [activePages, bookId, isDjvu, ocrByPage]);

  const stepPage = useCallback(
    (delta: 1 | -1) => {
      if (layout === "double") {
        const cur = computeSpread(currentPage, totalPages, startFromEven);
        if (cur.length === 0) return;
        if (delta > 0) {
          const next = cur[cur.length - 1] + 1;
          if (next < totalPages) onChangePage(next);
        } else {
          const prev = cur[0] - 1;
          if (prev >= 0) onChangePage(prev);
        }
      } else {
        const next = Math.max(0, Math.min(currentPage + delta, totalPages - 1));
        if (next !== currentPage) onChangePage(next);
      }
    },
    [currentPage, layout, onChangePage, startFromEven, totalPages],
  );

  const pageSwipe = usePageSwipe({
    motion,
    rtl,
    enabled: allowSwipe &&  layout !== "scroll" && zoomMode !== "custom",
    pageKey: bookId + ":" + currentPage + ":" + layout,

    canStep: (delta) =>
      delta > 0
        ? (layout === "double"
            ? (spreadPages.at(-1) ?? currentPage)
            : currentPage) <
          totalPages - 1
        : (layout === "double"
            ? (spreadPages[0] ?? currentPage)
            : currentPage) > 0,
    step: stepPage,
  });

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.target instanceof Element && e.target.closest("[data-reference],dialog[open]")) return;
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT")
      ) {
        return;
      }
      if (e.key === "ArrowRight" || e.key === "PageDown") {
        e.preventDefault();
        e.stopPropagation();
        stepPage(1);
      } else if (e.key === "ArrowLeft" || e.key === "PageUp") {
        e.preventDefault();
        e.stopPropagation();
        stepPage(-1);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [stepPage]);

  const aspectForPage = useCallback(
    (idx: number): number => {
      const dim = pageDimensions?.[idx];
      if (dim && dim[0] > 0 && dim[1] > 0) {
        return dim[0] / dim[1];
      }
      return isPresentation ? 16 / 9 : 0.72;
    },
    [isPresentation, pageDimensions],
  );

  const computePageWidthPx = useCallback(
    (idx: number): number => {
      const aspect = aspectForPage(idx);
      const availW = Math.max(1, viewportSize.width);
      const availH = Math.max(
        260,
        viewportSize.height - (showNotes ? 188 : 56),
      );
      const basePerSlotW =
        layout === "double"
          ? Math.max(1, (availW - 24) / 2)
          : Math.min(availW, 1080);

      if (zoomMode === "fit-width") {
        return basePerSlotW;
      }
      if (zoomMode === "fit-page") {
        const widthFromHeight = availH * aspect;
        return Math.min(basePerSlotW, widthFromHeight);
      }
      return Math.round((basePerSlotW * zoomPct) / 100);
    },
    [
      aspectForPage,
      layout,
      showNotes,
      viewportSize.height,
      viewportSize.width,
      zoomMode,
      zoomPct,
    ],
  );

  const currentNotes = metaByPage[currentPage]?.notes?.trim() ?? "";

  const handleRecognizeDjvuPage = useCallback(
    async (pageIdx: number, engine: string | null, lang: string | null, options?: import("../../lib/ocrPreparation").ScanOptions) => {
      options?.signal?.throwIfAborted();
      const res = await ocrBookPage(bookId, pageIdx, engine, lang, options?.expected);
      if (!options?.signal?.aborted && res.plainText.trim()) setOcrByPage((prev) => {
        // Keep the visible spread and a few recent scans, not every page in the queue.
        const next = {...prev, [pageIdx]: res};
        for (const key of Object.keys(next).map(Number)) {
          if (Math.abs(key-currentPage)>2 && key!==pageIdx) delete next[key];
        }
        return next;
      });
      return res;
    },
    [bookId, currentPage],
  );

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      {/* Quiet Ivory Secondary Viewer Bar */}
      <div
        className="hr-no-scrollbar flex h-11 shrink-0 items-center justify-between gap-2 overflow-x-auto border-b px-3 text-xs sm:px-4"
        style={{
          backgroundColor: "var(--hr-surface)",
          borderColor: "var(--hr-border-subtle)",
        }}
      >
        <div className="flex shrink-0 items-center gap-1.5">
          <div className="hr-segment">
            {(
              [
                {
                  id: "single",
                  label: tr("Tunggal"),
                  icon: <FileText className="h-3.5 w-3.5" />,
                },
                {
                  id: "double",
                  label: tr("Dua halaman"),
                  icon: <Columns2 className="h-3.5 w-3.5" />,
                },
                {
                  id: "scroll",
                  label: tr("Gulir"),
                  icon: <ScrollText className="h-3.5 w-3.5" />,
                },
              ] as {
                id: FixedLayoutMode;
                label: string;
                icon: React.ReactNode;
              }[]
            ).map((m) => (
              <button
                key={m.id}
                type="button"
                onClick={() => setLayout(m.id)}
                className="hr-segment-btn"
                data-active={layout === m.id}
              >
                {m.icon}
                <span>{m.label}</span>
              </button>
            ))}
          </div>

          {layout === "double" && (
            <button
              type="button"
              onClick={() => setStartFromEven((v) => !v)}
              className="hr-btn-ghost"
              data-active={startFromEven}
              title={tr("Halaman sampul tampil sendiri sebelum berpasangan")}
            >
              <BookOpen className="h-3.5 w-3.5" />
              <span>{tr("Sampul solo")}</span>
            </button>
          )}

          {isPresentation && (
            <button
              type="button"
              onClick={() => setShowNotes((v) => !v)}
              className="hr-btn-ghost"
              data-active={showNotes}
              title={tr("Tampilkan catatan pembicara untuk slide ini")}
            >
              <StickyNote className="h-3.5 w-3.5" />
              <span>{tr("Catatan pembicara")}</span>
              {currentNotes && (
                <span
                  className="h-1.5 w-1.5 rounded-full"
                  style={{ backgroundColor: "var(--hr-text-muted)" }}
                />
              )}
            </button>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1">
          {isDjvu && (
            <OcrPopoverControl key={bookId}
              bookId={bookId}
              currentPage={currentPage}
              totalPages={totalPages}
              currentPageOcr={ocrByPage[currentPage] ?? null}
              showTextLayer={showTextLayer}
              onToggleTextLayer={setShowTextLayer}
              showBoxes={showOcrBoxes}
              onToggleBoxes={setShowOcrBoxes}
              onRecognizePage={handleRecognizeDjvuPage}
              onCorrected={page => setOcrByPage(prev=>({...prev,[page.pageIndex]:page}))}
              onCacheCleared={() => setOcrByPage({})}
              onStatus={onStatus}
            />
          )}

          <button
            type="button"
            onClick={() => {
              setZoomMode("fit-width");
              setZoomPct(100);
            }}
            className="hr-btn-ghost"
            data-active={zoomMode === "fit-width"}
          >
            <MoveHorizontal className="h-3.5 w-3.5" />
            <span>{tr("Fit lebar")}</span>
          </button>

          <button
            type="button"
            onClick={() => {
              setZoomMode("fit-page");
              setZoomPct(100);
            }}
            className="hr-btn-ghost"
            data-active={zoomMode === "fit-page"}
          >
            <Maximize2 className="h-3.5 w-3.5" />
            <span>{tr("Fit halaman")}</span>
          </button>

          <div className="ml-1 flex items-center gap-0.5">
            <button
              type="button"
              onClick={() => {
                setZoomMode("custom");
                setZoomPct((z) => Math.max(50, z - 15));
              }}
              className="hr-icon-btn"
              style={{ width: 30, height: 30 }}
              title={tr("Perkecil")}
            >
              <ZoomOut className="h-3.5 w-3.5" />
            </button>
            <span
              className="w-11 text-center text-[12px] font-medium tabular-nums"
              style={{ color: "var(--hr-text-muted)" }}
            >
              {zoomMode === "custom" ? `${zoomPct}%` : "Auto"}
            </span>
            <button
              type="button"
              onClick={() => {
                setZoomMode("custom");
                setZoomPct((z) => Math.min(400, z + 15));
              }}
              className="hr-icon-btn"
              style={{ width: 30, height: 30 }}
              title={tr("Perbesar")}
            >
              <ZoomIn className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      </div>

      {/* Main Document Canvas */}
      <div
        ref={scrollerRef}
        {...pageSwipe}
        className="flex-1 overflow-auto p-6"
        style={{ backgroundColor: "var(--hr-bg)" }}
      >
        {layout === "scroll" ? (
          <div className="mx-auto flex flex-col items-center gap-5">
            {Array.from({ length: totalPages }, (_, idx) => (
              <div
                key={idx}
                className="flex flex-col items-center gap-1.5"
                onClick={() => {
                  if (idx !== currentPage) onChangePage(idx);
                }}
              >
                <FixedPageSurface
                  bookId={bookId}
                  format={format}
                  protocolOrigin={protocolOrigin}
                  pageIndex={idx}
                  targetWidthPx={computePageWidthPx(idx)}
                  aspectRatio={aspectForPage(idx)}
                  svgCache={svgCacheRef}
                  ocrResult={ocrByPage[idx]}
                  pageMeta={metaByPage[idx]}
                  showTextLayer={showTextLayer}
                  showOcrBoxes={showOcrBoxes}
                  lazy
                />
                <span
                  className="text-[11px] tabular-nums"
                  style={{ color: "var(--hr-text-faint)" }}
                >
                  {isPresentation
                    ? `Slide ${idx + 1}`
                    : tr("Halaman {0}", idx + 1)}{" "}
                  / {totalPages}
                </span>
              </div>
            ))}
          </div>
        ) : (
          <div className="flex min-h-full items-center justify-center gap-4">
            {activePages.map((idx) => (
              <FixedPageSurface
                key={idx}
                bookId={bookId}
                format={format}
                protocolOrigin={protocolOrigin}
                pageIndex={idx}
                targetWidthPx={computePageWidthPx(idx)}
                aspectRatio={aspectForPage(idx)}
                svgCache={svgCacheRef}
                ocrResult={ocrByPage[idx]}
                pageMeta={metaByPage[idx]}
                showTextLayer={showTextLayer}
                showOcrBoxes={showOcrBoxes}
              />
            ))}
          </div>
        )}
      </div>

      {/* Collapsible Speaker Notes Drawer (PPTX / PPT) */}
      {isPresentation && showNotes && (
        <div
          className="shrink-0 border-t px-6 py-3.5"
          style={{
            backgroundColor: "var(--hr-surface)",
            borderColor: "var(--hr-border-subtle)",
            maxHeight: "152px",
            overflowY: "auto",
          }}
        >
          <div
            className="mb-1.5 text-[12px] font-semibold"
            style={{ color: "var(--hr-text-muted)" }}
          >
            {tr("Catatan Pembicara · Slide")} {currentPage + 1}
          </div>
          <p
            className="whitespace-pre-wrap text-[13px] leading-relaxed"
            style={{
              color: currentNotes ? "var(--hr-text)" : "var(--hr-text-faint)",
            }}
          >
            {currentNotes || tr("Tidak ada catatan pada slide ini.")}
          </p>
        </div>
      )}
    </div>
  );
}
